use crate::transport::{
    AgentMethodReply, BluezTransport, BusEvent, DbusArg, DbusVal, TransportError,
};
use crate::types::{AuthRequestKind, ErrorCode, ManagedObjects, PropertyMap, LUME_AGENT_PATH};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::connection::Builder as ConnBuilder;
use zbus::blocking::{Connection as BlockingConn, MessageIterator};
use zbus::message::Type as MsgType;
use zbus::zvariant::{ObjectPath, OwnedValue, Structure, Type, Value};

const BLUEZ_BUS: &str = "org.bluez";
const BLUEZ_ROOT: &str = "/";
const BLUEZ_OBJ_MGR_ROOT: &str = "/org/bluez";
const MAX_PENDING_AGENT_CALLS: usize = 16;
const MAX_INFLIGHT_DBUS_CALLS: usize = 16;
const MAX_SYNC_WAITERS: usize = 32;
const MAX_QUEUED_CONTROL: usize = 128;
const MAX_QUEUED_SIGNALS: usize = 256;

fn is_authorized_bluez_sender(sender: &str, current_bluez_owner: Option<&str>) -> bool {
    current_bluez_owner == Some(sender)
}

enum ControlItem {
    Bus(zbus::Message),
    AsyncDone {
        op_id: u64,
        error: Option<TransportError>,
    },
    Closed(Option<TransportError>),
}

struct QueueState {
    control: VecDeque<ControlItem>,
    signals: VecDeque<zbus::Message>,
    evicted_signals: u64,
    closed: bool,
}

struct BoundedBusQueue {
    state: Mutex<QueueState>,
    notify_read: Condvar,
    notify_control_space: Condvar,
}

impl BoundedBusQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                control: VecDeque::new(),
                signals: VecDeque::new(),
                evicted_signals: 0,
                closed: false,
            }),
            notify_read: Condvar::new(),
            notify_control_space: Condvar::new(),
        }
    }

    fn is_property_changed(msg: &zbus::Message) -> bool {
        let hdr = msg.header();
        hdr.message_type() == MsgType::Signal
            && hdr.interface().map(|i| i.as_str()) == Some("org.freedesktop.DBus.Properties")
            && hdr.member().map(|m| m.as_str()) == Some("PropertiesChanged")
    }

    fn push_bus(&self, msg: zbus::Message) -> bool {
        if Self::is_property_changed(&msg) {
            let mut guard = self.state.lock().unwrap();
            if guard.closed {
                return false;
            }
            while guard.signals.len() >= MAX_QUEUED_SIGNALS {
                guard.signals.pop_front();
                guard.evicted_signals = guard.evicted_signals.saturating_add(1);
            }
            guard.signals.push_back(msg);
            self.notify_read.notify_one();
            return true;
        }
        self.push_control(ControlItem::Bus(msg))
    }

    fn push_control(&self, item: ControlItem) -> bool {
        let mut guard = self.state.lock().unwrap();
        while guard.control.len() >= MAX_QUEUED_CONTROL && !guard.closed {
            guard = self.notify_control_space.wait(guard).unwrap();
        }
        if guard.closed {
            return false;
        }
        guard.control.push_back(item);
        self.notify_read.notify_one();
        true
    }

    fn close(&self) {
        let mut guard = self.state.lock().unwrap();
        guard.closed = true;
        self.notify_read.notify_all();
        self.notify_control_space.notify_all();
    }

    fn pop_batch(
        &self,
        wait: Duration,
    ) -> Result<(Vec<ControlItem>, Vec<zbus::Message>), TransportError> {
        let mut guard = self.state.lock().unwrap();
        if guard.control.is_empty() && guard.signals.is_empty() && !guard.closed && !wait.is_zero()
        {
            let deadline = Instant::now() + wait;
            loop {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                if rem.is_zero() {
                    break;
                }
                let (next_guard, res) = self.notify_read.wait_timeout(guard, rem).unwrap();
                guard = next_guard;
                if !guard.control.is_empty()
                    || !guard.signals.is_empty()
                    || guard.closed
                    || res.timed_out()
                {
                    break;
                }
            }
        }
        if guard.control.is_empty() && guard.signals.is_empty() {
            if guard.closed {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.Disconnected",
                    "D-Bus connection closed",
                ));
            }
            return Ok((Vec::new(), Vec::new()));
        }
        let control: Vec<ControlItem> = guard.control.drain(..).collect();
        if !control.is_empty() {
            self.notify_control_space.notify_all();
        }
        let signals: Vec<zbus::Message> = guard.signals.drain(..).collect();
        Ok((control, signals))
    }
}

struct WorkerSlotGuard(Arc<AtomicUsize>);

impl Drop for WorkerSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct InflightOp {
    object_path: String,
    method: String,
    deadline: Option<Instant>,
}

fn call_sync_timeout<T, F>(
    conn: &BlockingConn,
    waiters: &Arc<AtomicUsize>,
    timeout_ms: i32,
    op: F,
) -> Result<T, TransportError>
where
    T: Send + 'static,
    F: FnOnce(BlockingConn) -> Result<T, TransportError> + Send + 'static,
{
    if timeout_ms <= 0 {
        return op(conn.clone());
    }
    if waiters.load(Ordering::Acquire) >= MAX_SYNC_WAITERS {
        return Err(TransportError::new(
            "org.bluez.Error.InProgress",
            "too many pending timed-out D-Bus calls",
        ));
    }
    waiters.fetch_add(1, Ordering::AcqRel);
    let guard = WorkerSlotGuard(Arc::clone(waiters));
    let conn_cloned = conn.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("lume-bluez-rpc".to_string())
        .spawn(move || {
            let _slot = guard;
            let _ = tx.send(op(conn_cloned));
        })
        .map_err(|e| TransportError::new("org.freedesktop.DBus.Error.Failed", e.to_string()))?;
    match rx.recv_timeout(Duration::from_millis(timeout_ms as u64)) {
        Ok(res) => res,
        Err(_) => Err(TransportError::new(
            "org.freedesktop.DBus.Error.Timeout",
            "D-Bus call timed out",
        )),
    }
}

fn zbus_err_to_transport(err: zbus::Error) -> TransportError {
    match err {
        zbus::Error::MethodError(name, detail, _) => {
            let dbus_name = name.as_str().to_string();
            let message = detail.unwrap_or_else(|| dbus_name.clone());
            TransportError::new(dbus_name, message)
        }
        zbus::Error::InputOutput(ref io_err) if io_err.kind() == ErrorKind::TimedOut => {
            TransportError::new("org.freedesktop.DBus.Error.Timeout", err.to_string())
        }
        zbus::Error::InputOutput(_) | zbus::Error::Connection(_, _) => {
            TransportError::new("org.freedesktop.DBus.Error.Disconnected", err.to_string())
        }
        other => TransportError::new("org.freedesktop.DBus.Error.Failed", other.to_string()),
    }
}

fn zvariant_to_dbus_val(val: &Value<'_>) -> DbusVal {
    match val {
        Value::U8(v) => DbusVal::Byte(*v),
        Value::Bool(v) => DbusVal::Bool(*v),
        Value::I16(v) => DbusVal::I16(*v),
        Value::U16(v) => DbusVal::U16(*v),
        Value::I32(v) => DbusVal::I32(*v),
        Value::U32(v) => DbusVal::U32(*v),
        Value::I64(v) => DbusVal::I64(*v),
        Value::U64(v) => DbusVal::U64(*v),
        Value::F64(v) => DbusVal::F64(*v),
        Value::ObjectPath(p) => DbusVal::ObjectPath(p.to_string()),
        Value::Str(s) => DbusVal::Str(s.to_string()),
        Value::Signature(s) => DbusVal::Str(s.to_string()),
        Value::Value(inner) => zvariant_to_dbus_val(inner),
        Value::Array(arr) => DbusVal::Array(arr.iter().map(zvariant_to_dbus_val).collect()),
        Value::Dict(dict) => {
            let mut map = BTreeMap::new();
            for (k, v) in dict.iter() {
                let key = zvariant_to_dbus_val(k).as_str().unwrap_or("").to_string();
                if !key.is_empty() {
                    map.insert(key, zvariant_to_dbus_val(v));
                }
            }
            DbusVal::Dict(map)
        }
        _ => DbusVal::Other,
    }
}

fn dbus_arg_to_value<'a>(arg: &'a DbusArg) -> Result<Value<'a>, TransportError> {
    match arg {
        DbusArg::ObjectPath(s) => ObjectPath::try_from(s.as_str())
            .map(Value::ObjectPath)
            .map_err(|e| TransportError::new("org.freedesktop.DBus.Error.InvalidArgs", e.to_string())),
        DbusArg::Str(s) => Ok(Value::from(s.as_str())),
        DbusArg::Bool(b) => Ok(Value::Bool(*b)),
        DbusArg::U32(u) => Ok(Value::U32(*u)),
    }
}

fn dbus_arg_to_owned_value(arg: &DbusArg) -> Result<OwnedValue, TransportError> {
    OwnedValue::try_from(dbus_arg_to_value(arg)?)
        .map_err(|e| TransportError::new("org.freedesktop.DBus.Error.InvalidArgs", e.to_string()))
}

fn call_with_first<A: Serialize + Type>(
    conn: &BlockingConn,
    path: &str,
    iface: &str,
    method: &str,
    first: &A,
    second: Option<&DbusArg>,
) -> Result<(), TransportError> {
    let res = match second {
        None => conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, first),
        Some(DbusArg::ObjectPath(s)) => {
            let p = ObjectPath::try_from(s.as_str()).map_err(|e| {
                TransportError::new("org.freedesktop.DBus.Error.InvalidArgs", e.to_string())
            })?;
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, p))
        }
        Some(DbusArg::Str(s)) => {
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, s.as_str()))
        }
        Some(DbusArg::Bool(b)) => {
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, *b))
        }
        Some(DbusArg::U32(u)) => {
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, *u))
        }
    };
    res.map(|_| ()).map_err(zbus_err_to_transport)
}

fn invoke_bluez_method(
    conn: &BlockingConn,
    path: &str,
    iface: &str,
    method: &str,
    args: &[DbusArg],
) -> Result<(), TransportError> {
    match args {
        [] => conn
            .call_method(Some(BLUEZ_BUS), path, Some(iface), method, &())
            .map(|_| ())
            .map_err(zbus_err_to_transport),
        [first] => dispatch_first_arg(conn, path, iface, method, first, None),
        [first, second] => dispatch_first_arg(conn, path, iface, method, first, Some(second)),
        _ => Err(TransportError::new(
            "org.freedesktop.DBus.Error.InvalidArgs",
            "unsupported BlueZ argument arity",
        )),
    }
}

fn dispatch_first_arg(
    conn: &BlockingConn,
    path: &str,
    iface: &str,
    method: &str,
    first: &DbusArg,
    second: Option<&DbusArg>,
) -> Result<(), TransportError> {
    match first {
        DbusArg::ObjectPath(s) => {
            let p = ObjectPath::try_from(s.as_str()).map_err(|e| {
                TransportError::new("org.freedesktop.DBus.Error.InvalidArgs", e.to_string())
            })?;
            call_with_first(conn, path, iface, method, &p, second)
        }
        DbusArg::Str(s) => call_with_first(conn, path, iface, method, &s.as_str(), second),
        DbusArg::Bool(b) => call_with_first(conn, path, iface, method, b, second),
        DbusArg::U32(u) => call_with_first(conn, path, iface, method, u, second),
    }
}

fn read_body_args(msg: &zbus::Message) -> Vec<DbusVal> {
    let body = msg.body();
    if body.is_empty() {
        return Vec::new();
    }
    let Ok(parsed) = body.deserialize::<Structure<'_>>() else {
        return Vec::new();
    };
    parsed.fields().iter().map(zvariant_to_dbus_val).collect()
}

fn dbus_val_to_interface_map(val: DbusVal) -> Option<BTreeMap<String, PropertyMap>> {
    let DbusVal::Dict(ifaces_raw) = val else {
        return None;
    };
    let mut out = BTreeMap::new();
    for (iface, props_val) in ifaces_raw {
        if let DbusVal::Dict(props) = props_val {
            out.insert(iface, props);
        }
    }
    Some(out)
}

pub struct ZbusTransport {
    conn: Option<BlockingConn>,
    queue: Arc<BoundedBusQueue>,
    reader: Option<thread::JoinHandle<()>>,
    next_call_id: u64,
    next_op_id: u64,
    pending_agent_calls: HashMap<u64, zbus::Message>,
    inflight_ops: HashMap<u64, InflightOp>,
    inflight_workers: Arc<AtomicUsize>,
    sync_waiters: Arc<AtomicUsize>,
    registered_agent_path: Option<String>,
}

impl ZbusTransport {
    pub fn connect() -> Result<Self, TransportError> {
        let conn = ConnBuilder::system()
            .map_err(zbus_err_to_transport)?
            .method_timeout(Duration::from_secs(40))
            .build()
            .map_err(zbus_err_to_transport)?;
        Self::from_connection(conn)
    }

    #[cfg(test)]
    pub(crate) fn connect_address(addr: &str) -> Result<Self, TransportError> {
        let conn = ConnBuilder::address(addr)
            .map_err(zbus_err_to_transport)?
            .method_timeout(Duration::from_secs(40))
            .build()
            .map_err(zbus_err_to_transport)?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: BlockingConn) -> Result<Self, TransportError> {
        let sync_waiters = Arc::new(AtomicUsize::new(0));
        let rules = [
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesAdded'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesRemoved'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
        ];
        for rule in rules {
            let rule_str = rule.to_string();
            call_sync_timeout(&conn, &sync_waiters, 2_000, move |c| {
                c.call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "AddMatch",
                    &rule_str,
                )
                .map(|_| ())
                .map_err(zbus_err_to_transport)
            })?;
        }

        let queue = Arc::new(BoundedBusQueue::new());
        let reader_queue = Arc::clone(&queue);
        let reader_conn = conn.clone();
        let reader = thread::Builder::new()
            .name("lume-bluez-reader".to_string())
            .spawn(move || {
                for item in MessageIterator::from(&reader_conn) {
                    match item {
                        Ok(msg) => {
                            if !reader_queue.push_bus(msg) {
                                return;
                            }
                        }
                        Err(err) => {
                            let _ = reader_queue
                                .push_control(ControlItem::Closed(Some(zbus_err_to_transport(err))));
                            return;
                        }
                    }
                }
                let _ = reader_queue.push_control(ControlItem::Closed(None));
            })
            .map_err(|e| TransportError::new("org.freedesktop.DBus.Error.Failed", e.to_string()))?;

        Ok(Self {
            conn: Some(conn),
            queue,
            reader: Some(reader),
            next_call_id: 1,
            next_op_id: 1,
            pending_agent_calls: HashMap::new(),
            inflight_ops: HashMap::new(),
            inflight_workers: Arc::new(AtomicUsize::new(0)),
            sync_waiters,
            registered_agent_path: None,
        })
    }

    fn conn(&self) -> Result<&BlockingConn, TransportError> {
        self.conn.as_ref().ok_or_else(|| {
            TransportError::new(
                "org.freedesktop.DBus.Error.Disconnected",
                "D-Bus connection closed",
            )
        })
    }

    fn is_bluez_sender(&self, sender: Option<&str>) -> bool {
        let Some(sender) = sender else {
            return false;
        };
        let Some(conn) = &self.conn else {
            return false;
        };
        let owner = call_sync_timeout(conn, &self.sync_waiters, 1_000, move |c| {
            let reply = c
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetNameOwner",
                    &BLUEZ_BUS,
                )
                .map_err(zbus_err_to_transport)?;
            reply
                .body()
                .deserialize::<String>()
                .map_err(zbus_err_to_transport)
        })
        .ok();
        is_authorized_bluez_sender(sender, owner.as_deref())
    }

    fn queue_agent_call(
        &mut self,
        msg: zbus::Message,
        device_path: String,
        auth: AuthRequestKind,
    ) -> Option<BusEvent> {
        if self.pending_agent_calls.len() >= MAX_PENDING_AGENT_CALLS {
            if let Some(conn) = &self.conn {
                let hdr = msg.header();
                let _ = conn.reply_error(
                    &hdr,
                    "org.bluez.Error.Rejected",
                    &"Too many pending pairing authentication requests",
                );
            }
            return None;
        }
        let call_id = self.next_call_id;
        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
        self.pending_agent_calls.insert(call_id, msg);
        Some(BusEvent::AgentCall {
            call_id,
            device_path,
            auth,
        })
    }

    fn handle_bus_message(&mut self, msg: zbus::Message, events: &mut Vec<BusEvent>) {
        let hdr = msg.header();
        let iface = hdr.interface().map(|i| i.as_str());
        let member = hdr.member().map(|m| m.as_str());
        let path = hdr.path().map(|p| p.as_str()).unwrap_or("");

        match hdr.message_type() {
            MsgType::Signal => match (iface, member) {
                (Some("org.freedesktop.DBus.ObjectManager"), Some("InterfacesAdded")) => {
                    let mut args = read_body_args(&msg);
                    if args.len() >= 2 {
                        let object_path = args[0].as_str().unwrap_or("").to_string();
                        if let Some(interfaces) = dbus_val_to_interface_map(args.remove(1)) {
                            if !object_path.is_empty() {
                                events.push(BusEvent::InterfacesAdded {
                                    object_path,
                                    interfaces,
                                });
                            }
                        }
                    }
                }
                (Some("org.freedesktop.DBus.ObjectManager"), Some("InterfacesRemoved")) => {
                    let args = read_body_args(&msg);
                    if args.len() >= 2 {
                        let object_path = args[0].as_str().unwrap_or("").to_string();
                        let interfaces = args[1]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default();
                        if !object_path.is_empty() {
                            events.push(BusEvent::InterfacesRemoved {
                                object_path,
                                interfaces,
                            });
                        }
                    }
                }
                (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
                    let mut args = read_body_args(&msg);
                    if !path.is_empty() && args.len() >= 2 {
                        let interface = args[0].as_str().unwrap_or("").to_string();
                        let invalidated = args
                            .get(2)
                            .and_then(DbusVal::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default();
                        if let DbusVal::Dict(changed) = args.remove(1) {
                            events.push(BusEvent::PropertiesChanged {
                                object_path: path.to_string(),
                                interface,
                                changed,
                                invalidated,
                            });
                        }
                    }
                }
                (Some("org.freedesktop.DBus"), Some("NameOwnerChanged")) => {
                    let args = read_body_args(&msg);
                    if args.len() >= 3 && args[0].as_str() == Some(BLUEZ_BUS) {
                        let new_owner = args[2].as_str().unwrap_or("");
                        events.push(BusEvent::BluezOwnerChanged {
                            has_owner: !new_owner.is_empty(),
                        });
                    }
                }
                _ => {}
            },
            MsgType::MethodCall
                if path == LUME_AGENT_PATH
                    || self.registered_agent_path.as_deref() == Some(path) =>
            {
                let sender = hdr.sender().map(|s| s.as_str());
                if !self.is_bluez_sender(sender) {
                    if let Some(conn) = &self.conn {
                        let _ = conn.reply_error(
                            &hdr,
                            "org.freedesktop.DBus.Error.AccessDenied",
                            &"Only the current org.bluez owner may invoke this pairing agent",
                        );
                    }
                    return;
                }
                if iface != Some("org.bluez.Agent1") {
                    return;
                }
                match member {
                    Some("Cancel") => {
                        if let Some(conn) = &self.conn {
                            let _ = conn.reply(&hdr, &());
                        }
                        events.push(BusEvent::AgentCancel);
                    }
                    Some("Release") => {
                        if let Some(conn) = &self.conn {
                            let _ = conn.reply(&hdr, &());
                        }
                        events.push(BusEvent::AgentRelease);
                    }
                    Some("RequestPinCode") => {
                        let dev = read_body_args(&msg)
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        drop(hdr);
                        if let Some(ev) =
                            self.queue_agent_call(msg, dev, AuthRequestKind::RequestPinCode)
                        {
                            events.push(ev);
                        }
                    }
                    Some("DisplayPinCode") => {
                        let args = read_body_args(&msg);
                        let dev = args
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        let pincode = args
                            .get(1)
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        if let Some(conn) = &self.conn {
                            let _ = conn.reply(&hdr, &());
                        }
                        let id = self.next_call_id;
                        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
                        events.push(BusEvent::AgentCall {
                            call_id: id,
                            device_path: dev,
                            auth: AuthRequestKind::DisplayPinCode { pincode },
                        });
                    }
                    Some("RequestPasskey") => {
                        let dev = read_body_args(&msg)
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        drop(hdr);
                        if let Some(ev) =
                            self.queue_agent_call(msg, dev, AuthRequestKind::RequestPasskey)
                        {
                            events.push(ev);
                        }
                    }
                    Some("DisplayPasskey") => {
                        let args = read_body_args(&msg);
                        let dev = args
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        let passkey = args.get(1).and_then(DbusVal::as_u32).unwrap_or(0);
                        let entered = args
                            .get(2)
                            .and_then(|v| match v {
                                DbusVal::U16(n) => Some(*n),
                                other => other.as_u32().and_then(|u| u16::try_from(u).ok()),
                            })
                            .unwrap_or(0);
                        if let Some(conn) = &self.conn {
                            let _ = conn.reply(&hdr, &());
                        }
                        let id = self.next_call_id;
                        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
                        events.push(BusEvent::AgentCall {
                            call_id: id,
                            device_path: dev,
                            auth: AuthRequestKind::DisplayPasskey { passkey, entered },
                        });
                    }
                    Some("RequestConfirmation") => {
                        let args = read_body_args(&msg);
                        let dev = args
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        let passkey = args.get(1).and_then(DbusVal::as_u32).unwrap_or(0);
                        drop(hdr);
                        if let Some(ev) = self.queue_agent_call(
                            msg,
                            dev,
                            AuthRequestKind::RequestConfirmation { passkey },
                        ) {
                            events.push(ev);
                        }
                    }
                    Some("RequestAuthorization") => {
                        let dev = read_body_args(&msg)
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        drop(hdr);
                        if let Some(ev) =
                            self.queue_agent_call(msg, dev, AuthRequestKind::RequestAuthorization)
                        {
                            events.push(ev);
                        }
                    }
                    Some("AuthorizeService") => {
                        let args = read_body_args(&msg);
                        let dev = args
                            .first()
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        let uuid = args
                            .get(1)
                            .and_then(DbusVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        drop(hdr);
                        if let Some(ev) = self.queue_agent_call(
                            msg,
                            dev,
                            AuthRequestKind::AuthorizeService { uuid },
                        ) {
                            events.push(ev);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl Drop for ZbusTransport {
    fn drop(&mut self) {
        let ids: Vec<u64> = self.pending_agent_calls.keys().copied().collect();
        for id in ids {
            let _ = self.reply_agent_call(id, Err(ErrorCode::AuthCanceled));
        }
        if let Some(path) = self.registered_agent_path.take() {
            if let Some(conn) = &self.conn {
                let _ = call_sync_timeout(conn, &self.sync_waiters, 1_000, move |c| {
                    let obj_path = ObjectPath::try_from(path.as_str()).map_err(|e| {
                        TransportError::new("org.freedesktop.DBus.Error.InvalidArgs", e.to_string())
                    })?;
                    c.call_method(
                        Some(BLUEZ_BUS),
                        BLUEZ_OBJ_MGR_ROOT,
                        Some("org.bluez.AgentManager1"),
                        "UnregisterAgent",
                        &obj_path,
                    )
                    .map(|_| ())
                    .map_err(zbus_err_to_transport)
                });
            }
        }
        self.queue.close();
        if let Some(conn) = self.conn.take() {
            let _ = conn.close();
        }
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
    }
}

impl BluezTransport for ZbusTransport {
    fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError> {
        let conn = self.conn()?;
        call_sync_timeout(conn, &self.sync_waiters, 4_000, move |c| {
            let reply = c
                .call_method(
                    Some(BLUEZ_BUS),
                    BLUEZ_ROOT,
                    Some("org.freedesktop.DBus.ObjectManager"),
                    "GetManagedObjects",
                    &(),
                )
                .map_err(zbus_err_to_transport)?;
            let body = reply.body();
            if body.is_empty() {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.InvalidArgs",
                    "empty GetManagedObjects response",
                ));
            }
            let parsed: Structure<'_> = body.deserialize().map_err(|_| {
                TransportError::new(
                    "org.freedesktop.DBus.Error.InvalidArgs",
                    "unexpected GetManagedObjects payload",
                )
            })?;
            let Some(DbusVal::Dict(objects_raw)) = parsed.fields().first().map(zvariant_to_dbus_val)
            else {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.InvalidArgs",
                    "unexpected GetManagedObjects payload",
                ));
            };
            let mut out = BTreeMap::new();
            for (path, ifaces_val) in objects_raw {
                if let Some(ifaces) = dbus_val_to_interface_map(ifaces_val) {
                    out.insert(path, ifaces);
                }
            }
            Ok(out)
        })
    }

    fn call_method(
        &mut self,
        object_path: &str,
        interface: &str,
        method: &str,
        args: &[DbusArg],
        timeout_ms: i32,
    ) -> Result<(), TransportError> {
        // Long device/adapter methods (Pair, Connect, Disconnect, RemoveDevice) must not
        // block the caller loop so incoming org.bluez.Agent1 calls can be serviced concurrently.
        let async_bluez_op = matches!(
            (interface, method),
            ("org.bluez.Device1", "Pair" | "Connect" | "Disconnect")
                | (
                    "org.bluez.Adapter1",
                    "RemoveDevice" | "StartDiscovery" | "StopDiscovery"
                )
        );
        if async_bluez_op {
            if self.inflight_workers.load(Ordering::Acquire) >= MAX_INFLIGHT_DBUS_CALLS {
                return Err(TransportError::new(
                    "org.bluez.Error.InProgress",
                    "too many concurrent D-Bus calls",
                ));
            }
            let conn = self.conn()?.clone();
            let queue = Arc::clone(&self.queue);
            let op_id = self.next_op_id;
            self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
            let deadline = (timeout_ms > 0)
                .then(|| Instant::now() + Duration::from_millis(timeout_ms as u64));
            self.inflight_ops.insert(
                op_id,
                InflightOp {
                    object_path: object_path.to_string(),
                    method: method.to_string(),
                    deadline,
                },
            );
            let path = object_path.to_string();
            let iface = interface.to_string();
            let meth = method.to_string();
            let owned_args = args.to_vec();
            self.inflight_workers.fetch_add(1, Ordering::AcqRel);
            let slot_guard = WorkerSlotGuard(Arc::clone(&self.inflight_workers));
            if let Err(err) = thread::Builder::new()
                .name("lume-bluez-call".to_string())
                .spawn(move || {
                    let _slot = slot_guard;
                    let error =
                        invoke_bluez_method(&conn, &path, &iface, &meth, &owned_args).err();
                    let _ = queue.push_control(ControlItem::AsyncDone { op_id, error });
                })
            {
                self.inflight_ops.remove(&op_id);
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.Failed",
                    err.to_string(),
                ));
            }
            return Ok(());
        }

        let conn = self.conn()?;
        let path = object_path.to_string();
        let iface = interface.to_string();
        let meth = method.to_string();
        let owned_args = args.to_vec();
        call_sync_timeout(conn, &self.sync_waiters, timeout_ms, move |c| {
            invoke_bluez_method(&c, &path, &iface, &meth, &owned_args)
        })
    }

    fn set_property(
        &mut self,
        object_path: &str,
        interface: &str,
        property: &str,
        value: DbusArg,
        timeout_ms: i32,
    ) -> Result<(), TransportError> {
        let conn = self.conn()?;
        let val = dbus_arg_to_owned_value(&value)?;
        let path = object_path.to_string();
        let iface = interface.to_string();
        let prop = property.to_string();
        call_sync_timeout(conn, &self.sync_waiters, timeout_ms, move |c| {
            c.call_method(
                Some(BLUEZ_BUS),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(iface, prop, val),
            )
            .map(|_| ())
            .map_err(zbus_err_to_transport)
        })
    }

    fn register_agent(&mut self, agent_path: &str, capability: &str) -> Result<(), TransportError> {
        self.call_method(
            BLUEZ_OBJ_MGR_ROOT,
            "org.bluez.AgentManager1",
            "RegisterAgent",
            &[
                DbusArg::ObjectPath(agent_path.to_string()),
                DbusArg::Str(capability.to_string()),
            ],
            3000,
        )?;
        self.registered_agent_path = Some(agent_path.to_string());
        Ok(())
    }

    fn unregister_agent(&mut self, agent_path: &str) -> Result<(), TransportError> {
        let res = self.call_method(
            BLUEZ_OBJ_MGR_ROOT,
            "org.bluez.AgentManager1",
            "UnregisterAgent",
            &[DbusArg::ObjectPath(agent_path.to_string())],
            2000,
        );
        self.registered_agent_path = None;
        res
    }

    fn request_default_agent(&mut self, agent_path: &str) -> Result<(), TransportError> {
        self.call_method(
            BLUEZ_OBJ_MGR_ROOT,
            "org.bluez.AgentManager1",
            "RequestDefaultAgent",
            &[DbusArg::ObjectPath(agent_path.to_string())],
            3000,
        )
    }

    fn poll_events(&mut self, wait_ms: i32) -> Result<Vec<BusEvent>, TransportError> {
        let now = Instant::now();
        let mut events = Vec::new();
        let expired: Vec<u64> = self
            .inflight_ops
            .iter()
            .filter_map(|(id, op)| op.deadline.filter(|d| *d <= now).map(|_| *id))
            .collect();
        for op_id in expired {
            if let Some(op) = self.inflight_ops.remove(&op_id) {
                events.push(BusEvent::MethodFailed {
                    object_path: op.object_path,
                    method: op.method,
                    error: TransportError::new(
                        "org.freedesktop.DBus.Error.Timeout",
                        "D-Bus call timed out",
                    ),
                });
            }
        }

        let mut effective_wait = if wait_ms > 0 && events.is_empty() {
            Duration::from_millis(wait_ms as u64)
        } else {
            Duration::ZERO
        };
        if let Some(earliest) = self.inflight_ops.values().filter_map(|op| op.deadline).min() {
            effective_wait = effective_wait.min(earliest.saturating_duration_since(now));
        }

        let (control, signals) = self.queue.pop_batch(effective_wait)?;
        for item in control {
            match item {
                ControlItem::AsyncDone { op_id, error } => {
                    if let Some(op) = self.inflight_ops.remove(&op_id) {
                        if let Some(error) = error {
                            events.push(BusEvent::MethodFailed {
                                object_path: op.object_path,
                                method: op.method,
                                error,
                            });
                        }
                    }
                }
                ControlItem::Closed(err) => {
                    return Err(err.unwrap_or_else(|| {
                        TransportError::new(
                            "org.freedesktop.DBus.Error.Disconnected",
                            "D-Bus connection closed",
                        )
                    }));
                }
                ControlItem::Bus(bus_msg) => self.handle_bus_message(bus_msg, &mut events),
            }
        }
        for sig_msg in signals {
            self.handle_bus_message(sig_msg, &mut events);
        }

        let after = Instant::now();
        let expired_after: Vec<u64> = self
            .inflight_ops
            .iter()
            .filter_map(|(id, op)| op.deadline.filter(|d| *d <= after).map(|_| *id))
            .collect();
        for op_id in expired_after {
            if let Some(op) = self.inflight_ops.remove(&op_id) {
                events.push(BusEvent::MethodFailed {
                    object_path: op.object_path,
                    method: op.method,
                    error: TransportError::new(
                        "org.freedesktop.DBus.Error.Timeout",
                        "D-Bus call timed out",
                    ),
                });
            }
        }
        Ok(events)
    }

    fn reply_agent_call(
        &mut self,
        call_id: u64,
        reply: Result<AgentMethodReply, ErrorCode>,
    ) -> Result<(), TransportError> {
        let Some(incoming) = self.pending_agent_calls.remove(&call_id) else {
            return Ok(());
        };
        let conn = self.conn()?;
        let hdr = incoming.header();
        let res = match reply {
            Ok(AgentMethodReply::Void) => conn.reply(&hdr, &()),
            Ok(AgentMethodReply::PinCode(pin)) => conn.reply(&hdr, &pin),
            Ok(AgentMethodReply::Passkey(key)) => conn.reply(&hdr, &key),
            Err(code) => {
                let err_name = match code {
                    ErrorCode::AuthCanceled => "org.bluez.Error.Canceled",
                    _ => "org.bluez.Error.Rejected",
                };
                conn.reply_error(&hdr, err_name, &code.as_str())
            }
        };
        res.map_err(zbus_err_to_transport)
    }
}

#[cfg(test)]
mod authorization_tests {
    use super::{is_authorized_bluez_sender, zvariant_to_dbus_val};
    use crate::transport::DbusVal;
    use zbus::zvariant::{Dict, ObjectPath, Signature, Value};

    #[test]
    fn pairing_agent_accepts_only_the_current_bluez_unique_owner() {
        assert!(is_authorized_bluez_sender(":1.42", Some(":1.42")));
        assert!(!is_authorized_bluez_sender(":1.43", Some(":1.42")));
        assert!(!is_authorized_bluez_sender(":1.42", None));
        assert!(!is_authorized_bluez_sender("org.bluez", Some(":1.42")));
    }

    #[test]
    fn zvariant_conversion_preserves_object_paths_and_nested_dicts() {
        let path = Value::ObjectPath(ObjectPath::try_from("/org/bluez/hci0").unwrap());
        assert_eq!(
            zvariant_to_dbus_val(&path),
            DbusVal::ObjectPath("/org/bluez/hci0".to_string())
        );

        let mut props = Dict::new(&Signature::Str, &Signature::Variant);
        props
            .append(
                Value::from("Powered"),
                Value::Value(Box::new(Value::Bool(true))),
            )
            .unwrap();
        let converted = zvariant_to_dbus_val(&Value::Dict(props));
        let dict = converted.as_dict().expect("dict");
        assert_eq!(dict.get("Powered").and_then(DbusVal::as_bool), Some(true));
    }

    #[test]
    fn dbus_arg_conversion_validates_object_paths_and_error_mapping() {
        use super::{dbus_arg_to_value, zbus_err_to_transport};
        use crate::transport::DbusArg;
        use std::io;

        assert!(dbus_arg_to_value(&DbusArg::ObjectPath("/org/bluez/hci0".into())).is_ok());
        let bad = dbus_arg_to_value(&DbusArg::ObjectPath("not a valid path".into())).unwrap_err();
        assert_eq!(bad.dbus_name, "org.freedesktop.DBus.Error.InvalidArgs");

        let timeout_err = zbus_err_to_transport(zbus::Error::InputOutput(
            io::Error::new(io::ErrorKind::TimedOut, "timed out").into(),
        ));
        assert_eq!(timeout_err.dbus_name, "org.freedesktop.DBus.Error.Timeout");
    }

    #[test]
    fn bounded_queue_evicts_property_floods_without_starving_control_or_deadlocking() {
        use super::{BoundedBusQueue, ControlItem, MAX_QUEUED_SIGNALS};
        use zbus::Message;

        let queue = BoundedBusQueue::new();
        for i in 0..1_000u32 {
            let prop_sig = Message::signal(
                "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01",
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
            )
            .unwrap()
            .build(&(
                "org.bluez.Device1",
                std::collections::HashMap::<String, zbus::zvariant::OwnedValue>::new(),
                vec![format!("Prop{i}")],
            ))
            .unwrap();
            assert!(queue.push_bus(prop_sig));
        }

        assert!(queue.push_control(ControlItem::AsyncDone {
            op_id: 42,
            error: None,
        }));

        {
            let state = queue.state.lock().unwrap();
            assert_eq!(state.signals.len(), MAX_QUEUED_SIGNALS);
            assert_eq!(state.evicted_signals, 1_000 - MAX_QUEUED_SIGNALS as u64);
        }

        let (control, signals) = queue.pop_batch(std::time::Duration::ZERO).unwrap();
        assert_eq!(control.len(), 1);
        assert!(matches!(
            control.first(),
            Some(ControlItem::AsyncDone {
                op_id: 42,
                error: None
            })
        ));
        assert_eq!(signals.len(), MAX_QUEUED_SIGNALS);

        queue.close();
        assert!(queue.pop_batch(std::time::Duration::from_millis(50)).is_err());
    }

    struct TempDbusDaemon {
        child: std::process::Child,
        address: String,
    }

    impl TempDbusDaemon {
        fn start() -> Option<Self> {
            use std::io::{BufRead, BufReader};
            use std::process::{Command, Stdio};

            let mut child = Command::new("dbus-daemon")
                .args(["--session", "--nopidfile", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let stdout = child.stdout.take()?;
            let mut line = String::new();
            BufReader::new(stdout).read_line(&mut line).ok()?;
            let address = line.trim().to_string();
            if address.is_empty() {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Some(Self { child, address })
        }
    }

    impl Drop for TempDbusDaemon {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    fn dbus_daemon_bluez_ops_agent_auth_timeout_and_clean_shutdown() {
        use super::{AgentMethodReply, BluezTransport, BusEvent, DbusArg, ZbusTransport};
        use crate::types::{AuthRequestKind, LUME_AGENT_PATH};
        use std::collections::{BTreeMap, HashMap};
        use std::sync::{Arc, Mutex};
        use std::thread;
        use std::time::{Duration, Instant};
        use zbus::blocking::connection::Builder;
        use zbus::blocking::MessageIterator;
        use zbus::message::Type as MsgType;
        use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

        let Some(bus) = TempDbusDaemon::start() else {
            panic!("dbus-daemon must be installed to run BlueZ wire integration tests");
        };
        let addr = bus.address.clone();

        let bluez_conn = Builder::address(addr.as_str()).unwrap().build().unwrap();
        bluez_conn.request_name("org.bluez").unwrap();

        let recorded_agent = Arc::new(Mutex::new(Option::<(String, String)>::None));
        let unregistered = Arc::new(Mutex::new(false));
        let agent_rec = Arc::clone(&recorded_agent);
        let unreg_rec = Arc::clone(&unregistered);

        let srv_conn = bluez_conn.clone();
        let srv_handle = thread::spawn(move || {
            for msg_res in MessageIterator::from(&srv_conn) {
                let Ok(msg) = msg_res else { break };
                let hdr = msg.header();
                if hdr.message_type() != MsgType::MethodCall {
                    continue;
                }
                let path = hdr.path().map(|p| p.as_str()).unwrap_or("");
                let iface = hdr.interface().map(|i| i.as_str());
                let member = hdr.member().map(|m| m.as_str());
                match (iface, member) {
                    (Some("org.freedesktop.DBus.ObjectManager"), Some("GetManagedObjects")) => {
                        let mut adapter_props = BTreeMap::new();
                        adapter_props
                            .insert("Address".into(), Value::from("11:22:33:44:55:66").try_into().unwrap());
                        adapter_props.insert("Alias".into(), Value::from("hci0").try_into().unwrap());
                        adapter_props.insert("Powered".into(), OwnedValue::from(true));
                        let mut adapter_ifaces = BTreeMap::new();
                        adapter_ifaces.insert("org.bluez.Adapter1".into(), adapter_props);

                        let mut dev_props = BTreeMap::new();
                        dev_props.insert(
                            "Adapter".into(),
                            Value::ObjectPath(ObjectPath::try_from("/org/bluez/hci0").unwrap())
                                .try_into()
                                .unwrap(),
                        );
                        dev_props
                            .insert("Address".into(), Value::from("AA:BB:CC:DD:EE:01").try_into().unwrap());
                        dev_props.insert("Alias".into(), Value::from("Studio Cans").try_into().unwrap());
                        dev_props.insert("Paired".into(), OwnedValue::from(false));
                        dev_props.insert("Connected".into(), OwnedValue::from(false));
                        dev_props.insert("Trusted".into(), OwnedValue::from(false));
                        let mut bat_props = BTreeMap::new();
                        bat_props.insert("Percentage".into(), OwnedValue::from(85u8));
                        let mut dev_ifaces = BTreeMap::new();
                        dev_ifaces.insert("org.bluez.Device1".into(), dev_props);
                        dev_ifaces.insert("org.bluez.Battery1".into(), bat_props);

                        let mut objects: HashMap<
                            OwnedObjectPath,
                            BTreeMap<String, BTreeMap<String, OwnedValue>>,
                        > = HashMap::new();
                        objects.insert(
                            ObjectPath::try_from("/org/bluez/hci0").unwrap().into(),
                            adapter_ifaces,
                        );
                        objects.insert(
                            ObjectPath::try_from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01")
                                .unwrap()
                                .into(),
                            dev_ifaces,
                        );
                        let _ = srv_conn.reply(&hdr, &objects);
                    }
                    (Some("org.freedesktop.DBus.Properties"), Some("Set")) => {
                        if let Ok((_ifname, prop, _val)) =
                            msg.body().deserialize::<(String, String, OwnedValue)>()
                        {
                            if prop == "SlowProp" {
                                let sc = srv_conn.clone();
                                let msg_owned = msg.clone();
                                thread::spawn(move || {
                                    thread::sleep(Duration::from_millis(350));
                                    let _ = sc.reply(&msg_owned.header(), &());
                                });
                            } else {
                                let _ = srv_conn.reply(&hdr, &());
                            }
                        }
                    }
                    (Some("org.bluez.AgentManager1"), Some("RegisterAgent")) => {
                        if let Ok((p, cap)) = msg.body().deserialize::<(OwnedObjectPath, String)>()
                        {
                            *agent_rec.lock().unwrap() = Some((p.to_string(), cap));
                        }
                        let _ = srv_conn.reply(&hdr, &());
                    }
                    (Some("org.bluez.AgentManager1"), Some("RequestDefaultAgent")) => {
                        let _ = srv_conn.reply(&hdr, &());
                    }
                    (Some("org.bluez.AgentManager1"), Some("UnregisterAgent")) => {
                        *unreg_rec.lock().unwrap() = true;
                        let _ = srv_conn.reply(&hdr, &());
                    }
                    (Some("org.bluez.Device1"), Some("Pair")) => {
                        if path.ends_with("slow_dev") {
                            // Never reply promptly to verify async per-op timeout + fast Drop.
                        } else {
                            let sc = srv_conn.clone();
                            let msg_owned = msg.clone();
                            let caller = hdr.sender().unwrap().as_str().to_string();
                            let agent_path = agent_rec
                                .lock()
                                .unwrap()
                                .as_ref()
                                .map(|(p, _)| p.clone())
                                .unwrap_or_else(|| LUME_AGENT_PATH.to_string());
                            let dev_path: OwnedObjectPath =
                                ObjectPath::try_from(path).unwrap().into();
                            thread::spawn(move || {
                                let auth_res = sc.call_method(
                                    Some(caller.as_str()),
                                    agent_path.as_str(),
                                    Some("org.bluez.Agent1"),
                                    "RequestConfirmation",
                                    &(dev_path, 654321u32),
                                );
                                match auth_res {
                                    Ok(_) => {
                                        let _ = sc.reply(&msg_owned.header(), &());
                                    }
                                    Err(err) => {
                                        let _ = sc.reply_error(
                                            &msg_owned.header(),
                                            "org.bluez.Error.AuthenticationFailed",
                                            &err.to_string(),
                                        );
                                    }
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
        });

        let mut transport = ZbusTransport::connect_address(&addr).unwrap();
        let objects = transport.get_managed_objects().unwrap();
        assert_eq!(
            objects["/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01"]["org.bluez.Battery1"]["Percentage"]
                .as_u8(),
            Some(85)
        );
        assert_eq!(
            objects["/org/bluez/hci0"]["org.bluez.Adapter1"]["Alias"].as_str(),
            Some("hci0")
        );

        transport
            .set_property(
                "/org/bluez/hci0",
                "org.bluez.Adapter1",
                "Powered",
                DbusArg::Bool(true),
                1_000,
            )
            .unwrap();

        let t0 = Instant::now();
        let sync_timeout = transport
            .set_property(
                "/org/bluez/hci0",
                "org.bluez.Adapter1",
                "SlowProp",
                DbusArg::Bool(true),
                60,
            )
            .unwrap_err();
        assert_eq!(sync_timeout.dbus_name, "org.freedesktop.DBus.Error.Timeout");
        assert!(t0.elapsed() < Duration::from_millis(250));

        transport
            .register_agent(LUME_AGENT_PATH, "KeyboardDisplay")
            .unwrap();
        transport.request_default_agent(LUME_AGENT_PATH).unwrap();
        assert_eq!(
            *recorded_agent.lock().unwrap(),
            Some((LUME_AGENT_PATH.to_string(), "KeyboardDisplay".to_string()))
        );

        // Unauthorized peer on the same bus must receive AccessDenied on Agent1.
        let attacker = Builder::address(addr.as_str()).unwrap().build().unwrap();
        let target_name = transport.conn().unwrap().unique_name().unwrap().as_str().to_string();
        let attacker_handle = thread::spawn(move || {
            let dev = ObjectPath::try_from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01").unwrap();
            attacker.call_method(
                Some(target_name.as_str()),
                LUME_AGENT_PATH,
                Some("org.bluez.Agent1"),
                "RequestConfirmation",
                &(dev, 111111u32),
            )
        });
        let spoof_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < spoof_deadline {
            let evs = transport.poll_events(25).unwrap();
            assert!(
                !evs.iter().any(|e| matches!(e, BusEvent::AgentCall { .. })),
                "unauthorized sender must not surface AgentCall"
            );
            if attacker_handle.is_finished() {
                break;
            }
        }
        let spoof_res = attacker_handle.join().unwrap();
        assert!(
            matches!(spoof_res, Err(zbus::Error::MethodError(ref name, _, _)) if name.as_str() == "org.freedesktop.DBus.Error.AccessDenied"),
            "unexpected spoof result: {spoof_res:?}"
        );

        // Authorized Pair -> RequestConfirmation -> reply_agent_call -> clean completion.
        transport
            .call_method(
                "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01",
                "org.bluez.Device1",
                "Pair",
                &[],
                5_000,
            )
            .unwrap();

        let mut auth_call_id = None;
        let pair_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < pair_deadline {
            for ev in transport.poll_events(25).unwrap() {
                if let BusEvent::AgentCall {
                    call_id,
                    auth: AuthRequestKind::RequestConfirmation { passkey },
                    ..
                } = ev
                {
                    assert_eq!(passkey, 654321);
                    auth_call_id = Some(call_id);
                }
            }
            if auth_call_id.is_some() {
                break;
            }
        }
        transport
            .reply_agent_call(auth_call_id.expect("AgentCall expected"), Ok(AgentMethodReply::Void))
            .unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(transport.poll_events(25).unwrap().is_empty());

        // Async Pair timeout fires according to per-op timeout_ms instead of waiting 40s.
        let t_async = Instant::now();
        transport
            .call_method(
                "/org/bluez/hci0/slow_dev",
                "org.bluez.Device1",
                "Pair",
                &[],
                80,
            )
            .unwrap();
        let mut timed_out_ev = None;
        for _ in 0..10 {
            let evs = transport.poll_events(200).unwrap();
            if let Some(ev) = evs
                .into_iter()
                .find(|e| matches!(e, BusEvent::MethodFailed { .. }))
            {
                timed_out_ev = Some(ev);
                break;
            }
        }
        assert!(
            matches!(
                timed_out_ev,
                Some(BusEvent::MethodFailed {
                    ref method,
                    ref error,
                    ..
                }) if method == "Pair" && error.dbus_name == "org.freedesktop.DBus.Error.Timeout"
            ),
            "expected async MethodFailed(Timeout), got {timed_out_ev:?}"
        );
        assert!(t_async.elapsed() < Duration::from_millis(400));

        // Drop while another slow Pair is inflight: must UnregisterAgent and shut down fast.
        transport
            .call_method(
                "/org/bluez/hci0/slow_dev",
                "org.bluez.Device1",
                "Pair",
                &[],
                5_000,
            )
            .unwrap();
        let drop_t0 = Instant::now();
        drop(transport);
        assert!(drop_t0.elapsed() < Duration::from_millis(1_500));
        assert!(*unregistered.lock().unwrap());

        drop(bluez_conn);
        drop(bus);
        let _ = srv_handle.join();
    }
}

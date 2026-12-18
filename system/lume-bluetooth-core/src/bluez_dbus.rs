use crate::transport::{
    AgentMethodReply, BluezTransport, BusEvent, DbusArg, DbusVal, TransportError,
};
use crate::types::{AuthRequestKind, ErrorCode, ManagedObjects, PropertyMap, LUME_AGENT_PATH};
use futures_lite::{FutureExt, StreamExt};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::io::ErrorKind;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use zbus::connection::Builder as ConnBuilder;
use zbus::fdo::{self, DBusProxy, ObjectManagerProxy, PropertiesProxy};
use zbus::message::Type as MsgType;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{
    ObjectPath, OwnedObjectPath, OwnedValue, Signature, Structure, Type, Value,
};
use zbus::{Connection, MessageStream, Task};

const BLUEZ_BUS: &str = "org.bluez";
const BLUEZ_ROOT: &str = "/";
const BLUEZ_OBJ_MGR_ROOT: &str = "/org/bluez";
const MAX_PENDING_AGENT_CALLS: usize = 16;
const MAX_INFLIGHT_DBUS_CALLS: usize = 16;
const MAX_QUEUED_CONTROL: usize = 128;
const MAX_BUS_CONTROL: usize = MAX_QUEUED_CONTROL - MAX_INFLIGHT_DBUS_CALLS - 1;
const MAX_QUEUED_SIGNALS: usize = 256;

fn is_authorized_bluez_sender(sender: &str, current_bluez_owner: Option<&str>) -> bool {
    current_bluez_owner == Some(sender)
}

pub async fn with_timeout<T, F>(timeout_ms: i32, fut: F) -> zbus::Result<T>
where
    F: Future<Output = zbus::Result<T>>,
{
    if timeout_ms <= 0 {
        return fut.await;
    }
    fut.or(async {
        async_io::Timer::after(Duration::from_millis(timeout_ms as u64)).await;
        Err(zbus::Error::InputOutput(
            std::io::Error::new(ErrorKind::TimedOut, "D-Bus call timed out").into(),
        ))
    })
    .await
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

fn fdo_err_to_zbus(err: fdo::Error) -> zbus::Error {
    match err {
        fdo::Error::ZBus(zerr) => zerr,
        other => zbus::Error::FDO(Box::new(other)),
    }
}

pub fn zvariant_to_dbus_val(val: &Value<'_>) -> DbusVal {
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
        Value::Array(arr) => {
            if matches!(arr.element_signature(), Signature::U8) {
                let bytes = arr
                    .iter()
                    .filter_map(|item| match item {
                        Value::U8(b) => Some(*b),
                        _ => None,
                    })
                    .collect();
                DbusVal::Bytes(bytes)
            } else {
                DbusVal::Array(arr.iter().map(zvariant_to_dbus_val).collect())
            }
        }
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

fn owned_props_to_map(props: HashMap<String, OwnedValue>) -> PropertyMap {
    props
        .into_iter()
        .map(|(k, v)| (k, zvariant_to_dbus_val(&Value::from(v))))
        .collect()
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

enum ControlItem {
    Bus(zbus::Message),
    AsyncDone {
        op_id: u64,
        error: Option<TransportError>,
    },
    Closed(Option<TransportError>),
}

impl ControlItem {
    fn is_evictable_signal(&self) -> bool {
        matches!(self, Self::Bus(msg) if msg.header().message_type() == MsgType::Signal)
    }
}

struct QueueState {
    control: VecDeque<ControlItem>,
    signals: VecDeque<zbus::Message>,
    agent_path: Option<String>,
    resync_needed: bool,
    closed: bool,
}

#[derive(Debug)]
enum PushBusOutcome {
    Queued,
    Ignored,
    RejectAgent(zbus::Message),
    Closed,
}

struct EventQueue {
    state: Mutex<QueueState>,
    notify_read: Condvar,
}

impl EventQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                control: VecDeque::new(),
                signals: VecDeque::new(),
                agent_path: None,
                resync_needed: false,
                closed: false,
            }),
            notify_read: Condvar::new(),
        }
    }

    fn set_agent_path(&self, path: Option<String>) {
        self.state.lock().unwrap().agent_path = path;
    }

    fn is_property_changed(msg: &zbus::Message) -> bool {
        let hdr = msg.header();
        hdr.message_type() == MsgType::Signal
            && hdr.interface().map(|i| i.as_str()) == Some("org.freedesktop.DBus.Properties")
            && hdr.member().map(|m| m.as_str()) == Some("PropertiesChanged")
            && hdr.path().is_some_and(|p| !p.as_str().is_empty())
    }

    fn is_relevant_bus_message(msg: &zbus::Message, agent_path: Option<&str>) -> bool {
        let hdr = msg.header();
        let iface = hdr.interface().map(|i| i.as_str());
        let member = hdr.member().map(|m| m.as_str());
        let path = hdr.path().map(|p| p.as_str()).unwrap_or("");

        match hdr.message_type() {
            MsgType::Signal => matches!(
                (iface, member),
                (
                    Some("org.freedesktop.DBus.ObjectManager"),
                    Some("InterfacesAdded" | "InterfacesRemoved")
                ) | (
                    Some("org.freedesktop.DBus.Properties"),
                    Some("PropertiesChanged")
                ) if !path.is_empty()
            ) || matches!(
                (iface, member),
                (Some("org.freedesktop.DBus"), Some("NameOwnerChanged"))
            ),
            MsgType::MethodCall => {
                path == LUME_AGENT_PATH || agent_path.is_some_and(|registered| path == registered)
            }
            _ => false,
        }
    }

    fn push_bus(&self, msg: zbus::Message) -> PushBusOutcome {
        let mut guard = self.state.lock().unwrap();
        if guard.closed {
            return PushBusOutcome::Closed;
        }
        if !Self::is_relevant_bus_message(&msg, guard.agent_path.as_deref()) {
            return PushBusOutcome::Ignored;
        }
        if Self::is_property_changed(&msg) {
            while guard.signals.len() >= MAX_QUEUED_SIGNALS {
                guard.signals.pop_front();
                guard.resync_needed = true;
            }
            guard.signals.push_back(msg);
        } else {
            // Reserve headroom above MAX_BUS_CONTROL for AsyncDone and Closed.
            if guard.control.len() >= MAX_BUS_CONTROL {
                if let Some(idx) = guard.control.iter().position(ControlItem::is_evictable_signal) {
                    guard.control.remove(idx);
                    guard.resync_needed = true;
                }
            }
            if guard.control.len() >= MAX_BUS_CONTROL {
                if msg.header().message_type() == MsgType::MethodCall {
                    return PushBusOutcome::RejectAgent(msg);
                }
                guard.resync_needed = true;
                self.notify_read.notify_one();
                return PushBusOutcome::Queued;
            }
            guard.control.push_back(ControlItem::Bus(msg));
        }
        self.notify_read.notify_one();
        PushBusOutcome::Queued
    }

    fn push_control(&self, item: ControlItem) {
        let mut guard = self.state.lock().unwrap();
        if guard.closed {
            return;
        }
        if guard.control.len() >= MAX_QUEUED_CONTROL {
            if let Some(idx) = guard.control.iter().position(ControlItem::is_evictable_signal) {
                guard.control.remove(idx);
                guard.resync_needed = true;
            } else if matches!(item, ControlItem::Closed(_)) {
                if let Some(idx) = guard
                    .control
                    .iter()
                    .position(|queued| !matches!(queued, ControlItem::Closed(_)))
                {
                    guard.control.remove(idx);
                }
            } else {
                return;
            }
        }
        guard.control.push_back(item);
        self.notify_read.notify_one();
    }

    #[cfg(test)]
    fn has_resync_pending(&self) -> bool {
        self.state.lock().unwrap().resync_needed
    }

    fn close(&self) {
        let mut guard = self.state.lock().unwrap();
        guard.closed = true;
        self.notify_read.notify_all();
    }

    fn pop_batch(
        &self,
        wait: Duration,
    ) -> Result<(Vec<ControlItem>, Vec<zbus::Message>, bool), TransportError> {
        let mut guard = self.state.lock().unwrap();
        if guard.control.is_empty()
            && guard.signals.is_empty()
            && !guard.resync_needed
            && !guard.closed
            && !wait.is_zero()
        {
            let deadline = Instant::now() + wait;
            while guard.control.is_empty()
                && guard.signals.is_empty()
                && !guard.resync_needed
                && !guard.closed
            {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                if rem.is_zero() {
                    break;
                }
                let (next_guard, res) = self.notify_read.wait_timeout(guard, rem).unwrap();
                guard = next_guard;
                if res.timed_out() {
                    break;
                }
            }
        }
        if guard.control.is_empty() && guard.signals.is_empty() && !guard.resync_needed {
            if guard.closed {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.Disconnected",
                    "D-Bus connection closed",
                ));
            }
            return Ok((Vec::new(), Vec::new(), false));
        }
        let control = guard.control.drain(..).collect();
        let signals = guard.signals.drain(..).collect();
        let resync_needed = std::mem::take(&mut guard.resync_needed);
        Ok((control, signals, resync_needed))
    }
}

async fn call_with_first<A: Serialize + Type>(
    conn: &Connection,
    path: &str,
    iface: &str,
    method: &str,
    first: &A,
    second: Option<&DbusArg>,
) -> Result<(), TransportError> {
    let res = match second {
        None => conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, first).await,
        Some(DbusArg::ObjectPath(s)) => {
            let p = ObjectPath::try_from(s.as_str()).map_err(|e| {
                TransportError::new("org.freedesktop.DBus.Error.InvalidArgs", e.to_string())
            })?;
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, p)).await
        }
        Some(DbusArg::Str(s)) => {
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, s.as_str())).await
        }
        Some(DbusArg::Bool(b)) => {
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, *b)).await
        }
        Some(DbusArg::U32(u)) => {
            conn.call_method(Some(BLUEZ_BUS), path, Some(iface), method, &(first, *u)).await
        }
    };
    res.map(|_| ()).map_err(zbus_err_to_transport)
}

async fn invoke_bluez_method(
    conn: &Connection,
    path: &str,
    iface: &str,
    method: &str,
    args: &[DbusArg],
) -> Result<(), TransportError> {
    match args {
        [] => conn
            .call_method(Some(BLUEZ_BUS), path, Some(iface), method, &())
            .await
            .map(|_| ())
            .map_err(zbus_err_to_transport),
        [first] => dispatch_first_arg(conn, path, iface, method, first, None).await,
        [first, second] => dispatch_first_arg(conn, path, iface, method, first, Some(second)).await,
        _ => Err(TransportError::new(
            "org.freedesktop.DBus.Error.InvalidArgs",
            "unsupported BlueZ argument arity",
        )),
    }
}

async fn dispatch_first_arg(
    conn: &Connection,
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
            call_with_first(conn, path, iface, method, &p, second).await
        }
        DbusArg::Str(s) => call_with_first(conn, path, iface, method, &s.as_str(), second).await,
        DbusArg::Bool(b) => call_with_first(conn, path, iface, method, b, second).await,
        DbusArg::U32(u) => call_with_first(conn, path, iface, method, u, second).await,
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

pub struct ZbusTransport {
    conn: Connection,
    queue: Arc<EventQueue>,
    _reader_task: Task<()>,
    next_call_id: u64,
    next_op_id: u64,
    pending_agent_calls: HashMap<u64, zbus::Message>,
    inflight_tasks: HashMap<u64, (String, String, Task<()>)>,
    registered_agent_path: Option<String>,
}

impl ZbusTransport {
    pub fn connect() -> Result<Self, TransportError> {
        async_io::block_on(async {
            let conn = ConnBuilder::system()
                .map_err(zbus_err_to_transport)?
                .build()
                .await
                .map_err(zbus_err_to_transport)?;
            Self::from_connection(conn).await
        })
    }

    #[cfg(test)]
    pub(crate) fn connect_address(addr: &str) -> Result<Self, TransportError> {
        async_io::block_on(async {
            let conn = ConnBuilder::address(addr)
                .map_err(zbus_err_to_transport)?
                .build()
                .await
                .map_err(zbus_err_to_transport)?;
            Self::from_connection(conn).await
        })
    }

    async fn from_connection(conn: Connection) -> Result<Self, TransportError> {
        let dbus = DBusProxy::builder(&conn)
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(zbus_err_to_transport)?;
        let rules = [
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesAdded'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesRemoved'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
        ];
        for rule_str in rules {
            let rule = zbus::MatchRule::try_from(rule_str).map_err(zbus_err_to_transport)?;
            with_timeout(2_000, async {
                dbus.add_match_rule(rule).await.map_err(fdo_err_to_zbus)
            })
            .await
            .map_err(zbus_err_to_transport)?;
        }

        let queue = Arc::new(EventQueue::new());
        let reader_queue = Arc::clone(&queue);
        let reader_conn = conn.clone();
        let reader_task = conn.executor().spawn(
            async move {
                let mut stream = MessageStream::from(&reader_conn);
                while let Some(item) = stream.next().await {
                    match item {
                        Ok(msg) => match reader_queue.push_bus(msg) {
                            PushBusOutcome::Queued | PushBusOutcome::Ignored => {}
                            PushBusOutcome::RejectAgent(msg) => {
                                let hdr = msg.header();
                                let _ = reader_conn
                                    .reply_error(
                                        &hdr,
                                        "org.bluez.Error.Rejected",
                                        &"Pairing agent queue saturated",
                                    )
                                    .await;
                            }
                            PushBusOutcome::Closed => return,
                        },
                        Err(err) => {
                            reader_queue.push_control(ControlItem::Closed(Some(
                                zbus_err_to_transport(err),
                            )));
                            return;
                        }
                    }
                }
                reader_queue.push_control(ControlItem::Closed(None));
            },
            "lume-bluez-reader",
        );

        Ok(Self {
            conn,
            queue,
            _reader_task: reader_task,
            next_call_id: 1,
            next_op_id: 1,
            pending_agent_calls: HashMap::new(),
            inflight_tasks: HashMap::new(),
            registered_agent_path: None,
        })
    }

    fn is_bluez_sender(&self, sender: Option<&str>) -> bool {
        let Some(sender) = sender else {
            return false;
        };
        let owner = async_io::block_on(with_timeout(1_000, async {
            let dbus = DBusProxy::builder(&self.conn)
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            let bus_name = zbus::names::BusName::try_from(BLUEZ_BUS)?;
            dbus.get_name_owner(bus_name)
                .await
                .map(|o| o.to_string())
                .map_err(fdo_err_to_zbus)
        }))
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
            let hdr = msg.header();
            let _ = async_io::block_on(self.conn.reply_error(
                &hdr,
                "org.bluez.Error.Rejected",
                &"Too many pending pairing authentication requests",
            ));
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
                    if let Ok((object_path, ifaces_raw)) = msg
                        .body()
                        .deserialize::<(OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>)>()
                    {
                        let interfaces = ifaces_raw
                            .into_iter()
                            .map(|(ifname, props)| (ifname, owned_props_to_map(props)))
                            .collect();
                        events.push(BusEvent::InterfacesAdded {
                            object_path: object_path.to_string(),
                            interfaces,
                        });
                    }
                }
                (Some("org.freedesktop.DBus.ObjectManager"), Some("InterfacesRemoved")) => {
                    if let Ok((object_path, interfaces)) =
                        msg.body().deserialize::<(OwnedObjectPath, Vec<String>)>()
                    {
                        events.push(BusEvent::InterfacesRemoved {
                            object_path: object_path.to_string(),
                            interfaces,
                        });
                    }
                }
                (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
                    if !path.is_empty() {
                        if let Ok((interface, changed_raw, invalidated)) = msg
                            .body()
                            .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                        {
                            events.push(BusEvent::PropertiesChanged {
                                object_path: path.to_string(),
                                interface,
                                changed: owned_props_to_map(changed_raw),
                                invalidated,
                            });
                        }
                    }
                }
                (Some("org.freedesktop.DBus"), Some("NameOwnerChanged")) => {
                    if let Ok((name, _old, new_owner)) =
                        msg.body().deserialize::<(String, String, String)>()
                    {
                        if name == BLUEZ_BUS {
                            events.push(BusEvent::BluezOwnerChanged {
                                has_owner: !new_owner.is_empty(),
                            });
                        }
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
                    let _ = async_io::block_on(self.conn.reply_error(
                        &hdr,
                        "org.freedesktop.DBus.Error.AccessDenied",
                        &"Only the current org.bluez owner may invoke this pairing agent",
                    ));
                    return;
                }
                if iface != Some("org.bluez.Agent1") {
                    return;
                }
                match member {
                    Some("Cancel") => {
                        let _ = async_io::block_on(self.conn.reply(&hdr, &()));
                        events.push(BusEvent::AgentCancel);
                    }
                    Some("Release") => {
                        let _ = async_io::block_on(self.conn.reply(&hdr, &()));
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
                        let _ = async_io::block_on(self.conn.reply(&hdr, &()));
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
                        let _ = async_io::block_on(self.conn.reply(&hdr, &()));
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
            let _ = async_io::block_on(with_timeout(1_000, async {
                if let Ok(obj_path) = ObjectPath::try_from(path.as_str()) {
                    let _ = self
                        .conn
                        .call_method(
                            Some(BLUEZ_BUS),
                            BLUEZ_OBJ_MGR_ROOT,
                            Some("org.bluez.AgentManager1"),
                            "UnregisterAgent",
                            &obj_path,
                        )
                        .await;
                }
                Ok(())
            }));
        }
        self.inflight_tasks.clear();
        self.queue.close();
        let _ = async_io::block_on(self.conn.clone().close());
    }
}

impl BluezTransport for ZbusTransport {
    fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError> {
        let raw = async_io::block_on(with_timeout(4_000, async {
            let om = ObjectManagerProxy::builder(&self.conn)
                .destination(BLUEZ_BUS)?
                .path(BLUEZ_ROOT)?
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            om.get_managed_objects().await.map_err(fdo_err_to_zbus)
        }))
        .map_err(zbus_err_to_transport)?;

        let mut out = BTreeMap::new();
        for (path, ifaces) in raw {
            let iface_map = ifaces
                .into_iter()
                .map(|(ifname, props)| (ifname.to_string(), owned_props_to_map(props)))
                .collect();
            out.insert(path.to_string(), iface_map);
        }
        Ok(out)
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
            if self.inflight_tasks.len() >= MAX_INFLIGHT_DBUS_CALLS {
                return Err(TransportError::new(
                    "org.bluez.Error.InProgress",
                    "too many concurrent D-Bus calls",
                ));
            }
            let conn = self.conn.clone();
            let queue = Arc::clone(&self.queue);
            let op_id = self.next_op_id;
            self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
            let path = object_path.to_string();
            let iface = interface.to_string();
            let meth = method.to_string();
            let owned_args = args.to_vec();
            let task = self.conn.executor().spawn(
                async move {
                    let res = with_timeout(timeout_ms, async {
                        invoke_bluez_method(&conn, &path, &iface, &meth, &owned_args)
                            .await
                            .map_err(|e| zbus::Error::Failure(e.dbus_name + "|" + &e.message))
                    })
                    .await;
                    let error = match res {
                        Ok(()) => None,
                        Err(zbus::Error::Failure(packed)) => {
                            let (name, msg) = packed.split_once('|').unwrap_or((&packed, &packed));
                            Some(TransportError::new(name, msg))
                        }
                        Err(other) => Some(zbus_err_to_transport(other)),
                    };
                    queue.push_control(ControlItem::AsyncDone { op_id, error });
                },
                "lume-bluez-call",
            );
            self.inflight_tasks
                .insert(op_id, (object_path.to_string(), method.to_string(), task));
            return Ok(());
        }

        async_io::block_on(with_timeout(timeout_ms, async {
            invoke_bluez_method(&self.conn, object_path, interface, method, args)
                .await
                .map_err(|e| zbus::Error::Failure(e.dbus_name + "|" + &e.message))
        }))
        .map_err(|err| match err {
            zbus::Error::Failure(packed) => {
                let (name, msg) = packed.split_once('|').unwrap_or((&packed, &packed));
                TransportError::new(name, msg)
            }
            other => zbus_err_to_transport(other),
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
        let val = dbus_arg_to_value(&value)?;
        async_io::block_on(with_timeout(timeout_ms, async {
            let props = PropertiesProxy::builder(&self.conn)
                .destination(BLUEZ_BUS)?
                .path(object_path)?
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            let iface_name = zbus::names::InterfaceName::try_from(interface)?;
            props
                .set(iface_name, property, val)
                .await
                .map_err(fdo_err_to_zbus)
        }))
        .map_err(zbus_err_to_transport)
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
        self.queue.set_agent_path(Some(agent_path.to_string()));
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
        self.queue.set_agent_path(None);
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
        let wait = if wait_ms > 0 {
            Duration::from_millis(wait_ms as u64)
        } else {
            Duration::ZERO
        };
        let (control, signals, resync_needed) = self.queue.pop_batch(wait)?;
        let mut events = Vec::new();
        for item in control {
            match item {
                ControlItem::AsyncDone { op_id, error } => {
                    if let Some((object_path, method, _task)) = self.inflight_tasks.remove(&op_id)
                    {
                        if let Some(error) = error {
                            events.push(BusEvent::MethodFailed {
                                object_path,
                                method,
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
        if resync_needed {
            events.push(BusEvent::ResyncRequired);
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
        let hdr = incoming.header();
        let res = async_io::block_on(async {
            match reply {
                Ok(AgentMethodReply::Void) => self.conn.reply(&hdr, &()).await,
                Ok(AgentMethodReply::PinCode(pin)) => self.conn.reply(&hdr, &pin).await,
                Ok(AgentMethodReply::Passkey(key)) => self.conn.reply(&hdr, &key).await,
                Err(code) => {
                    let err_name = match code {
                        ErrorCode::AuthCanceled => "org.bluez.Error.Canceled",
                        _ => "org.bluez.Error.Rejected",
                    };
                    self.conn.reply_error(&hdr, err_name, &code.as_str()).await
                }
            }
        });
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
    fn bounded_queue_evicts_property_floods_marks_resync_and_preserves_control() {
        use super::{ControlItem, EventQueue, PushBusOutcome, MAX_QUEUED_SIGNALS};
        use zbus::Message;

        let queue = EventQueue::new();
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
            assert!(matches!(queue.push_bus(prop_sig), PushBusOutcome::Queued));
        }

        queue.push_control(ControlItem::AsyncDone {
            op_id: 42,
            error: None,
        });

        let (control, signals, resync_needed) = queue.pop_batch(std::time::Duration::ZERO).unwrap();
        assert!(resync_needed, "eviction must trigger state resynchronization");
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

    #[test]
    fn bounded_queue_filters_irrelevant_and_enforces_strict_control_cap() {
        use super::{
            ControlItem, EventQueue, PushBusOutcome, MAX_BUS_CONTROL, MAX_INFLIGHT_DBUS_CALLS,
            MAX_QUEUED_CONTROL,
        };
        use zbus::Message;

        let queue = EventQueue::new();

        // Irrelevant signals and unrelated MethodCalls must not consume control slots.
        let name_acquired = Message::signal(
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameAcquired",
        )
        .unwrap()
        .build(&(":1.42",))
        .unwrap();
        assert!(matches!(queue.push_bus(name_acquired), PushBusOutcome::Ignored));

        let unrelated_call = Message::method_call("/org/unrelated/Object", "Ping")
            .unwrap()
            .interface("org.example.Test")
            .unwrap()
            .build(&())
            .unwrap();
        assert!(matches!(queue.push_bus(unrelated_call), PushBusOutcome::Ignored));
        assert_eq!(queue.state.lock().unwrap().control.len(), 0);

        // Fill control queue up to MAX_BUS_CONTROL with Agent1 MethodCalls (non-evictable).
        for i in 0..MAX_BUS_CONTROL {
            let call = Message::method_call(crate::types::LUME_AGENT_PATH, "RequestConfirmation")
                .unwrap()
                .interface("org.bluez.Agent1")
                .unwrap()
                .build(&(i as u32,))
                .unwrap();
            assert!(matches!(queue.push_bus(call), PushBusOutcome::Queued));
        }
        assert_eq!(queue.state.lock().unwrap().control.len(), MAX_BUS_CONTROL);

        // Next Agent1 MethodCall cannot fit cleanly: must return RejectAgent without overflowing.
        let overflow_call =
            Message::method_call(crate::types::LUME_AGENT_PATH, "RequestConfirmation")
                .unwrap()
                .interface("org.bluez.Agent1")
                .unwrap()
                .build(&(9999u32,))
                .unwrap();
        assert!(matches!(
            queue.push_bus(overflow_call),
            PushBusOutcome::RejectAgent(_)
        ));
        assert_eq!(queue.state.lock().unwrap().control.len(), MAX_BUS_CONTROL);

        // Overflowing topology signal sets resync_needed without growing past MAX_BUS_CONTROL.
        let overflow_sig = Message::signal(
            "/org/bluez",
            "org.freedesktop.DBus.ObjectManager",
            "InterfacesRemoved",
        )
        .unwrap()
        .build(&("/org/bluez/hci0/dev_AA", Vec::<String>::new()))
        .unwrap();
        assert!(matches!(queue.push_bus(overflow_sig), PushBusOutcome::Queued));
        {
            let guard = queue.state.lock().unwrap();
            assert_eq!(guard.control.len(), MAX_BUS_CONTROL);
            assert!(guard.resync_needed);
        }

        // Reserved headroom fits all inflight AsyncDone + Closed without overflowing MAX_QUEUED_CONTROL.
        for op_id in 0..(MAX_INFLIGHT_DBUS_CALLS as u64 + 8) {
            queue.push_control(ControlItem::AsyncDone { op_id, error: None });
            assert!(queue.state.lock().unwrap().control.len() <= MAX_QUEUED_CONTROL);
        }
        assert_eq!(queue.state.lock().unwrap().control.len(), MAX_QUEUED_CONTROL);

        // Closed always replaces an older non-Closed item rather than exceeding MAX_QUEUED_CONTROL.
        queue.push_control(ControlItem::Closed(None));
        {
            let guard = queue.state.lock().unwrap();
            assert_eq!(guard.control.len(), MAX_QUEUED_CONTROL);
            assert!(matches!(guard.control.back(), Some(ControlItem::Closed(None))));
        }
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
    fn dbus_daemon_bluez_ops_agent_auth_timeout_resync_and_clean_shutdown() {
        use super::{AgentMethodReply, BluezTransport, BusEvent, DbusArg, ZbusTransport};
        use crate::types::{AuthRequestKind, LUME_AGENT_PATH};
        use futures_lite::StreamExt;
        use std::collections::{BTreeMap, HashMap};
        use std::sync::{Arc, Mutex};
        use std::thread;
        use std::time::{Duration, Instant};
        use zbus::connection::Builder;
        use zbus::message::Type as MsgType;
        use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
        use zbus::MessageStream;

        let Some(bus) = TempDbusDaemon::start() else {
            panic!("dbus-daemon must be installed to run BlueZ wire integration tests");
        };
        let addr = bus.address.clone();

        let bluez_conn = async_io::block_on(async {
            let c = Builder::address(addr.as_str()).unwrap().build().await.unwrap();
            c.request_name("org.bluez").await.unwrap();
            c
        });

        let recorded_agent = Arc::new(Mutex::new(Option::<(String, String)>::None));
        let unregistered = Arc::new(Mutex::new(false));
        let agent_rec = Arc::clone(&recorded_agent);
        let unreg_rec = Arc::clone(&unregistered);

        let srv_conn = bluez_conn.clone();
        let srv_task = srv_conn.executor().spawn(
            {
                let srv_conn = srv_conn.clone();
                async move {
                    let mut stream = MessageStream::from(&srv_conn);
                    while let Some(Ok(msg)) = stream.next().await {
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
                                adapter_props.insert(
                                    "Address".into(),
                                    Value::from("11:22:33:44:55:66").try_into().unwrap(),
                                );
                                adapter_props
                                    .insert("Alias".into(), Value::from("hci0").try_into().unwrap());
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
                                dev_props.insert(
                                    "Address".into(),
                                    Value::from("AA:BB:CC:DD:EE:01").try_into().unwrap(),
                                );
                                dev_props.insert(
                                    "Alias".into(),
                                    Value::from("Studio Cans").try_into().unwrap(),
                                );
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
                                let _ = srv_conn.reply(&hdr, &objects).await;
                            }
                            (Some("org.freedesktop.DBus.Properties"), Some("Set")) => {
                                if let Ok((_ifname, prop, _val)) =
                                    msg.body().deserialize::<(String, String, OwnedValue)>()
                                {
                                    if prop == "SlowProp" {
                                        let sc = srv_conn.clone();
                                        let msg_owned = msg.clone();
                                        srv_conn
                                            .executor()
                                            .spawn(
                                                async move {
                                                    async_io::Timer::after(Duration::from_millis(350))
                                                        .await;
                                                    let _ = sc.reply(&msg_owned.header(), &()).await;
                                                },
                                                "mock-slow-prop",
                                            )
                                            .detach();
                                    } else {
                                        let _ = srv_conn.reply(&hdr, &()).await;
                                    }
                                }
                            }
                            (Some("org.bluez.AgentManager1"), Some("RegisterAgent")) => {
                                if let Ok((p, cap)) =
                                    msg.body().deserialize::<(OwnedObjectPath, String)>()
                                {
                                    *agent_rec.lock().unwrap() = Some((p.to_string(), cap));
                                }
                                let _ = srv_conn.reply(&hdr, &()).await;
                            }
                            (Some("org.bluez.AgentManager1"), Some("RequestDefaultAgent")) => {
                                let _ = srv_conn.reply(&hdr, &()).await;
                            }
                            (Some("org.bluez.AgentManager1"), Some("UnregisterAgent")) => {
                                *unreg_rec.lock().unwrap() = true;
                                let _ = srv_conn.reply(&hdr, &()).await;
                            }
                            (Some("org.bluez.Device1"), Some("Pair")) => {
                                if !path.ends_with("slow_dev") {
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
                                    srv_conn
                                        .executor()
                                        .spawn(
                                            async move {
                                                let auth_res = sc
                                                    .call_method(
                                                        Some(caller.as_str()),
                                                        agent_path.as_str(),
                                                        Some("org.bluez.Agent1"),
                                                        "RequestConfirmation",
                                                        &(dev_path, 654321u32),
                                                    )
                                                    .await;
                                                match auth_res {
                                                    Ok(_) => {
                                                        let _ =
                                                            sc.reply(&msg_owned.header(), &()).await;
                                                    }
                                                    Err(err) => {
                                                        let _ = sc
                                                            .reply_error(
                                                                &msg_owned.header(),
                                                                "org.bluez.Error.AuthenticationFailed",
                                                                &err.to_string(),
                                                            )
                                                            .await;
                                                    }
                                                }
                                            },
                                            "mock-pair",
                                        )
                                        .detach();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            },
            "mock-bluez-srv",
        );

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
        let attacker = async_io::block_on(async {
            Builder::address(addr.as_str()).unwrap().build().await.unwrap()
        });
        let target_name = transport.conn.unique_name().unwrap().as_str().to_string();
        let attacker_handle = thread::spawn(move || {
            async_io::block_on(async {
                let dev = ObjectPath::try_from("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01").unwrap();
                attacker
                    .call_method(
                        Some(target_name.as_str()),
                        LUME_AGENT_PATH,
                        Some("org.bluez.Agent1"),
                        "RequestConfirmation",
                        &(dev, 111111u32),
                    )
                    .await
            })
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

        // Overflowing PropertiesChanged signals triggers BusEvent::ResyncRequired.
        async_io::block_on(async {
            let empty_props: HashMap<&str, OwnedValue> = HashMap::new();
            for i in 0..300u32 {
                let _ = bluez_conn
                    .emit_signal(
                        None::<&str>,
                        "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01",
                        "org.freedesktop.DBus.Properties",
                        "PropertiesChanged",
                        &(
                            "org.bluez.Device1",
                            &empty_props,
                            vec![format!("Rssi{i}")],
                        ),
                    )
                    .await;
            }
        });
        // Wait for the burst to reach the bounded queue before poll_events drains signals.
        let resync_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < resync_deadline && !transport.queue.has_resync_pending() {
            thread::sleep(Duration::from_millis(5));
        }
        let saw_resync = transport
            .poll_events(25)
            .unwrap()
            .contains(&BusEvent::ResyncRequired);
        assert!(saw_resync, "dropped property signals must emit BusEvent::ResyncRequired");

        // Drop while another slow Pair is inflight: must UnregisterAgent and cancel cleanly.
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

        drop(srv_task);
        let _ = async_io::block_on(bluez_conn.close());
        drop(bus);
    }
}

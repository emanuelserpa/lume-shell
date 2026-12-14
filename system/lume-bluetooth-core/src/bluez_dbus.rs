use crate::transport::{
    AgentMethodReply, BluezTransport, BusEvent, DbusArg, DbusVal, TransportError,
};
use crate::types::{AuthRequestKind, ErrorCode, ManagedObjects, PropertyMap, LUME_AGENT_PATH};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;
use zbus::blocking::connection::Builder as ConnBuilder;
use zbus::blocking::{Connection as BlockingConn, MessageIterator};
use zbus::message::Type as MsgType;
use zbus::zvariant::{ObjectPath, Structure, Type, Value};

const BLUEZ_BUS: &str = "org.bluez";
const BLUEZ_ROOT: &str = "/";
const BLUEZ_OBJ_MGR_ROOT: &str = "/org/bluez";
const MAX_PENDING_AGENT_CALLS: usize = 16;
const MAX_INFLIGHT_DBUS_CALLS: usize = 16;

fn is_authorized_bluez_sender(sender: &str, current_bluez_owner: Option<&str>) -> bool {
    current_bluez_owner == Some(sender)
}

enum LoopMsg {
    Bus(zbus::Message),
    AsyncDone {
        object_path: String,
        method: String,
        error: Option<TransportError>,
    },
    Closed(Option<TransportError>),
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
    rx: mpsc::Receiver<LoopMsg>,
    tx: mpsc::Sender<LoopMsg>,
    reader: Option<thread::JoinHandle<()>>,
    next_call_id: u64,
    pending_agent_calls: HashMap<u64, zbus::Message>,
    inflight_calls: usize,
    registered_agent_path: Option<String>,
}

impl ZbusTransport {
    pub fn connect() -> Result<Self, TransportError> {
        let conn = ConnBuilder::system()
            .map_err(zbus_err_to_transport)?
            .method_timeout(Duration::from_secs(40))
            .build()
            .map_err(zbus_err_to_transport)?;

        let rules = [
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesAdded'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesRemoved'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
        ];
        for rule in rules {
            conn.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "AddMatch",
                &rule,
            )
            .map_err(zbus_err_to_transport)?;
        }

        let (tx, rx) = mpsc::channel();
        let reader_tx = tx.clone();
        let reader_conn = conn.clone();
        let reader = thread::Builder::new()
            .name("lume-bluez-reader".to_string())
            .spawn(move || {
                for item in MessageIterator::from(&reader_conn) {
                    match item {
                        Ok(msg) => {
                            if reader_tx.send(LoopMsg::Bus(msg)).is_err() {
                                return;
                            }
                        }
                        Err(err) => {
                            let _ =
                                reader_tx.send(LoopMsg::Closed(Some(zbus_err_to_transport(err))));
                            return;
                        }
                    }
                }
                let _ = reader_tx.send(LoopMsg::Closed(None));
            })
            .map_err(|e| TransportError::new("org.freedesktop.DBus.Error.Failed", e.to_string()))?;

        Ok(Self {
            conn: Some(conn),
            rx,
            tx,
            reader: Some(reader),
            next_call_id: 1,
            pending_agent_calls: HashMap::new(),
            inflight_calls: 0,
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
        let owner = match conn.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &BLUEZ_BUS,
        ) {
            Ok(reply) => reply.body().deserialize::<String>().ok(),
            Err(_) => None,
        };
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
                if let Ok(obj_path) = ObjectPath::try_from(path.as_str()) {
                    let _ = conn.call_method(
                        Some(BLUEZ_BUS),
                        BLUEZ_OBJ_MGR_ROOT,
                        Some("org.bluez.AgentManager1"),
                        "UnregisterAgent",
                        &obj_path,
                    );
                }
            }
        }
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
        let reply = conn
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
    }

    fn call_method(
        &mut self,
        object_path: &str,
        interface: &str,
        method: &str,
        args: &[DbusArg],
        _timeout_ms: i32,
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
            if self.inflight_calls >= MAX_INFLIGHT_DBUS_CALLS {
                return Err(TransportError::new(
                    "org.bluez.Error.InProgress",
                    "too many concurrent D-Bus calls",
                ));
            }
            let conn = self.conn()?.clone();
            let tx = self.tx.clone();
            let path = object_path.to_string();
            let iface = interface.to_string();
            let meth = method.to_string();
            let owned_args = args.to_vec();
            self.inflight_calls += 1;
            if let Err(err) = thread::Builder::new()
                .name("lume-bluez-call".to_string())
                .spawn(move || {
                    let error = invoke_bluez_method(&conn, &path, &iface, &meth, &owned_args).err();
                    let _ = tx.send(LoopMsg::AsyncDone {
                        object_path: path,
                        method: meth,
                        error,
                    });
                })
            {
                self.inflight_calls -= 1;
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.Failed",
                    err.to_string(),
                ));
            }
            return Ok(());
        }

        let conn = self.conn()?;
        invoke_bluez_method(conn, object_path, interface, method, args)
    }

    fn set_property(
        &mut self,
        object_path: &str,
        interface: &str,
        property: &str,
        value: DbusArg,
        _timeout_ms: i32,
    ) -> Result<(), TransportError> {
        let conn = self.conn()?;
        let val = dbus_arg_to_value(&value)?;
        conn.call_method(
            Some(BLUEZ_BUS),
            object_path,
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(interface, property, val),
        )
        .map(|_| ())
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
        let mut events = Vec::new();
        let mut pending = Vec::new();
        if wait_ms > 0 {
            match self.rx.recv_timeout(Duration::from_millis(wait_ms as u64)) {
                Ok(msg) => pending.push(msg),
                Err(RecvTimeoutError::Timeout) => return Ok(events),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(TransportError::new(
                        "org.freedesktop.DBus.Error.Disconnected",
                        "D-Bus connection closed",
                    ));
                }
            }
        }
        while let Ok(msg) = self.rx.try_recv() {
            pending.push(msg);
        }

        for msg in pending {
            match msg {
                LoopMsg::AsyncDone {
                    object_path,
                    method,
                    error,
                } => {
                    self.inflight_calls = self.inflight_calls.saturating_sub(1);
                    if let Some(error) = error {
                        events.push(BusEvent::MethodFailed {
                            object_path,
                            method,
                            error,
                        });
                    }
                }
                LoopMsg::Closed(err) => {
                    return Err(err.unwrap_or_else(|| {
                        TransportError::new(
                            "org.freedesktop.DBus.Error.Disconnected",
                            "D-Bus connection closed",
                        )
                    }));
                }
                LoopMsg::Bus(bus_msg) => self.handle_bus_message(bus_msg, &mut events),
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
}

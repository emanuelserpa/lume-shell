use crate::transport::{
    AgentMethodReply, BluezTransport, BusEvent, DbusArg, DbusVal, TransportError,
};
use crate::types::{AuthRequestKind, ErrorCode, ManagedObjects, PropertyMap, LUME_AGENT_PATH};
use std::collections::{BTreeMap, HashMap};
use std::ffi::{CStr, CString};
use std::mem::zeroed;
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

const BLUEZ_BUS: &str = "org.bluez";
const BLUEZ_ROOT: &str = "/";
const BLUEZ_OBJ_MGR_ROOT: &str = "/org/bluez";
const DBUS_BUS_SYSTEM: c_int = 1;

const DBUS_TYPE_INVALID: c_int = 0;
const DBUS_TYPE_BYTE: c_int = b'y' as c_int;
const DBUS_TYPE_BOOLEAN: c_int = b'b' as c_int;
const DBUS_TYPE_INT16: c_int = b'n' as c_int;
const DBUS_TYPE_UINT16: c_int = b'q' as c_int;
const DBUS_TYPE_INT32: c_int = b'i' as c_int;
const DBUS_TYPE_UINT32: c_int = b'u' as c_int;
const DBUS_TYPE_INT64: c_int = b'x' as c_int;
const DBUS_TYPE_UINT64: c_int = b't' as c_int;
const DBUS_TYPE_DOUBLE: c_int = b'd' as c_int;
const DBUS_TYPE_STRING: c_int = b's' as c_int;
const DBUS_TYPE_OBJECT_PATH: c_int = b'o' as c_int;
const DBUS_TYPE_SIGNATURE: c_int = b'g' as c_int;
const DBUS_TYPE_ARRAY: c_int = b'a' as c_int;
const DBUS_TYPE_VARIANT: c_int = b'v' as c_int;
const DBUS_TYPE_DICT_ENTRY: c_int = b'e' as c_int;

const DBUS_MESSAGE_TYPE_ERROR: c_int = 3;
const MAX_PENDING_AGENT_CALLS: usize = 16;
const MAX_INFLIGHT_DBUS_CALLS: usize = 16;

fn is_authorized_bluez_sender(sender: &str, current_bluez_owner: Option<&str>) -> bool {
    current_bluez_owner == Some(sender)
}

#[repr(C)]
struct DBusError {
    name: *const c_char,
    message: *const c_char,
    bits: u32,
    _pad: u32,
    padding1: *mut c_void,
}

#[repr(C)]
struct DBusMessageIter {
    _opaque: [*mut c_void; 16],
}

type DBusConnection = c_void;
type DBusMessage = c_void;
type DBusPendingCall = c_void;

struct RawMsg(*mut DBusMessage);

impl Drop for RawMsg {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { dbus_message_unref(self.0) };
        }
    }
}

struct InflightCall {
    object_path: String,
    method: String,
    pending: *mut DBusPendingCall,
}

impl Drop for InflightCall {
    fn drop(&mut self) {
        if !self.pending.is_null() {
            unsafe {
                if dbus_pending_call_get_completed(self.pending) == 0 {
                    dbus_pending_call_cancel(self.pending);
                }
                dbus_pending_call_unref(self.pending);
            }
        }
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s.as_bytes()).unwrap_or_else(|_| CString::new("").unwrap())
}

fn dbus_err_to_transport(err: &mut DBusError) -> TransportError {
    let name = if err.name.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(err.name) }
            .to_string_lossy()
            .into_owned()
    };
    let msg = if err.message.is_null() {
        if name.is_empty() {
            "D-Bus call failed".to_string()
        } else {
            name.clone()
        }
    } else {
        unsafe { CStr::from_ptr(err.message) }
            .to_string_lossy()
            .into_owned()
    };
    unsafe { dbus_error_free(err) };
    TransportError::new(name, msg)
}

fn read_dbus_str(iter: *mut DBusMessageIter) -> String {
    let mut p: *const c_char = ptr::null();
    unsafe {
        dbus_message_iter_get_basic(iter, (&mut p as *mut *const c_char).cast::<c_void>());
    }
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn read_dbus_val(iter: *mut DBusMessageIter) -> DbusVal {
    let arg_type = unsafe { dbus_message_iter_get_arg_type(iter) };
    match arg_type {
        DBUS_TYPE_INVALID => DbusVal::Other,
        DBUS_TYPE_BYTE => {
            let mut v: u8 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut u8).cast::<c_void>()) };
            DbusVal::Byte(v)
        }
        DBUS_TYPE_BOOLEAN => {
            let mut v: u32 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut u32).cast::<c_void>()) };
            DbusVal::Bool(v != 0)
        }
        DBUS_TYPE_INT16 => {
            let mut v: i16 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut i16).cast::<c_void>()) };
            DbusVal::I16(v)
        }
        DBUS_TYPE_UINT16 => {
            let mut v: u16 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut u16).cast::<c_void>()) };
            DbusVal::U16(v)
        }
        DBUS_TYPE_INT32 => {
            let mut v: i32 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut i32).cast::<c_void>()) };
            DbusVal::I32(v)
        }
        DBUS_TYPE_UINT32 => {
            let mut v: u32 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut u32).cast::<c_void>()) };
            DbusVal::U32(v)
        }
        DBUS_TYPE_INT64 => {
            let mut v: i64 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut i64).cast::<c_void>()) };
            DbusVal::I64(v)
        }
        DBUS_TYPE_UINT64 => {
            let mut v: u64 = 0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut u64).cast::<c_void>()) };
            DbusVal::U64(v)
        }
        DBUS_TYPE_DOUBLE => {
            let mut v: f64 = 0.0;
            unsafe { dbus_message_iter_get_basic(iter, (&mut v as *mut f64).cast::<c_void>()) };
            DbusVal::F64(v)
        }
        DBUS_TYPE_OBJECT_PATH => DbusVal::ObjectPath(read_dbus_str(iter)),
        DBUS_TYPE_STRING | DBUS_TYPE_SIGNATURE => DbusVal::Str(read_dbus_str(iter)),
        DBUS_TYPE_VARIANT => {
            let mut sub: DBusMessageIter = unsafe { zeroed() };
            unsafe { dbus_message_iter_recurse(iter, &mut sub) };
            read_dbus_val(&mut sub)
        }
        DBUS_TYPE_ARRAY => {
            let elem_type = unsafe { dbus_message_iter_get_element_type(iter) };
            let mut sub: DBusMessageIter = unsafe { zeroed() };
            unsafe { dbus_message_iter_recurse(iter, &mut sub) };
            if elem_type == DBUS_TYPE_DICT_ENTRY {
                let mut map = BTreeMap::new();
                while unsafe { dbus_message_iter_get_arg_type(&mut sub) } != DBUS_TYPE_INVALID {
                    let mut entry: DBusMessageIter = unsafe { zeroed() };
                    unsafe { dbus_message_iter_recurse(&mut sub, &mut entry) };
                    let key = read_dbus_val(&mut entry).as_str().unwrap_or("").to_string();
                    let val = if unsafe { dbus_message_iter_next(&mut entry) } != 0 {
                        read_dbus_val(&mut entry)
                    } else {
                        DbusVal::Other
                    };
                    if !key.is_empty() {
                        map.insert(key, val);
                    }
                    unsafe { dbus_message_iter_next(&mut sub) };
                }
                DbusVal::Dict(map)
            } else {
                let mut arr = Vec::new();
                while unsafe { dbus_message_iter_get_arg_type(&mut sub) } != DBUS_TYPE_INVALID {
                    arr.push(read_dbus_val(&mut sub));
                    unsafe { dbus_message_iter_next(&mut sub) };
                }
                DbusVal::Array(arr)
            }
        }
        _ => DbusVal::Other,
    }
}

fn append_dbus_arg(iter: *mut DBusMessageIter, arg: &DbusArg) {
    match arg {
        DbusArg::ObjectPath(s) => {
            let cs = cstr(s);
            let mut p = cs.as_ptr();
            unsafe {
                dbus_message_iter_append_basic(
                    iter,
                    DBUS_TYPE_OBJECT_PATH,
                    (&mut p as *mut *const c_char).cast::<c_void>(),
                );
            }
        }
        DbusArg::Str(s) => {
            let cs = cstr(s);
            let mut p = cs.as_ptr();
            unsafe {
                dbus_message_iter_append_basic(
                    iter,
                    DBUS_TYPE_STRING,
                    (&mut p as *mut *const c_char).cast::<c_void>(),
                );
            }
        }
        DbusArg::Bool(b) => {
            let mut v: u32 = u32::from(*b);
            unsafe {
                dbus_message_iter_append_basic(
                    iter,
                    DBUS_TYPE_BOOLEAN,
                    (&mut v as *mut u32).cast::<c_void>(),
                );
            }
        }
        DbusArg::U32(u) => {
            let mut v = *u;
            unsafe {
                dbus_message_iter_append_basic(
                    iter,
                    DBUS_TYPE_UINT32,
                    (&mut v as *mut u32).cast::<c_void>(),
                );
            }
        }
    }
}

fn append_variant(iter: *mut DBusMessageIter, val: &DbusArg) {
    let sig = match val {
        DbusArg::Bool(_) => cstr("b"),
        DbusArg::Str(_) => cstr("s"),
        DbusArg::ObjectPath(_) => cstr("o"),
        DbusArg::U32(_) => cstr("u"),
    };
    let mut sub: DBusMessageIter = unsafe { zeroed() };
    unsafe {
        dbus_message_iter_open_container(iter, DBUS_TYPE_VARIANT, sig.as_ptr(), &mut sub);
    }
    append_dbus_arg(&mut sub, val);
    unsafe {
        dbus_message_iter_close_container(iter, &mut sub);
    }
}

fn read_all_args(msg: *mut DBusMessage) -> Vec<DbusVal> {
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(msg, &mut iter) } == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    loop {
        if unsafe { dbus_message_iter_get_arg_type(&mut iter) } == DBUS_TYPE_INVALID {
            break;
        }
        out.push(read_dbus_val(&mut iter));
        if unsafe { dbus_message_iter_next(&mut iter) } == 0 {
            break;
        }
    }
    out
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

pub struct LibdbusTransport {
    conn: *mut DBusConnection,
    next_call_id: u64,
    pending_agent_calls: HashMap<u64, RawMsg>,
    inflight_calls: Vec<InflightCall>,
    registered_agent_path: Option<String>,
}

impl LibdbusTransport {
    pub fn connect() -> Result<Self, TransportError> {
        unsafe {
            dbus_threads_init_default();
        }
        let mut err: DBusError = unsafe { zeroed() };
        unsafe { dbus_error_init(&mut err) };
        let conn = unsafe { dbus_bus_get_private(DBUS_BUS_SYSTEM, &mut err) };
        if conn.is_null() {
            return Err(dbus_err_to_transport(&mut err));
        }
        unsafe {
            dbus_connection_set_exit_on_disconnect(conn, 0);
        }

        let rules = [
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesAdded'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesRemoved'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
        ];
        for rule in rules {
            let c_rule = cstr(rule);
            let mut match_err: DBusError = unsafe { zeroed() };
            unsafe {
                dbus_error_init(&mut match_err);
                dbus_bus_add_match(conn, c_rule.as_ptr(), &mut match_err);
                if dbus_error_is_set(&match_err) != 0 {
                    let e = dbus_err_to_transport(&mut match_err);
                    dbus_connection_close(conn);
                    dbus_connection_unref(conn);
                    return Err(e);
                }
            }
        }
        unsafe { dbus_connection_flush(conn) };

        Ok(Self {
            conn,
            next_call_id: 1,
            pending_agent_calls: HashMap::new(),
            inflight_calls: Vec::new(),
            registered_agent_path: None,
        })
    }

    fn send_with_reply(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        build: impl FnOnce(&mut DBusMessageIter),
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, TransportError> {
        let c_dest = cstr(dest);
        let c_path = cstr(path);
        let c_iface = cstr(iface);
        let c_method = cstr(method);
        let msg = unsafe {
            dbus_message_new_method_call(
                c_dest.as_ptr(),
                c_path.as_ptr(),
                c_iface.as_ptr(),
                c_method.as_ptr(),
            )
        };
        if msg.is_null() {
            return Err(TransportError::new(
                "org.freedesktop.DBus.Error.NoMemory",
                "failed to allocate D-Bus message",
            ));
        }
        let _msg_guard = RawMsg(msg);

        let mut app_iter: DBusMessageIter = unsafe { zeroed() };
        unsafe { dbus_message_iter_init_append(msg, &mut app_iter) };
        build(&mut app_iter);

        let mut err: DBusError = unsafe { zeroed() };
        unsafe { dbus_error_init(&mut err) };
        let reply = unsafe {
            dbus_connection_send_with_reply_and_block(self.conn, msg, timeout_ms, &mut err)
        };
        if reply.is_null() {
            return Err(dbus_err_to_transport(&mut err));
        }
        let _reply_guard = RawMsg(reply);

        let mut reply_iter: DBusMessageIter = unsafe { zeroed() };
        if unsafe { dbus_message_iter_init(reply, &mut reply_iter) } == 0 {
            return Ok(None);
        }
        Ok(Some(read_dbus_val(&mut reply_iter)))
    }

    fn send_empty_reply(&self, incoming: *mut DBusMessage) {
        let reply = unsafe { dbus_message_new_method_return(incoming) };
        if !reply.is_null() {
            unsafe {
                dbus_connection_send(self.conn, reply, ptr::null_mut());
                dbus_connection_flush(self.conn);
                dbus_message_unref(reply);
            }
        }
    }

    fn send_error_reply(&self, incoming: *mut DBusMessage, name: &str, detail: &str) {
        let error_name = cstr(name);
        let error_detail = cstr(detail);
        let reply =
            unsafe { dbus_message_new_error(incoming, error_name.as_ptr(), error_detail.as_ptr()) };
        if !reply.is_null() {
            unsafe {
                dbus_connection_send(self.conn, reply, ptr::null_mut());
                dbus_connection_flush(self.conn);
                dbus_message_unref(reply);
            }
        }
    }

    fn is_bluez_sender(&mut self, msg: *mut DBusMessage) -> bool {
        let sender_ptr = unsafe { dbus_message_get_sender(msg) };
        if sender_ptr.is_null() {
            return false;
        }
        let sender = unsafe { CStr::from_ptr(sender_ptr) }
            .to_string_lossy()
            .into_owned();
        let owner = self.send_with_reply(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            |iter| append_dbus_arg(iter, &DbusArg::Str(BLUEZ_BUS.to_string())),
            1000,
        );
        let owner = match owner {
            Ok(Some(DbusVal::Str(owner))) => Some(owner),
            _ => None,
        };
        is_authorized_bluez_sender(&sender, owner.as_deref())
    }

    fn is_method(msg: *mut DBusMessage, iface: &str, member: &str) -> bool {
        let ci = cstr(iface);
        let cm = cstr(member);
        unsafe { dbus_message_is_method_call(msg, ci.as_ptr(), cm.as_ptr()) != 0 }
    }

    fn is_signal(msg: *mut DBusMessage, iface: &str, member: &str) -> bool {
        let ci = cstr(iface);
        let cm = cstr(member);
        unsafe { dbus_message_is_signal(msg, ci.as_ptr(), cm.as_ptr()) != 0 }
    }

    fn message_path(msg: *mut DBusMessage) -> String {
        let p = unsafe { dbus_message_get_path(msg) };
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    }

    fn queue_agent_call(
        &mut self,
        raw: RawMsg,
        device_path: String,
        auth: AuthRequestKind,
    ) -> Option<BusEvent> {
        if self.pending_agent_calls.len() >= MAX_PENDING_AGENT_CALLS {
            self.send_error_reply(
                raw.0,
                "org.bluez.Error.Rejected",
                "Too many pending pairing authentication requests",
            );
            return None;
        }
        let call_id = self.next_call_id;
        self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
        self.pending_agent_calls.insert(call_id, raw);
        Some(BusEvent::AgentCall {
            call_id,
            device_path,
            auth,
        })
    }
}

impl Drop for LibdbusTransport {
    fn drop(&mut self) {
        let ids: Vec<u64> = self.pending_agent_calls.keys().copied().collect();
        for id in ids {
            let _ = self.reply_agent_call(id, Err(ErrorCode::AuthCanceled));
        }
        if let Some(path) = self.registered_agent_path.take() {
            let _ = self.send_with_reply(
                BLUEZ_BUS,
                BLUEZ_OBJ_MGR_ROOT,
                "org.bluez.AgentManager1",
                "UnregisterAgent",
                |iter| append_dbus_arg(iter, &DbusArg::ObjectPath(path)),
                1000,
            );
        }
        unsafe {
            dbus_connection_close(self.conn);
            dbus_connection_unref(self.conn);
        }
    }
}

impl BluezTransport for LibdbusTransport {
    fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError> {
        let val = self
            .send_with_reply(
                BLUEZ_BUS,
                BLUEZ_ROOT,
                "org.freedesktop.DBus.ObjectManager",
                "GetManagedObjects",
                |_| {},
                4000,
            )?
            .ok_or_else(|| {
                TransportError::new(
                    "org.freedesktop.DBus.Error.InvalidArgs",
                    "empty GetManagedObjects response",
                )
            })?;
        let DbusVal::Dict(objects_raw) = val else {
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
        timeout_ms: i32,
    ) -> Result<(), TransportError> {
        // Long device/adapter methods (Pair, Connect, Disconnect, RemoveDevice) must not
        // block the D-Bus loop so incoming org.bluez.Agent1 calls can be serviced concurrently.
        let async_bluez_op = matches!(
            (interface, method),
            ("org.bluez.Device1", "Pair" | "Connect" | "Disconnect")
                | (
                    "org.bluez.Adapter1",
                    "RemoveDevice" | "StartDiscovery" | "StopDiscovery"
                )
        );
        if async_bluez_op {
            if self.inflight_calls.len() >= MAX_INFLIGHT_DBUS_CALLS {
                return Err(TransportError::new(
                    "org.bluez.Error.InProgress",
                    "too many concurrent D-Bus calls",
                ));
            }
            let c_dest = cstr(BLUEZ_BUS);
            let c_path = cstr(object_path);
            let c_iface = cstr(interface);
            let c_method = cstr(method);
            let msg = unsafe {
                dbus_message_new_method_call(
                    c_dest.as_ptr(),
                    c_path.as_ptr(),
                    c_iface.as_ptr(),
                    c_method.as_ptr(),
                )
            };
            if msg.is_null() {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.NoMemory",
                    "failed to allocate async D-Bus message",
                ));
            }
            let _msg_guard = RawMsg(msg);
            let mut app_iter: DBusMessageIter = unsafe { zeroed() };
            unsafe { dbus_message_iter_init_append(msg, &mut app_iter) };
            for arg in args {
                append_dbus_arg(&mut app_iter, arg);
            }
            let mut pending: *mut DBusPendingCall = ptr::null_mut();
            let sent = unsafe {
                dbus_connection_send_with_reply(self.conn, msg, &mut pending, timeout_ms)
            };
            if sent == 0 || pending.is_null() {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.Disconnected",
                    "failed to dispatch async BlueZ call",
                ));
            }
            unsafe { dbus_connection_flush(self.conn) };
            self.inflight_calls.push(InflightCall {
                object_path: object_path.to_string(),
                method: method.to_string(),
                pending,
            });
            return Ok(());
        }

        let _ = self.send_with_reply(
            BLUEZ_BUS,
            object_path,
            interface,
            method,
            |iter| {
                for arg in args {
                    append_dbus_arg(iter, arg);
                }
            },
            timeout_ms,
        )?;
        Ok(())
    }

    fn set_property(
        &mut self,
        object_path: &str,
        interface: &str,
        property: &str,
        value: DbusArg,
        timeout_ms: i32,
    ) -> Result<(), TransportError> {
        let _ = self.send_with_reply(
            BLUEZ_BUS,
            object_path,
            "org.freedesktop.DBus.Properties",
            "Set",
            |iter| {
                append_dbus_arg(iter, &DbusArg::Str(interface.to_string()));
                append_dbus_arg(iter, &DbusArg::Str(property.to_string()));
                append_variant(iter, &value);
            },
            timeout_ms,
        )?;
        Ok(())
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
        unsafe {
            if dbus_connection_read_write(self.conn, wait_ms) == 0 {
                return Err(TransportError::new(
                    "org.freedesktop.DBus.Error.Disconnected",
                    "D-Bus connection closed",
                ));
            }
        }
        let mut events = Vec::new();
        // Check any completed async BlueZ calls (e.g. Pair / Connect / Disconnect failures).
        let mut idx = 0;
        while idx < self.inflight_calls.len() {
            let completed =
                unsafe { dbus_pending_call_get_completed(self.inflight_calls[idx].pending) != 0 };
            if !completed {
                idx += 1;
                continue;
            }
            let call = self.inflight_calls.remove(idx);
            let reply = unsafe { dbus_pending_call_steal_reply(call.pending) };
            if !reply.is_null() {
                let _reply_guard = RawMsg(reply);
                if unsafe { dbus_message_get_type(reply) } == DBUS_MESSAGE_TYPE_ERROR {
                    let err_name_ptr = unsafe { dbus_message_get_error_name(reply) };
                    let dbus_name = if err_name_ptr.is_null() {
                        String::new()
                    } else {
                        unsafe { CStr::from_ptr(err_name_ptr) }
                            .to_string_lossy()
                            .into_owned()
                    };
                    let args = read_all_args(reply);
                    let message = args
                        .first()
                        .and_then(DbusVal::as_str)
                        .unwrap_or(&dbus_name)
                        .to_string();
                    events.push(BusEvent::MethodFailed {
                        object_path: call.object_path.clone(),
                        method: call.method.clone(),
                        error: TransportError::new(dbus_name, message),
                    });
                }
            }
        }
        loop {
            let msg = unsafe { dbus_connection_pop_message(self.conn) };
            if msg.is_null() {
                break;
            }
            let raw = RawMsg(msg);

            if Self::is_signal(msg, "org.freedesktop.DBus.ObjectManager", "InterfacesAdded") {
                let mut args = read_all_args(msg);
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
                continue;
            }

            if Self::is_signal(
                msg,
                "org.freedesktop.DBus.ObjectManager",
                "InterfacesRemoved",
            ) {
                let args = read_all_args(msg);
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
                continue;
            }

            if Self::is_signal(msg, "org.freedesktop.DBus.Properties", "PropertiesChanged") {
                let object_path = Self::message_path(msg);
                let mut args = read_all_args(msg);
                if !object_path.is_empty() && args.len() >= 2 {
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
                            object_path,
                            interface,
                            changed,
                            invalidated,
                        });
                    }
                }
                continue;
            }

            if Self::is_signal(msg, "org.freedesktop.DBus", "NameOwnerChanged") {
                let args = read_all_args(msg);
                if args.len() >= 3 && args[0].as_str() == Some(BLUEZ_BUS) {
                    let new_owner = args[2].as_str().unwrap_or("");
                    events.push(BusEvent::BluezOwnerChanged {
                        has_owner: !new_owner.is_empty(),
                    });
                }
                continue;
            }

            let path = Self::message_path(msg);
            if path == LUME_AGENT_PATH
                || self.registered_agent_path.as_deref() == Some(path.as_str())
            {
                if !self.is_bluez_sender(msg) {
                    self.send_error_reply(
                        msg,
                        "org.freedesktop.DBus.Error.AccessDenied",
                        "Only the current org.bluez owner may invoke this pairing agent",
                    );
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "Cancel") {
                    self.send_empty_reply(msg);
                    events.push(BusEvent::AgentCancel);
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "Release") {
                    self.send_empty_reply(msg);
                    events.push(BusEvent::AgentRelease);
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "RequestPinCode") {
                    let args = read_all_args(msg);
                    let dev = args
                        .first()
                        .and_then(DbusVal::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(event) =
                        self.queue_agent_call(raw, dev, AuthRequestKind::RequestPinCode)
                    {
                        events.push(event);
                    }
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "DisplayPinCode") {
                    let args = read_all_args(msg);
                    let dev = args
                        .first()
                        .and_then(DbusVal::as_str)
                        .unwrap_or("")
                        .to_string();
                    let pin = args
                        .get(1)
                        .and_then(DbusVal::as_str)
                        .unwrap_or("")
                        .to_string();
                    self.send_empty_reply(msg);
                    let id = self.next_call_id;
                    self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
                    events.push(BusEvent::AgentCall {
                        call_id: id,
                        device_path: dev,
                        auth: AuthRequestKind::DisplayPinCode { pincode: pin },
                    });
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "RequestPasskey") {
                    let args = read_all_args(msg);
                    let dev = args
                        .first()
                        .and_then(DbusVal::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(event) =
                        self.queue_agent_call(raw, dev, AuthRequestKind::RequestPasskey)
                    {
                        events.push(event);
                    }
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "DisplayPasskey") {
                    let args = read_all_args(msg);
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
                    self.send_empty_reply(msg);
                    let id = self.next_call_id;
                    self.next_call_id = self.next_call_id.wrapping_add(1).max(1);
                    events.push(BusEvent::AgentCall {
                        call_id: id,
                        device_path: dev,
                        auth: AuthRequestKind::DisplayPasskey { passkey, entered },
                    });
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "RequestConfirmation") {
                    let args = read_all_args(msg);
                    let dev = args
                        .first()
                        .and_then(DbusVal::as_str)
                        .unwrap_or("")
                        .to_string();
                    let passkey = args.get(1).and_then(DbusVal::as_u32).unwrap_or(0);
                    if let Some(event) = self.queue_agent_call(
                        raw,
                        dev,
                        AuthRequestKind::RequestConfirmation { passkey },
                    ) {
                        events.push(event);
                    }
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "RequestAuthorization") {
                    let args = read_all_args(msg);
                    let dev = args
                        .first()
                        .and_then(DbusVal::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(event) =
                        self.queue_agent_call(raw, dev, AuthRequestKind::RequestAuthorization)
                    {
                        events.push(event);
                    }
                    continue;
                }
                if Self::is_method(msg, "org.bluez.Agent1", "AuthorizeService") {
                    let args = read_all_args(msg);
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
                    if let Some(event) =
                        self.queue_agent_call(raw, dev, AuthRequestKind::AuthorizeService { uuid })
                    {
                        events.push(event);
                    }
                    continue;
                }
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
        let msg = match reply {
            Ok(AgentMethodReply::Void) => unsafe { dbus_message_new_method_return(incoming.0) },
            Ok(AgentMethodReply::PinCode(pin)) => {
                let m = unsafe { dbus_message_new_method_return(incoming.0) };
                if !m.is_null() {
                    let mut iter: DBusMessageIter = unsafe { zeroed() };
                    unsafe { dbus_message_iter_init_append(m, &mut iter) };
                    append_dbus_arg(&mut iter, &DbusArg::Str(pin));
                }
                m
            }
            Ok(AgentMethodReply::Passkey(key)) => {
                let m = unsafe { dbus_message_new_method_return(incoming.0) };
                if !m.is_null() {
                    let mut iter: DBusMessageIter = unsafe { zeroed() };
                    unsafe { dbus_message_iter_init_append(m, &mut iter) };
                    append_dbus_arg(&mut iter, &DbusArg::U32(key));
                }
                m
            }
            Err(code) => {
                let err_name = match code {
                    ErrorCode::AuthCanceled => cstr("org.bluez.Error.Canceled"),
                    _ => cstr("org.bluez.Error.Rejected"),
                };
                let err_msg = cstr(code.as_str());
                unsafe { dbus_message_new_error(incoming.0, err_name.as_ptr(), err_msg.as_ptr()) }
            }
        };
        if msg.is_null() {
            return Err(TransportError::new(
                "org.freedesktop.DBus.Error.NoMemory",
                "failed to allocate D-Bus agent reply",
            ));
        }
        unsafe {
            dbus_connection_send(self.conn, msg, ptr::null_mut());
            dbus_connection_flush(self.conn);
            dbus_message_unref(msg);
        }
        Ok(())
    }
}

#[link(name = "dbus-1")]
extern "C" {
    fn dbus_threads_init_default() -> c_int;
    fn dbus_error_init(error: *mut DBusError);
    fn dbus_error_free(error: *mut DBusError);
    fn dbus_error_is_set(error: *const DBusError) -> c_int;
    fn dbus_bus_get_private(bus_type: c_int, error: *mut DBusError) -> *mut DBusConnection;
    fn dbus_connection_set_exit_on_disconnect(conn: *mut DBusConnection, exit_on_disconnect: c_int);
    fn dbus_connection_close(conn: *mut DBusConnection);
    fn dbus_connection_unref(conn: *mut DBusConnection);
    fn dbus_bus_add_match(conn: *mut DBusConnection, rule: *const c_char, error: *mut DBusError);
    fn dbus_connection_flush(conn: *mut DBusConnection);
    fn dbus_connection_read_write(conn: *mut DBusConnection, timeout_ms: c_int) -> c_int;
    fn dbus_connection_pop_message(conn: *mut DBusConnection) -> *mut DBusMessage;
    fn dbus_connection_send(
        conn: *mut DBusConnection,
        message: *mut DBusMessage,
        serial: *mut u32,
    ) -> c_int;
    fn dbus_connection_send_with_reply(
        conn: *mut DBusConnection,
        message: *mut DBusMessage,
        pending_return: *mut *mut DBusPendingCall,
        timeout_milliseconds: c_int,
    ) -> c_int;
    fn dbus_connection_send_with_reply_and_block(
        conn: *mut DBusConnection,
        message: *mut DBusMessage,
        timeout_ms: c_int,
        error: *mut DBusError,
    ) -> *mut DBusMessage;
    fn dbus_pending_call_get_completed(pending: *mut DBusPendingCall) -> c_int;
    fn dbus_pending_call_steal_reply(pending: *mut DBusPendingCall) -> *mut DBusMessage;
    fn dbus_pending_call_cancel(pending: *mut DBusPendingCall);
    fn dbus_pending_call_unref(pending: *mut DBusPendingCall);
    fn dbus_message_get_type(message: *mut DBusMessage) -> c_int;
    fn dbus_message_get_error_name(message: *mut DBusMessage) -> *const c_char;
    fn dbus_message_new_method_call(
        destination: *const c_char,
        path: *const c_char,
        iface: *const c_char,
        method: *const c_char,
    ) -> *mut DBusMessage;
    fn dbus_message_new_method_return(method_call: *mut DBusMessage) -> *mut DBusMessage;
    fn dbus_message_new_error(
        reply_to: *mut DBusMessage,
        error_name: *const c_char,
        error_message: *const c_char,
    ) -> *mut DBusMessage;
    fn dbus_message_unref(msg: *mut DBusMessage);
    fn dbus_message_get_path(msg: *mut DBusMessage) -> *const c_char;
    fn dbus_message_get_sender(msg: *mut DBusMessage) -> *const c_char;
    fn dbus_message_is_method_call(
        msg: *mut DBusMessage,
        iface: *const c_char,
        method: *const c_char,
    ) -> c_int;
    fn dbus_message_is_signal(
        msg: *mut DBusMessage,
        iface: *const c_char,
        signal_name: *const c_char,
    ) -> c_int;
    fn dbus_message_iter_init(msg: *mut DBusMessage, iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_next(iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_get_arg_type(iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_get_element_type(iter: *mut DBusMessageIter) -> c_int;
    fn dbus_message_iter_recurse(iter: *mut DBusMessageIter, sub: *mut DBusMessageIter);
    fn dbus_message_iter_get_basic(iter: *mut DBusMessageIter, value: *mut c_void);
    fn dbus_message_iter_init_append(msg: *mut DBusMessage, iter: *mut DBusMessageIter);
    fn dbus_message_iter_append_basic(
        iter: *mut DBusMessageIter,
        type_: c_int,
        value: *mut c_void,
    ) -> c_int;
    fn dbus_message_iter_open_container(
        iter: *mut DBusMessageIter,
        type_: c_int,
        contained_signature: *const c_char,
        sub: *mut DBusMessageIter,
    ) -> c_int;
    fn dbus_message_iter_close_container(
        iter: *mut DBusMessageIter,
        sub: *mut DBusMessageIter,
    ) -> c_int;
}

#[cfg(test)]
mod authorization_tests {
    use super::is_authorized_bluez_sender;

    #[test]
    fn pairing_agent_accepts_only_the_current_bluez_unique_owner() {
        assert!(is_authorized_bluez_sender(":1.42", Some(":1.42")));
        assert!(!is_authorized_bluez_sender(":1.43", Some(":1.42")));
        assert!(!is_authorized_bluez_sender(":1.42", None));
        assert!(!is_authorized_bluez_sender("org.bluez", Some(":1.42")));
    }
}

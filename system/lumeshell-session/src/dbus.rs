use crate::compositor::Actions;
use crate::telemetry::escape_json;
use std::collections::{BTreeMap, HashMap};
use std::ffi::{CStr, CString};
use std::mem::zeroed;
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;
use std::sync::Arc;

const DBUS_BUS_SESSION: c_int = 0;
const DBUS_BUS_SYSTEM: c_int = 1;
const DBUS_NAME_FLAG_ALLOW_REPLACEMENT: c_int = 0x1;
const DBUS_NAME_FLAG_REPLACE_EXISTING: c_int = 0x2;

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

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DbusVal {
    Str(String),
    Bool(bool),
    Byte(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Bytes(Vec<u8>),
    Array(Vec<DbusVal>),
    Dict(BTreeMap<String, DbusVal>),
    Other,
}

#[allow(dead_code)]
impl DbusVal {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            DbusVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            DbusVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            DbusVal::U32(v) => Some(*v),
            DbusVal::Byte(v) => Some(*v as u32),
            DbusVal::U16(v) => Some(*v as u32),
            DbusVal::I32(v) if *v >= 0 => Some(*v as u32),
            DbusVal::U64(v) => u32::try_from(*v).ok(),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            DbusVal::I32(v) => Some(*v),
            DbusVal::Byte(v) => Some(*v as i32),
            DbusVal::I16(v) => Some(*v as i32),
            DbusVal::U16(v) => Some(*v as i32),
            DbusVal::U32(v) => i32::try_from(*v).ok(),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            DbusVal::U64(v) => Some(*v),
            DbusVal::U32(v) => Some(*v as u64),
            DbusVal::Byte(v) => Some(*v as u64),
            DbusVal::I64(v) if *v >= 0 => Some(*v as u64),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            DbusVal::Bytes(b) => Some(b.as_slice()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[DbusVal]> {
        match self {
            DbusVal::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    pub fn as_dict(&self) -> Option<&BTreeMap<String, DbusVal>> {
        match self {
            DbusVal::Dict(map) => Some(map),
            _ => None,
        }
    }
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

struct RawMsg(*mut DBusMessage);

impl Drop for RawMsg {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { dbus_message_unref(self.0) };
        }
    }
}

pub type EventEmitter = Arc<dyn Fn(&str) + Send + Sync>;

pub fn init_threads() {
    unsafe {
        dbus_threads_init_default();
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new("").unwrap())
}

fn acquire_inhibit(
    conn: *mut DBusConnection,
    what: &str,
    who: &str,
    why: &str,
    mode: &str,
) -> Option<OwnedFd> {
    let dest = cstr("org.freedesktop.login1");
    let path = cstr("/org/freedesktop/login1");
    let iface = cstr("org.freedesktop.login1.Manager");
    let method = cstr("Inhibit");
    let msg = unsafe {
        dbus_message_new_method_call(
            dest.as_ptr(),
            path.as_ptr(),
            iface.as_ptr(),
            method.as_ptr(),
        )
    };
    if msg.is_null() {
        return None;
    }
    let _msg_guard = RawMsg(msg);

    let c_what = cstr(what);
    let c_who = cstr(who);
    let c_why = cstr(why);
    let c_mode = cstr(mode);
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    unsafe {
        dbus_message_iter_init_append(msg, &mut iter);
        for val in [&c_what, &c_who, &c_why, &c_mode] {
            let mut ptr = val.as_ptr();
            dbus_message_iter_append_basic(
                &mut iter,
                DBUS_TYPE_STRING,
                (&mut ptr as *mut *const c_char).cast::<c_void>(),
            );
        }
    }

    let mut err: DBusError = unsafe { zeroed() };
    unsafe { dbus_error_init(&mut err) };
    let reply = unsafe { dbus_connection_send_with_reply_and_block(conn, msg, 5000, &mut err) };
    if reply.is_null() {
        let detail = if err.message.is_null() {
            "unknown D-Bus error".to_string()
        } else {
            unsafe { CStr::from_ptr(err.message) }
                .to_string_lossy()
                .into_owned()
        };
        unsafe { dbus_error_free(&mut err) };
        eprintln!("lumeshell-session: Inhibit({what}, {mode}) failed: {detail}");
        return None;
    }
    let _reply_guard = RawMsg(reply);

    let mut reply_iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(reply, &mut reply_iter) } == 0 {
        return None;
    }
    let mut fd: i32 = -1;
    unsafe {
        dbus_message_iter_get_basic(&mut reply_iter, (&mut fd as *mut i32).cast::<c_void>());
    }
    if fd < 0 {
        return None;
    }
    Some(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn read_bool_arg(msg: *mut DBusMessage) -> Option<bool> {
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(msg, &mut iter) } == 0 {
        return None;
    }
    let mut val: u32 = 0;
    unsafe {
        dbus_message_iter_get_basic(&mut iter, (&mut val as *mut u32).cast::<c_void>());
    }
    Some(val != 0)
}

fn read_u32_arg(msg: *mut DBusMessage) -> Option<u32> {
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(msg, &mut iter) } == 0 {
        return None;
    }
    let mut val: u32 = 0;
    unsafe {
        dbus_message_iter_get_basic(&mut iter, (&mut val as *mut u32).cast::<c_void>());
    }
    Some(val)
}

fn read_three_strings(msg: *mut DBusMessage) -> Option<(String, String, String)> {
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(msg, &mut iter) } == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(3);
    for idx in 0..3 {
        let mut p: *const c_char = ptr::null();
        unsafe {
            dbus_message_iter_get_basic(&mut iter, (&mut p as *mut *const c_char).cast::<c_void>());
        }
        let s = if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        };
        out.push(s);
        if idx < 2 && unsafe { dbus_message_iter_next(&mut iter) } == 0 {
            return None;
        }
    }
    Some((out.remove(0), out.remove(0), out.remove(0)))
}

fn read_all_strings(msg: *mut DBusMessage) -> Vec<String> {
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(msg, &mut iter) } == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    loop {
        let arg_type = unsafe { dbus_message_iter_get_arg_type(&mut iter) };
        if arg_type == DBUS_TYPE_INVALID {
            break;
        }
        if matches!(arg_type, DBUS_TYPE_STRING | DBUS_TYPE_OBJECT_PATH) {
            out.push(read_dbus_str(&mut iter));
        }
        if unsafe { dbus_message_iter_next(&mut iter) } == 0 {
            break;
        }
    }
    out
}

fn read_properties_changed(msg: *mut DBusMessage) -> Option<(String, BTreeMap<String, DbusVal>)> {
    let mut iter: DBusMessageIter = unsafe { zeroed() };
    if unsafe { dbus_message_iter_init(msg, &mut iter) } == 0 {
        return None;
    }
    let iface = match read_dbus_val(&mut iter) {
        DbusVal::Str(s) => s,
        _ => return None,
    };
    if unsafe { dbus_message_iter_next(&mut iter) } == 0 {
        return None;
    }
    let changed = match read_dbus_val(&mut iter) {
        DbusVal::Dict(map) => map,
        _ => return None,
    };
    Some((iface, changed))
}

fn message_path(msg: *mut DBusMessage) -> String {
    let p = unsafe { dbus_message_get_path(msg) };
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn unescape_systemd_unit(escaped: &str) -> String {
    let bytes = escaped.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'_' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex_str, 16) {
                    out.push(byte);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unescape_cgroup_slashes(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    let bytes = segment.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() && bytes[i + 1] == b'x' {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 2..i + 4]) {
                if let Ok(byte) = u8::from_str_radix(hex_str, 16) {
                    out.push(byte as char);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn title_case_if_lower(label: &str) -> String {
    let mut chars = label.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if label.chars().any(|c| c.is_uppercase()) {
        return label.to_string();
    }
    let mut out = String::with_capacity(label.len());
    out.extend(first.to_uppercase());
    out.push_str(chars.as_str());
    out
}

pub(crate) fn oom_target_label(cgroup_or_unit: &str) -> String {
    let last_seg = cgroup_or_unit
        .trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim();
    if last_seg.is_empty() {
        return "Aplicativo".to_string();
    }

    let decoded = unescape_cgroup_slashes(last_seg);
    let mut name = decoded.as_str();
    for suffix in [".scope", ".service", ".slice"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            name = stripped;
            break;
        }
    }

    // Strip trailing systemd instance/PID suffixes like -12345, -52551-0, or -8de0670f.
    let mut parts: Vec<&str> = name.split('-').collect();
    while parts.len() > 1 {
        let tail = parts[parts.len() - 1];
        let is_pid_or_hex = !tail.is_empty()
            && (tail.chars().all(|c| c.is_ascii_digit())
                || (tail.len() >= 6 && tail.chars().all(|c| c.is_ascii_hexdigit())));
        if is_pid_or_hex {
            parts.pop();
        } else {
            break;
        }
    }
    let trimmed = parts.join("-");
    let cleaned = if let Some(rest) = trimmed.strip_prefix("app-flatpak-") {
        rest.rsplit('.').next().unwrap_or(rest)
    } else if let Some(rest) = trimmed.strip_prefix("app-") {
        // Only strip known desktop/compositor launcher prefixes; preserve dashed
        // app names like app-zen-browser-1234.scope.
        const LAUNCHERS: &[&str] = &[
            "hyprland", "gnome", "kde", "plasma", "sway", "niri", "mango", "labwc", "uwsm",
        ];
        let mut iter = rest.splitn(2, '-');
        let first = iter.next().unwrap_or(rest);
        let stripped = match iter.next() {
            Some(second)
                if !second.is_empty()
                    && LAUNCHERS.iter().any(|p| p.eq_ignore_ascii_case(first)) =>
            {
                second
            }
            _ => rest,
        };
        if stripped.matches('.').count() >= 2 {
            stripped.rsplit('.').next().unwrap_or(stripped)
        } else {
            stripped
        }
    } else {
        trimmed.as_str()
    };

    let final_name = cleaned.trim();
    if final_name.is_empty() || final_name.starts_with("user@") {
        "Aplicativo".to_string()
    } else {
        title_case_if_lower(final_name)
    }
}

pub(crate) fn extract_earlyoom_target(summary: &str, body: &str) -> Option<String> {
    let text = if !body.trim().is_empty() { body } else { summary };
    let lower = text.to_ascii_lowercase();
    let marker = "killing process ";
    if let Some(idx) = lower.find(marker) {
        let after = text[idx + marker.len()..].trim();
        // Format: "<pid> <procname>" (or "<pid> (<procname>)")
        let mut tokens = after.split_whitespace();
        let first = tokens.next().unwrap_or("");
        let proc_name = if first.chars().all(|c| c.is_ascii_digit()) {
            tokens.next().unwrap_or("")
        } else {
            first
        };
        let clean = proc_name.trim_matches(|c: char| c == '(' || c == ')' || c == ',' || c == '.');
        if !clean.is_empty() {
            return Some(title_case_if_lower(clean));
        }
    }
    if lower.contains("earlyoom") || lower.contains("low memory") {
        return Some("Aplicativo".to_string());
    }
    None
}

pub(crate) fn format_oom_event_json(source: &str, target: &str, unit: &str, reason: &str) -> String {
    format!(
        r#"{{"type":"oom_kill","source":"{}","target":"{}","unit":"{}","reason":"{}"}}"#,
        escape_json(source),
        escape_json(target),
        escape_json(unit),
        escape_json(reason),
    )
}

fn subscribe_systemd_user(conn: *mut DBusConnection) {
    let dest = cstr("org.freedesktop.systemd1");
    let path = cstr("/org/freedesktop/systemd1");
    let iface = cstr("org.freedesktop.systemd1.Manager");
    let method = cstr("Subscribe");
    let msg = unsafe {
        dbus_message_new_method_call(dest.as_ptr(), path.as_ptr(), iface.as_ptr(), method.as_ptr())
    };
    if msg.is_null() {
        return;
    }
    let _guard = RawMsg(msg);
    let mut err: DBusError = unsafe { zeroed() };
    unsafe { dbus_error_init(&mut err) };
    let reply = unsafe { dbus_connection_send_with_reply_and_block(conn, msg, 2000, &mut err) };
    if reply.is_null() {
        unsafe { dbus_error_free(&mut err) };
    } else {
        let _rguard = RawMsg(reply);
    }
}

fn send_empty_reply(conn: *mut DBusConnection, call: *mut DBusMessage) {
    let reply = unsafe { dbus_message_new_method_return(call) };
    if !reply.is_null() {
        let _guard = RawMsg(reply);
        unsafe {
            dbus_connection_send(conn, reply, ptr::null_mut());
            dbus_connection_flush(conn);
        }
    }
}

fn send_u32_reply(conn: *mut DBusConnection, call: *mut DBusMessage, value: u32) {
    let reply = unsafe { dbus_message_new_method_return(call) };
    if !reply.is_null() {
        let _guard = RawMsg(reply);
        let mut iter: DBusMessageIter = unsafe { zeroed() };
        let mut v = value;
        unsafe {
            dbus_message_iter_init_append(reply, &mut iter);
            dbus_message_iter_append_basic(
                &mut iter,
                DBUS_TYPE_UINT32,
                (&mut v as *mut u32).cast::<c_void>(),
            );
            dbus_connection_send(conn, reply, ptr::null_mut());
            dbus_connection_flush(conn);
        }
    }
}

pub fn run_system_bus_loop(actions: Arc<dyn Actions>, emit: EventEmitter) {
    let mut err: DBusError = unsafe { zeroed() };
    unsafe { dbus_error_init(&mut err) };
    let conn = unsafe { dbus_bus_get(DBUS_BUS_SYSTEM, &mut err) };
    if conn.is_null() {
        unsafe { dbus_error_free(&mut err) };
        eprintln!("lumeshell-session: failed to connect system D-Bus");
        return;
    }

    // Hold lid switch inhibitor directly so logind delegates lid actions to Lume.
    let _lid_fd = acquire_inhibit(
        conn,
        "handle-lid-switch",
        "Lume",
        "Lume handles the lid switch",
        "block",
    );
    let mut sleep_fd = acquire_inhibit(
        conn,
        "sleep",
        "Lume",
        "Lock screen cleanly before system sleep",
        "delay",
    );

    let m_sleep = cstr("type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'");
    let m_lock = cstr("type='signal',interface='org.freedesktop.login1.Session',member='Lock'");
    let m_unlock = cstr("type='signal',interface='org.freedesktop.login1.Session',member='Unlock'");
    let m_oomd = cstr("type='signal',interface='org.freedesktop.oom1.Manager',member='Killed'");
    let m_earlyoom = cstr("type='signal',interface='net.nuetzlich.SystemNotifications',member='Notify'");
    unsafe {
        dbus_bus_add_match(conn, m_sleep.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_lock.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_unlock.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_oomd.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_earlyoom.as_ptr(), ptr::null_mut());
        dbus_connection_flush(conn);
    }

    let iface_mgr = cstr("org.freedesktop.login1.Manager");
    let sig_sleep = cstr("PrepareForSleep");
    let iface_sess = cstr("org.freedesktop.login1.Session");
    let sig_lock = cstr("Lock");
    let sig_unlock = cstr("Unlock");
    let iface_oom1 = cstr("org.freedesktop.oom1.Manager");
    let sig_killed = cstr("Killed");
    let iface_sysnotif = cstr("net.nuetzlich.SystemNotifications");
    let sig_notify = cstr("Notify");

    loop {
        if unsafe { dbus_connection_read_write(conn, 500) } == 0 {
            eprintln!("lumeshell-session: system D-Bus connection closed");
            break;
        }
        loop {
            let msg = unsafe { dbus_connection_pop_message(conn) };
            if msg.is_null() {
                break;
            }
            let _guard = RawMsg(msg);
            if unsafe { dbus_message_is_signal(msg, iface_mgr.as_ptr(), sig_sleep.as_ptr()) } != 0 {
                if let Some(preparing) = read_bool_arg(msg) {
                    if preparing {
                        emit(r#"{"type":"sleep","preparing":true}"#);
                        actions.lock_and_wait_for_sleep();
                        sleep_fd.take();
                    } else {
                        if sleep_fd.is_none() {
                            sleep_fd = acquire_inhibit(
                                conn,
                                "sleep",
                                "Lume",
                                "Lock screen cleanly before system sleep",
                                "delay",
                            );
                        }
                        actions.dpms(true);
                        emit(r#"{"type":"sleep","preparing":false}"#);
                    }
                }
            } else if unsafe {
                dbus_message_is_signal(msg, iface_sess.as_ptr(), sig_lock.as_ptr())
            } != 0
            {
                emit(r#"{"type":"session_lock"}"#);
                actions.pause_media_and_lock();
            } else if unsafe {
                dbus_message_is_signal(msg, iface_sess.as_ptr(), sig_unlock.as_ptr())
            } != 0
            {
                actions.dpms(true);
                emit(r#"{"type":"session_unlock"}"#);
            } else if unsafe {
                dbus_message_is_signal(msg, iface_oom1.as_ptr(), sig_killed.as_ptr())
            } != 0
            {
                let args = read_all_strings(msg);
                let cgroup = args.first().map(|s| s.as_str()).unwrap_or("");
                let reason = args.get(1).map(|s| s.as_str()).unwrap_or("oom-kill");
                let target = oom_target_label(cgroup);
                emit(&format_oom_event_json("systemd-oomd", &target, cgroup, reason));
            } else if unsafe {
                dbus_message_is_signal(msg, iface_sysnotif.as_ptr(), sig_notify.as_ptr())
            } != 0
            {
                let args = read_all_strings(msg);
                let summary = args.first().map(|s| s.as_str()).unwrap_or("");
                let body = args.get(1).map(|s| s.as_str()).unwrap_or("");
                if let Some(target) = extract_earlyoom_target(summary, body) {
                    emit(&format_oom_event_json("earlyoom", &target, "", body));
                }
            }
        }
    }
}

pub fn run_screensaver_loop(emit: EventEmitter) {
    let mut err: DBusError = unsafe { zeroed() };
    unsafe { dbus_error_init(&mut err) };
    let conn = unsafe { dbus_bus_get(DBUS_BUS_SESSION, &mut err) };
    if conn.is_null() {
        unsafe { dbus_error_free(&mut err) };
        eprintln!("lumeshell-session: failed to connect session D-Bus");
        return;
    }

    let svc = cstr("org.freedesktop.ScreenSaver");
    unsafe { dbus_error_init(&mut err) };
    let req = unsafe {
        dbus_bus_request_name(
            conn,
            svc.as_ptr(),
            DBUS_NAME_FLAG_ALLOW_REPLACEMENT | DBUS_NAME_FLAG_REPLACE_EXISTING,
            &mut err,
        )
    };
    if req < 0 {
        unsafe { dbus_error_free(&mut err) };
        eprintln!("lumeshell-session: could not acquire org.freedesktop.ScreenSaver");
    }

    subscribe_systemd_user(conn);

    let m_owner = cstr(
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
    );
    let m_unit_props = cstr(
        "type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path_namespace='/org/freedesktop/systemd1/unit'",
    );
    unsafe {
        dbus_bus_add_match(conn, m_owner.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_unit_props.as_ptr(), ptr::null_mut());
        dbus_connection_flush(conn);
    }

    let iface_ss = cstr("org.freedesktop.ScreenSaver");
    let m_inhibit = cstr("Inhibit");
    let m_uninhibit = cstr("UnInhibit");
    let m_activity = cstr("SimulateUserActivity");
    let iface_peer = cstr("org.freedesktop.DBus.Peer");
    let m_ping = cstr("Ping");
    let iface_dbus = cstr("org.freedesktop.DBus");
    let sig_owner = cstr("NameOwnerChanged");
    let iface_props = cstr("org.freedesktop.DBus.Properties");
    let sig_props = cstr("PropertiesChanged");

    let mut cookies: HashMap<u32, String> = HashMap::new();
    let mut next_cookie: u32 = 1;
    let mut was_active = false;

    let emit_if_changed = |map: &HashMap<u32, String>, prev: &mut bool| {
        let count = map.len();
        let active = count > 0;
        if active != *prev {
            *prev = active;
            emit(&format!(
                r#"{{"type":"screensaver_inhibit","active":{active},"count":{count}}}"#
            ));
        }
    };

    loop {
        if unsafe { dbus_connection_read_write(conn, 500) } == 0 {
            eprintln!("lumeshell-session: session D-Bus connection closed");
            break;
        }
        loop {
            let msg = unsafe { dbus_connection_pop_message(conn) };
            if msg.is_null() {
                break;
            }
            let _guard = RawMsg(msg);
            if unsafe { dbus_message_is_method_call(msg, iface_ss.as_ptr(), m_inhibit.as_ptr()) }
                != 0
            {
                let sender_ptr = unsafe { dbus_message_get_sender(msg) };
                let sender = if sender_ptr.is_null() {
                    String::new()
                } else {
                    unsafe { CStr::from_ptr(sender_ptr) }
                        .to_string_lossy()
                        .into_owned()
                };
                let cookie = next_cookie;
                next_cookie = next_cookie.wrapping_add(1).max(1);
                cookies.insert(cookie, sender);
                send_u32_reply(conn, msg, cookie);
                emit_if_changed(&cookies, &mut was_active);
            } else if unsafe {
                dbus_message_is_method_call(msg, iface_ss.as_ptr(), m_uninhibit.as_ptr())
            } != 0
            {
                if let Some(cookie) = read_u32_arg(msg) {
                    cookies.remove(&cookie);
                    emit_if_changed(&cookies, &mut was_active);
                }
                send_empty_reply(conn, msg);
            } else if unsafe {
                dbus_message_is_method_call(msg, iface_ss.as_ptr(), m_activity.as_ptr())
            } != 0
            {
                emit(r#"{"type":"user_activity"}"#);
                send_empty_reply(conn, msg);
            } else if unsafe {
                dbus_message_is_method_call(msg, iface_peer.as_ptr(), m_ping.as_ptr())
            } != 0
            {
                send_empty_reply(conn, msg);
            } else if unsafe {
                dbus_message_is_signal(msg, iface_dbus.as_ptr(), sig_owner.as_ptr())
            } != 0
            {
                if let Some((_name, old_owner, new_owner)) = read_three_strings(msg) {
                    if !old_owner.is_empty() && new_owner.is_empty() {
                        cookies.retain(|_, owner| owner != &old_owner);
                        emit_if_changed(&cookies, &mut was_active);
                    }
                }
            } else if unsafe {
                dbus_message_is_signal(msg, iface_props.as_ptr(), sig_props.as_ptr())
            } != 0
            {
                if let Some((unit_iface, changed)) = read_properties_changed(msg) {
                    let is_unit_iface = matches!(
                        unit_iface.as_str(),
                        "org.freedesktop.systemd1.Service" | "org.freedesktop.systemd1.Scope"
                    );
                    let result = changed.get("Result").and_then(|v| v.as_str());
                    if is_unit_iface && result == Some("oom-kill") {
                        let obj_path = message_path(msg);
                        let raw_unit = obj_path.rsplit('/').next().unwrap_or("");
                        let unit = unescape_systemd_unit(raw_unit);
                        let target = oom_target_label(&unit);
                        emit(&format_oom_event_json("systemd", &target, &unit, "oom-kill"));
                    }
                }
            }
        }
    }
}

pub(crate) struct SystemBus {
    conn: *mut DBusConnection,
}

fn dbus_err_string(err: &mut DBusError) -> String {
    let detail = if !err.message.is_null() {
        unsafe { CStr::from_ptr(err.message) }
            .to_string_lossy()
            .into_owned()
    } else if !err.name.is_null() {
        unsafe { CStr::from_ptr(err.name) }
            .to_string_lossy()
            .into_owned()
    } else {
        "D-Bus call failed".to_string()
    };
    unsafe { dbus_error_free(err) };
    detail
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
        DBUS_TYPE_STRING | DBUS_TYPE_OBJECT_PATH | DBUS_TYPE_SIGNATURE => {
            DbusVal::Str(read_dbus_str(iter))
        }
        DBUS_TYPE_VARIANT => {
            let mut sub: DBusMessageIter = unsafe { zeroed() };
            unsafe { dbus_message_iter_recurse(iter, &mut sub) };
            read_dbus_val(&mut sub)
        }
        DBUS_TYPE_ARRAY => {
            let elem_type = unsafe { dbus_message_iter_get_element_type(iter) };
            let mut sub: DBusMessageIter = unsafe { zeroed() };
            unsafe { dbus_message_iter_recurse(iter, &mut sub) };
            if elem_type == DBUS_TYPE_BYTE {
                let mut bytes = Vec::new();
                while unsafe { dbus_message_iter_get_arg_type(&mut sub) } != DBUS_TYPE_INVALID {
                    let mut v: u8 = 0;
                    unsafe {
                        dbus_message_iter_get_basic(&mut sub, (&mut v as *mut u8).cast::<c_void>());
                        dbus_message_iter_next(&mut sub);
                    }
                    bytes.push(v);
                }
                DbusVal::Bytes(bytes)
            } else if elem_type == DBUS_TYPE_DICT_ENTRY {
                let mut map = BTreeMap::new();
                while unsafe { dbus_message_iter_get_arg_type(&mut sub) } != DBUS_TYPE_INVALID {
                    let mut entry: DBusMessageIter = unsafe { zeroed() };
                    unsafe { dbus_message_iter_recurse(&mut sub, &mut entry) };
                    let key = match read_dbus_val(&mut entry) {
                        DbusVal::Str(s) => s,
                        _ => String::new(),
                    };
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

impl SystemBus {
    fn connect_bus(bus_type: c_int) -> Result<Self, String> {
        let mut err: DBusError = unsafe { zeroed() };
        unsafe { dbus_error_init(&mut err) };
        let conn = unsafe { dbus_bus_get(bus_type, &mut err) };
        if conn.is_null() {
            return Err(dbus_err_string(&mut err));
        }
        Ok(Self { conn })
    }

    pub fn connect() -> Result<Self, String> {
        Self::connect_bus(DBUS_BUS_SYSTEM)
    }

    pub fn connect_session() -> Result<Self, String> {
        Self::connect_bus(DBUS_BUS_SESSION)
    }

    fn send_and_read(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        append_fn: impl FnOnce(&mut DBusMessageIter),
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, String> {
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
            return Err("failed to allocate D-Bus message".to_string());
        }
        let _msg_guard = RawMsg(msg);

        let mut app_iter: DBusMessageIter = unsafe { zeroed() };
        unsafe { dbus_message_iter_init_append(msg, &mut app_iter) };
        append_fn(&mut app_iter);

        let mut err: DBusError = unsafe { zeroed() };
        unsafe { dbus_error_init(&mut err) };
        let reply = unsafe {
            dbus_connection_send_with_reply_and_block(self.conn, msg, timeout_ms, &mut err)
        };
        if reply.is_null() {
            return Err(dbus_err_string(&mut err));
        }
        let _reply_guard = RawMsg(reply);

        let mut reply_iter: DBusMessageIter = unsafe { zeroed() };
        if unsafe { dbus_message_iter_init(reply, &mut reply_iter) } == 0 {
            return Ok(None);
        }
        Ok(Some(read_dbus_val(&mut reply_iter)))
    }

    pub fn call_no_args(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, String> {
        self.send_and_read(dest, path, iface, method, |_| {}, timeout_ms)
    }

    pub fn call_one_str(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        arg: &str,
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, String> {
        let c_arg = cstr(arg);
        self.send_and_read(
            dest,
            path,
            iface,
            method,
            |iter| {
                let mut p = c_arg.as_ptr();
                unsafe {
                    dbus_message_iter_append_basic(
                        iter,
                        DBUS_TYPE_STRING,
                        (&mut p as *mut *const c_char).cast::<c_void>(),
                    );
                }
            },
            timeout_ms,
        )
    }

    pub fn call_two_bools(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        arg1: bool,
        arg2: bool,
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, String> {
        self.send_and_read(
            dest,
            path,
            iface,
            method,
            |iter| {
                for b in [arg1, arg2] {
                    let mut v: u32 = u32::from(b);
                    unsafe {
                        dbus_message_iter_append_basic(
                            iter,
                            DBUS_TYPE_BOOLEAN,
                            (&mut v as *mut u32).cast::<c_void>(),
                        );
                    }
                }
            },
            timeout_ms,
        )
    }

    pub fn call_empty_vardict(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        timeout_ms: i32,
    ) -> Result<(), String> {
        let sig = cstr("{sv}");
        let _ = self.send_and_read(
            dest,
            path,
            iface,
            method,
            |iter| {
                let mut sub: DBusMessageIter = unsafe { zeroed() };
                unsafe {
                    dbus_message_iter_open_container(
                        iter,
                        DBUS_TYPE_ARRAY,
                        sig.as_ptr(),
                        &mut sub,
                    );
                    dbus_message_iter_close_container(iter, &mut sub);
                }
            },
            timeout_ms,
        )?;
        Ok(())
    }

    pub fn get_managed_objects(
        &self,
        dest: &str,
        path: &str,
        timeout_ms: i32,
    ) -> Result<BTreeMap<String, DbusVal>, String> {
        match self.call_no_args(
            dest,
            path,
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            timeout_ms,
        )? {
            Some(DbusVal::Dict(map)) => Ok(map),
            _ => Err("unexpected GetManagedObjects response".to_string()),
        }
    }

    pub fn get_all_props(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        timeout_ms: i32,
    ) -> Result<BTreeMap<String, DbusVal>, String> {
        match self.call_one_str(
            dest,
            path,
            "org.freedesktop.DBus.Properties",
            "GetAll",
            iface,
            timeout_ms,
        )? {
            Some(DbusVal::Dict(map)) => Ok(map),
            _ => Err("unexpected Properties.GetAll response".to_string()),
        }
    }
}

#[link(name = "dbus-1")]
extern "C" {
    fn dbus_threads_init_default() -> c_int;
    fn dbus_error_init(error: *mut DBusError);
    fn dbus_error_free(error: *mut DBusError);
    fn dbus_bus_get(bus_type: c_int, error: *mut DBusError) -> *mut DBusConnection;
    fn dbus_bus_request_name(
        conn: *mut DBusConnection,
        name: *const c_char,
        flags: c_int,
        error: *mut DBusError,
    ) -> c_int;
    fn dbus_bus_add_match(conn: *mut DBusConnection, rule: *const c_char, error: *mut DBusError);
    fn dbus_connection_flush(conn: *mut DBusConnection);
    fn dbus_connection_read_write(conn: *mut DBusConnection, timeout_ms: c_int) -> c_int;
    fn dbus_connection_pop_message(conn: *mut DBusConnection) -> *mut DBusMessage;
    fn dbus_connection_send(
        conn: *mut DBusConnection,
        msg: *mut DBusMessage,
        serial: *mut u32,
    ) -> c_int;
    fn dbus_connection_send_with_reply_and_block(
        conn: *mut DBusConnection,
        msg: *mut DBusMessage,
        timeout_ms: c_int,
        error: *mut DBusError,
    ) -> *mut DBusMessage;
    fn dbus_message_new_method_call(
        bus_name: *const c_char,
        path: *const c_char,
        iface: *const c_char,
        method: *const c_char,
    ) -> *mut DBusMessage;
    fn dbus_message_new_method_return(method_call: *mut DBusMessage) -> *mut DBusMessage;
    fn dbus_message_unref(msg: *mut DBusMessage);
    fn dbus_message_get_sender(msg: *mut DBusMessage) -> *const c_char;
    fn dbus_message_get_path(msg: *mut DBusMessage) -> *const c_char;
    fn dbus_message_is_method_call(
        msg: *mut DBusMessage,
        iface: *const c_char,
        method: *const c_char,
    ) -> c_int;
    fn dbus_message_is_signal(
        msg: *mut DBusMessage,
        iface: *const c_char,
        member: *const c_char,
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
        type_code: c_int,
        value: *const c_void,
    ) -> c_int;
    fn dbus_message_iter_open_container(
        iter: *mut DBusMessageIter,
        type_code: c_int,
        contained_signature: *const c_char,
        sub: *mut DBusMessageIter,
    ) -> c_int;
    fn dbus_message_iter_close_container(
        iter: *mut DBusMessageIter,
        sub: *mut DBusMessageIter,
    ) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::{
        extract_earlyoom_target, format_oom_event_json, oom_target_label, unescape_systemd_unit,
    };

    #[test]
    fn resolves_friendly_oom_target_labels() {
        assert_eq!(
            oom_target_label("/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-com.stremio.Stremio-1260532703.scope"),
            "Stremio"
        );
        assert_eq!(
            oom_target_label("app-Hyprland-easyeffects-8de0670f.scope"),
            "Easyeffects"
        );
        assert_eq!(oom_target_label("app-zen-browser-1234.scope"), "Zen-browser");
        assert_eq!(oom_target_label("app-gnome-org.gnome.Loupe-123.scope"), "Loupe");
        assert_eq!(oom_target_label("kitty-52551-0.scope"), "Kitty");
        assert_eq!(oom_target_label("app-elecwhat-232048.scope"), "Elecwhat");
        assert_eq!(oom_target_label("/system.slice/docker.service"), "Docker");
    }

    #[test]
    fn unescapes_systemd_object_paths_and_earlyoom_notices() {
        assert_eq!(
            unescape_systemd_unit("app_2dflatpak_2dinfo_2efebvre_2eKomikku_2d123_2escope"),
            "app-flatpak-info.febvre.Komikku-123.scope"
        );
        assert_eq!(
            extract_earlyoom_target("earlyoom", "Low memory! Killing process 9412 zen-bin"),
            Some("Zen-bin".to_string())
        );
        assert_eq!(extract_earlyoom_target("other", "normal message"), None);
        let json = format_oom_event_json("systemd-oomd", "Stremio", "app.scope", "memory-high");
        assert!(json.contains(r#""type":"oom_kill""#));
        assert!(json.contains(r#""target":"Stremio""#));
    }
}



use crate::compositor::Actions;
use std::collections::HashMap;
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

const DBUS_TYPE_UINT32: c_int = b'u' as c_int;
const DBUS_TYPE_STRING: c_int = b's' as c_int;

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
    unsafe {
        dbus_bus_add_match(conn, m_sleep.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_lock.as_ptr(), ptr::null_mut());
        dbus_bus_add_match(conn, m_unlock.as_ptr(), ptr::null_mut());
        dbus_connection_flush(conn);
    }

    let iface_mgr = cstr("org.freedesktop.login1.Manager");
    let sig_sleep = cstr("PrepareForSleep");
    let iface_sess = cstr("org.freedesktop.login1.Session");
    let sig_lock = cstr("Lock");
    let sig_unlock = cstr("Unlock");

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

    let m_owner = cstr(
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
    );
    unsafe {
        dbus_bus_add_match(conn, m_owner.as_ptr(), ptr::null_mut());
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
            }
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
    fn dbus_message_iter_get_basic(iter: *mut DBusMessageIter, value: *mut c_void);
    fn dbus_message_iter_init_append(msg: *mut DBusMessage, iter: *mut DBusMessageIter);
    fn dbus_message_iter_append_basic(
        iter: *mut DBusMessageIter,
        type_code: c_int,
        value: *const c_void,
    ) -> c_int;
}



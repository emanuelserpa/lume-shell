use crate::compositor::Actions;
use crate::telemetry::escape_json;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;
use zbus::blocking::connection::Builder as ConnBuilder;
use zbus::blocking::{Connection as BlockingConn, MessageIterator};
use zbus::fdo::RequestNameFlags;
use zbus::message::Type as MsgType;
use zbus::zvariant::{OwnedFd, OwnedValue, Structure};

const MAX_SYSTEM_TIMEOUT_WAITERS: usize = 32;

struct WaiterSlotGuard(Arc<AtomicUsize>);

impl Drop for WaiterSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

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

pub type EventEmitter = Arc<dyn Fn(&str) + Send + Sync>;

fn acquire_inhibit(
    conn: &BlockingConn,
    what: &str,
    who: &str,
    why: &str,
    mode: &str,
) -> Option<OwnedFd> {
    let args = (
        what.to_string(),
        who.to_string(),
        why.to_string(),
        mode.to_string(),
    );
    let reply = call_method_with_deadline(
        conn,
        None,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        "Inhibit",
        args,
        5_000,
    );
    match reply {
        Ok(msg) => msg.body().deserialize::<OwnedFd>().ok(),
        Err(detail) => {
            eprintln!("lumeshell-session: Inhibit({what}, {mode}) failed: {detail}");
            None
        }
    }
}

fn call_method_with_deadline<B>(
    conn: &BlockingConn,
    waiters: Option<&Arc<AtomicUsize>>,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: B,
    timeout_ms: i32,
) -> Result<zbus::Message, String>
where
    B: serde::ser::Serialize + zbus::zvariant::DynamicType + Send + 'static,
{
    if timeout_ms <= 0 {
        return conn
            .call_method(Some(dest), path, Some(iface), method, &body)
            .map_err(zbus_err_string);
    }
    let counter = waiters
        .cloned()
        .unwrap_or_else(|| Arc::new(AtomicUsize::new(0)));
    if counter.load(Ordering::Acquire) >= MAX_SYSTEM_TIMEOUT_WAITERS {
        return Err("too many pending timed-out D-Bus calls".to_string());
    }
    counter.fetch_add(1, Ordering::AcqRel);
    let guard = WaiterSlotGuard(Arc::clone(&counter));
    let conn_cloned = conn.clone();
    let dest = dest.to_string();
    let path = path.to_string();
    let iface = iface.to_string();
    let method = method.to_string();
    let (tx, rx) = mpsc::sync_channel(1);
    if let Err(err) = thread::Builder::new()
        .name("lume-dbus-rpc".to_string())
        .spawn(move || {
            let _slot = guard;
            let res = conn_cloned
                .call_method(Some(dest), path, Some(iface), method, &body)
                .map_err(zbus_err_string);
            let _ = tx.send(res);
        })
    {
        return Err(err.to_string());
    }
    match rx.recv_timeout(Duration::from_millis(timeout_ms as u64)) {
        Ok(res) => res,
        Err(_) => Err("D-Bus call timed out".to_string()),
    }
}

fn body_strings(msg: &zbus::Message) -> Vec<String> {
    let body = msg.body();
    let Ok(parsed) = body.deserialize::<Structure<'_>>() else {
        return Vec::new();
    };
    parsed
        .fields()
        .iter()
        .filter_map(|v| match zvariant_to_dbus_val(v) {
            DbusVal::Str(s) => Some(s),
            _ => None,
        })
        .collect()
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

fn add_match(conn: &BlockingConn, rule: &str) {
    let _ = call_method_with_deadline(
        conn,
        None,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "AddMatch",
        rule.to_string(),
        2_000,
    );
}

fn subscribe_systemd_user(conn: &BlockingConn) {
    let _ = call_method_with_deadline(
        conn,
        None,
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        "Subscribe",
        (),
        2_000,
    );
}

pub fn run_system_bus_loop(actions: Arc<dyn Actions>, emit: EventEmitter) {
    let conn = match ConnBuilder::system()
        .map(|b| b.method_timeout(Duration::from_millis(10_000)))
        .and_then(|b| b.build())
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("lumeshell-session: failed to connect system D-Bus: {err}");
            return;
        }
    };
    run_system_bus_with_conn(conn, actions, emit);
}

pub(crate) fn run_system_bus_with_conn(
    conn: BlockingConn,
    actions: Arc<dyn Actions>,
    emit: EventEmitter,
) {

    // Hold lid switch inhibitor directly so logind delegates lid actions to Lume.
    let _lid_fd = acquire_inhibit(
        &conn,
        "handle-lid-switch",
        "Lume",
        "Lume handles the lid switch",
        "block",
    );
    let mut sleep_fd = acquire_inhibit(
        &conn,
        "sleep",
        "Lume",
        "Lock screen cleanly before system sleep",
        "delay",
    );

    for rule in [
        "type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
        "type='signal',interface='org.freedesktop.login1.Session',member='Lock'",
        "type='signal',interface='org.freedesktop.login1.Session',member='Unlock'",
        "type='signal',interface='org.freedesktop.oom1.Manager',member='Killed'",
        "type='signal',interface='net.nuetzlich.SystemNotifications',member='Notify'",
    ] {
        add_match(&conn, rule);
    }

    for msg_res in MessageIterator::from(&conn) {
        let msg = match msg_res {
            Ok(m) => m,
            Err(err) => {
                eprintln!("lumeshell-session: system D-Bus connection closed: {err}");
                return;
            }
        };
        let hdr = msg.header();
        if hdr.message_type() != MsgType::Signal {
            continue;
        }
        let iface = hdr.interface().map(|i| i.as_str());
        let member = hdr.member().map(|m| m.as_str());
        match (iface, member) {
            (Some("org.freedesktop.login1.Manager"), Some("PrepareForSleep")) => {
                if let Ok(preparing) = msg.body().deserialize::<bool>() {
                    if preparing {
                        emit(r#"{"type":"sleep","preparing":true}"#);
                        actions.lock_and_wait_for_sleep();
                        sleep_fd.take();
                    } else {
                        if sleep_fd.is_none() {
                            sleep_fd = acquire_inhibit(
                                &conn,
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
            }
            (Some("org.freedesktop.login1.Session"), Some("Lock")) => {
                emit(r#"{"type":"session_lock"}"#);
                actions.pause_media_and_lock();
            }
            (Some("org.freedesktop.login1.Session"), Some("Unlock")) => {
                actions.dpms(true);
                emit(r#"{"type":"session_unlock"}"#);
            }
            (Some("org.freedesktop.oom1.Manager"), Some("Killed")) => {
                let args = body_strings(&msg);
                let cgroup = args.first().map(|s| s.as_str()).unwrap_or("");
                let reason = args.get(1).map(|s| s.as_str()).unwrap_or("oom-kill");
                let target = oom_target_label(cgroup);
                emit(&format_oom_event_json("systemd-oomd", &target, cgroup, reason));
            }
            (Some("net.nuetzlich.SystemNotifications"), Some("Notify")) => {
                let args = body_strings(&msg);
                let summary = args.first().map(|s| s.as_str()).unwrap_or("");
                let body = args.get(1).map(|s| s.as_str()).unwrap_or("");
                if let Some(target) = extract_earlyoom_target(summary, body) {
                    emit(&format_oom_event_json("earlyoom", &target, "", body));
                }
            }
            _ => {}
        }
    }
    eprintln!("lumeshell-session: system D-Bus connection closed");
}

pub fn run_screensaver_loop(emit: EventEmitter) {
    let conn = match ConnBuilder::session()
        .map(|b| b.method_timeout(Duration::from_millis(10_000)))
        .and_then(|b| b.build())
    {
        Ok(c) => c,
        Err(err) => {
            eprintln!("lumeshell-session: failed to connect session D-Bus: {err}");
            return;
        }
    };
    run_screensaver_with_conn(conn, emit);
}

pub(crate) fn run_screensaver_with_conn(conn: BlockingConn, emit: EventEmitter) {

    let flags = RequestNameFlags::AllowReplacement | RequestNameFlags::ReplaceExisting;
    if let Err(err) = conn.request_name_with_flags("org.freedesktop.ScreenSaver", flags) {
        eprintln!(
            "lumeshell-session: could not acquire org.freedesktop.ScreenSaver: {}",
            zbus_err_string(err)
        );
    }

    subscribe_systemd_user(&conn);

    add_match(
        &conn,
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
    );
    add_match(
        &conn,
        "type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path_namespace='/org/freedesktop/systemd1/unit'",
    );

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

    for msg_res in MessageIterator::from(&conn) {
        let msg = match msg_res {
            Ok(m) => m,
            Err(err) => {
                eprintln!("lumeshell-session: session D-Bus connection closed: {err}");
                return;
            }
        };
        let hdr = msg.header();
        let iface = hdr.interface().map(|i| i.as_str());
        let member = hdr.member().map(|m| m.as_str());
        match hdr.message_type() {
            MsgType::MethodCall => match (iface, member) {
                (Some("org.freedesktop.ScreenSaver"), Some("Inhibit")) => {
                    let sender = hdr
                        .sender()
                        .map(|s| s.as_str().to_string())
                        .unwrap_or_default();
                    let cookie = next_cookie;
                    next_cookie = next_cookie.wrapping_add(1).max(1);
                    cookies.insert(cookie, sender);
                    let _ = conn.reply(&hdr, &cookie);
                    emit_if_changed(&cookies, &mut was_active);
                }
                (Some("org.freedesktop.ScreenSaver"), Some("UnInhibit")) => {
                    if let Ok(cookie) = msg.body().deserialize::<u32>() {
                        cookies.remove(&cookie);
                        emit_if_changed(&cookies, &mut was_active);
                    }
                    let _ = conn.reply(&hdr, &());
                }
                (Some("org.freedesktop.ScreenSaver"), Some("SimulateUserActivity")) => {
                    emit(r#"{"type":"user_activity"}"#);
                    let _ = conn.reply(&hdr, &());
                }
                (Some("org.freedesktop.DBus.Peer"), Some("Ping")) => {
                    let _ = conn.reply(&hdr, &());
                }
                _ => {}
            },
            MsgType::Signal => match (iface, member) {
                (Some("org.freedesktop.DBus"), Some("NameOwnerChanged")) => {
                    if let Ok((_name, old_owner, new_owner)) =
                        msg.body().deserialize::<(String, String, String)>()
                    {
                        if !old_owner.is_empty() && new_owner.is_empty() {
                            cookies.retain(|_, owner| owner != &old_owner);
                            emit_if_changed(&cookies, &mut was_active);
                        }
                    }
                }
                (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
                    let body = msg.body();
                    if let Ok(parsed) = body.deserialize::<Structure<'_>>() {
                        let fields = parsed.fields();
                        if fields.len() >= 2 {
                            if let (DbusVal::Str(unit_iface), DbusVal::Dict(changed)) = (
                                zvariant_to_dbus_val(&fields[0]),
                                zvariant_to_dbus_val(&fields[1]),
                            ) {
                                let is_unit_iface = matches!(
                                    unit_iface.as_str(),
                                    "org.freedesktop.systemd1.Service"
                                        | "org.freedesktop.systemd1.Scope"
                                );
                                if is_unit_iface
                                    && changed.get("Result").and_then(DbusVal::as_str)
                                        == Some("oom-kill")
                                {
                                    let obj_path = hdr.path().map(|p| p.as_str()).unwrap_or("");
                                    let raw_unit = obj_path.rsplit('/').next().unwrap_or("");
                                    let unit = unescape_systemd_unit(raw_unit);
                                    let target = oom_target_label(&unit);
                                    emit(&format_oom_event_json(
                                        "systemd", &target, &unit, "oom-kill",
                                    ));
                                }
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    eprintln!("lumeshell-session: session D-Bus connection closed");
}

pub(crate) struct SystemBus {
    conn: Option<zbus::blocking::Connection>,
    inflight_timeouts: Arc<AtomicUsize>,
}

impl Drop for SystemBus {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            let _ = conn.close();
        }
    }
}

fn zbus_err_string(err: zbus::Error) -> String {
    match err {
        zbus::Error::MethodError(name, detail, _) => {
            detail.unwrap_or_else(|| name.to_string())
        }
        other => other.to_string(),
    }
}

pub(crate) fn zvariant_to_dbus_val(val: &zbus::zvariant::Value<'_>) -> DbusVal {
    use zbus::zvariant::{Signature, Value};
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
        Value::Str(s) => DbusVal::Str(s.to_string()),
        Value::ObjectPath(p) => DbusVal::Str(p.to_string()),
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
                if let DbusVal::Str(key) = zvariant_to_dbus_val(k) {
                    if !key.is_empty() {
                        map.insert(key, zvariant_to_dbus_val(v));
                    }
                }
            }
            DbusVal::Dict(map)
        }
        _ => DbusVal::Other,
    }
}

impl SystemBus {
    pub fn connect() -> Result<Self, String> {
        let conn = zbus::blocking::connection::Builder::system()
            .map_err(zbus_err_string)?
            .method_timeout(std::time::Duration::from_millis(10_000))
            .build()
            .map_err(zbus_err_string)?;
        Ok(Self {
            conn: Some(conn),
            inflight_timeouts: Arc::new(AtomicUsize::new(0)),
        })
    }

    #[cfg(test)]
    pub(crate) fn connect_address(addr: &str) -> Result<Self, String> {
        let conn = zbus::blocking::connection::Builder::address(addr)
            .map_err(zbus_err_string)?
            .method_timeout(std::time::Duration::from_millis(10_000))
            .build()
            .map_err(zbus_err_string)?;
        Ok(Self {
            conn: Some(conn),
            inflight_timeouts: Arc::new(AtomicUsize::new(0)),
        })
    }

    fn call_and_read<B: serde::ser::Serialize + zbus::zvariant::DynamicType + Send + 'static>(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        body: B,
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, String> {
        let conn = self
            .conn
            .as_ref()
            .ok_or_else(|| "D-Bus connection closed".to_string())?;
        let reply = call_method_with_deadline(
            conn,
            Some(&self.inflight_timeouts),
            dest,
            path,
            iface,
            method,
            body,
            timeout_ms,
        )?;
        let msg_body = reply.body();
        if msg_body.is_empty() {
            return Ok(None);
        }
        let parsed: zbus::zvariant::Structure<'_> =
            msg_body.deserialize().map_err(zbus_err_string)?;
        Ok(parsed.fields().first().map(zvariant_to_dbus_val))
    }

    pub fn call_no_args(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        timeout_ms: i32,
    ) -> Result<Option<DbusVal>, String> {
        self.call_and_read(dest, path, iface, method, (), timeout_ms)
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
        self.call_and_read(dest, path, iface, method, arg.to_string(), timeout_ms)
    }

    pub fn call_empty_vardict(
        &self,
        dest: &str,
        path: &str,
        iface: &str,
        method: &str,
        timeout_ms: i32,
    ) -> Result<(), String> {
        let empty: BTreeMap<String, OwnedValue> = BTreeMap::new();
        let _ = self.call_and_read(dest, path, iface, method, empty, timeout_ms)?;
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

    #[test]
    fn zvariant_conversion_maps_bytes_object_paths_and_dicts() {
        use super::{zvariant_to_dbus_val, DbusVal};
        use zbus::zvariant::{Array, Dict, ObjectPath, Signature, Value};

        let mut ssid = Array::new(&Signature::U8);
        for b in b"LumeWiFi" {
            ssid.append(Value::U8(*b)).unwrap();
        }
        assert_eq!(
            zvariant_to_dbus_val(&Value::Array(ssid)),
            DbusVal::Bytes(b"LumeWiFi".to_vec())
        );

        let mut props = Dict::new(&Signature::Str, &Signature::Variant);
        props
            .append(
                Value::from("Device"),
                Value::Value(Box::new(Value::ObjectPath(
                    ObjectPath::try_from("/org/freedesktop/NetworkManager/Devices/1").unwrap(),
                ))),
            )
            .unwrap();
        let dict = zvariant_to_dbus_val(&Value::Dict(props));
        assert_eq!(
            dict.as_dict()
                .and_then(|m| m.get("Device"))
                .and_then(DbusVal::as_str),
            Some("/org/freedesktop/NetworkManager/Devices/1")
        );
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
            let mut reader = BufReader::new(stdout);
            reader.read_line(&mut line).ok()?;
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

    struct TestActions {
        events: std::sync::Mutex<Vec<&'static str>>,
    }

    impl crate::compositor::Actions for TestActions {
        fn dpms(&self, _on: bool) {
            self.events.lock().unwrap().push("dpms");
        }
        fn lock_and_wait_for_sleep(&self) {
            self.events.lock().unwrap().push("lock_sleep");
        }
        fn pause_media_and_lock(&self) {
            self.events.lock().unwrap().push("pause_lock");
        }
        fn suspend(&self) {
            self.events.lock().unwrap().push("suspend");
        }
        fn query_monitors(&self) -> Vec<String> {
            Vec::new()
        }
        fn set_animations(&self, _enabled: bool) {}
        fn set_monitor_disabled(&self, _output: &str, _disabled: bool) {}
        fn set_monitor_position(&self, _output: &str, _position: &str) {}
    }

    #[test]
    fn dbus_daemon_network_queries_and_per_call_timeout() {
        use super::{DbusVal, SystemBus};
        use std::collections::{BTreeMap, HashMap};
        use std::sync::{Arc, Mutex};
        use std::thread;
        use std::time::{Duration, Instant};
        use zbus::blocking::connection::Builder;
        use zbus::blocking::MessageIterator;
        use zbus::message::Type as MsgType;
        use zbus::zvariant::{Array, ObjectPath, OwnedObjectPath, OwnedValue, Signature, Value};

        let Some(bus) = TempDbusDaemon::start() else {
            panic!("dbus-daemon must be installed to run D-Bus wire integration tests");
        };
        let addr = bus.address.clone();
        let server_conn = Builder::address(addr.as_str()).unwrap().build().unwrap();
        server_conn
            .request_name("org.freedesktop.NetworkManager")
            .unwrap();

        let scan_called = Arc::new(Mutex::new(false));
        let scan_flag = Arc::clone(&scan_called);
        let srv_handle = thread::spawn(move || {
            for msg_res in MessageIterator::from(&server_conn) {
                let Ok(msg) = msg_res else { break };
                let hdr = msg.header();
                if hdr.message_type() != MsgType::MethodCall {
                    continue;
                }
                let iface = hdr.interface().map(|i| i.as_str());
                let member = hdr.member().map(|m| m.as_str());
                match (iface, member) {
                    (Some("org.freedesktop.DBus.ObjectManager"), Some("GetManagedObjects")) => {
                        let mut ssid = Array::new(&Signature::U8);
                        for b in b"StudioNet" {
                            ssid.append(Value::U8(*b)).unwrap();
                        }
                        let mut ap_props: BTreeMap<String, OwnedValue> = BTreeMap::new();
                        ap_props.insert("Ssid".into(), Value::Array(ssid).try_into().unwrap());
                        ap_props.insert("Strength".into(), OwnedValue::from(88u8));

                        let mut ap_ifaces: BTreeMap<String, BTreeMap<String, OwnedValue>> =
                            BTreeMap::new();
                        ap_ifaces.insert(
                            "org.freedesktop.NetworkManager.AccessPoint".into(),
                            ap_props,
                        );

                        let mut nm_props: BTreeMap<String, OwnedValue> = BTreeMap::new();
                        nm_props.insert("WirelessEnabled".into(), OwnedValue::from(true));
                        let mut nm_ifaces: BTreeMap<String, BTreeMap<String, OwnedValue>> =
                            BTreeMap::new();
                        nm_ifaces.insert("org.freedesktop.NetworkManager".into(), nm_props);

                        let mut objects: HashMap<
                            OwnedObjectPath,
                            BTreeMap<String, BTreeMap<String, OwnedValue>>,
                        > = HashMap::new();
                        objects.insert(
                            ObjectPath::try_from("/org/freedesktop/NetworkManager")
                                .unwrap()
                                .into(),
                            nm_ifaces,
                        );
                        objects.insert(
                            ObjectPath::try_from("/org/freedesktop/NetworkManager/AccessPoint/1")
                                .unwrap()
                                .into(),
                            ap_ifaces,
                        );
                        let _ = server_conn.reply(&hdr, &objects);
                    }
                    (Some("org.freedesktop.NetworkManager"), Some("CheckConnectivity")) => {
                        let _ = server_conn.reply(&hdr, &4u32);
                    }
                    (
                        Some("org.freedesktop.NetworkManager.Device.Wireless"),
                        Some("RequestScan"),
                    ) => {
                        *scan_flag.lock().unwrap() = true;
                        let _ = server_conn.reply(&hdr, &());
                    }
                    (Some("org.freedesktop.NetworkManager"), Some("SlowMethod")) => {
                        let sc = server_conn.clone();
                        let msg_owned = msg.clone();
                        thread::spawn(move || {
                            thread::sleep(Duration::from_millis(350));
                            let _ = sc.reply(&msg_owned.header(), &0u32);
                        });
                    }
                    (Some("org.freedesktop.DBus.Properties"), Some("GetAll")) => {
                        let mut d: BTreeMap<String, OwnedValue> = BTreeMap::new();
                        d.insert(
                            "HwAddress".into(),
                            Value::from("AA:BB:CC:11:22:33").try_into().unwrap(),
                        );
                        let _ = server_conn.reply(&hdr, &d);
                    }
                    _ => {}
                }
            }
        });

        let sb = SystemBus::connect_address(&addr).unwrap();
        let objects = sb
            .get_managed_objects(
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                2_000,
            )
            .unwrap();
        let ap_ssid = objects
            .get("/org/freedesktop/NetworkManager/AccessPoint/1")
            .and_then(DbusVal::as_dict)
            .and_then(|m| m.get("org.freedesktop.NetworkManager.AccessPoint"))
            .and_then(DbusVal::as_dict)
            .and_then(|m| m.get("Ssid"))
            .and_then(DbusVal::as_bytes);
        assert_eq!(ap_ssid, Some(b"StudioNet".as_slice()));

        let conn_state = sb
            .call_no_args(
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
                "CheckConnectivity",
                1_500,
            )
            .unwrap();
        assert_eq!(conn_state.as_ref().and_then(DbusVal::as_u32), Some(4));

        sb.call_empty_vardict(
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager/Devices/0",
            "org.freedesktop.NetworkManager.Device.Wireless",
            "RequestScan",
            1_500,
        )
        .unwrap();
        assert!(*scan_called.lock().unwrap());

        let t0 = Instant::now();
        let timeout_err = sb
            .call_no_args(
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
                "SlowMethod",
                60,
            )
            .unwrap_err();
        assert!(
            timeout_err.contains("timed out"),
            "unexpected timeout error: {timeout_err}"
        );
        assert!(
            t0.elapsed() < Duration::from_millis(250),
            "per-call timeout elapsed too slowly: {:?}",
            t0.elapsed()
        );

        drop(sb);
        drop(bus);
        let _ = srv_handle.join();
    }

    #[test]
    fn dbus_daemon_logind_and_screensaver_loops() {
        use super::{run_screensaver_with_conn, run_system_bus_with_conn};
        use std::os::fd::AsFd;
        use std::os::unix::net::UnixStream;
        use std::sync::{Arc, Mutex};
        use std::thread;
        use std::time::{Duration, Instant};
        use zbus::blocking::connection::Builder;
        use zbus::blocking::MessageIterator;
        use zbus::message::Type as MsgType;
        use zbus::zvariant::{Fd, OwnedValue, Value};

        let Some(bus) = TempDbusDaemon::start() else {
            panic!("dbus-daemon must be installed to run D-Bus wire integration tests");
        };
        let addr = bus.address.clone();

        // Mock login1 + systemd1 provider on the temporary bus.
        let mock_conn = Builder::address(addr.as_str()).unwrap().build().unwrap();
        mock_conn.request_name("org.freedesktop.login1").unwrap();
        mock_conn.request_name("org.freedesktop.systemd1").unwrap();
        let inhibit_calls = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let inhibit_log = Arc::clone(&inhibit_calls);
        let _kept_fds = Arc::new(Mutex::new(Vec::<UnixStream>::new()));
        let fds_keep = Arc::clone(&_kept_fds);
        let srv_conn = mock_conn.clone();
        let srv_handle = thread::spawn(move || {
            for msg_res in MessageIterator::from(&srv_conn) {
                let Ok(msg) = msg_res else { break };
                let hdr = msg.header();
                if hdr.message_type() != MsgType::MethodCall {
                    continue;
                }
                match (
                    hdr.interface().map(|i| i.as_str()),
                    hdr.member().map(|m| m.as_str()),
                ) {
                    (Some("org.freedesktop.login1.Manager"), Some("Inhibit")) => {
                        if let Ok((what, _who, _why, mode)) =
                            msg.body().deserialize::<(String, String, String, String)>()
                        {
                            inhibit_log.lock().unwrap().push((what, mode));
                        }
                        let (a, b) = UnixStream::pair().unwrap();
                        let fd = Fd::Borrowed(a.as_fd());
                        let _ = srv_conn.reply(&hdr, &fd);
                        fds_keep.lock().unwrap().push(b);
                    }
                    (Some("org.freedesktop.systemd1.Manager"), Some("Subscribe")) => {
                        let _ = srv_conn.reply(&hdr, &());
                    }
                    _ => {}
                }
            }
        });

        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let actions = Arc::new(TestActions {
            events: Mutex::new(Vec::new()),
        });

        let sys_conn = Builder::address(addr.as_str())
            .unwrap()
            .method_timeout(Duration::from_millis(5_000))
            .build()
            .unwrap();
        let sys_emit_buf = Arc::clone(&events);
        let sys_emit: super::EventEmitter = Arc::new(move |line| {
            sys_emit_buf.lock().unwrap().push(line.to_string());
        });
        let sys_actions = Arc::clone(&actions);
        let sys_thread = thread::spawn(move || {
            run_system_bus_with_conn(sys_conn, sys_actions, sys_emit);
        });

        let ss_conn = Builder::address(addr.as_str())
            .unwrap()
            .method_timeout(Duration::from_millis(5_000))
            .build()
            .unwrap();
        let ss_emit_buf = Arc::clone(&events);
        let ss_emit: super::EventEmitter = Arc::new(move |line| {
            ss_emit_buf.lock().unwrap().push(line.to_string());
        });
        let ss_thread = thread::spawn(move || {
            run_screensaver_with_conn(ss_conn, ss_emit);
        });

        let wait_until = |pred: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if pred() {
                    return true;
                }
                thread::sleep(Duration::from_millis(20));
            }
            false
        };

        assert!(
            wait_until(&|| {
                let calls = inhibit_calls.lock().unwrap();
                calls.iter().any(|(w, _)| w == "handle-lid-switch")
                    && calls.iter().any(|(w, _)| w == "sleep")
            }),
            "login1 inhibitors were not acquired"
        );

        let driver = Builder::address(addr.as_str()).unwrap().build().unwrap();
        assert!(
            wait_until(&|| driver
                .call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    "/org/freedesktop/ScreenSaver",
                    Some("org.freedesktop.ScreenSaver"),
                    "SimulateUserActivity",
                    &(),
                )
                .is_ok()),
            "ScreenSaver service never registered"
        );

        // Separate client tests NameOwnerChanged automatic cookie cleanup on disconnect.
        let client = Builder::address(addr.as_str()).unwrap().build().unwrap();
        let cookie: u32 = client
            .call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/org/freedesktop/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "Inhibit",
                &("firefox", "playing video"),
            )
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        assert!(cookie >= 1);
        assert!(wait_until(&|| events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e == r#"{"type":"screensaver_inhibit","active":true,"count":1}"#)));

        drop(client);
        assert!(wait_until(&|| events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e == r#"{"type":"screensaver_inhibit","active":false,"count":0}"#)));

        // systemd unit OOM signal + logind PrepareForSleep / Session.Lock / oom1 / earlyoom.
        let changed: std::collections::BTreeMap<&str, OwnedValue> =
            [("Result", Value::from("oom-kill").try_into().unwrap())]
                .into_iter()
                .collect();
        mock_conn
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/systemd1/unit/app_2dzen_2dbrowser_2d1234_2escope",
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(
                    "org.freedesktop.systemd1.Scope",
                    changed,
                    Vec::<String>::new(),
                ),
            )
            .unwrap();

        mock_conn
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "PrepareForSleep",
                &true,
            )
            .unwrap();
        mock_conn
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "PrepareForSleep",
                &false,
            )
            .unwrap();
        mock_conn
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/login1/session/self",
                "org.freedesktop.login1.Session",
                "Lock",
                &(),
            )
            .unwrap();
        mock_conn
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/oom1",
                "org.freedesktop.oom1.Manager",
                "Killed",
                &("/user.slice/app-firefox-99.scope", "memory-high"),
            )
            .unwrap();

        assert!(wait_until(&|| {
            let log = events.lock().unwrap();
            log.iter().any(|e| e.contains(r#""type":"user_activity""#))
                && log.iter().any(|e| e.contains(r#""target":"Zen-browser""#))
                && log.iter().any(|e| e == r#"{"type":"sleep","preparing":true}"#)
                && log.iter().any(|e| e == r#"{"type":"sleep","preparing":false}"#)
                && log.iter().any(|e| e == r#"{"type":"session_lock"}"#)
                && log.iter().any(|e| e.contains(r#""source":"systemd-oomd""#))
        }));
        assert!(actions.events.lock().unwrap().contains(&"lock_sleep"));
        assert!(actions.events.lock().unwrap().contains(&"pause_lock"));
        assert!(actions.events.lock().unwrap().contains(&"dpms"));

        drop(driver);
        drop(mock_conn);
        drop(bus);
        let _ = sys_thread.join();
        let _ = ss_thread.join();
        let _ = srv_handle.join();
    }
}



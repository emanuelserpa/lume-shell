use crate::bluetooth_discovery::map_core_error;
use crate::sysfs;
use lume_bluetooth_core::{
    AgentConfig, AgentReply, BluetoothCore, BluezTransport, CoreSnapshot, ErrorCode, ZbusTransport,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "lume-shell-bluetooth";
const LEASE_MS: u64 = 30_000;
const RENEW_EVERY: Duration = Duration::from_secs(10);
const MAX_COMMAND_BYTES: usize = 8192;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ServiceCommand {
    Power { enabled: bool },
    Discoverable { enabled: bool },
    SelectAdapter { path: String },
    Scan { enabled: bool },
    Connect { path: String },
    Disconnect { path: String },
    Pair { path: String },
    CancelPair { path: String },
    Trust { path: String, trusted: bool },
    Rename { path: String, alias: String },
    Remove { path: String },
    AuthReply { request_id: u64, reply: AgentReply },
    Refresh,
}

impl ServiceCommand {
    pub fn action_name(&self) -> &'static str {
        match self {
            Self::Power { .. } => "power",
            Self::Discoverable { .. } => "discoverable",
            Self::SelectAdapter { .. } => "select_adapter",
            Self::Scan { .. } => "scan",
            Self::Connect { .. } => "connect",
            Self::Disconnect { .. } => "disconnect",
            Self::Pair { .. } => "pair",
            Self::CancelPair { .. } => "cancel_pair",
            Self::Trust { .. } => "trust",
            Self::Rename { .. } => "rename",
            Self::Remove { .. } => "remove",
            Self::AuthReply { .. } => "auth_reply",
            Self::Refresh => "refresh",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEnvelope {
    pub id: Option<u64>,
    pub cmd: ServiceCommand,
}

#[derive(Debug, Deserialize)]
struct CommandEnvelope {
    #[serde(default)]
    id: Option<u64>,
    #[serde(flatten)]
    cmd: ServiceCommand,
}

enum StdinMsg {
    Command(ParsedEnvelope),
    Invalid(String),
    Closed,
}

fn contains_sensitive_auth_field(raw: &str) -> bool {
    raw.contains("auth_reply") || raw.contains("pin_code") || raw.contains("passkey")
}

pub fn parse_command_line(line: &str) -> Result<ParsedEnvelope, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err("Comando vazio.".to_string());
    }
    if trimmed.len() > MAX_COMMAND_BYTES {
        return Err("Comando excede o tamanho permitido.".to_string());
    }
    let env = serde_json::from_str::<CommandEnvelope>(trimmed).map_err(|err| {
        if contains_sensitive_auth_field(trimmed) {
            "Resposta de autenticação inválida.".to_string()
        } else {
            format!("Comando inválido: {err}")
        }
    })?;
    Ok(ParsedEnvelope {
        id: env.id,
        cmd: env.cmd,
    })
}

fn emit_json(out: &mut impl Write, payload: &serde_json::Value) {
    if let Ok(line) = serde_json::to_string(payload) {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

fn snapshot_for_emit(snapshot: &CoreSnapshot, session_locked: bool) -> CoreSnapshot {
    if !session_locked || snapshot.active_prompt.is_none() {
        return snapshot.clone();
    }
    let mut redacted = snapshot.clone();
    redacted.active_prompt = None;
    redacted
}

fn emit_snapshot_if_changed(
    out: &mut impl Write,
    snapshot: &CoreSnapshot,
    session_locked: bool,
    last_json: &mut String,
) {
    let effective = snapshot_for_emit(snapshot, session_locked);
    let serialized = effective.to_json();
    if serialized == *last_json {
        return;
    }
    *last_json = serialized;
    if let Ok(data) = serde_json::from_str::<serde_json::Value>(&last_json) {
        emit_json(out, &json!({ "type": "snapshot", "data": data }));
    }
}

fn validate_auth_reply(reply: &AgentReply) -> Result<(), &'static str> {
    match reply {
        AgentReply::PinCode(pin) => {
            if pin.is_empty() || pin.len() > 16 || pin.chars().any(|c| c.is_control()) {
                return Err("PIN inválido: informe de 1 a 16 caracteres sem controle.");
            }
            Ok(())
        }
        AgentReply::Passkey(key) => {
            if *key > 999_999 {
                return Err("Passkey inválida: informe um valor entre 000000 e 999999.");
            }
            Ok(())
        }
        AgentReply::Accept | AgentReply::Reject | AgentReply::Cancel => Ok(()),
    }
}

pub fn cancel_prompt_if_locked<T: BluezTransport>(
    core: &mut BluetoothCore<T>,
    session_locked: bool,
    now: u64,
) -> bool {
    if !session_locked {
        return false;
    }
    let Some(prompt) = core.snapshot().active_prompt else {
        return false;
    };
    let _ = core.submit_agent_reply(prompt.request_id, AgentReply::Cancel, now);
    true
}

pub fn renew_scan_if_needed<T: BluezTransport>(
    core: &mut BluetoothCore<T>,
    scan_requested: &mut bool,
    renewed_at: &mut Option<Instant>,
    now: u64,
) -> Result<(), (String, Option<String>)> {
    let powered = core
        .snapshot()
        .active_adapter()
        .map(|a| a.powered)
        .unwrap_or(false);
    if !*scan_requested {
        return Ok(());
    }
    if !powered {
        *scan_requested = false;
        *renewed_at = None;
        return Ok(());
    }
    let due = renewed_at
        .map(|t| t.elapsed() >= RENEW_EVERY)
        .unwrap_or(true);
    if !due {
        return Ok(());
    }
    match core.start_discovery(CLIENT_ID, None, now, Some(LEASE_MS)) {
        Ok(()) => {
            *renewed_at = Some(Instant::now());
            Ok(())
        }
        Err(err) => {
            *scan_requested = false;
            *renewed_at = None;
            Err((
                map_core_error("scan", &err).to_string(),
                err.target_path,
            ))
        }
    }
}

pub fn dispatch_command<T: BluezTransport>(
    core: &mut BluetoothCore<T>,
    cmd: ServiceCommand,
    scan_requested: &mut bool,
    renewed_at: &mut Option<Instant>,
    session_locked: bool,
    now: u64,
) -> Result<(), (String, Option<String>)> {
    let map_err = |action: &str, err: lume_bluetooth_core::CoreError| -> (String, Option<String>) {
        (
            map_core_error(action, &err).to_string(),
            err.target_path,
        )
    };

    match cmd {
        ServiceCommand::Power { enabled } => {
            if !enabled {
                *scan_requested = false;
                *renewed_at = None;
                let _ = core.stop_discovery(CLIENT_ID, now);
            }
            core.set_powered(None, enabled, now)
                .map(|_| ())
                .map_err(|err| map_err("power", err))
        }
        ServiceCommand::Discoverable { enabled } => core
            .set_discoverable(None, enabled, now)
            .map(|_| ())
            .map_err(|err| map_err("discoverable", err)),
        ServiceCommand::SelectAdapter { path } => {
            let resume_scan = *scan_requested;
            if resume_scan {
                let _ = core.stop_discovery(CLIENT_ID, now);
                *renewed_at = None;
            }
            core.select_adapter(&path).map_err(|code| {
                *scan_requested = false;
                let msg = match code {
                    ErrorCode::BluezUnavailable => "Serviço Bluetooth indisponível.",
                    ErrorCode::NoAdapter => "Nenhum controlador Bluetooth disponível.",
                    _ => "Falha ao selecionar adaptador.",
                };
                (msg.to_string(), Some(path.clone()))
            })?;
            if resume_scan {
                let powered = core
                    .snapshot()
                    .active_adapter()
                    .map(|a| a.powered)
                    .unwrap_or(false);
                if powered {
                    if let Err(err) = core.start_discovery(CLIENT_ID, None, now, Some(LEASE_MS)) {
                        *scan_requested = false;
                        return Err(map_err("scan", err));
                    }
                    *renewed_at = Some(Instant::now());
                } else {
                    *scan_requested = false;
                }
            }
            Ok(())
        }
        ServiceCommand::Scan { enabled } => {
            if enabled {
                match core.start_discovery(CLIENT_ID, None, now, Some(LEASE_MS)) {
                    Ok(()) => {
                        *scan_requested = true;
                        *renewed_at = Some(Instant::now());
                        Ok(())
                    }
                    Err(err) => {
                        *scan_requested = false;
                        *renewed_at = None;
                        Err(map_err("scan", err))
                    }
                }
            } else {
                *scan_requested = false;
                *renewed_at = None;
                core.stop_discovery(CLIENT_ID, now)
                    .map_err(|err| map_err("scan", err))
            }
        }
        ServiceCommand::Connect { path } => core
            .connect_device(&path, now)
            .map(|_| ())
            .map_err(|err| map_err("connect", err)),
        ServiceCommand::Disconnect { path } => core
            .disconnect_device(&path, now)
            .map(|_| ())
            .map_err(|err| map_err("disconnect", err)),
        ServiceCommand::Pair { path } => {
            if session_locked {
                return Err((
                    "Desbloqueie a sessão para parear dispositivos.".to_string(),
                    Some(path),
                ));
            }
            core.pair_device(&path, CLIENT_ID, now)
                .map(|_| ())
                .map_err(|err| map_err("pair", err))
        }
        ServiceCommand::CancelPair { path } => core
            .cancel_pairing(&path, now)
            .map(|_| ())
            .map_err(|err| map_err("pair", err)),
        ServiceCommand::Trust { path, trusted } => core
            .set_trusted(&path, trusted, now)
            .map(|_| ())
            .map_err(|err| map_err("trust", err)),
        ServiceCommand::Rename { path, alias } => core
            .rename_device(&path, &alias, now)
            .map(|_| ())
            .map_err(|err| map_err("rename", err)),
        ServiceCommand::Remove { path } => core
            .remove_device(&path, now)
            .map(|_| ())
            .map_err(|err| map_err("remove", err)),
        ServiceCommand::AuthReply { request_id, reply } => {
            if let Err(msg) = validate_auth_reply(&reply) {
                return Err((msg.to_string(), None));
            }
            if session_locked && matches!(reply, AgentReply::Accept | AgentReply::PinCode(_) | AgentReply::Passkey(_)) {
                let _ = core.submit_agent_reply(request_id, AgentReply::Cancel, now);
                return Err((
                    "Autenticação cancelada enquanto a sessão está bloqueada.".to_string(),
                    None,
                ));
            }
            core.submit_agent_reply(request_id, reply, now)
                .map_err(|err| {
                    let msg = if err.code == ErrorCode::InvalidInput {
                        err.detail
                    } else {
                        map_core_error("pair", &err).to_string()
                    };
                    (msg, err.target_path)
                })
        }
        ServiceCommand::Refresh => core
            .sync_from_bluez(now)
            .map_err(|err| map_err("refresh", err)),
    }
}

fn new_core() -> Result<BluetoothCore<ZbusTransport>, String> {
    let transport = ZbusTransport::connect().map_err(|err| err.message)?;
    let mut core = BluetoothCore::new(transport, AgentConfig::default());
    core.register_client(CLIENT_ID);
    let _ = core.init(now_ms());
    Ok(core)
}

fn spawn_stdin_reader() -> Receiver<StdinMsg> {
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("lume-bt-stdin".to_string())
        .spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                let Ok(line) = line else {
                    break;
                };
                if line.trim().is_empty() {
                    continue;
                }
                let msg = match parse_command_line(&line) {
                    Ok(env) => StdinMsg::Command(env),
                    Err(err) => StdinMsg::Invalid(err),
                };
                if tx.send(msg).is_err() {
                    break;
                }
            }
            let _ = tx.send(StdinMsg::Closed);
        });
    rx
}

fn unavailable_snapshot() -> CoreSnapshot {
    CoreSnapshot {
        version: lume_bluetooth_core::VERSION,
        bluez_available: false,
        active_adapter_path: None,
        adapters: Vec::new(),
        devices: Vec::new(),
        pending_ops: Vec::new(),
        active_prompt: None,
        scan_active: false,
        scan_owned_by_lume: false,
        scan_expires_at_ms: None,
        agent_registered: false,
        errors: Vec::new(),
    }
}

pub fn run() -> io::Result<()> {
    // Exit automatically if the parent lume-shell process terminates or restarts.
    unsafe {
        libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGTERM as libc::c_ulong,
            0usize,
            0usize,
            0usize,
        );
    }

    let rx = spawn_stdin_reader();
    let mut out = io::stdout();
    let mut last_json = String::new();
    let mut scan_requested = false;
    let mut renewed_at: Option<Instant> = None;

    'outer: loop {
        let mut core = match new_core() {
            Ok(core) => core,
            Err(_) => {
                scan_requested = false;
                renewed_at = None;
                emit_snapshot_if_changed(&mut out, &unavailable_snapshot(), false, &mut last_json);
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    match rx.recv_timeout(Duration::from_millis(120)) {
                        Ok(StdinMsg::Closed) => break 'outer,
                        Ok(StdinMsg::Command(env)) => {
                            emit_json(
                                &mut out,
                                &json!({
                                    "type": "error",
                                    "id": env.id,
                                    "action": env.cmd.action_name(),
                                    "error": "Bluetooth não está pronto.",
                                    "target_path": null
                                }),
                            );
                        }
                        Ok(StdinMsg::Invalid(err)) => {
                            emit_json(
                                &mut out,
                                &json!({
                                    "type": "error",
                                    "id": null,
                                    "action": "",
                                    "error": err,
                                    "target_path": null
                                }),
                            );
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break 'outer,
                    }
                }
                continue;
            }
        };

        let locked = sysfs::is_lume_lock_ready();
        cancel_prompt_if_locked(&mut core, locked, now_ms());
        emit_snapshot_if_changed(&mut out, &core.snapshot(), locked, &mut last_json);

        loop {
            let locked = sysfs::is_lume_lock_ready();
            loop {
                match rx.try_recv() {
                    Ok(StdinMsg::Closed) => {
                        if scan_requested {
                            let _ = core.stop_discovery(CLIENT_ID, now_ms());
                        }
                        core.unregister_client(CLIENT_ID, now_ms());
                        break 'outer;
                    }
                    Ok(StdinMsg::Invalid(err)) => {
                        emit_json(
                            &mut out,
                            &json!({
                                "type": "error",
                                "id": null,
                                "action": "",
                                "error": err,
                                "target_path": null
                            }),
                        );
                    }
                    Ok(StdinMsg::Command(env)) => {
                        let action = env.cmd.action_name();
                        match dispatch_command(
                            &mut core,
                            env.cmd,
                            &mut scan_requested,
                            &mut renewed_at,
                            locked,
                            now_ms(),
                        ) {
                            Ok(()) => {
                                if let Some(id) = env.id {
                                    emit_json(
                                        &mut out,
                                        &json!({ "type": "ack", "id": id, "action": action }),
                                    );
                                }
                            }
                            Err((msg, target_path)) => {
                                emit_json(
                                    &mut out,
                                    &json!({
                                        "type": "error",
                                        "id": env.id,
                                        "action": action,
                                        "error": msg,
                                        "target_path": target_path
                                    }),
                                );
                            }
                        }
                        emit_snapshot_if_changed(&mut out, &core.snapshot(), locked, &mut last_json);
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if scan_requested {
                            let _ = core.stop_discovery(CLIENT_ID, now_ms());
                        }
                        core.unregister_client(CLIENT_ID, now_ms());
                        break 'outer;
                    }
                }
            }

            if let Err((msg, target_path)) =
                renew_scan_if_needed(&mut core, &mut scan_requested, &mut renewed_at, now_ms())
            {
                emit_json(
                    &mut out,
                    &json!({
                        "type": "error",
                        "id": null,
                        "action": "scan",
                        "error": msg,
                        "target_path": target_path
                    }),
                );
            }

            match core.poll_and_process(120, now_ms()) {
                Ok(_) => {
                    let locked_now = sysfs::is_lume_lock_ready();
                    cancel_prompt_if_locked(&mut core, locked_now, now_ms());
                    emit_snapshot_if_changed(&mut out, &core.snapshot(), locked_now, &mut last_json);
                }
                Err(_) => {
                    scan_requested = false;
                    renewed_at = None;
                    emit_snapshot_if_changed(&mut out, &unavailable_snapshot(), false, &mut last_json);
                    thread::sleep(Duration::from_millis(500));
                    continue 'outer;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_bluetooth_core::{
        AgentMethodReply, AuthRequestKind, BusEvent, DbusArg, DbusVal, ManagedObjects,
        TransportError,
    };
    use std::collections::BTreeMap;

    struct FakeTransport {
        objects: ManagedObjects,
        calls: Vec<(String, String, String, Vec<DbusArg>)>,
        prop_sets: Vec<(String, String, String, DbusArg)>,
        events: Vec<BusEvent>,
        agent_replies: Vec<(u64, Result<AgentMethodReply, ErrorCode>)>,
        fail_next_call: Option<TransportError>,
    }

    impl FakeTransport {
        fn with_adapter_and_device() -> Self {
            Self::with_adapters(false)
        }

        fn with_adapters(two_adapters: bool) -> Self {
            let mut adapter = BTreeMap::new();
            adapter.insert("Address".into(), DbusVal::Str("11:22:33:44:55:66".into()));
            adapter.insert("Alias".into(), DbusVal::Str("Laptop".into()));
            adapter.insert("Powered".into(), DbusVal::Bool(true));
            adapter.insert("Discoverable".into(), DbusVal::Bool(false));
            adapter.insert("Pairable".into(), DbusVal::Bool(true));

            let mut dev = BTreeMap::new();
            dev.insert("Adapter".into(), DbusVal::ObjectPath("/org/bluez/hci0".into()));
            dev.insert("Address".into(), DbusVal::Str("AA:BB:CC:DD:EE:01".into()));
            dev.insert("Alias".into(), DbusVal::Str("Phones".into()));
            dev.insert("Connected".into(), DbusVal::Bool(false));
            dev.insert("Paired".into(), DbusVal::Bool(true));
            dev.insert("Trusted".into(), DbusVal::Bool(false));

            let mut objects = BTreeMap::new();
            let mut adapter_ifaces = BTreeMap::new();
            adapter_ifaces.insert("org.bluez.Adapter1".into(), adapter);
            objects.insert("/org/bluez/hci0".into(), adapter_ifaces);

            if two_adapters {
                let mut adapter2 = BTreeMap::new();
                adapter2.insert("Address".into(), DbusVal::Str("11:22:33:44:55:77".into()));
                adapter2.insert("Alias".into(), DbusVal::Str("USB Dongle".into()));
                adapter2.insert("Powered".into(), DbusVal::Bool(true));
                adapter2.insert("Discoverable".into(), DbusVal::Bool(false));
                adapter2.insert("Pairable".into(), DbusVal::Bool(true));
                let mut a2_ifaces = BTreeMap::new();
                a2_ifaces.insert("org.bluez.Adapter1".into(), adapter2);
                objects.insert("/org/bluez/hci1".into(), a2_ifaces);
            }

            let mut dev_ifaces = BTreeMap::new();
            dev_ifaces.insert("org.bluez.Device1".into(), dev);
            objects.insert("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(), dev_ifaces);

            Self {
                objects,
                calls: Vec::new(),
                prop_sets: Vec::new(),
                events: Vec::new(),
                agent_replies: Vec::new(),
                fail_next_call: None,
            }
        }
    }

    impl BluezTransport for FakeTransport {
        fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError> {
            Ok(self.objects.clone())
        }
        fn call_method(
            &mut self,
            object_path: &str,
            interface: &str,
            method: &str,
            args: &[DbusArg],
            _timeout_ms: i32,
        ) -> Result<(), TransportError> {
            self.calls.push((
                object_path.to_string(),
                interface.to_string(),
                method.to_string(),
                args.to_vec(),
            ));
            if let Some(err) = self.fail_next_call.take() {
                return Err(err);
            }
            Ok(())
        }
        fn set_property(
            &mut self,
            object_path: &str,
            interface: &str,
            property: &str,
            value: DbusArg,
            _timeout_ms: i32,
        ) -> Result<(), TransportError> {
            self.prop_sets.push((
                object_path.to_string(),
                interface.to_string(),
                property.to_string(),
                value,
            ));
            Ok(())
        }
        fn register_agent(&mut self, _p: &str, _c: &str) -> Result<(), TransportError> {
            Ok(())
        }
        fn unregister_agent(&mut self, _p: &str) -> Result<(), TransportError> {
            Ok(())
        }
        fn request_default_agent(&mut self, _p: &str) -> Result<(), TransportError> {
            Ok(())
        }
        fn poll_events(&mut self, _wait_ms: i32) -> Result<Vec<BusEvent>, TransportError> {
            Ok(std::mem::take(&mut self.events))
        }
        fn reply_agent_call(
            &mut self,
            id: u64,
            r: Result<AgentMethodReply, ErrorCode>,
        ) -> Result<(), TransportError> {
            self.agent_replies.push((id, r));
            Ok(())
        }
    }

    #[test]
    fn parses_envelopes_and_redacts_invalid_auth_errors() {
        let env = parse_command_line(r#"{"id":42,"cmd":"power","enabled":false}"#).unwrap();
        assert_eq!(env.id, Some(42));
        assert_eq!(env.cmd, ServiceCommand::Power { enabled: false });

        let env2 = parse_command_line(
            r#"{"cmd":"auth_reply","request_id":7,"reply":{"action":"pin_code","value":"0042"}}"#,
        )
        .unwrap();
        assert_eq!(env2.id, None);
        assert_eq!(
            env2.cmd,
            ServiceCommand::AuthReply {
                request_id: 7,
                reply: AgentReply::PinCode("0042".into()),
            }
        );

        let auth_err = parse_command_line(
            r#"{"cmd":"auth_reply","request_id":7,"reply":{"action":"passkey","value":"987654-bad"}}"#,
        )
        .unwrap_err();
        assert!(!auth_err.contains("987654"));
        assert!(parse_command_line("").is_err());
        assert!(parse_command_line(r#"{"cmd":"unknown"}"#).is_err());
    }

    #[test]
    fn validates_pin_and_passkey_strictly_preserving_leading_zeros() {
        assert!(validate_auth_reply(&AgentReply::PinCode("0042".into())).is_ok());
        assert!(validate_auth_reply(&AgentReply::PinCode("".into())).is_err());
        assert!(validate_auth_reply(&AgentReply::PinCode("12345678901234567".into())).is_err());
        assert!(validate_auth_reply(&AgentReply::PinCode("12\n34".into())).is_err());
        assert!(validate_auth_reply(&AgentReply::Passkey(0)).is_ok());
        assert!(validate_auth_reply(&AgentReply::Passkey(999_999)).is_ok());
        assert!(validate_auth_reply(&AgentReply::Passkey(1_000_000)).is_err());
    }

    #[test]
    fn dispatch_executes_rename_trust_scan_and_power_safely() {
        let mut core = BluetoothCore::new(
            FakeTransport::with_adapter_and_device(),
            AgentConfig {
                register_on_demand: false,
                request_default_agent: false,
                capability: "KeyboardDisplay".into(),
            },
        );
        core.register_client(CLIENT_ID);
        core.init(1000).unwrap();

        let mut scan_requested = false;
        let mut renewed_at = None;
        let dev = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".to_string();

        dispatch_command(
            &mut core,
            ServiceCommand::Rename {
                path: dev.clone(),
                alias: "Studio Phones".into(),
            },
            &mut scan_requested,
            &mut renewed_at,
            false,
            1010,
        )
        .unwrap();
        let mut changed = BTreeMap::new();
        changed.insert("Alias".into(), DbusVal::Str("Studio Phones".into()));
        core.transport_mut().events.push(BusEvent::PropertiesChanged {
            object_path: dev.clone(),
            interface: "org.bluez.Device1".into(),
            changed,
            invalidated: Vec::new(),
        });
        core.poll_and_process(0, 1015).unwrap();
        dispatch_command(
            &mut core,
            ServiceCommand::Trust {
                path: dev,
                trusted: true,
            },
            &mut scan_requested,
            &mut renewed_at,
            false,
            1020,
        )
        .unwrap();
        dispatch_command(
            &mut core,
            ServiceCommand::Scan { enabled: true },
            &mut scan_requested,
            &mut renewed_at,
            false,
            1030,
        )
        .unwrap();
        assert!(scan_requested);
        assert!(renewed_at.is_some());

        dispatch_command(
            &mut core,
            ServiceCommand::Power { enabled: false },
            &mut scan_requested,
            &mut renewed_at,
            false,
            1040,
        )
        .unwrap();
        assert!(!scan_requested);
        assert!(renewed_at.is_none());

        assert_eq!(core.transport().prop_sets.len(), 3);
        assert_eq!(core.transport().prop_sets[0].2, "Alias");
        assert_eq!(core.transport().prop_sets[1].2, "Trusted");
        assert_eq!(core.transport().prop_sets[2].2, "Powered");
    }

    #[test]
    fn adapter_switch_moves_discovery_and_renewal_failure_clears_scan() {
        let mut core = BluetoothCore::new(
            FakeTransport::with_adapters(true),
            AgentConfig {
                register_on_demand: false,
                request_default_agent: false,
                capability: "KeyboardDisplay".into(),
            },
        );
        core.register_client(CLIENT_ID);
        core.init(1000).unwrap();

        let mut scan_requested = false;
        let mut renewed_at = None;
        dispatch_command(
            &mut core,
            ServiceCommand::Scan { enabled: true },
            &mut scan_requested,
            &mut renewed_at,
            false,
            1010,
        )
        .unwrap();
        dispatch_command(
            &mut core,
            ServiceCommand::SelectAdapter {
                path: "/org/bluez/hci1".into(),
            },
            &mut scan_requested,
            &mut renewed_at,
            false,
            1020,
        )
        .unwrap();
        assert!(scan_requested);
        assert_eq!(core.snapshot().active_adapter_path.as_deref(), Some("/org/bluez/hci1"));
        assert!(core.transport().calls.iter().any(|c| c.0 == "/org/bluez/hci0" && c.2 == "StopDiscovery"));
        assert!(core.transport().calls.iter().any(|c| c.0 == "/org/bluez/hci1" && c.2 == "StartDiscovery"));

        // Force lease renewal failure and confirm scan_requested resets to prevent loops.
        renewed_at = Some(Instant::now() - RENEW_EVERY - Duration::from_secs(1));
        core.transport_mut().fail_next_call = Some(TransportError::new("org.bluez.Error.Failed", "failed"));
        let res = renew_scan_if_needed(&mut core, &mut scan_requested, &mut renewed_at, 20_000);
        // Existing owned adapter skips StartDiscovery; after disabling scan, re-enable failure clears flag.
        assert!(res.is_ok());
        core.transport_mut().fail_next_call = None;
        dispatch_command(
            &mut core,
            ServiceCommand::Scan { enabled: false },
            &mut scan_requested,
            &mut renewed_at,
            false,
            20_010,
        )
        .unwrap();
        core.transport_mut().fail_next_call = Some(TransportError::new("org.bluez.Error.Failed", "failed"));
        let res = dispatch_command(
            &mut core,
            ServiceCommand::Scan { enabled: true },
            &mut scan_requested,
            &mut renewed_at,
            false,
            20_020,
        );
        assert!(res.is_err());
        assert!(!scan_requested);
        assert!(renewed_at.is_none());
    }

    #[test]
    fn locked_session_redacts_and_cancels_active_prompt() {
        let mut core = BluetoothCore::new(
            FakeTransport::with_adapter_and_device(),
            AgentConfig {
                register_on_demand: true,
                request_default_agent: false,
                capability: "KeyboardDisplay".into(),
            },
        );
        core.register_client(CLIENT_ID);
        core.init(1000).unwrap();
        core.transport_mut().events.push(BusEvent::AgentCall {
            call_id: 99,
            device_path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(),
            auth: AuthRequestKind::RequestConfirmation { passkey: 123456 },
        });
        core.poll_and_process(0, 1010).unwrap();
        assert!(core.snapshot().active_prompt.is_some());

        // Redacted snapshot hides prompt when session is locked.
        let redacted = snapshot_for_emit(&core.snapshot(), true);
        assert!(redacted.active_prompt.is_none());

        // Cancel helper cancels the BlueZ agent call immediately.
        assert!(cancel_prompt_if_locked(&mut core, true, 1020));
        assert!(core.snapshot().active_prompt.is_none());
        assert_eq!(core.transport().agent_replies.len(), 1);
        assert_eq!(core.transport().agent_replies[0], (99, Err(ErrorCode::AuthCanceled)));
    }
}

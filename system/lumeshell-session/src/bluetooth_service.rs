use crate::bluetooth_discovery::map_core_error;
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ServiceCommand {
    Power {
        enabled: bool,
    },
    Discoverable {
        enabled: bool,
    },
    SelectAdapter {
        path: String,
    },
    Scan {
        enabled: bool,
    },
    Connect {
        path: String,
    },
    Disconnect {
        path: String,
    },
    Pair {
        path: String,
    },
    CancelPair {
        path: String,
    },
    Trust {
        path: String,
        trusted: bool,
    },
    Rename {
        path: String,
        alias: String,
    },
    Remove {
        path: String,
    },
    AuthReply {
        request_id: u64,
        reply: AgentReply,
    },
    Refresh,
}

enum StdinMsg {
    Command(ServiceCommand),
    Invalid(String),
    Closed,
}

pub fn parse_command_line(line: &str) -> Result<ServiceCommand, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err("empty command".to_string());
    }
    if trimmed.len() > 8192 {
        return Err("command too large".to_string());
    }
    serde_json::from_str::<ServiceCommand>(trimmed).map_err(|err| format!("invalid command: {err}"))
}

fn emit_json(out: &mut impl Write, payload: &serde_json::Value) {
    if let Ok(line) = serde_json::to_string(payload) {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

fn emit_snapshot_if_changed(
    out: &mut impl Write,
    snapshot: &CoreSnapshot,
    last_json: &mut String,
) {
    let serialized = snapshot.to_json();
    if serialized == *last_json {
        return;
    }
    *last_json = serialized;
    if let Ok(data) = serde_json::from_str::<serde_json::Value>(&last_json) {
        emit_json(out, &json!({ "type": "snapshot", "data": data }));
    }
}

pub fn dispatch_command<T: BluezTransport>(
    core: &mut BluetoothCore<T>,
    cmd: ServiceCommand,
    scan_requested: &mut bool,
    renewed_at: &mut Option<Instant>,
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
            if *scan_requested {
                let _ = core.stop_discovery(CLIENT_ID, now);
                *renewed_at = None;
            }
            core.select_adapter(&path).map_err(|code| {
                let msg = match code {
                    ErrorCode::BluezUnavailable => "Serviço Bluetooth indisponível.",
                    ErrorCode::NoAdapter => "Nenhum controlador Bluetooth disponível.",
                    _ => "Falha ao selecionar adaptador.",
                };
                (msg.to_string(), Some(path))
            })
        }
        ServiceCommand::Scan { enabled } => {
            *scan_requested = enabled;
            if enabled {
                *renewed_at = Some(Instant::now());
                core.start_discovery(CLIENT_ID, None, now, Some(LEASE_MS))
                    .map_err(|err| {
                        *scan_requested = false;
                        *renewed_at = None;
                        map_err("scan", err)
                    })
            } else {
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
        ServiceCommand::Pair { path } => core
            .pair_device(&path, CLIENT_ID, now)
            .map(|_| ())
            .map_err(|err| map_err("pair", err)),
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
        ServiceCommand::AuthReply { request_id, reply } => core
            .submit_agent_reply(request_id, reply, now)
            .map_err(|err| map_err("pair", err)),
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
                    Ok(cmd) => StdinMsg::Command(cmd),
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
                emit_snapshot_if_changed(&mut out, &unavailable_snapshot(), &mut last_json);
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    match rx.recv_timeout(Duration::from_millis(120)) {
                        Ok(StdinMsg::Closed) => break 'outer,
                        Ok(StdinMsg::Command(ServiceCommand::Scan { enabled })) => {
                            scan_requested = enabled;
                        }
                        Ok(StdinMsg::Command(_)) => {
                            emit_json(
                                &mut out,
                                &json!({
                                    "type": "error",
                                    "error": "Bluetooth não está pronto.",
                                    "target_path": null
                                }),
                            );
                        }
                        Ok(StdinMsg::Invalid(err)) => {
                            emit_json(
                                &mut out,
                                &json!({ "type": "error", "error": err, "target_path": null }),
                            );
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break 'outer,
                    }
                }
                continue;
            }
        };

        emit_snapshot_if_changed(&mut out, &core.snapshot(), &mut last_json);
        if scan_requested {
            let _ = core.start_discovery(CLIENT_ID, None, now_ms(), Some(LEASE_MS));
            renewed_at = Some(Instant::now());
        }

        loop {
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
                            &json!({ "type": "error", "error": err, "target_path": null }),
                        );
                    }
                    Ok(StdinMsg::Command(cmd)) => {
                        if let Err((msg, target_path)) = dispatch_command(
                            &mut core,
                            cmd,
                            &mut scan_requested,
                            &mut renewed_at,
                            now_ms(),
                        ) {
                            emit_json(
                                &mut out,
                                &json!({
                                    "type": "error",
                                    "error": msg,
                                    "target_path": target_path
                                }),
                            );
                        }
                        emit_snapshot_if_changed(&mut out, &core.snapshot(), &mut last_json);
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

            let powered = core
                .snapshot()
                .active_adapter()
                .map(|a| a.powered)
                .unwrap_or(false);
            if scan_requested && powered {
                if renewed_at
                    .map(|t| t.elapsed() >= RENEW_EVERY)
                    .unwrap_or(true)
                {
                    let _ = core.start_discovery(CLIENT_ID, None, now_ms(), Some(LEASE_MS));
                    renewed_at = Some(Instant::now());
                }
            } else if !powered && scan_requested {
                scan_requested = false;
                renewed_at = None;
            }

            match core.poll_and_process(120, now_ms()) {
                Ok(snapshot) => emit_snapshot_if_changed(&mut out, &snapshot, &mut last_json),
                Err(_) => {
                    renewed_at = None;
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
        AgentMethodReply, BusEvent, DbusArg, DbusVal, ManagedObjects, TransportError,
    };
    use std::collections::BTreeMap;

    struct FakeTransport {
        objects: ManagedObjects,
        calls: Vec<(String, String, String, Vec<DbusArg>)>,
        prop_sets: Vec<(String, String, String, DbusArg)>,
        events: Vec<BusEvent>,
    }

    impl FakeTransport {
        fn with_adapter_and_device() -> Self {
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

            let mut dev_ifaces = BTreeMap::new();
            dev_ifaces.insert("org.bluez.Device1".into(), dev);
            objects.insert("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(), dev_ifaces);

            Self {
                objects,
                calls: Vec::new(),
                prop_sets: Vec::new(),
                events: Vec::new(),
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
            _id: u64,
            _r: Result<AgentMethodReply, ErrorCode>,
        ) -> Result<(), TransportError> {
            Ok(())
        }
    }

    #[test]
    fn parses_service_commands_and_rejects_invalid_payloads() {
        assert_eq!(
            parse_command_line(r#"{"cmd":"power","enabled":false}"#).unwrap(),
            ServiceCommand::Power { enabled: false }
        );
        assert_eq!(
            parse_command_line(r#"{"cmd":"rename","path":"/org/bluez/hci0/dev_1","alias":"My Earbuds"}"#).unwrap(),
            ServiceCommand::Rename {
                path: "/org/bluez/hci0/dev_1".into(),
                alias: "My Earbuds".into(),
            }
        );
        assert_eq!(
            parse_command_line(r#"{"cmd":"auth_reply","request_id":7,"reply":{"action":"accept"}}"#).unwrap(),
            ServiceCommand::AuthReply {
                request_id: 7,
                reply: AgentReply::Accept,
            }
        );
        assert!(parse_command_line("").is_err());
        assert!(parse_command_line(r#"{"cmd":"unknown"}"#).is_err());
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
                path: dev.clone(),
                trusted: true,
            },
            &mut scan_requested,
            &mut renewed_at,
            1020,
        )
        .unwrap();
        dispatch_command(
            &mut core,
            ServiceCommand::Scan { enabled: true },
            &mut scan_requested,
            &mut renewed_at,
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
}

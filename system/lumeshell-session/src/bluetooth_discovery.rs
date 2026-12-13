use lume_bluetooth_core::{
    AgentConfig, BluetoothCore, BluezTransport, CoreError, ErrorCode, LibdbusTransport,
    OperationPhase, PendingOperation,
};
use serde_json::json;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "lume-shell-popup";
const LEASE_MS: u64 = 30_000;
const RENEW_EVERY: Duration = Duration::from_secs(10);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn new_core() -> Result<BluetoothCore<LibdbusTransport>, String> {
    let transport = LibdbusTransport::connect().map_err(|err| err.message)?;
    let mut core = BluetoothCore::new(transport, AgentConfig::default());
    core.register_client(CLIENT_ID);
    let _ = core.init(now_ms());
    Ok(core)
}

pub fn run() -> Result<(), String> {
    let mut core = loop {
        match new_core() {
            Ok(core) => break core,
            Err(_) => thread::sleep(Duration::from_secs(2)),
        }
    };
    let mut renewed_at = None;
    loop {
        if renewed_at
            .map(|t: Instant| t.elapsed() >= RENEW_EVERY)
            .unwrap_or(true)
        {
            let _ = core.start_discovery(CLIENT_ID, None, now_ms(), Some(LEASE_MS));
            renewed_at = Some(Instant::now());
        }
        match core.poll_and_process(500, now_ms()) {
            Ok(_) => {}
            Err(_) => {
                thread::sleep(Duration::from_secs(1));
                core = loop {
                    match new_core() {
                        Ok(core) => break core,
                        Err(_) => thread::sleep(Duration::from_secs(2)),
                    }
                };
                renewed_at = None;
            }
        }
    }
}

fn is_valid_mac(value: &str) -> bool {
    let mut parts = value.split(':');
    let mut count = 0usize;
    for part in &mut parts {
        count += 1;
        if part.len() != 2 || !part.chars().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
    }
    count == 6
}

enum ParsedAction<'a> {
    Power(bool),
    Connect(&'a str),
    Disconnect(&'a str),
    Trust(&'a str),
    Remove(&'a str),
    Pair(&'a str),
}

fn parse_action(args: &[String]) -> Result<(&str, ParsedAction<'_>), (String, &'static str)> {
    let action = args.first().map(String::as_str).unwrap_or("").trim();
    if action.is_empty() {
        return Err((String::new(), "Ação inválida."));
    }

    let require_mac = || -> Result<&str, (String, &'static str)> {
        let mac = args.get(1).map(String::as_str).unwrap_or("").trim();
        if !is_valid_mac(mac) {
            return Err((action.to_string(), "Dispositivo inválido."));
        }
        Ok(mac)
    };

    let parsed = match action {
        "power-on" => ParsedAction::Power(true),
        "power-off" => ParsedAction::Power(false),
        "connect" => ParsedAction::Connect(require_mac()?),
        "disconnect" => ParsedAction::Disconnect(require_mac()?),
        "trust" => ParsedAction::Trust(require_mac()?),
        "remove" => ParsedAction::Remove(require_mac()?),
        "pair" => ParsedAction::Pair(require_mac()?),
        _ => return Err((action.to_string(), "Ação Bluetooth desconhecida.")),
    };
    Ok((action, parsed))
}

fn map_bt_error(action: &str, code: ErrorCode, detail: &str) -> &'static str {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        return "A operação Bluetooth expirou.";
    }
    if lower.contains("authentication")
        || matches!(
            code,
            ErrorCode::AuthRejected | ErrorCode::AuthCanceled | ErrorCode::AuthTimeout
        )
    {
        return "Falha de autenticação.";
    }
    match code {
        ErrorCode::InvalidInput => "Dispositivo inválido.",
        ErrorCode::BluezUnavailable | ErrorCode::NoAdapter | ErrorCode::AdapterOff => {
            "Bluetooth não está pronto."
        }
        ErrorCode::DeviceNotFound | ErrorCode::AdapterMismatch => "Dispositivo não disponível.",
        ErrorCode::PermissionDenied => "A operação foi recusada pelo BlueZ.",
        ErrorCode::ConnectionFailed => {
            if action == "connect" {
                "Não foi possível conectar."
            } else {
                "A operação Bluetooth falhou."
            }
        }
        ErrorCode::OperationInFlight | ErrorCode::Unsupported => "A operação Bluetooth falhou.",
        ErrorCode::AuthRejected | ErrorCode::AuthCanceled | ErrorCode::AuthTimeout => {
            "Falha de autenticação."
        }
    }
}

fn map_core_error(action: &str, err: &CoreError) -> &'static str {
    map_bt_error(action, err.code, &err.detail)
}

fn find_device_path<T: BluezTransport>(core: &BluetoothCore<T>, mac: &str) -> Option<String> {
    let snap = core.snapshot();
    if let Some(active) = snap.active_adapter_path.as_deref() {
        if let Some(dev) = snap
            .devices
            .iter()
            .find(|d| d.adapter_path == active && d.address.eq_ignore_ascii_case(mac))
        {
            return Some(dev.path.clone());
        }
    }
    snap.devices
        .iter()
        .find(|d| d.address.eq_ignore_ascii_case(mac))
        .map(|d| d.path.clone())
}

fn wait_for_op<T: BluezTransport>(
    core: &mut BluetoothCore<T>,
    action: &str,
    op: PendingOperation,
    timeout: Duration,
) -> Result<(), &'static str> {
    if op.phase == OperationPhase::Confirmed {
        return Ok(());
    }
    if matches!(op.phase, OperationPhase::Failed | OperationPhase::Cancelled) {
        let code = op.error_code.unwrap_or(ErrorCode::ConnectionFailed);
        let detail = op.error_detail.as_deref().unwrap_or("");
        return Err(map_bt_error(action, code, detail));
    }

    let start = Instant::now();
    loop {
        let elapsed = start.elapsed();
        if elapsed >= timeout {
            if action == "pair" {
                let _ = core.cancel_pairing(&op.target_path, now_ms());
            }
            return Err("A operação Bluetooth expirou.");
        }
        let remaining_ms = timeout.saturating_sub(elapsed).as_millis() as i32;
        let wait_ms = remaining_ms.clamp(10, 150);
        let snap = core
            .poll_and_process(wait_ms, now_ms())
            .map_err(|err| map_core_error(action, &err))?;

        if let Some(current) = snap.pending_ops.iter().find(|item| item.id == op.id) {
            match current.phase {
                OperationPhase::Confirmed => return Ok(()),
                OperationPhase::Failed | OperationPhase::Cancelled => {
                    let code = current.error_code.unwrap_or(ErrorCode::ConnectionFailed);
                    let detail = current.error_detail.as_deref().unwrap_or("");
                    return Err(map_bt_error(action, code, detail));
                }
                OperationPhase::Requested | OperationPhase::Pending => {}
            }
        }
    }
}

fn action_timeout(parsed: &ParsedAction<'_>) -> Duration {
    match parsed {
        ParsedAction::Power(_) | ParsedAction::Trust(_) | ParsedAction::Remove(_) => {
            Duration::from_secs(8)
        }
        ParsedAction::Connect(_) => Duration::from_secs(20),
        ParsedAction::Disconnect(_) => Duration::from_secs(10),
        ParsedAction::Pair(_) => Duration::from_secs(35),
    }
}

pub fn execute_action_with_transport<T: BluezTransport>(
    transport: T,
    args: &[String],
    timeout_override: Option<Duration>,
) -> (bool, String, Option<String>) {
    let (action, parsed) = match parse_action(args) {
        Ok(res) => res,
        Err((action, msg)) => return (false, action, Some(msg.to_string())),
    };

    // Short-lived CLI actions never hijack desktop Pairing/Auth Agent ownership.
    let agent_cfg = AgentConfig {
        register_on_demand: false,
        request_default_agent: false,
        capability: "NoInputNoOutput".to_string(),
    };
    let mut core = BluetoothCore::new(transport, agent_cfg);
    if let Err(err) = core.init(now_ms()) {
        return (
            false,
            action.to_string(),
            Some(map_core_error(action, &err).to_string()),
        );
    }

    let timeout = timeout_override.unwrap_or_else(|| action_timeout(&parsed));
    let op_res = match parsed {
        ParsedAction::Power(enabled) => core.set_powered(None, enabled, now_ms()),
        ParsedAction::Connect(mac) => match find_device_path(&core, mac) {
            Some(path) => core.connect_device(&path, now_ms()),
            None => {
                return (
                    false,
                    action.to_string(),
                    Some("Dispositivo não disponível.".to_string()),
                )
            }
        },
        ParsedAction::Disconnect(mac) => match find_device_path(&core, mac) {
            Some(path) => core.disconnect_device(&path, now_ms()),
            None => {
                return (
                    false,
                    action.to_string(),
                    Some("Dispositivo não disponível.".to_string()),
                )
            }
        },
        ParsedAction::Trust(mac) => match find_device_path(&core, mac) {
            Some(path) => core.set_trusted(&path, true, now_ms()),
            None => {
                return (
                    false,
                    action.to_string(),
                    Some("Dispositivo não disponível.".to_string()),
                )
            }
        },
        ParsedAction::Remove(mac) => match find_device_path(&core, mac) {
            Some(path) => core.remove_device(&path, now_ms()),
            None => {
                return (
                    false,
                    action.to_string(),
                    Some("Dispositivo não disponível.".to_string()),
                )
            }
        },
        ParsedAction::Pair(mac) => match find_device_path(&core, mac) {
            Some(path) => core.pair_device(&path, CLIENT_ID, now_ms()),
            None => {
                return (
                    false,
                    action.to_string(),
                    Some("Dispositivo não disponível.".to_string()),
                )
            }
        },
    };

    let op = match op_res {
        Ok(op) => op,
        Err(err) => {
            return (
                false,
                action.to_string(),
                Some(map_core_error(action, &err).to_string()),
            )
        }
    };

    match wait_for_op(&mut core, action, op, timeout) {
        Ok(()) => (true, action.to_string(), None),
        Err(msg) => (false, action.to_string(), Some(msg.to_string())),
    }
}

pub fn run_action(args: &[String]) -> ExitCode {
    let (ok, action, error) = match parse_action(args) {
        Err((action, msg)) => (false, action, Some(msg.to_string())),
        Ok(_) => match LibdbusTransport::connect() {
            Ok(transport) => execute_action_with_transport(transport, args, None),
            Err(_) => {
                let action = args.first().map(String::as_str).unwrap_or("").trim();
                (
                    false,
                    action.to_string(),
                    Some("Bluetooth não está pronto.".to_string()),
                )
            }
        },
    };

    println!(
        "{}",
        json!({
            "ok": ok,
            "version": 1,
            "action": action,
            "error": error,
        })
    );
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_bluetooth_core::{AgentMethodReply, BusEvent, DbusArg, DbusVal, ManagedObjects, TransportError};
    use std::collections::{BTreeMap, VecDeque};

    struct FakeTransport {
        objects: ManagedObjects,
        calls: Vec<(String, String, String, Vec<DbusArg>)>,
        prop_sets: Vec<(String, String, String, DbusArg)>,
        agent_registrations: usize,
        events: VecDeque<BusEvent>,
        next_call_error: Option<TransportError>,
    }

    impl FakeTransport {
        fn with_device(powered: bool, connected: bool, paired: bool, trusted: bool) -> Self {
            let mut adapter = BTreeMap::new();
            adapter.insert("Address".to_string(), DbusVal::Str("11:22:33:44:55:66".into()));
            adapter.insert("Alias".to_string(), DbusVal::Str("hci0".into()));
            adapter.insert("Powered".to_string(), DbusVal::Bool(powered));

            let mut dev = BTreeMap::new();
            dev.insert("Adapter".to_string(), DbusVal::ObjectPath("/org/bluez/hci0".into()));
            dev.insert("Address".to_string(), DbusVal::Str("AA:BB:CC:DD:EE:01".into()));
            dev.insert("Alias".to_string(), DbusVal::Str("Headphones".into()));
            dev.insert("Connected".to_string(), DbusVal::Bool(connected));
            dev.insert("Paired".to_string(), DbusVal::Bool(paired));
            dev.insert("Trusted".to_string(), DbusVal::Bool(trusted));

            let mut objects = BTreeMap::new();
            let mut adapter_ifaces = BTreeMap::new();
            adapter_ifaces.insert("org.bluez.Adapter1".to_string(), adapter);
            objects.insert("/org/bluez/hci0".to_string(), adapter_ifaces);

            let mut dev_ifaces = BTreeMap::new();
            dev_ifaces.insert("org.bluez.Device1".to_string(), dev);
            objects.insert("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".to_string(), dev_ifaces);

            Self {
                objects,
                calls: Vec::new(),
                prop_sets: Vec::new(),
                agent_registrations: 0,
                events: VecDeque::new(),
                next_call_error: None,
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
            if let Some(err) = self.next_call_error.take() {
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

        fn register_agent(&mut self, _agent_path: &str, _capability: &str) -> Result<(), TransportError> {
            self.agent_registrations += 1;
            Ok(())
        }

        fn unregister_agent(&mut self, _agent_path: &str) -> Result<(), TransportError> {
            Ok(())
        }

        fn request_default_agent(&mut self, _agent_path: &str) -> Result<(), TransportError> {
            Ok(())
        }

        fn poll_events(&mut self, _wait_ms: i32) -> Result<Vec<BusEvent>, TransportError> {
            Ok(self.events.drain(..).collect())
        }

        fn reply_agent_call(
            &mut self,
            _call_id: u64,
            _reply: Result<AgentMethodReply, ErrorCode>,
        ) -> Result<(), TransportError> {
            Ok(())
        }
    }

    impl BluezTransport for &mut FakeTransport {
        fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError> {
            (**self).get_managed_objects()
        }
        fn call_method(
            &mut self,
            object_path: &str,
            interface: &str,
            method: &str,
            args: &[DbusArg],
            timeout_ms: i32,
        ) -> Result<(), TransportError> {
            (**self).call_method(object_path, interface, method, args, timeout_ms)
        }
        fn set_property(
            &mut self,
            object_path: &str,
            interface: &str,
            property: &str,
            value: DbusArg,
            timeout_ms: i32,
        ) -> Result<(), TransportError> {
            (**self).set_property(object_path, interface, property, value, timeout_ms)
        }
        fn register_agent(&mut self, agent_path: &str, capability: &str) -> Result<(), TransportError> {
            (**self).register_agent(agent_path, capability)
        }
        fn unregister_agent(&mut self, agent_path: &str) -> Result<(), TransportError> {
            (**self).unregister_agent(agent_path)
        }
        fn request_default_agent(&mut self, agent_path: &str) -> Result<(), TransportError> {
            (**self).request_default_agent(agent_path)
        }
        fn poll_events(&mut self, wait_ms: i32) -> Result<Vec<BusEvent>, TransportError> {
            (**self).poll_events(wait_ms)
        }
        fn reply_agent_call(
            &mut self,
            call_id: u64,
            reply: Result<AgentMethodReply, ErrorCode>,
        ) -> Result<(), TransportError> {
            (**self).reply_agent_call(call_id, reply)
        }
    }

    fn prop_changed(path: &str, iface: &str, key: &str, val: DbusVal) -> BusEvent {
        let mut changed = BTreeMap::new();
        changed.insert(key.to_string(), val);
        BusEvent::PropertiesChanged {
            object_path: path.to_string(),
            interface: iface.to_string(),
            changed,
            invalidated: Vec::new(),
        }
    }

    #[test]
    fn validates_actions_and_macs_without_touching_bluez() {
        let t = FakeTransport::with_device(true, false, false, false);
        let (ok, action, err) = execute_action_with_transport(t, &[], None);
        assert!(!ok);
        assert_eq!(action, "");
        assert_eq!(err.as_deref(), Some("Ação inválida."));

        let t = FakeTransport::with_device(true, false, false, false);
        let args = vec!["connect".into(), "bad-mac".into()];
        let (ok, action, err) = execute_action_with_transport(t, &args, None);
        assert!(!ok);
        assert_eq!(action, "connect");
        assert_eq!(err.as_deref(), Some("Dispositivo inválido."));

        let t = FakeTransport::with_device(true, false, false, false);
        let args = vec!["unknown".into()];
        let (ok, action, err) = execute_action_with_transport(t, &args, None);
        assert!(!ok);
        assert_eq!(action, "unknown");
        assert_eq!(err.as_deref(), Some("Ação Bluetooth desconhecida."));
    }

    #[test]
    fn connect_and_pair_confirm_and_never_set_trusted() {
        let mut t = FakeTransport::with_device(true, false, false, false);
        t.events.push_back(prop_changed(
            "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01",
            "org.bluez.Device1",
            "Connected",
            DbusVal::Bool(true),
        ));
        let args = vec!["connect".into(), "aa:bb:cc:dd:ee:01".into()];
        let (ok, action, err) =
            execute_action_with_transport(&mut t, &args, Some(Duration::from_millis(200)));
        assert!(ok, "expected ok, got err={err:?}");
        assert_eq!(action, "connect");
        assert!(err.is_none());
        assert!(t.prop_sets.is_empty());
        assert_eq!(t.agent_registrations, 0);

        let mut t = FakeTransport::with_device(true, false, false, false);
        t.events.push_back(prop_changed(
            "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01",
            "org.bluez.Device1",
            "Paired",
            DbusVal::Bool(true),
        ));
        let args = vec!["pair".into(), "AA:BB:CC:DD:EE:01".into()];
        let (ok, action, err) =
            execute_action_with_transport(&mut t, &args, Some(Duration::from_millis(200)));
        assert!(ok, "expected ok, got err={err:?}");
        assert_eq!(action, "pair");
        assert!(t.prop_sets.is_empty());
        assert_eq!(t.agent_registrations, 0);
        assert_eq!(t.calls.len(), 1);
        assert_eq!(t.calls[0].2, "Pair");
    }

    #[test]
    fn pair_maps_auth_failure_and_keeps_trusted_untouched() {
        let mut t = FakeTransport::with_device(true, false, false, false);
        t.events.push_back(BusEvent::MethodFailed {
            object_path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(),
            method: "Pair".into(),
            error: TransportError::new("org.bluez.Error.AuthenticationFailed", "auth failed"),
        });
        let args = vec!["pair".into(), "AA:BB:CC:DD:EE:01".into()];
        let (ok, _, err) = execute_action_with_transport(t, &args, Some(Duration::from_millis(200)));
        assert!(!ok);
        assert_eq!(err.as_deref(), Some("Falha de autenticação."));
    }

    #[test]
    fn power_and_remove_and_timeout_work() {
        let mut t = FakeTransport::with_device(false, false, true, false);
        t.events.push_back(prop_changed(
            "/org/bluez/hci0",
            "org.bluez.Adapter1",
            "Powered",
            DbusVal::Bool(true),
        ));
        let args = vec!["power-on".into()];
        let (ok, _, err) = execute_action_with_transport(t, &args, Some(Duration::from_millis(200)));
        assert!(ok, "expected ok, got err={err:?}");

        let mut t = FakeTransport::with_device(true, true, true, false);
        t.events.push_back(BusEvent::InterfacesRemoved {
            object_path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(),
            interfaces: vec!["org.bluez.Device1".into()],
        });
        let args = vec!["remove".into(), "AA:BB:CC:DD:EE:01".into()];
        let (ok, _, err) = execute_action_with_transport(t, &args, Some(Duration::from_millis(200)));
        assert!(ok, "expected ok, got err={err:?}");

        let t = FakeTransport::with_device(true, true, true, false);
        let args = vec!["disconnect".into(), "AA:BB:CC:DD:EE:01".into()];
        let (ok, _, err) = execute_action_with_transport(t, &args, Some(Duration::from_millis(40)));
        assert!(!ok);
        assert_eq!(err.as_deref(), Some("A operação Bluetooth expirou."));
    }
}

pub mod bluez_dbus;
pub mod core;
pub mod transport;
pub mod types;

pub use bluez_dbus::{with_timeout, zvariant_to_dbus_val, ZbusTransport};
pub use core::BluetoothCore;
pub use transport::{AgentMethodReply, BluezTransport, BusEvent, DbusArg, DbusVal, TransportError};
pub use types::{
    AdapterInfo, AgentConfig, AgentPrompt, AgentReply, AuthRequestKind, CoreError, CoreSnapshot,
    DeviceCategory, DeviceInfo, ErrorCode, ManagedObjects, OperationKind, OperationPhase,
    PendingOperation, LUME_AGENT_PATH, VERSION,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{InterfaceMap, PropertyMap};
    use std::collections::{BTreeMap, VecDeque};

    struct MockTransport {
        objects: ManagedObjects,
        calls: Vec<(String, String, String, Vec<DbusArg>)>,
        prop_sets: Vec<(String, String, String, DbusArg)>,
        agent_registrations: Vec<(String, String)>,
        agent_unregistrations: Vec<String>,
        default_agent_requests: Vec<String>,
        agent_replies: Vec<(u64, Result<AgentMethodReply, ErrorCode>)>,
        pending_events: VecDeque<BusEvent>,
        get_objects_error: Option<TransportError>,
        next_call_error: Option<TransportError>,
        poll_error: Option<TransportError>,
    }

    impl MockTransport {
        fn new() -> Self {
            Self {
                objects: BTreeMap::new(),
                calls: Vec::new(),
                prop_sets: Vec::new(),
                agent_registrations: Vec::new(),
                agent_unregistrations: Vec::new(),
                default_agent_requests: Vec::new(),
                agent_replies: Vec::new(),
                pending_events: VecDeque::new(),
                get_objects_error: None,
                next_call_error: None,
                poll_error: None,
            }
        }

        fn insert_adapter(
            &mut self,
            path: &str,
            addr: &str,
            alias: &str,
            powered: bool,
            discovering: bool,
        ) {
            let mut props: PropertyMap = BTreeMap::new();
            props.insert("Address".into(), DbusVal::Str(addr.into()));
            props.insert("Name".into(), DbusVal::Str(alias.into()));
            props.insert("Alias".into(), DbusVal::Str(alias.into()));
            props.insert("Powered".into(), DbusVal::Bool(powered));
            props.insert("Discovering".into(), DbusVal::Bool(discovering));
            props.insert("Discoverable".into(), DbusVal::Bool(false));
            props.insert("Pairable".into(), DbusVal::Bool(true));
            let mut ifaces: InterfaceMap = BTreeMap::new();
            ifaces.insert("org.bluez.Adapter1".into(), props);
            self.objects.insert(path.into(), ifaces);
        }

        fn insert_device(
            &mut self,
            path: &str,
            adapter: &str,
            addr: &str,
            name: &str,
            icon: &str,
            paired: bool,
            connected: bool,
            battery: Option<u8>,
        ) {
            let mut dev: PropertyMap = BTreeMap::new();
            dev.insert("Address".into(), DbusVal::Str(addr.into()));
            dev.insert("Name".into(), DbusVal::Str(name.into()));
            dev.insert("Alias".into(), DbusVal::Str(name.into()));
            dev.insert("Adapter".into(), DbusVal::ObjectPath(adapter.into()));
            dev.insert("Icon".into(), DbusVal::Str(icon.into()));
            dev.insert("Paired".into(), DbusVal::Bool(paired));
            dev.insert("Trusted".into(), DbusVal::Bool(false));
            dev.insert("Connected".into(), DbusVal::Bool(connected));
            dev.insert("Blocked".into(), DbusVal::Bool(false));
            if icon.contains("audio") {
                dev.insert(
                    "UUIDs".into(),
                    DbusVal::Array(vec![DbusVal::Str(
                        "0000110b-0000-1000-8000-00805f9b34fb".into(),
                    )]),
                );
            }
            let mut ifaces: InterfaceMap = BTreeMap::new();
            ifaces.insert("org.bluez.Device1".into(), dev);
            if let Some(pct) = battery {
                let mut bat: PropertyMap = BTreeMap::new();
                bat.insert("Percentage".into(), DbusVal::Byte(pct));
                ifaces.insert("org.bluez.Battery1".into(), bat);
            }
            self.objects.insert(path.into(), ifaces);
        }
    }

    impl BluezTransport for MockTransport {
        fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError> {
            if let Some(err) = self.get_objects_error.clone() {
                return Err(err);
            }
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
                object_path.into(),
                interface.into(),
                method.into(),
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
            self.prop_sets
                .push((object_path.into(), interface.into(), property.into(), value));
            if let Some(err) = self.next_call_error.take() {
                return Err(err);
            }
            Ok(())
        }

        fn register_agent(
            &mut self,
            agent_path: &str,
            capability: &str,
        ) -> Result<(), TransportError> {
            self.agent_registrations
                .push((agent_path.into(), capability.into()));
            Ok(())
        }

        fn unregister_agent(&mut self, agent_path: &str) -> Result<(), TransportError> {
            self.agent_unregistrations.push(agent_path.into());
            Ok(())
        }

        fn request_default_agent(&mut self, agent_path: &str) -> Result<(), TransportError> {
            self.default_agent_requests.push(agent_path.into());
            Ok(())
        }

        fn poll_events(&mut self, _wait_ms: i32) -> Result<Vec<BusEvent>, TransportError> {
            if let Some(err) = self.poll_error.take() {
                return Err(err);
            }
            Ok(self.pending_events.drain(..).collect())
        }

        fn reply_agent_call(
            &mut self,
            call_id: u64,
            reply: Result<AgentMethodReply, ErrorCode>,
        ) -> Result<(), TransportError> {
            self.agent_replies.push((call_id, reply));
            Ok(())
        }
    }

    #[test]
    fn multi_adapter_discovery_selection_and_hotplug_fallback() {
        let mut tr = MockTransport::new();
        tr.insert_adapter(
            "/org/bluez/hci1",
            "AA:00:00:00:00:02",
            "USB Dongle",
            true,
            false,
        );
        tr.insert_device(
            "/org/bluez/hci1/dev_11_22_33_44_55_66",
            "/org/bluez/hci1",
            "11:22:33:44:55:66",
            "Sony WH-1000XM5",
            "audio-headphones",
            true,
            false,
            None,
        );

        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        let snap = core.init(1000).unwrap();
        // Never assumes hci0 when only hci1 exists.
        assert_eq!(snap.active_adapter_path.as_deref(), Some("/org/bluez/hci1"));
        assert_eq!(snap.devices.len(), 1);
        assert_eq!(snap.devices[0].category, DeviceCategory::AudioHeadphones);
        assert!(snap.devices[0].has_audio);
        // Battery must stay None when Battery1 is missing (never synthesized).
        assert_eq!(snap.devices[0].battery, None);

        // Hotplug hci2 and remove hci1 -> falls back cleanly to hci2.
        let mut hci2_props: PropertyMap = BTreeMap::new();
        hci2_props.insert("Address".into(), DbusVal::Str("BB:00:00:00:00:03".into()));
        hci2_props.insert("Alias".into(), DbusVal::Str("USB-2".into()));
        hci2_props.insert("Powered".into(), DbusVal::Bool(true));
        let mut hci2_ifaces = BTreeMap::new();
        hci2_ifaces.insert("org.bluez.Adapter1".into(), hci2_props);

        core.transport_mut()
            .pending_events
            .push_back(BusEvent::InterfacesAdded {
                object_path: "/org/bluez/hci2".into(),
                interfaces: hci2_ifaces,
            });
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::InterfacesRemoved {
                object_path: "/org/bluez/hci1".into(),
                interfaces: vec!["org.bluez.Adapter1".into()],
            });

        let snap2 = core.poll_and_process(0, 1200).unwrap();
        assert_eq!(
            snap2.active_adapter_path.as_deref(),
            Some("/org/bluez/hci2")
        );
        assert!(snap2.devices.is_empty());
    }

    #[test]
    fn operations_wait_for_property_confirmation_and_timeout_cleanly() {
        let mut tr = MockTransport::new();
        tr.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, false);
        tr.insert_device(
            "/org/bluez/hci0/dev_AA_BB",
            "/org/bluez/hci0",
            "AA:BB:CC:DD:EE:01",
            "Mouse",
            "input-mouse",
            true,
            false,
            Some(67),
        );

        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();

        // Calling connect moves into Pending, NOT prematurely Confirmed!
        let op = core
            .connect_device("/org/bluez/hci0/dev_AA_BB", 1100)
            .unwrap();
        assert_eq!(op.phase, OperationPhase::Pending);
        assert!(
            core.transport().prop_sets.is_empty(),
            "connect must not auto-trust"
        );

        // Concurrent connect on same device rejected with OperationInFlight.
        let dup = core
            .connect_device("/org/bluez/hci0/dev_AA_BB", 1200)
            .unwrap_err();
        assert_eq!(dup.code, ErrorCode::OperationInFlight);

        // PropertiesChanged Connected=true confirms op cleanly.
        let mut changed = BTreeMap::new();
        changed.insert("Connected".into(), DbusVal::Bool(true));
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::PropertiesChanged {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interface: "org.bluez.Device1".into(),
                changed,
                invalidated: vec![],
            });
        let snap = core.poll_and_process(0, 1300).unwrap();
        assert_eq!(snap.pending_ops[0].phase, OperationPhase::Confirmed);
        assert!(snap.devices[0].connected);

        // Battery updates incrementally without wiping device.
        let mut bat_changed = BTreeMap::new();
        bat_changed.insert("Percentage".into(), DbusVal::Byte(84));
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::PropertiesChanged {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interface: "org.bluez.Battery1".into(),
                changed: bat_changed,
                invalidated: vec![],
            });
        let snap_bat = core.poll_and_process(0, 1400).unwrap();
        assert_eq!(snap_bat.devices[0].battery, Some(84));

        // Zero is a reported value, invalid values do not overwrite the last
        // valid reading, and invalidation/interface removal clear stale data.
        let mut zero = BTreeMap::new();
        zero.insert("Percentage".into(), DbusVal::Byte(0));
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::PropertiesChanged {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interface: "org.bluez.Battery1".into(),
                changed: zero,
                invalidated: vec![],
            });
        assert_eq!(
            core.poll_and_process(0, 1500).unwrap().devices[0].battery,
            Some(0)
        );

        let mut invalid = BTreeMap::new();
        invalid.insert("Percentage".into(), DbusVal::Byte(101));
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::PropertiesChanged {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interface: "org.bluez.Battery1".into(),
                changed: invalid,
                invalidated: vec![],
            });
        assert_eq!(
            core.poll_and_process(0, 1600).unwrap().devices[0].battery,
            Some(0)
        );

        core.transport_mut()
            .pending_events
            .push_back(BusEvent::PropertiesChanged {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interface: "org.bluez.Battery1".into(),
                changed: BTreeMap::new(),
                invalidated: vec!["Percentage".into()],
            });
        assert_eq!(
            core.poll_and_process(0, 1700).unwrap().devices[0].battery,
            None
        );

        let mut restore = BTreeMap::new();
        restore.insert("Percentage".into(), DbusVal::Byte(50));
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::PropertiesChanged {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interface: "org.bluez.Battery1".into(),
                changed: restore,
                invalidated: vec![],
            });
        core.poll_and_process(0, 1800).unwrap();
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::InterfacesRemoved {
                object_path: "/org/bluez/hci0/dev_AA_BB".into(),
                interfaces: vec!["org.bluez.Battery1".into()],
            });
        assert_eq!(
            core.poll_and_process(0, 1900).unwrap().devices[0].battery,
            None
        );

        // Disconnect that never receives BlueZ signal expires cleanly via tick().
        let disc_op = core
            .disconnect_device("/org/bluez/hci0/dev_AA_BB", 2000)
            .unwrap();
        assert_eq!(disc_op.phase, OperationPhase::Pending);
        core.tick(2000 + core::DEFAULT_OP_TIMEOUT_MS + 1);
        let snap_exp = core.snapshot();
        let failed = snap_exp
            .pending_ops
            .iter()
            .find(|o| o.id == disc_op.id)
            .unwrap();
        assert_eq!(failed.phase, OperationPhase::Failed);
        assert_eq!(failed.error_code, Some(ErrorCode::ConnectionFailed));
    }

    #[test]
    fn pairing_agent_coexistence_pin_passkey_cancel_and_no_secret_logs() {
        let mut tr = MockTransport::new();
        tr.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, false);
        tr.insert_device(
            "/org/bluez/hci0/dev_KB",
            "/org/bluez/hci0",
            "AA:BB:CC:DD:EE:77",
            "Keychron K2",
            "input-keyboard",
            false,
            false,
            None,
        );

        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();
        core.register_client("standalone-window");
        core.register_client("shell-popup");

        // Pairing registers Lume agent on-demand WITHOUT stealing RequestDefaultAgent.
        let pair_op = core
            .pair_device("/org/bluez/hci0/dev_KB", "standalone-window", 1100)
            .unwrap();
        assert_eq!(pair_op.phase, OperationPhase::Pending);
        assert_eq!(core.transport().agent_registrations.len(), 1);
        assert!(core.transport().default_agent_requests.is_empty());

        // Incoming Passkey Confirmation routed specifically to initiator client.
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::AgentCall {
                call_id: 42,
                device_path: "/org/bluez/hci0/dev_KB".into(),
                auth: AuthRequestKind::RequestConfirmation { passkey: 654321 },
            });
        let snap = core.poll_and_process(0, 1200).unwrap();
        let prompt = snap.active_prompt.as_ref().unwrap();
        assert_eq!(
            prompt.initiator_client_id.as_deref(),
            Some("standalone-window")
        );
        let dbg_str = format!("{prompt:?}");
        assert!(
            !dbg_str.contains("654321"),
            "Debug output must redact passkeys: {dbg_str}"
        );

        core.submit_agent_reply(prompt.request_id, AgentReply::Accept, 1300)
            .unwrap();
        assert_eq!(
            core.transport().agent_replies,
            vec![(42, Ok(AgentMethodReply::Void))]
        );

        // Next PIN request + user cancellation propagates CancelPairing and Canceled reply.
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::AgentCall {
                call_id: 43,
                device_path: "/org/bluez/hci0/dev_KB".into(),
                auth: AuthRequestKind::RequestPinCode,
            });
        let snap2 = core.poll_and_process(0, 1400).unwrap();
        let req2 = snap2.active_prompt.unwrap().request_id;
        core.submit_agent_reply(req2, AgentReply::PinCode("0000".into()), 1450)
            .unwrap();
        let reply_dbg = format!("{:?}", core.transport().agent_replies.last().unwrap().1);
        assert!(
            !reply_dbg.contains("0000"),
            "AgentMethodReply Debug must redact PIN"
        );

        // If Paired never arrives and user cancels pairing, CancelPairing runs & op cancels.
        core.cancel_pairing("/org/bluez/hci0/dev_KB", 1500).unwrap();
        let snap3 = core.snapshot();
        assert_eq!(snap3.pending_ops[0].phase, OperationPhase::Cancelled);
        assert!(core
            .transport()
            .calls
            .iter()
            .any(|(p, _, m, _)| p == "/org/bluez/hci0/dev_KB" && m == "CancelPairing"));
    }

    #[test]
    fn discovery_lease_respects_external_scans_and_stops_only_when_owned() {
        let mut tr = MockTransport::new();
        tr.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, false);
        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();

        // Two frontends request discovery -> only ONE StartDiscovery call.
        core.start_discovery("shell-popup", None, 1100, Some(10_000))
            .unwrap();
        core.start_discovery("standalone-app", None, 1200, Some(20_000))
            .unwrap();
        let start_count = core
            .transport()
            .calls
            .iter()
            .filter(|(_, _, m, _)| m == "StartDiscovery")
            .count();
        assert_eq!(start_count, 1);

        // Closing one frontend keeps scan alive until the second closes or expires.
        core.stop_discovery("shell-popup", 1300).unwrap();
        assert_eq!(
            core.transport()
                .calls
                .iter()
                .filter(|(_, _, m, _)| m == "StopDiscovery")
                .count(),
            0
        );
        core.stop_discovery("standalone-app", 1400).unwrap();
        assert_eq!(
            core.transport()
                .calls
                .iter()
                .filter(|(_, _, m, _)| m == "StopDiscovery")
                .count(),
            1
        );

        // Another connection is already scanning. BlueZ grants each connection
        // its own StartDiscovery session; releasing ours leaves theirs active.
        let mut tr_ext = MockTransport::new();
        tr_ext.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, true);
        let mut core_ext = BluetoothCore::new(tr_ext, AgentConfig::default());
        core_ext.init(1000).unwrap();
        core_ext
            .start_discovery("standalone-app", None, 1100, Some(10_000))
            .unwrap();
        core_ext.stop_discovery("standalone-app", 1200).unwrap();
        assert_eq!(
            core_ext
                .transport()
                .calls
                .iter()
                .filter(|(_, _, m, _)| m == "StartDiscovery")
                .count(),
            1
        );
        assert_eq!(
            core_ext
                .transport()
                .calls
                .iter()
                .filter(|(_, _, m, _)| m == "StopDiscovery")
                .count(),
            1
        );
        assert!(core_ext.snapshot().scan_active); // external adapter state remains discovering
        assert!(!core_ext.snapshot().scan_owned_by_lume);
    }

    #[test]
    fn discovery_sessions_are_owned_and_released_per_adapter() {
        let mut tr = MockTransport::new();
        tr.insert_adapter(
            "/org/bluez/hci0",
            "14:5A:FC:18:15:D2",
            "built-in",
            true,
            false,
        );
        tr.insert_adapter("/org/bluez/hci1", "AA:00:00:00:00:01", "USB", true, false);
        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();
        core.start_discovery("popup", Some("/org/bluez/hci0"), 1100, Some(10_000))
            .unwrap();
        core.start_discovery("settings", Some("/org/bluez/hci1"), 1200, Some(10_000))
            .unwrap();

        let starts: Vec<_> = core
            .transport()
            .calls
            .iter()
            .filter(|(_, _, method, _)| method == "StartDiscovery")
            .map(|(path, _, _, _)| path.as_str())
            .collect();
        assert_eq!(starts, vec!["/org/bluez/hci0", "/org/bluez/hci1"]);

        core.stop_discovery("popup", 1300).unwrap();
        let stops: Vec<_> = core
            .transport()
            .calls
            .iter()
            .filter(|(_, _, method, _)| method == "StopDiscovery")
            .map(|(path, _, _, _)| path.as_str())
            .collect();
        assert_eq!(stops, vec!["/org/bluez/hci0"]);

        core.select_adapter("/org/bluez/hci1").unwrap();
        assert!(core.snapshot().scan_owned_by_lume);
        core.stop_discovery("settings", 1400).unwrap();
        let stops: Vec<_> = core
            .transport()
            .calls
            .iter()
            .filter(|(_, _, method, _)| method == "StopDiscovery")
            .map(|(path, _, _, _)| path.as_str())
            .collect();
        assert_eq!(stops, vec!["/org/bluez/hci0", "/org/bluez/hci1"]);
    }

    #[test]
    fn bluez_restart_and_legacy_popup_adapter_contract() {
        let mut tr = MockTransport::new();
        tr.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, false);
        tr.insert_device(
            "/org/bluez/hci0/dev_HP",
            "/org/bluez/hci0",
            "AA:BB:CC:DD:EE:01",
            "Headphones",
            "audio-headphones",
            true,
            true,
            Some(84),
        );
        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();
        core.register_client("standalone-app");
        core.ensure_agent_registered(1020).unwrap();
        // Start an in-flight disconnect so it is Pending when BlueZ stops.
        let op = core
            .disconnect_device("/org/bluez/hci0/dev_HP", 1050)
            .unwrap();
        assert_eq!(op.phase, OperationPhase::Pending);

        let legacy = core.snapshot().to_legacy_popup_value();
        assert_eq!(legacy["version"], 1);
        assert_eq!(legacy["connected_count"], 1);
        assert_eq!(legacy["tooltip"], "Bluetooth: Headphones • 84%");

        // BlueZ disappears -> ops fail cleanly, agent_registered resets.
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::BluezOwnerChanged { has_owner: false });
        let down = core.poll_and_process(0, 1100).unwrap();
        assert!(!down.bluez_available);
        assert!(!down.agent_registered);
        assert_eq!(
            down.pending_ops[0].error_code,
            Some(ErrorCode::BluezUnavailable)
        );

        // BlueZ comes back -> resyncs objects & re-registers agent cleanly.
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::BluezOwnerChanged { has_owner: true });
        let up = core.poll_and_process(0, 1500).unwrap();
        assert!(up.bluez_available);
        assert_eq!(up.adapters.len(), 1);
        assert!(up.agent_registered);
    }

    #[test]
    fn rejects_invalid_alias_and_agent_without_frontend() {
        let mut tr = MockTransport::new();
        tr.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, false);
        tr.insert_device(
            "/org/bluez/hci0/dev_1",
            "/org/bluez/hci0",
            "AA:BB:CC:DD:EE:01",
            "Speaker",
            "audio-card",
            true,
            false,
            None,
        );
        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();

        // Invalid alias rejected before calling D-Bus.
        let err = core
            .rename_device("/org/bluez/hci0/dev_1", "bad\nname", 1100)
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert!(core.transport().prop_sets.is_empty());

        // Unexpected incoming agent call when NO frontend is registered -> safely rejected!
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::AgentCall {
                call_id: 99,
                device_path: "/org/bluez/hci0/dev_1".into(),
                auth: AuthRequestKind::RequestAuthorization,
            });
        let snap = core.poll_and_process(0, 1200).unwrap();
        assert!(snap.active_prompt.is_none());
        assert_eq!(
            core.transport().agent_replies,
            vec![(99, Err(ErrorCode::AuthRejected))]
        );
    }

    #[test]
    fn device_removal_mid_pair_and_bounded_discovered_eviction_and_validation() {
        let mut tr = MockTransport::new();
        tr.insert_adapter("/org/bluez/hci0", "14:5A:FC:18:15:D2", "t14", true, false);
        tr.insert_device(
            "/org/bluez/hci0/dev_PAIRED",
            "/org/bluez/hci0",
            "AA:00:00:00:00:01",
            "Paired Keyboard",
            "input-keyboard",
            true,
            false,
            None,
        );
        tr.insert_device(
            "/org/bluez/hci0/dev_PAIRING",
            "/org/bluez/hci0",
            "AA:00:00:00:00:02",
            "New Buds",
            "audio-headphones",
            false,
            false,
            None,
        );
        let mut core = BluetoothCore::new(tr, AgentConfig::default());
        core.init(1000).unwrap();
        core.register_client("app");

        // Pair starts, prompt arrives, then device vanishes mid-pair -> prompt & op cleaned cleanly.
        let pair_op = core
            .pair_device("/org/bluez/hci0/dev_PAIRING", "app", 1100)
            .unwrap();
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::AgentCall {
                call_id: 77,
                device_path: "/org/bluez/hci0/dev_PAIRING".into(),
                auth: AuthRequestKind::RequestPasskey,
            });
        let s1 = core.poll_and_process(0, 1150).unwrap();
        let prompt_id = s1.active_prompt.unwrap().request_id;
        // Out-of-range passkey must be rejected without closing BlueZ prompt.
        let bad_key = core
            .submit_agent_reply(prompt_id, AgentReply::Passkey(1_234_567), 1160)
            .unwrap_err();
        assert_eq!(bad_key.code, ErrorCode::InvalidInput);
        assert!(core.snapshot().active_prompt.is_some());

        core.transport_mut()
            .pending_events
            .push_back(BusEvent::InterfacesRemoved {
                object_path: "/org/bluez/hci0/dev_PAIRING".into(),
                interfaces: vec!["org.bluez.Device1".into()],
            });
        let s2 = core.poll_and_process(0, 1200).unwrap();
        assert!(s2.active_prompt.is_none());
        let failed = s2.pending_ops.iter().find(|o| o.id == pair_op.id).unwrap();
        assert_eq!(failed.phase, OperationPhase::Failed);
        assert_eq!(failed.error_code, Some(ErrorCode::DeviceNotFound));

        // RemoveDevice transitions to Confirmed on InterfacesRemoved.
        let rem_op = core
            .remove_device("/org/bluez/hci0/dev_PAIRED", 1300)
            .unwrap();
        assert_eq!(rem_op.phase, OperationPhase::Pending);
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::InterfacesRemoved {
                object_path: "/org/bluez/hci0/dev_PAIRED".into(),
                interfaces: vec!["org.bluez.Device1".into()],
            });
        let s3 = core.poll_and_process(0, 1400).unwrap();
        assert_eq!(
            s3.pending_ops
                .iter()
                .find(|o| o.id == rem_op.id)
                .unwrap()
                .phase,
            OperationPhase::Confirmed
        );
        assert!(!s3
            .devices
            .iter()
            .any(|d| d.path == "/org/bluez/hci0/dev_PAIRED"));

        // Re-add one paired device and flood 140 unpaired discovered devices -> paired stays, discovered bounded <= 128.
        let mut p_ifaces = BTreeMap::new();
        let mut p_props = BTreeMap::new();
        p_props.insert("Address".into(), DbusVal::Str("CC:00:00:00:00:01".into()));
        p_props.insert("Alias".into(), DbusVal::Str("KeepMe".into()));
        p_props.insert(
            "Adapter".into(),
            DbusVal::ObjectPath("/org/bluez/hci0".into()),
        );
        p_props.insert("Paired".into(), DbusVal::Bool(true));
        p_ifaces.insert("org.bluez.Device1".into(), p_props);
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::InterfacesAdded {
                object_path: "/org/bluez/hci0/dev_KEEP".into(),
                interfaces: p_ifaces,
            });
        for idx in 0..140u32 {
            let mut d_ifaces = BTreeMap::new();
            let mut d_props = BTreeMap::new();
            d_props.insert(
                "Address".into(),
                DbusVal::Str(format!("DD:00:00:00:{:02X}:{:02X}", idx >> 8, idx & 0xff)),
            );
            d_props.insert("Name".into(), DbusVal::Str(format!("Beacon {idx}")));
            d_props.insert(
                "Adapter".into(),
                DbusVal::ObjectPath("/org/bluez/hci0".into()),
            );
            d_props.insert("Paired".into(), DbusVal::Bool(false));
            d_ifaces.insert("org.bluez.Device1".into(), d_props);
            core.transport_mut()
                .pending_events
                .push_back(BusEvent::InterfacesAdded {
                    object_path: format!("/org/bluez/hci0/dev_D_{idx}"),
                    interfaces: d_ifaces,
                });
        }
        let s4 = core.poll_and_process(0, 1500).unwrap();
        assert!(s4
            .devices
            .iter()
            .any(|d| d.path == "/org/bluez/hci0/dev_KEEP"));
        let unpaired_count = s4
            .devices
            .iter()
            .filter(|d| !d.paired && !d.connected)
            .count();
        assert!(
            unpaired_count <= 128,
            "expected <= 128 unpaired, got {unpaired_count}"
        );
    }

    #[test]
    fn resync_required_event_triggers_authoritative_snapshot_refresh() {
        let mut core = BluetoothCore::new(MockTransport::new(), AgentConfig::default());
        core.init(1000).unwrap();

        let mut new_dev = PropertyMap::new();
        new_dev.insert(
            "Adapter".into(),
            DbusVal::ObjectPath("/org/bluez/hci0".into()),
        );
        new_dev.insert("Address".into(), DbusVal::Str("11:22:33:44:55:99".into()));
        new_dev.insert("Alias".into(), DbusVal::Str("Resynced Earbuds".into()));
        new_dev.insert("Paired".into(), DbusVal::Bool(true));
        new_dev.insert("Connected".into(), DbusVal::Bool(true));
        let mut ifaces = InterfaceMap::new();
        ifaces.insert("org.bluez.Device1".into(), new_dev);
        core.transport_mut()
            .objects
            .insert("/org/bluez/hci0/dev_11_22_33_44_55_99".into(), ifaces);
        core.transport_mut()
            .pending_events
            .push_back(BusEvent::ResyncRequired);

        let snap = core.poll_and_process(0, 1100).unwrap();
        assert!(snap
            .devices
            .iter()
            .any(|d| d.path == "/org/bluez/hci0/dev_11_22_33_44_55_99" && d.connected));
    }
}

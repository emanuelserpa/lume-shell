use crate::transport::{
    AgentMethodReply, BluezTransport, BusEvent, DbusArg, DbusVal, TransportError,
};
use crate::types::{
    derive_device_category, has_audio_capability, AdapterInfo, AgentConfig, AgentPrompt,
    AgentReply, AuthRequestKind, CoreError, CoreSnapshot, DeviceInfo, ErrorCode, InterfaceMap,
    ManagedObjects, OperationKind, OperationPhase, PendingOperation, PropertyMap, LUME_AGENT_PATH,
    VERSION,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub use crate::transport::BluezTransport as _;

pub const DEFAULT_DISCOVERY_TTL_MS: u64 = 30_000;
pub const DEFAULT_OP_TIMEOUT_MS: u64 = 25_000;
pub const DEFAULT_PAIR_TIMEOUT_MS: u64 = 45_000;
pub const DEFAULT_AUTH_PROMPT_TIMEOUT_MS: u64 = 35_000;

const MAX_DISCOVERED_UNPAIRED: usize = 128;
const MAX_PENDING_OPS: usize = 32;
const MAX_ERROR_HISTORY: usize = 16;

fn dict_str<'a>(map: &'a PropertyMap, key: &str) -> &'a str {
    map.get(key).and_then(DbusVal::as_str).unwrap_or("")
}

fn dict_bool(map: &PropertyMap, key: &str) -> bool {
    map.get(key).and_then(DbusVal::as_bool).unwrap_or(false)
}

fn dict_u32(map: &PropertyMap, key: &str) -> u32 {
    map.get(key).and_then(DbusVal::as_u32).unwrap_or(0)
}

fn dict_i16_opt(map: &PropertyMap, key: &str) -> Option<i16> {
    map.get(key).and_then(DbusVal::as_i16)
}

fn dict_uuids(map: &PropertyMap, key: &str) -> Vec<String> {
    map.get(key)
        .and_then(DbusVal::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn valid_bluez_path(path: &str) -> bool {
    path.starts_with("/org/bluez/") && !path.contains("..") && !path.contains('\0')
}

fn parse_adapter(path: &str, props: &PropertyMap) -> AdapterInfo {
    let address = dict_str(props, "Address").to_string();
    let name = dict_str(props, "Name").to_string();
    let alias_raw = dict_str(props, "Alias");
    let alias = if !alias_raw.is_empty() {
        alias_raw.to_string()
    } else if !name.is_empty() {
        name.clone()
    } else {
        address.clone()
    };
    AdapterInfo {
        path: path.to_string(),
        address,
        name,
        alias,
        powered: dict_bool(props, "Powered"),
        discovering: dict_bool(props, "Discovering"),
        discoverable: dict_bool(props, "Discoverable"),
        discoverable_timeout: dict_u32(props, "DiscoverableTimeout"),
        pairable: dict_bool(props, "Pairable"),
        pairable_timeout: dict_u32(props, "PairableTimeout"),
    }
}

fn parse_device(path: &str, ifaces: &InterfaceMap) -> Option<DeviceInfo> {
    let dev = ifaces.get("org.bluez.Device1")?;
    let address = dict_str(dev, "Address").to_string();
    if address.is_empty() {
        return None;
    }
    let adapter_path = dict_str(dev, "Adapter").to_string();
    let name = dict_str(dev, "Name").to_string();
    let alias_raw = dict_str(dev, "Alias");
    let alias = if !alias_raw.is_empty() {
        alias_raw.to_string()
    } else if !name.is_empty() {
        name.clone()
    } else {
        address.clone()
    };
    let icon = dict_str(dev, "Icon").to_string();
    let class = dict_u32(dev, "Class");
    let uuids = dict_uuids(dev, "UUIDs");
    let display = if !alias.is_empty() { &alias } else { &name };
    let category = derive_device_category(&icon, class, display);
    let has_audio = has_audio_capability(&uuids, &icon, class);
    let battery = ifaces
        .get("org.bluez.Battery1")
        .and_then(|b| b.get("Percentage"))
        .and_then(DbusVal::as_u8)
        .filter(|&p| p <= 100);

    Some(DeviceInfo {
        path: path.to_string(),
        adapter_path,
        address,
        name,
        alias,
        icon,
        class,
        category,
        paired: dict_bool(dev, "Paired"),
        trusted: dict_bool(dev, "Trusted"),
        blocked: dict_bool(dev, "Blocked"),
        connected: dict_bool(dev, "Connected"),
        pairing: false,
        rssi: dict_i16_opt(dev, "RSSI"),
        battery,
        uuids,
        has_audio,
    })
}

struct ActivePromptRecord {
    call_id: u64,
    is_display_only: bool,
    prompt: AgentPrompt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpExpectation {
    expected_bool: Option<bool>,
    expected_str: Option<String>,
    initiator_client_id: Option<String>,
}

pub struct BluetoothCore<T: BluezTransport> {
    transport: T,
    agent_config: AgentConfig,
    bluez_available: bool,
    adapters: BTreeMap<String, AdapterInfo>,
    active_adapter_path: Option<String>,
    devices: BTreeMap<String, DeviceInfo>,
    discovered_order: VecDeque<String>,
    pending_ops: Vec<PendingOperation>,
    op_expectations: BTreeMap<u64, OpExpectation>,
    next_op_id: u64,
    next_prompt_id: u64,
    scan_leases: BTreeMap<String, (String, u64)>, // client_id -> (adapter_path, expires_at_ms)
    discovery_owned_by_lume: BTreeSet<String>,    // per-adapter sessions started by this connection
    agent_registered: bool,
    active_prompt: Option<ActivePromptRecord>,
    active_clients: BTreeSet<String>,
    errors: VecDeque<CoreError>,
}

impl<T: BluezTransport> BluetoothCore<T> {
    pub fn new(transport: T, agent_config: AgentConfig) -> Self {
        Self {
            transport,
            agent_config,
            bluez_available: false,
            adapters: BTreeMap::new(),
            active_adapter_path: None,
            devices: BTreeMap::new(),
            discovered_order: VecDeque::new(),
            pending_ops: Vec::new(),
            op_expectations: BTreeMap::new(),
            next_op_id: 1,
            next_prompt_id: 1,
            scan_leases: BTreeMap::new(),
            discovery_owned_by_lume: BTreeSet::new(),
            agent_registered: false,
            active_prompt: None,
            active_clients: BTreeSet::new(),
            errors: VecDeque::new(),
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn register_client(&mut self, client_id: &str) {
        if !client_id.trim().is_empty() {
            self.active_clients.insert(client_id.to_string());
        }
    }

    pub fn unregister_client(&mut self, client_id: &str, now_ms: u64) {
        self.active_clients.remove(client_id);
        let _ = self.stop_discovery(client_id, now_ms);
        if self.active_clients.is_empty() {
            if let Some(active) = self.active_prompt.take() {
                if !active.is_display_only {
                    let _ = self
                        .transport
                        .reply_agent_call(active.call_id, Err(ErrorCode::AuthCanceled));
                }
            }
            if self.agent_registered {
                let _ = self.transport.unregister_agent(LUME_AGENT_PATH);
                self.agent_registered = false;
            }
        }
    }

    pub fn init(&mut self, now_ms: u64) -> Result<CoreSnapshot, CoreError> {
        match self.sync_from_bluez(now_ms) {
            Ok(()) => Ok(self.snapshot()),
            Err(err) => Err(err),
        }
    }

    pub fn sync_from_bluez(&mut self, now_ms: u64) -> Result<(), CoreError> {
        let objects = self.transport.get_managed_objects().map_err(|e| {
            let code = e.to_error_code();
            if code == ErrorCode::BluezUnavailable {
                self.bluez_available = false;
                self.adapters.clear();
                self.devices.clear();
                self.active_adapter_path = None;
            }
            let err = CoreError {
                code,
                detail: e.message,
                target_path: None,
                at_ms: now_ms,
            };
            self.push_error(err.clone());
            err
        })?;
        self.bluez_available = true;
        self.rebuild_from_objects(&objects);
        self.reconcile_pending_ops(now_ms);
        Ok(())
    }

    fn rebuild_from_objects(&mut self, objects: &ManagedObjects) {
        let prev_active = self.active_adapter_path.clone();
        self.adapters.clear();
        self.devices.clear();
        self.discovered_order.clear();

        for (path, ifaces) in objects {
            if let Some(props) = ifaces.get("org.bluez.Adapter1") {
                self.adapters
                    .insert(path.clone(), parse_adapter(path, props));
            }
            if let Some(dev) = parse_device(path, ifaces) {
                let is_unpaired = !dev.paired && !dev.connected;
                self.devices.insert(path.clone(), dev);
                if is_unpaired {
                    self.track_discovered(path.clone());
                }
            }
        }

        if let Some(prev) = prev_active {
            if self.adapters.contains_key(&prev) {
                self.active_adapter_path = Some(prev);
                return;
            }
        }
        self.active_adapter_path = self.adapters.keys().next().cloned();
    }

    fn track_discovered(&mut self, path: String) {
        if !self.discovered_order.iter().any(|p| p == &path) {
            self.discovered_order.push_back(path);
        }
        while self.discovered_order.len() > MAX_DISCOVERED_UNPAIRED {
            let Some(oldest) = self.discovered_order.pop_front() else {
                break;
            };
            if let Some(dev) = self.devices.get(&oldest) {
                if !dev.paired && !dev.connected && !dev.pairing {
                    self.devices.remove(&oldest);
                    continue;
                }
            }
        }
    }

    fn push_error(&mut self, err: CoreError) {
        if self.errors.len() >= MAX_ERROR_HISTORY {
            self.errors.pop_front();
        }
        self.errors.push_back(err);
    }

    pub fn select_adapter(&mut self, adapter_path: &str) -> Result<(), ErrorCode> {
        if !self.bluez_available {
            return Err(ErrorCode::BluezUnavailable);
        }
        if !self.adapters.contains_key(adapter_path) {
            return Err(ErrorCode::NoAdapter);
        }
        self.active_adapter_path = Some(adapter_path.to_string());
        Ok(())
    }

    pub fn set_powered(
        &mut self,
        adapter_path: Option<&str>,
        enabled: bool,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let adapter = self.resolve_adapter(adapter_path, now_ms)?;
        let current = self.adapters.get(&adapter).map(|a| a.powered);
        let op = self.begin_op(
            OperationKind::Power,
            &adapter,
            &adapter,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(enabled),
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        if let Err(err) = self.transport.set_property(
            &adapter,
            "org.bluez.Adapter1",
            "Powered",
            DbusArg::Bool(enabled),
            5000,
        ) {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if current == Some(enabled) {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn set_discoverable(
        &mut self,
        adapter_path: Option<&str>,
        enabled: bool,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let adapter = self.resolve_powered_adapter(adapter_path, now_ms)?;
        let current = self.adapters.get(&adapter).map(|a| a.discoverable);
        let op = self.begin_op(
            OperationKind::Discoverable,
            &adapter,
            &adapter,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(enabled),
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        if let Err(err) = self.transport.set_property(
            &adapter,
            "org.bluez.Adapter1",
            "Discoverable",
            DbusArg::Bool(enabled),
            4000,
        ) {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if current == Some(enabled) {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn set_pairable(
        &mut self,
        adapter_path: Option<&str>,
        enabled: bool,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let adapter = self.resolve_powered_adapter(adapter_path, now_ms)?;
        let current = self.adapters.get(&adapter).map(|a| a.pairable);
        let op = self.begin_op(
            OperationKind::Pairable,
            &adapter,
            &adapter,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(enabled),
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        if let Err(err) = self.transport.set_property(
            &adapter,
            "org.bluez.Adapter1",
            "Pairable",
            DbusArg::Bool(enabled),
            4000,
        ) {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if current == Some(enabled) {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn start_discovery(
        &mut self,
        client_id: &str,
        adapter_path: Option<&str>,
        now_ms: u64,
        ttl_ms: Option<u64>,
    ) -> Result<(), CoreError> {
        if client_id.trim().is_empty() {
            return Err(CoreError {
                code: ErrorCode::InvalidInput,
                detail: "client_id cannot be empty".to_string(),
                target_path: None,
                at_ms: now_ms,
            });
        }
        let adapter = self.resolve_powered_adapter(adapter_path, now_ms)?;
        let ttl = ttl_ms.unwrap_or(DEFAULT_DISCOVERY_TTL_MS).max(1000);
        let expires_at = now_ms.saturating_add(ttl);

        self.register_client(client_id);

        if let Some((old_adapter, _)) = self.scan_leases.get(client_id).cloned() {
            if old_adapter != adapter {
                self.scan_leases.remove(client_id);
                if !self
                    .scan_leases
                    .values()
                    .any(|(leased, _)| leased == &old_adapter)
                {
                    self.stop_owned_discovery(&old_adapter, now_ms)?;
                }
            }
        }

        if !self.discovery_owned_by_lume.contains(&adapter) {
            self.transport
                .call_method(&adapter, "org.bluez.Adapter1", "StartDiscovery", &[], 5000)
                .map_err(|e| {
                    let ce = CoreError {
                        code: e.to_error_code(),
                        detail: e.message,
                        target_path: Some(adapter.clone()),
                        at_ms: now_ms,
                    };
                    self.push_error(ce.clone());
                    ce
                })?;
            self.discovery_owned_by_lume.insert(adapter.clone());
        }

        self.scan_leases
            .insert(client_id.to_string(), (adapter, expires_at));
        Ok(())
    }

    pub fn stop_discovery(&mut self, client_id: &str, now_ms: u64) -> Result<(), CoreError> {
        let removed = self.scan_leases.remove(client_id);
        let Some((adapter, _)) = removed else {
            return Ok(());
        };
        if self
            .scan_leases
            .values()
            .any(|(leased, _)| leased == &adapter)
        {
            return Ok(());
        }
        self.stop_owned_discovery(&adapter, now_ms)
    }

    fn stop_owned_discovery(&mut self, adapter: &str, now_ms: u64) -> Result<(), CoreError> {
        if !self.discovery_owned_by_lume.remove(adapter) {
            return Ok(());
        }
        let is_powered = self
            .adapters
            .get(adapter)
            .map(|a| a.powered)
            .unwrap_or(false);
        if !is_powered {
            return Ok(());
        }
        if let Err(err) =
            self.transport
                .call_method(adapter, "org.bluez.Adapter1", "StopDiscovery", &[], 4000)
        {
            let code = err.to_error_code();
            if !matches!(
                code,
                ErrorCode::AdapterOff | ErrorCode::DeviceNotFound | ErrorCode::BluezUnavailable
            ) {
                let ce = CoreError {
                    code,
                    detail: err.message,
                    target_path: Some(adapter.to_string()),
                    at_ms: now_ms,
                };
                self.push_error(ce.clone());
                return Err(ce);
            }
        }
        Ok(())
    }

    pub fn ensure_agent_registered(&mut self, now_ms: u64) -> Result<(), CoreError> {
        if self.agent_registered {
            return Ok(());
        }
        self.transport
            .register_agent(LUME_AGENT_PATH, &self.agent_config.capability)
            .map_err(|e| {
                let ce = CoreError {
                    code: e.to_error_code(),
                    detail: e.message,
                    target_path: Some(LUME_AGENT_PATH.to_string()),
                    at_ms: now_ms,
                };
                self.push_error(ce.clone());
                ce
            })?;
        self.agent_registered = true;
        if self.agent_config.request_default_agent {
            if let Err(e) = self.transport.request_default_agent(LUME_AGENT_PATH) {
                let ce = CoreError {
                    code: e.to_error_code(),
                    detail: e.message,
                    target_path: Some(LUME_AGENT_PATH.to_string()),
                    at_ms: now_ms,
                };
                self.push_error(ce);
            }
        }
        Ok(())
    }

    pub fn connect_device(
        &mut self,
        device_path: &str,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        let already = dev.connected;
        let op = self.begin_op(
            OperationKind::Connect,
            device_path,
            &dev.adapter_path,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(true),
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        // Explicit policy: connect NEVER modifies Trusted automatically.
        if let Err(err) =
            self.transport
                .call_method(device_path, "org.bluez.Device1", "Connect", &[], 20_000)
        {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if already {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn disconnect_device(
        &mut self,
        device_path: &str,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        let already = !dev.connected;
        let op = self.begin_op(
            OperationKind::Disconnect,
            device_path,
            &dev.adapter_path,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(false),
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        if let Err(err) =
            self.transport
                .call_method(device_path, "org.bluez.Device1", "Disconnect", &[], 10_000)
        {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if already {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn pair_device(
        &mut self,
        device_path: &str,
        client_id: &str,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        if client_id.trim().is_empty() {
            return Err(CoreError {
                code: ErrorCode::InvalidInput,
                detail: "client_id required to pair".to_string(),
                target_path: Some(device_path.to_string()),
                at_ms: now_ms,
            });
        }
        self.register_client(client_id);
        if self.agent_config.register_on_demand {
            self.ensure_agent_registered(now_ms)?;
        }
        let already = dev.paired;
        let adapter_path = dev.adapter_path.clone();
        let op = self.begin_op(
            OperationKind::Pair,
            device_path,
            &adapter_path,
            now_ms,
            DEFAULT_PAIR_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(true),
                expected_str: None,
                initiator_client_id: Some(client_id.to_string()),
            },
        )?;
        if let Some(d) = self.devices.get_mut(device_path) {
            d.pairing = !already;
        }
        if let Err(err) =
            self.transport
                .call_method(device_path, "org.bluez.Device1", "Pair", &[], 35_000)
        {
            if let Some(d) = self.devices.get_mut(device_path) {
                d.pairing = false;
            }
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if already {
            if let Some(d) = self.devices.get_mut(device_path) {
                d.pairing = false;
            }
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn cancel_pairing(&mut self, device_path: &str, now_ms: u64) -> Result<(), CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        if let Some(active) = self.active_prompt.take() {
            if active.prompt.device_path == device_path && !active.is_display_only {
                let _ = self
                    .transport
                    .reply_agent_call(active.call_id, Err(ErrorCode::AuthCanceled));
            }
        }
        let res = self.transport.call_method(
            device_path,
            "org.bluez.Device1",
            "CancelPairing",
            &[],
            5000,
        );
        if let Some(d) = self.devices.get_mut(&dev.path) {
            d.pairing = false;
        }
        for op in &mut self.pending_ops {
            if op.target_path == device_path
                && op.kind == OperationKind::Pair
                && matches!(
                    op.phase,
                    OperationPhase::Requested | OperationPhase::Pending
                )
            {
                op.phase = OperationPhase::Cancelled;
                op.error_code = Some(ErrorCode::AuthCanceled);
                self.op_expectations.remove(&op.id);
            }
        }
        res.map_err(|e| CoreError {
            code: e.to_error_code(),
            detail: e.message,
            target_path: Some(device_path.to_string()),
            at_ms: now_ms,
        })
    }

    pub fn set_trusted(
        &mut self,
        device_path: &str,
        trusted: bool,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        let already = dev.trusted == trusted;
        let kind = if trusted {
            OperationKind::Trust
        } else {
            OperationKind::Untrust
        };
        let op = self.begin_op(
            kind,
            device_path,
            &dev.adapter_path,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: Some(trusted),
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        if let Err(err) = self.transport.set_property(
            device_path,
            "org.bluez.Device1",
            "Trusted",
            DbusArg::Bool(trusted),
            4000,
        ) {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if already {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn rename_device(
        &mut self,
        device_path: &str,
        new_alias: &str,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        let trimmed = new_alias.trim();
        if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(|c| c.is_control()) {
            return Err(CoreError {
                code: ErrorCode::InvalidInput,
                detail: "invalid device alias".to_string(),
                target_path: Some(device_path.to_string()),
                at_ms: now_ms,
            });
        }
        let already = dev.alias == trimmed;
        let op = self.begin_op(
            OperationKind::Rename,
            device_path,
            &dev.adapter_path,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: None,
                expected_str: Some(trimmed.to_string()),
                initiator_client_id: None,
            },
        )?;
        if let Err(err) = self.transport.set_property(
            device_path,
            "org.bluez.Device1",
            "Alias",
            DbusArg::Str(trimmed.to_string()),
            4000,
        ) {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        if already {
            return Ok(self.confirm_op(op.id));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn remove_device(
        &mut self,
        device_path: &str,
        now_ms: u64,
    ) -> Result<PendingOperation, CoreError> {
        let dev = self.validate_device_on_powered_adapter(device_path, now_ms)?;
        let adapter_path = dev.adapter_path.clone();
        let op = self.begin_op(
            OperationKind::Remove,
            device_path,
            &adapter_path,
            now_ms,
            DEFAULT_OP_TIMEOUT_MS,
            OpExpectation {
                expected_bool: None,
                expected_str: None,
                initiator_client_id: None,
            },
        )?;
        if let Err(err) = self.transport.call_method(
            &adapter_path,
            "org.bluez.Adapter1",
            "RemoveDevice",
            &[DbusArg::ObjectPath(device_path.to_string())],
            8000,
        ) {
            return Err(self.fail_op(op.id, err, now_ms));
        }
        Ok(self.op_by_id(op.id).unwrap_or(op))
    }

    pub fn submit_agent_reply(
        &mut self,
        request_id: u64,
        reply: AgentReply,
        now_ms: u64,
    ) -> Result<(), CoreError> {
        let Some(active) = self.active_prompt.as_ref() else {
            return Err(CoreError {
                code: ErrorCode::DeviceNotFound,
                detail: "no active agent request".to_string(),
                target_path: None,
                at_ms: now_ms,
            });
        };
        if active.prompt.request_id != request_id {
            return Err(CoreError {
                code: ErrorCode::InvalidInput,
                detail: "mismatched agent request_id".to_string(),
                target_path: None,
                at_ms: now_ms,
            });
        }
        let call_id = active.call_id;
        let is_display_only = active.is_display_only;
        let dev_path = active.prompt.device_path.clone();
        let auth_kind = active.prompt.auth.clone();

        if is_display_only {
            if matches!(reply, AgentReply::Cancel | AgentReply::Reject) {
                self.active_prompt = None;
                return self.cancel_pairing(&dev_path, now_ms);
            }
            self.active_prompt = None;
            return Ok(());
        }

        let transport_reply: Result<AgentMethodReply, ErrorCode> = match (&auth_kind, reply) {
            (AuthRequestKind::RequestPinCode, AgentReply::PinCode(pin)) => {
                if pin.is_empty()
                    || pin.len() > 16
                    || pin.contains('\0')
                    || pin.chars().any(|c| c.is_control())
                {
                    return Err(CoreError {
                        code: ErrorCode::InvalidInput,
                        detail: "PIN must be 1..=16 non-control characters".to_string(),
                        target_path: Some(dev_path),
                        at_ms: now_ms,
                    });
                }
                Ok(AgentMethodReply::PinCode(pin))
            }
            (AuthRequestKind::RequestPasskey, AgentReply::Passkey(key)) => {
                if key > 999_999 {
                    return Err(CoreError {
                        code: ErrorCode::InvalidInput,
                        detail: "passkey must be 0..=999999".to_string(),
                        target_path: Some(dev_path),
                        at_ms: now_ms,
                    });
                }
                Ok(AgentMethodReply::Passkey(key))
            }
            (
                AuthRequestKind::RequestConfirmation { .. }
                | AuthRequestKind::RequestAuthorization
                | AuthRequestKind::AuthorizeService { .. },
                AgentReply::Accept,
            ) => Ok(AgentMethodReply::Void),
            (_, AgentReply::Cancel) => Err(ErrorCode::AuthCanceled),
            (_, AgentReply::Reject) => Err(ErrorCode::AuthRejected),
            _ => {
                return Err(CoreError {
                    code: ErrorCode::InvalidInput,
                    detail: "reply variant incompatible with auth prompt".to_string(),
                    target_path: Some(dev_path),
                    at_ms: now_ms,
                });
            }
        };

        self.active_prompt = None;
        self.transport
            .reply_agent_call(call_id, transport_reply)
            .map_err(|e| {
                let ce = CoreError {
                    code: e.to_error_code(),
                    detail: e.message,
                    target_path: Some(dev_path),
                    at_ms: now_ms,
                };
                self.push_error(ce.clone());
                ce
            })
    }

    pub fn poll_and_process(
        &mut self,
        wait_ms: i32,
        now_ms: u64,
    ) -> Result<CoreSnapshot, CoreError> {
        let events = self.transport.poll_events(wait_ms).map_err(|e| {
            let code = e.to_error_code();
            if code == ErrorCode::BluezUnavailable {
                self.handle_bluez_lost(now_ms);
            }
            let ce = CoreError {
                code,
                detail: e.message,
                target_path: None,
                at_ms: now_ms,
            };
            self.push_error(ce.clone());
            ce
        })?;
        for ev in events {
            self.apply_event(ev, now_ms);
        }
        self.tick(now_ms);
        Ok(self.snapshot())
    }

    pub fn tick(&mut self, now_ms: u64) {
        // Expire stale discovery leases cleanly.
        let expired_clients: Vec<String> = self
            .scan_leases
            .iter()
            .filter_map(|(cid, (_, exp))| (*exp <= now_ms).then(|| cid.clone()))
            .collect();
        for cid in expired_clients {
            let _ = self.stop_discovery(&cid, now_ms);
        }

        // Expire timed-out agent prompts safely (never block BlueZ forever).
        if let Some(active) = self.active_prompt.as_ref() {
            if active.prompt.expires_at_ms <= now_ms {
                let call_id = active.call_id;
                let is_display = active.is_display_only;
                let dev_path = active.prompt.device_path.clone();
                self.active_prompt = None;
                if !is_display {
                    let _ = self
                        .transport
                        .reply_agent_call(call_id, Err(ErrorCode::AuthTimeout));
                }
                self.push_error(CoreError {
                    code: ErrorCode::AuthTimeout,
                    detail: "authentication prompt timed out".to_string(),
                    target_path: Some(dev_path),
                    at_ms: now_ms,
                });
            }
        }

        // Expire stuck pending operations so UI controls cannot stay disabled forever.
        for op in &mut self.pending_ops {
            if matches!(
                op.phase,
                OperationPhase::Requested | OperationPhase::Pending
            ) && op.deadline_ms <= now_ms
            {
                op.phase = OperationPhase::Failed;
                let code = match op.kind {
                    OperationKind::Pair => ErrorCode::AuthTimeout,
                    _ => ErrorCode::ConnectionFailed,
                };
                op.error_code = Some(code);
                op.error_detail =
                    Some("operation timed out waiting for BlueZ state change".to_string());
                self.op_expectations.remove(&op.id);
                if op.kind == OperationKind::Pair {
                    if let Some(d) = self.devices.get_mut(&op.target_path) {
                        d.pairing = false;
                    }
                }
            }
        }
    }

    fn apply_event(&mut self, event: BusEvent, now_ms: u64) {
        match event {
            BusEvent::InterfacesAdded {
                object_path,
                interfaces,
            } => {
                if let Some(props) = interfaces.get("org.bluez.Adapter1") {
                    self.adapters
                        .insert(object_path.clone(), parse_adapter(&object_path, props));
                    if self.active_adapter_path.is_none() {
                        self.active_adapter_path = Some(object_path.clone());
                    }
                }
                if let Some(dev) = parse_device(&object_path, &interfaces) {
                    let is_unpaired = !dev.paired && !dev.connected;
                    self.devices.insert(object_path.clone(), dev);
                    if is_unpaired {
                        self.track_discovered(object_path);
                    }
                } else if let Some(bat_props) = interfaces.get("org.bluez.Battery1") {
                    if let Some(dev) = self.devices.get_mut(&object_path) {
                        dev.battery = bat_props
                            .get("Percentage")
                            .and_then(DbusVal::as_u8)
                            .filter(|&p| p <= 100);
                    }
                }
                self.reconcile_pending_ops(now_ms);
            }
            BusEvent::InterfacesRemoved {
                object_path,
                interfaces,
            } => {
                if interfaces.iter().any(|i| i == "org.bluez.Battery1") {
                    if let Some(dev) = self.devices.get_mut(&object_path) {
                        dev.battery = None;
                    }
                }
                if interfaces.iter().any(|i| i == "org.bluez.Device1") {
                    self.devices.remove(&object_path);
                    self.discovered_order.retain(|p| p != &object_path);
                    if let Some(active) = self.active_prompt.as_ref() {
                        if active.prompt.device_path == object_path {
                            let call_id = active.call_id;
                            let is_display = active.is_display_only;
                            self.active_prompt = None;
                            if !is_display {
                                let _ = self
                                    .transport
                                    .reply_agent_call(call_id, Err(ErrorCode::DeviceNotFound));
                            }
                        }
                    }
                    self.handle_device_removed_ops(&object_path, now_ms);
                }
                if interfaces.iter().any(|i| i == "org.bluez.Adapter1") {
                    self.adapters.remove(&object_path);
                    let removed_devs: Vec<String> = self
                        .devices
                        .iter()
                        .filter_map(|(p, d)| (d.adapter_path == object_path).then(|| p.clone()))
                        .collect();
                    for p in &removed_devs {
                        self.devices.remove(p);
                        self.discovered_order.retain(|x| x != p);
                    }
                    self.scan_leases.retain(|_, (ap, _)| ap != &object_path);
                    self.discovery_owned_by_lume.remove(&object_path);
                    if self.active_adapter_path.as_deref() == Some(object_path.as_str()) {
                        self.active_adapter_path = self.adapters.keys().next().cloned();
                    }
                    self.fail_ops_for_adapter(&object_path, ErrorCode::NoAdapter, now_ms);
                }
            }
            BusEvent::PropertiesChanged {
                object_path,
                interface,
                changed,
                invalidated,
            } => {
                self.apply_properties_changed(
                    &object_path,
                    &interface,
                    &changed,
                    &invalidated,
                    now_ms,
                );
                self.reconcile_pending_ops(now_ms);
            }
            BusEvent::BluezOwnerChanged { has_owner } => {
                if !has_owner {
                    self.handle_bluez_lost(now_ms);
                } else {
                    self.bluez_available = true;
                    let _ = self.sync_from_bluez(now_ms);
                    if self.agent_config.register_on_demand && !self.active_clients.is_empty() {
                        let _ = self.ensure_agent_registered(now_ms);
                    }
                }
            }
            BusEvent::AgentCall {
                call_id,
                device_path,
                auth,
            } => {
                self.handle_agent_call(call_id, &device_path, auth, now_ms);
            }
            BusEvent::MethodFailed {
                object_path,
                method,
                error,
            } => {
                self.handle_async_method_failed(&object_path, &method, error, now_ms);
            }
            BusEvent::AgentCancel => {
                if let Some(active) = self.active_prompt.take() {
                    let dev = active.prompt.device_path;
                    if let Some(d) = self.devices.get_mut(&dev) {
                        d.pairing = false;
                    }
                    for op in &mut self.pending_ops {
                        if op.target_path == dev
                            && op.kind == OperationKind::Pair
                            && matches!(
                                op.phase,
                                OperationPhase::Requested | OperationPhase::Pending
                            )
                        {
                            op.phase = OperationPhase::Cancelled;
                            op.error_code = Some(ErrorCode::AuthCanceled);
                            self.op_expectations.remove(&op.id);
                        }
                    }
                }
            }
            BusEvent::AgentRelease => {
                self.agent_registered = false;
                if let Some(active) = self.active_prompt.take() {
                    if !active.is_display_only {
                        let _ = self
                            .transport
                            .reply_agent_call(active.call_id, Err(ErrorCode::AuthCanceled));
                    }
                }
            }
            BusEvent::ResyncRequired => {
                let _ = self.sync_from_bluez(now_ms);
            }
        }
    }

    fn apply_properties_changed(
        &mut self,
        path: &str,
        iface: &str,
        changed: &PropertyMap,
        invalidated: &[String],
        _now_ms: u64,
    ) {
        if iface == "org.bluez.Adapter1" {
            if let Some(adapter) = self.adapters.get_mut(path) {
                if let Some(v) = changed.get("Powered").and_then(DbusVal::as_bool) {
                    adapter.powered = v;
                    if !v {
                        self.scan_leases.retain(|_, (ap, _)| ap != path);
                        self.discovery_owned_by_lume.remove(path);
                    }
                }
                if let Some(v) = changed.get("Discovering").and_then(DbusVal::as_bool) {
                    adapter.discovering = v;
                }
                if let Some(v) = changed.get("Discoverable").and_then(DbusVal::as_bool) {
                    adapter.discoverable = v;
                }
                if let Some(v) = changed.get("DiscoverableTimeout").and_then(DbusVal::as_u32) {
                    adapter.discoverable_timeout = v;
                }
                if let Some(v) = changed.get("Pairable").and_then(DbusVal::as_bool) {
                    adapter.pairable = v;
                }
                if let Some(v) = changed.get("PairableTimeout").and_then(DbusVal::as_u32) {
                    adapter.pairable_timeout = v;
                }
                if let Some(s) = changed.get("Alias").and_then(DbusVal::as_str) {
                    adapter.alias = s.to_string();
                }
            }
        } else if iface == "org.bluez.Device1" {
            if let Some(dev) = self.devices.get_mut(path) {
                if let Some(s) = changed.get("Name").and_then(DbusVal::as_str) {
                    dev.name = s.to_string();
                }
                if let Some(s) = changed.get("Alias").and_then(DbusVal::as_str) {
                    dev.alias = s.to_string();
                }
                if let Some(b) = changed.get("Paired").and_then(DbusVal::as_bool) {
                    dev.paired = b;
                    if b {
                        dev.pairing = false;
                        self.discovered_order.retain(|p| p != path);
                    }
                }
                if let Some(b) = changed.get("Trusted").and_then(DbusVal::as_bool) {
                    dev.trusted = b;
                }
                if let Some(b) = changed.get("Blocked").and_then(DbusVal::as_bool) {
                    dev.blocked = b;
                }
                if let Some(b) = changed.get("Connected").and_then(DbusVal::as_bool) {
                    dev.connected = b;
                    if b {
                        self.discovered_order.retain(|p| p != path);
                    }
                }
                if let Some(s) = changed.get("Icon").and_then(DbusVal::as_str) {
                    dev.icon = s.to_string();
                }
                if let Some(c) = changed.get("Class").and_then(DbusVal::as_u32) {
                    dev.class = c;
                }
                if changed.contains_key("UUIDs") {
                    dev.uuids = dict_uuids(changed, "UUIDs");
                }
                if let Some(r) = changed.get("RSSI").and_then(DbusVal::as_i16) {
                    dev.rssi = Some(r);
                } else if invalidated.iter().any(|k| k == "RSSI") {
                    dev.rssi = None;
                }
                let display = dev.display_name().to_string();
                dev.category = derive_device_category(&dev.icon, dev.class, &display);
                dev.has_audio = has_audio_capability(&dev.uuids, &dev.icon, dev.class);
            }
        } else if iface == "org.bluez.Battery1" {
            if let Some(dev) = self.devices.get_mut(path) {
                if let Some(p) = changed.get("Percentage").and_then(DbusVal::as_u8) {
                    if p <= 100 {
                        dev.battery = Some(p);
                    }
                } else if invalidated.iter().any(|k| k == "Percentage") {
                    dev.battery = None;
                }
            }
        }
    }

    fn handle_agent_call(
        &mut self,
        call_id: u64,
        device_path: &str,
        auth: AuthRequestKind,
        now_ms: u64,
    ) {
        let is_display_only = matches!(
            auth,
            AuthRequestKind::DisplayPinCode { .. } | AuthRequestKind::DisplayPasskey { .. }
        );

        // If no UI client is attached, safely reject interactive requests instead of stalling BlueZ.
        if self.active_clients.is_empty() {
            if !is_display_only {
                let _ = self
                    .transport
                    .reply_agent_call(call_id, Err(ErrorCode::AuthRejected));
            }
            return;
        }

        // Prevent duplicate dialogs: if an interactive prompt is already pending for another call,
        // update only if it is DisplayPasskey for the same device; otherwise reject competing call.
        if let Some(existing) = self.active_prompt.as_mut() {
            if existing.prompt.device_path == device_path && is_display_only {
                existing.prompt.auth = auth;
                existing.prompt.expires_at_ms =
                    now_ms.saturating_add(DEFAULT_AUTH_PROMPT_TIMEOUT_MS);
                return;
            }
            if !is_display_only {
                let _ = self
                    .transport
                    .reply_agent_call(call_id, Err(ErrorCode::AuthRejected));
            }
            return;
        }

        let (dev_name, dev_addr) = self
            .devices
            .get(device_path)
            .map(|d| (d.display_name().to_string(), d.address.clone()))
            .unwrap_or_else(|| (device_path.to_string(), String::new()));

        let initiator = self.pending_ops.iter().rev().find_map(|op| {
            if op.target_path == device_path
                && op.kind == OperationKind::Pair
                && matches!(
                    op.phase,
                    OperationPhase::Requested | OperationPhase::Pending
                )
            {
                self.op_expectations
                    .get(&op.id)
                    .and_then(|e| e.initiator_client_id.clone())
            } else {
                None
            }
        });

        let request_id = self.next_prompt_id;
        self.next_prompt_id = self.next_prompt_id.wrapping_add(1).max(1);

        self.active_prompt = Some(ActivePromptRecord {
            call_id,
            is_display_only,
            prompt: AgentPrompt {
                request_id,
                device_path: device_path.to_string(),
                device_name: dev_name,
                device_address: dev_addr,
                auth,
                initiator_client_id: initiator,
                expires_at_ms: now_ms.saturating_add(DEFAULT_AUTH_PROMPT_TIMEOUT_MS),
            },
        });
    }

    fn handle_async_method_failed(
        &mut self,
        object_path: &str,
        method: &str,
        error: TransportError,
        now_ms: u64,
    ) {
        let code = error.to_error_code();
        if method == "StartDiscovery" {
            self.scan_leases.retain(|_, (ap, _)| ap != object_path);
            self.discovery_owned_by_lume.remove(object_path);
        }
        let mut op_ids = Vec::new();
        for op in &self.pending_ops {
            let matches_op = matches!(
                op.phase,
                OperationPhase::Requested | OperationPhase::Pending
            ) && (op.target_path == object_path
                || (method == "RemoveDevice"
                    && op.adapter_path == object_path
                    && op.kind == OperationKind::Remove));
            if matches_op {
                op_ids.push(op.id);
            }
        }
        if let Some(d) = self.devices.get_mut(object_path) {
            if method == "Pair" {
                d.pairing = false;
            }
        }
        if method == "Pair" {
            if let Some(active) = self.active_prompt.as_ref() {
                if active.prompt.device_path == object_path {
                    self.active_prompt = None;
                }
            }
        }
        if op_ids.is_empty() {
            self.push_error(CoreError {
                code,
                detail: error.message,
                target_path: Some(object_path.to_string()),
                at_ms: now_ms,
            });
        } else {
            for id in op_ids {
                self.fail_op(id, error.clone(), now_ms);
            }
        }
    }

    fn handle_bluez_lost(&mut self, now_ms: u64) {
        self.bluez_available = false;
        self.agent_registered = false;
        self.adapters.clear();
        self.devices.clear();
        self.discovered_order.clear();
        self.active_adapter_path = None;
        self.scan_leases.clear();
        self.discovery_owned_by_lume.clear();
        if let Some(active) = self.active_prompt.take() {
            if !active.is_display_only {
                let _ = self
                    .transport
                    .reply_agent_call(active.call_id, Err(ErrorCode::BluezUnavailable));
            }
        }
        for op in &mut self.pending_ops {
            if matches!(
                op.phase,
                OperationPhase::Requested | OperationPhase::Pending
            ) {
                op.phase = OperationPhase::Failed;
                op.error_code = Some(ErrorCode::BluezUnavailable);
                op.error_detail = Some("BlueZ service disconnected".to_string());
                self.op_expectations.remove(&op.id);
            }
        }
        self.push_error(CoreError {
            code: ErrorCode::BluezUnavailable,
            detail: "BlueZ daemon stopped or unreachable".to_string(),
            target_path: None,
            at_ms: now_ms,
        });
    }

    fn handle_device_removed_ops(&mut self, device_path: &str, _now_ms: u64) {
        if let Some(active) = self.active_prompt.as_ref() {
            if active.prompt.device_path == device_path {
                self.active_prompt = None;
            }
        }
        for op in &mut self.pending_ops {
            if op.target_path == device_path
                && matches!(
                    op.phase,
                    OperationPhase::Requested | OperationPhase::Pending
                )
            {
                if op.kind == OperationKind::Remove {
                    op.phase = OperationPhase::Confirmed;
                } else {
                    op.phase = OperationPhase::Failed;
                    op.error_code = Some(ErrorCode::DeviceNotFound);
                    op.error_detail = Some("device disappeared during operation".to_string());
                }
                self.op_expectations.remove(&op.id);
            }
        }
    }

    fn fail_ops_for_adapter(&mut self, adapter_path: &str, code: ErrorCode, _now_ms: u64) {
        for op in &mut self.pending_ops {
            if op.adapter_path == adapter_path
                && matches!(
                    op.phase,
                    OperationPhase::Requested | OperationPhase::Pending
                )
            {
                op.phase = OperationPhase::Failed;
                op.error_code = Some(code);
                op.error_detail = Some("adapter removed".to_string());
                self.op_expectations.remove(&op.id);
            }
        }
    }

    fn reconcile_pending_ops(&mut self, _now_ms: u64) {
        let mut to_confirm = Vec::new();
        for op in &self.pending_ops {
            if !matches!(
                op.phase,
                OperationPhase::Requested | OperationPhase::Pending
            ) {
                continue;
            }
            let Some(exp) = self.op_expectations.get(&op.id) else {
                continue;
            };
            let matched = match op.kind {
                OperationKind::Power => self
                    .adapters
                    .get(&op.target_path)
                    .map(|a| exp.expected_bool == Some(a.powered))
                    .unwrap_or(false),
                OperationKind::Discoverable => self
                    .adapters
                    .get(&op.target_path)
                    .map(|a| exp.expected_bool == Some(a.discoverable))
                    .unwrap_or(false),
                OperationKind::Pairable => self
                    .adapters
                    .get(&op.target_path)
                    .map(|a| exp.expected_bool == Some(a.pairable))
                    .unwrap_or(false),
                OperationKind::Connect | OperationKind::Disconnect => self
                    .devices
                    .get(&op.target_path)
                    .map(|d| exp.expected_bool == Some(d.connected))
                    .unwrap_or(false),
                OperationKind::Pair => self
                    .devices
                    .get(&op.target_path)
                    .map(|d| exp.expected_bool == Some(d.paired))
                    .unwrap_or(false),
                OperationKind::Trust | OperationKind::Untrust => self
                    .devices
                    .get(&op.target_path)
                    .map(|d| exp.expected_bool == Some(d.trusted))
                    .unwrap_or(false),
                OperationKind::Rename => self
                    .devices
                    .get(&op.target_path)
                    .map(|d| exp.expected_str.as_deref() == Some(d.alias.as_str()))
                    .unwrap_or(false),
                OperationKind::Remove => !self.devices.contains_key(&op.target_path),
                OperationKind::Scan | OperationKind::CancelPair => true,
            };
            if matched {
                to_confirm.push(op.id);
            }
        }
        for id in to_confirm {
            self.confirm_op(id);
        }
    }

    fn resolve_adapter(
        &self,
        adapter_path: Option<&str>,
        now_ms: u64,
    ) -> Result<String, CoreError> {
        if !self.bluez_available {
            return Err(CoreError {
                code: ErrorCode::BluezUnavailable,
                detail: "BlueZ service is unavailable".to_string(),
                target_path: None,
                at_ms: now_ms,
            });
        }
        let chosen = match adapter_path {
            Some(p) => p.to_string(),
            None => self.active_adapter_path.clone().unwrap_or_default(),
        };
        if chosen.is_empty() || !self.adapters.contains_key(&chosen) {
            return Err(CoreError {
                code: ErrorCode::NoAdapter,
                detail: "no Bluetooth adapter found".to_string(),
                target_path: (!chosen.is_empty()).then_some(chosen),
                at_ms: now_ms,
            });
        }
        Ok(chosen)
    }

    fn resolve_powered_adapter(
        &self,
        adapter_path: Option<&str>,
        now_ms: u64,
    ) -> Result<String, CoreError> {
        let adapter = self.resolve_adapter(adapter_path, now_ms)?;
        if !self
            .adapters
            .get(&adapter)
            .map(|a| a.powered)
            .unwrap_or(false)
        {
            return Err(CoreError {
                code: ErrorCode::AdapterOff,
                detail: "adapter is powered off".to_string(),
                target_path: Some(adapter),
                at_ms: now_ms,
            });
        }
        Ok(adapter)
    }

    fn validate_device_on_powered_adapter(
        &self,
        device_path: &str,
        now_ms: u64,
    ) -> Result<DeviceInfo, CoreError> {
        if !self.bluez_available {
            return Err(CoreError {
                code: ErrorCode::BluezUnavailable,
                detail: "BlueZ service unavailable".to_string(),
                target_path: Some(device_path.to_string()),
                at_ms: now_ms,
            });
        }
        if !valid_bluez_path(device_path) {
            return Err(CoreError {
                code: ErrorCode::InvalidInput,
                detail: "invalid device path".to_string(),
                target_path: Some(device_path.to_string()),
                at_ms: now_ms,
            });
        }
        let Some(dev) = self.devices.get(device_path).cloned() else {
            return Err(CoreError {
                code: ErrorCode::DeviceNotFound,
                detail: "device not found".to_string(),
                target_path: Some(device_path.to_string()),
                at_ms: now_ms,
            });
        };
        let powered = self
            .adapters
            .get(&dev.adapter_path)
            .map(|a| a.powered)
            .unwrap_or(false);
        if !powered {
            return Err(CoreError {
                code: ErrorCode::AdapterOff,
                detail: "device adapter is powered off".to_string(),
                target_path: Some(dev.adapter_path),
                at_ms: now_ms,
            });
        }
        Ok(dev)
    }

    fn begin_op(
        &mut self,
        kind: OperationKind,
        target_path: &str,
        adapter_path: &str,
        now_ms: u64,
        timeout_ms: u64,
        expectation: OpExpectation,
    ) -> Result<PendingOperation, CoreError> {
        // Prevent competing in-flight ops on the same target (except CancelPair).
        if self.pending_ops.iter().any(|op| {
            op.target_path == target_path
                && matches!(
                    op.phase,
                    OperationPhase::Requested | OperationPhase::Pending
                )
        }) {
            return Err(CoreError {
                code: ErrorCode::OperationInFlight,
                detail: "another operation is already pending for this target".to_string(),
                target_path: Some(target_path.to_string()),
                at_ms: now_ms,
            });
        }

        // Bound pending op history.
        if self.pending_ops.len() >= MAX_PENDING_OPS {
            if let Some(pos) = self.pending_ops.iter().position(|op| {
                !matches!(
                    op.phase,
                    OperationPhase::Requested | OperationPhase::Pending
                )
            }) {
                let removed = self.pending_ops.remove(pos);
                self.op_expectations.remove(&removed.id);
            }
        }

        let id = self.next_op_id;
        self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
        let op = PendingOperation {
            id,
            kind,
            phase: OperationPhase::Pending,
            target_path: target_path.to_string(),
            adapter_path: adapter_path.to_string(),
            started_at_ms: now_ms,
            deadline_ms: now_ms.saturating_add(timeout_ms),
            error_code: None,
            error_detail: None,
        };
        self.pending_ops.push(op.clone());
        self.op_expectations.insert(id, expectation);
        Ok(op)
    }

    fn confirm_op(&mut self, op_id: u64) -> PendingOperation {
        self.op_expectations.remove(&op_id);
        let mut out = None;
        for op in &mut self.pending_ops {
            if op.id == op_id {
                op.phase = OperationPhase::Confirmed;
                out = Some(op.clone());
                break;
            }
        }
        out.unwrap_or(PendingOperation {
            id: op_id,
            kind: OperationKind::Connect,
            phase: OperationPhase::Confirmed,
            target_path: String::new(),
            adapter_path: String::new(),
            started_at_ms: 0,
            deadline_ms: 0,
            error_code: None,
            error_detail: None,
        })
    }

    fn fail_op(&mut self, op_id: u64, err: TransportError, now_ms: u64) -> CoreError {
        self.op_expectations.remove(&op_id);
        let code = err.to_error_code();
        let mut target_path = None;
        for op in &mut self.pending_ops {
            if op.id == op_id {
                op.phase = OperationPhase::Failed;
                op.error_code = Some(code);
                op.error_detail = Some(err.message.clone());
                target_path = Some(op.target_path.clone());
                break;
            }
        }
        let ce = CoreError {
            code,
            detail: err.message,
            target_path,
            at_ms: now_ms,
        };
        self.push_error(ce.clone());
        ce
    }

    fn op_by_id(&self, op_id: u64) -> Option<PendingOperation> {
        self.pending_ops.iter().find(|o| o.id == op_id).cloned()
    }

    pub fn snapshot(&self) -> CoreSnapshot {
        let mut adapters: Vec<AdapterInfo> = self.adapters.values().cloned().collect();
        adapters.sort_by(|a, b| a.path.cmp(&b.path));

        let mut devices: Vec<DeviceInfo> = self.devices.values().cloned().collect();
        devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then(b.paired.cmp(&a.paired))
                .then_with(|| {
                    a.display_name()
                        .to_ascii_lowercase()
                        .cmp(&b.display_name().to_ascii_lowercase())
                })
                .then_with(|| a.path.cmp(&b.path))
        });

        let active_adapter = self
            .active_adapter_path
            .as_deref()
            .and_then(|p| self.adapters.get(p));
        let active_path = self.active_adapter_path.as_deref();
        let scan_active = active_adapter.map(|a| a.discovering).unwrap_or(false)
            || active_path.is_some_and(|path| self.scan_leases.values().any(|(ap, _)| ap == path));
        let scan_owned =
            active_path.is_some_and(|path| self.discovery_owned_by_lume.contains(path));
        let scan_expires_at_ms = active_path.and_then(|path| {
            self.scan_leases
                .values()
                .filter(|(ap, _)| ap == path)
                .map(|(_, e)| *e)
                .max()
        });

        CoreSnapshot {
            version: VERSION,
            bluez_available: self.bluez_available,
            active_adapter_path: self.active_adapter_path.clone(),
            adapters,
            devices,
            pending_ops: self.pending_ops.clone(),
            active_prompt: self.active_prompt.as_ref().map(|r| r.prompt.clone()),
            scan_active,
            scan_owned_by_lume: scan_owned,
            scan_expires_at_ms,
            agent_registered: self.agent_registered,
            errors: self.errors.iter().cloned().collect(),
        }
    }
}

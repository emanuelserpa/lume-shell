use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub const VERSION: u32 = 1;
pub const LUME_AGENT_PATH: &str = "/org/lume/BluetoothAgent";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    #[serde(rename = "err_bluez_unavailable")]
    BluezUnavailable,
    #[serde(rename = "err_no_adapter")]
    NoAdapter,
    #[serde(rename = "err_adapter_off")]
    AdapterOff,
    #[serde(rename = "err_adapter_mismatch")]
    AdapterMismatch,
    #[serde(rename = "err_device_not_found")]
    DeviceNotFound,
    #[serde(rename = "err_auth_rejected")]
    AuthRejected,
    #[serde(rename = "err_auth_timeout")]
    AuthTimeout,
    #[serde(rename = "err_auth_canceled")]
    AuthCanceled,
    #[serde(rename = "err_connection_failed")]
    ConnectionFailed,
    #[serde(rename = "err_operation_in_flight")]
    OperationInFlight,
    #[serde(rename = "err_permission_denied")]
    PermissionDenied,
    #[serde(rename = "err_unsupported")]
    Unsupported,
    #[serde(rename = "err_invalid_input")]
    InvalidInput,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BluezUnavailable => "err_bluez_unavailable",
            Self::NoAdapter => "err_no_adapter",
            Self::AdapterOff => "err_adapter_off",
            Self::AdapterMismatch => "err_adapter_mismatch",
            Self::DeviceNotFound => "err_device_not_found",
            Self::AuthRejected => "err_auth_rejected",
            Self::AuthTimeout => "err_auth_timeout",
            Self::AuthCanceled => "err_auth_canceled",
            Self::ConnectionFailed => "err_connection_failed",
            Self::OperationInFlight => "err_operation_in_flight",
            Self::PermissionDenied => "err_permission_denied",
            Self::Unsupported => "err_unsupported",
            Self::InvalidInput => "err_invalid_input",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCategory {
    AudioHeadphones,
    AudioSpeaker,
    InputKeyboard,
    InputMouse,
    InputGamepad,
    Phone,
    Computer,
    Wearable,
    Other,
}

impl DeviceCategory {
    pub fn icon_token(self) -> &'static str {
        match self {
            Self::AudioHeadphones => "headphones",
            Self::AudioSpeaker => "headphones",
            Self::InputKeyboard => "bar-keyboard",
            Self::InputMouse => "mouse",
            Self::InputGamepad => "bar-game",
            Self::Phone => "device-mobile",
            Self::Computer => "device-desktop",
            Self::Wearable => "bar-clock",
            Self::Other => "bluetooth",
        }
    }
}

pub fn derive_device_category(icon: &str, class: u32, name: &str) -> DeviceCategory {
    let icon_low = icon.trim().to_ascii_lowercase();
    if icon_low.contains("headset") || icon_low.contains("headphone") {
        return DeviceCategory::AudioHeadphones;
    }
    if icon_low.contains("speaker") || icon_low.contains("audio-card") {
        return DeviceCategory::AudioSpeaker;
    }
    if icon_low.contains("keyboard") {
        return DeviceCategory::InputKeyboard;
    }
    if icon_low.contains("mouse") || icon_low.contains("tablet") {
        return DeviceCategory::InputMouse;
    }
    if icon_low.contains("gaming") || icon_low.contains("joystick") {
        return DeviceCategory::InputGamepad;
    }
    if icon_low.contains("phone") {
        return DeviceCategory::Phone;
    }
    if icon_low.contains("computer") {
        return DeviceCategory::Computer;
    }
    if icon_low.contains("watch") {
        return DeviceCategory::Wearable;
    }

    // Standard Bluetooth Class of Device (CoD): major class = bits 12..8, minor = bits 7..2.
    let major = (class >> 8) & 0x1F;
    let minor = (class >> 2) & 0x3F;
    match major {
        1 => return DeviceCategory::Computer,
        2 => return DeviceCategory::Phone,
        4 => {
            return match minor {
                1 | 2 | 6 => DeviceCategory::AudioHeadphones,
                4 | 5 | 7..=10 => DeviceCategory::AudioSpeaker,
                _ => DeviceCategory::AudioHeadphones,
            };
        }
        5 => {
            if minor & 0x01 != 0 || minor & 0x02 != 0 {
                return DeviceCategory::InputGamepad;
            }
            if (minor & 0x10) != 0 {
                return DeviceCategory::InputKeyboard;
            }
            if (minor & 0x20) != 0 {
                return DeviceCategory::InputMouse;
            }
        }
        7 => return DeviceCategory::Wearable,
        _ => {}
    }

    let name_low = name.trim().to_ascii_lowercase();
    if name_low.contains("headphone")
        || name_low.contains("headset")
        || name_low.contains("earbuds")
        || name_low.contains("airpods")
        || name_low.contains("buds")
        || name_low.contains("moondrop")
    {
        return DeviceCategory::AudioHeadphones;
    }
    if name_low.contains("speaker") || name_low.contains("soundbar") {
        return DeviceCategory::AudioSpeaker;
    }
    if name_low.contains("keyboard")
        || name_low.contains("teclado")
        || name_low.contains("keychron")
    {
        return DeviceCategory::InputKeyboard;
    }
    if name_low.contains("mouse") || name_low.contains("trackpad") {
        return DeviceCategory::InputMouse;
    }
    if name_low.contains("gamepad")
        || name_low.contains("controller")
        || name_low.contains("xbox")
        || name_low.contains("dualsense")
        || name_low.contains("dualshock")
    {
        return DeviceCategory::InputGamepad;
    }
    if name_low.contains("iphone")
        || name_low.contains("android")
        || name_low.contains("pixel")
        || name_low.contains("galaxy")
        || name_low.contains("phone")
    {
        return DeviceCategory::Phone;
    }
    if name_low.contains("watch") || name_low.contains("band") {
        return DeviceCategory::Wearable;
    }
    DeviceCategory::Other
}

pub fn has_audio_capability(uuids: &[String], icon: &str, class: u32) -> bool {
    let icon_low = icon.to_ascii_lowercase();
    if icon_low.contains("audio") || icon_low.contains("headphone") || icon_low.contains("headset")
    {
        return true;
    }
    if ((class >> 8) & 0x1F) == 4 {
        return true;
    }
    uuids.iter().any(|u| {
        let low = u.to_ascii_lowercase();
        low.starts_with("0000110a-")
            || low.starts_with("0000110b-")
            || low.starts_with("00001108-")
            || low.starts_with("0000111e-")
            || low.starts_with("0000110d-")
            || low.starts_with("0000184e-")
            || low.starts_with("00001850-")
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub path: String,
    pub address: String,
    pub name: String,
    pub alias: String,
    pub powered: bool,
    pub discovering: bool,
    pub discoverable: bool,
    pub discoverable_timeout: u32,
    pub pairable: bool,
    pub pairable_timeout: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub path: String,
    pub adapter_path: String,
    pub address: String,
    pub name: String,
    pub alias: String,
    pub icon: String,
    pub class: u32,
    pub category: DeviceCategory,
    pub paired: bool,
    pub trusted: bool,
    pub blocked: bool,
    pub connected: bool,
    pub pairing: bool,
    pub rssi: Option<i16>,
    /// Populated only when BlueZ exposes org.bluez.Battery1.Percentage; never synthesized.
    pub battery: Option<u8>,
    pub uuids: Vec<String>,
    pub has_audio: bool,
}

impl DeviceInfo {
    pub fn display_name(&self) -> &str {
        if !self.alias.trim().is_empty() {
            &self.alias
        } else if !self.name.trim().is_empty() {
            &self.name
        } else {
            &self.address
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Power,
    Discoverable,
    Pairable,
    Scan,
    Connect,
    Disconnect,
    Pair,
    CancelPair,
    Trust,
    Untrust,
    Rename,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationPhase {
    Requested,
    Pending,
    Confirmed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingOperation {
    pub id: u64,
    pub kind: OperationKind,
    pub phase: OperationPhase,
    pub target_path: String,
    pub adapter_path: String,
    pub started_at_ms: u64,
    pub deadline_ms: u64,
    pub error_code: Option<ErrorCode>,
    pub error_detail: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthRequestKind {
    RequestPinCode,
    DisplayPinCode { pincode: String },
    RequestPasskey,
    DisplayPasskey { passkey: u32, entered: u16 },
    RequestConfirmation { passkey: u32 },
    RequestAuthorization,
    AuthorizeService { uuid: String },
}

impl fmt::Debug for AuthRequestKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestPinCode => write!(f, "RequestPinCode"),
            Self::DisplayPinCode { .. } => write!(f, "DisplayPinCode([REDACTED])"),
            Self::RequestPasskey => write!(f, "RequestPasskey"),
            Self::DisplayPasskey { entered, .. } => {
                write!(f, "DisplayPasskey([REDACTED], entered={entered})")
            }
            Self::RequestConfirmation { .. } => write!(f, "RequestConfirmation([REDACTED])"),
            Self::RequestAuthorization => write!(f, "RequestAuthorization"),
            Self::AuthorizeService { uuid } => write!(f, "AuthorizeService({uuid})"),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPrompt {
    pub request_id: u64,
    pub device_path: String,
    pub device_name: String,
    pub device_address: String,
    pub auth: AuthRequestKind,
    pub initiator_client_id: Option<String>,
    pub expires_at_ms: u64,
}

impl fmt::Debug for AgentPrompt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentPrompt")
            .field("request_id", &self.request_id)
            .field("device_path", &self.device_path)
            .field("device_name", &self.device_name)
            .field("device_address", &self.device_address)
            .field("auth", &self.auth)
            .field("initiator_client_id", &self.initiator_client_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", content = "value", rename_all = "snake_case")]
pub enum AgentReply {
    Accept,
    PinCode(String),
    Passkey(u32),
    Reject,
    Cancel,
}

impl fmt::Debug for AgentReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Accept => write!(f, "Accept"),
            Self::PinCode(_) => write!(f, "PinCode([REDACTED])"),
            Self::Passkey(_) => write!(f, "Passkey([REDACTED])"),
            Self::Reject => write!(f, "Reject"),
            Self::Cancel => write!(f, "Cancel"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreError {
    pub code: ErrorCode,
    pub detail: String,
    pub target_path: Option<String>,
    pub at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfig {
    pub register_on_demand: bool,
    /// Opt-in only; Lume never steals default BlueZ agent ownership unless explicitly authorized.
    pub request_default_agent: bool,
    pub capability: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            register_on_demand: true,
            request_default_agent: false,
            capability: "KeyboardDisplay".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreSnapshot {
    pub version: u32,
    pub bluez_available: bool,
    pub active_adapter_path: Option<String>,
    pub adapters: Vec<AdapterInfo>,
    pub devices: Vec<DeviceInfo>,
    pub pending_ops: Vec<PendingOperation>,
    pub active_prompt: Option<AgentPrompt>,
    pub scan_active: bool,
    pub scan_owned_by_lume: bool,
    pub scan_expires_at_ms: Option<u64>,
    pub agent_registered: bool,
    pub errors: Vec<CoreError>,
}

impl CoreSnapshot {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            format!(
                "{{\"version\":{},\"bluez_available\":false,\"adapters\":[],\"devices\":[],\"pending_ops\":[],\"errors\":[]}}",
                VERSION
            )
        })
    }

    pub fn active_adapter(&self) -> Option<&AdapterInfo> {
        let active = self.active_adapter_path.as_deref()?;
        self.adapters.iter().find(|a| a.path == active)
    }

    /// Produces the legacy Lume Shell popup JSON shape (compat envelope version = 1)
    /// scoped to the active adapter so Phase D integration remains lossless.
    pub fn to_legacy_popup_value(&self) -> serde_json::Value {
        use serde_json::json;
        let Some(adapter) = self.active_adapter() else {
            return json!({
                "ok": false,
                "version": VERSION,
                "available": false,
                "error": if self.bluez_available {
                    "Nenhum controlador Bluetooth disponível."
                } else {
                    "Serviço Bluetooth indisponível."
                },
                "powered": false,
                "discoverable": false,
                "pairable": false,
                "controller": "",
                "controller_alias": "",
                "connected_count": 0,
                "connected": [],
                "paired_devices": [],
                "discovered": [],
                "text": "󰂲",
                "tooltip": "Bluetooth indisponível",
            });
        };

        let mut connected = Vec::new();
        let mut paired_devices = Vec::new();
        let mut discovered = Vec::new();

        if adapter.powered {
            for dev in &self.devices {
                if dev.adapter_path != adapter.path {
                    continue;
                }
                let battery_i32 = dev.battery.map(i32::from).unwrap_or(-1);
                let rec = json!({
                    "path": dev.path,
                    "mac": dev.address,
                    "name": dev.name,
                    "alias": dev.alias,
                    "paired": dev.paired,
                    "trusted": dev.trusted,
                    "connected": dev.connected,
                    "blocked": dev.blocked,
                    "icon": dev.icon,
                    "battery": battery_i32,
                    "category": dev.category,
                    "has_audio": dev.has_audio,
                    "rssi": dev.rssi,
                });
                if dev.connected {
                    connected.push(rec);
                } else if dev.paired {
                    paired_devices.push(rec);
                } else if has_human_name(&dev.name) {
                    discovered.push(rec);
                }
            }
        }

        let tooltip = if !adapter.powered {
            "Bluetooth desligado".to_string()
        } else if connected.is_empty() {
            "Bluetooth: Nenhum dispositivo".to_string()
        } else if connected.len() == 1 {
            let d = &connected[0];
            let label = d["alias"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| d["name"].as_str())
                .unwrap_or("");
            let bat = d["battery"].as_i64().unwrap_or(-1);
            if bat >= 0 {
                format!("Bluetooth: {label} • {bat}%")
            } else {
                format!("Bluetooth: {label}")
            }
        } else {
            let names: Vec<&str> = connected
                .iter()
                .take(2)
                .filter_map(|d| {
                    d["alias"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .or_else(|| d["name"].as_str())
                })
                .collect();
            if connected.len() > 2 {
                format!("Bluetooth: {} +{}", names.join(", "), connected.len() - 2)
            } else {
                format!("Bluetooth: {}", names.join(", "))
            }
        };

        json!({
            "ok": true,
            "version": VERSION,
            "available": true,
            "error": serde_json::Value::Null,
            "powered": adapter.powered,
            "discoverable": adapter.discoverable,
            "pairable": adapter.pairable,
            "controller": adapter.address,
            "controller_alias": adapter.alias,
            "adapter_path": adapter.path,
            "connected_count": connected.len(),
            "connected": connected,
            "paired_devices": paired_devices,
            "discovered": discovered,
            "text": if adapter.powered { "" } else { "󰂲" },
            "tooltip": tooltip,
        })
    }
}

pub fn is_address_like(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 17 {
        return false;
    }
    let sep = bytes[2];
    if sep != b':' && sep != b'-' {
        return false;
    }
    bytes.iter().enumerate().all(|(idx, &ch)| {
        if idx % 3 == 2 {
            ch == sep
        } else {
            ch.is_ascii_hexdigit()
        }
    })
}

pub fn is_uuid_like(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() == 32 {
        return bytes.iter().all(|b| b.is_ascii_hexdigit());
    }
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(idx, &ch)| {
        if matches!(idx, 8 | 13 | 18 | 23) {
            ch == b'-'
        } else {
            ch.is_ascii_hexdigit()
        }
    })
}

pub fn has_human_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || is_address_like(trimmed) || is_uuid_like(trimmed) {
        return false;
    }
    let mut rest = trimmed.as_bytes();
    let mut pairs = 0usize;
    while rest.len() >= 3 && rest[0].is_ascii_hexdigit() && rest[1].is_ascii_hexdigit() {
        if matches!(rest[2], b'-' | b'_' | b':') {
            pairs += 1;
            rest = &rest[3..];
        } else {
            break;
        }
    }
    pairs < 2
}

pub type PropertyMap = BTreeMap<String, crate::transport::DbusVal>;
pub type InterfaceMap = BTreeMap<String, PropertyMap>;
pub type ManagedObjects = BTreeMap<String, InterfaceMap>;

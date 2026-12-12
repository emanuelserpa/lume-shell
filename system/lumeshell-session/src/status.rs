use crate::dbus::{DbusVal, SystemBus};
use crate::telemetry::escape_json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const VERSION: u32 = 1;
const NM_BUS: &str = "org.freedesktop.NetworkManager";
const NM_ROOT_PATH: &str = "/org/freedesktop";
const NM_MANAGER_PATH: &str = "/org/freedesktop/NetworkManager";

const NM_DEVICE_TYPE_WIFI: u32 = 2;
const NM_CONNECTIVITY_PORTAL: u32 = 2;
const NM_AP_FLAGS_PRIVACY: u32 = 0x1;
const NM_AP_SEC_KEY_MGMT_PSK: u32 = 0x100;
const NM_AP_SEC_KEY_MGMT_802_1X: u32 = 0x200;
const NM_AP_SEC_KEY_MGMT_SAE: u32 = 0x400;
const NM_AP_SEC_KEY_MGMT_OWE: u32 = 0x800;

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct BtDevice {
    mac: String,
    name: String,
    alias: String,
    paired: bool,
    trusted: bool,
    connected: bool,
    blocked: bool,
    icon: String,
    battery: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SavedConnection {
    name: String,
    uuid: String,
    ctype: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WifiNetwork {
    ssid: String,
    signal: u8,
    security: String,
    secure: bool,
    active: bool,
    saved: bool,
    uuid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VpnProfile {
    name: String,
    uuid: String,
    ctype: String,
    active: bool,
}

fn dict_str<'a>(map: &'a BTreeMap<String, DbusVal>, key: &str) -> &'a str {
    map.get(key).and_then(DbusVal::as_str).unwrap_or("")
}

fn dict_bool(map: &BTreeMap<String, DbusVal>, key: &str) -> bool {
    map.get(key).and_then(DbusVal::as_bool).unwrap_or(false)
}

fn dict_u32(map: &BTreeMap<String, DbusVal>, key: &str) -> u32 {
    map.get(key).and_then(DbusVal::as_u32).unwrap_or(0)
}

fn dict_u64(map: &BTreeMap<String, DbusVal>, key: &str) -> u64 {
    map.get(key).and_then(DbusVal::as_u64).unwrap_or(0)
}

fn opt_json_str(value: Option<&str>) -> String {
    match value {
        Some(s) => format!("\"{}\"", escape_json(s)),
        None => "null".to_string(),
    }
}

#[cfg(test)]
fn format_bt_device_json(dev: &BtDevice) -> String {
    format!(
        "{{\"mac\":\"{}\",\"name\":\"{}\",\"alias\":\"{}\",\"paired\":{},\"trusted\":{},\"connected\":{},\"blocked\":{},\"icon\":\"{}\",\"battery\":{}}}",
        escape_json(&dev.mac),
        escape_json(&dev.name),
        escape_json(&dev.alias),
        dev.paired,
        dev.trusted,
        dev.connected,
        dev.blocked,
        escape_json(&dev.icon),
        dev.battery,
    )
}

#[cfg(test)]
fn sort_bt_devices(list: &mut [BtDevice]) {
    list.sort_by(|a, b| {
        let ka = if a.alias.is_empty() { &a.name } else { &a.alias };
        let kb = if b.alias.is_empty() { &b.name } else { &b.alias };
        ka.to_lowercase().cmp(&kb.to_lowercase())
    });
}

#[cfg(test)]
use lume_bluetooth_core::types::has_human_name;

fn bt_error_json(err: &str) -> String {
    serde_json::json!({
        "ok": false, "version": VERSION, "available": false, "error": err,
        "powered": false, "discoverable": false, "pairable": false,
        "controller": "", "controller_alias": "", "connected_count": 0,
        "connected": [], "paired_devices": [], "discovered": [],
        "text": "󰂲", "tooltip": "Bluetooth indisponível"
    }).to_string()
}

#[cfg(test)]
pub(crate) fn bluetooth_json_from_objects(objects: &BTreeMap<String, DbusVal>) -> String {
    let mut adapter: Option<(&str, &BTreeMap<String, DbusVal>)> = None;
    for (path, ifaces_val) in objects {
        let Some(ifaces) = ifaces_val.as_dict() else {
            continue;
        };
        if let Some(props) = ifaces.get("org.bluez.Adapter1").and_then(DbusVal::as_dict) {
            adapter = Some((path.as_str(), props));
            break;
        }
    }

    let Some((adapter_path, adapter_props)) = adapter else {
        return bt_error_json("Nenhum controlador Bluetooth disponível.");
    };

    let controller = dict_str(adapter_props, "Address").to_string();
    if controller.is_empty() {
        return bt_error_json("Nenhum controlador Bluetooth disponível.");
    }
    let controller_alias = dict_str(adapter_props, "Alias").to_string();
    let powered = dict_bool(adapter_props, "Powered");
    let discoverable = dict_bool(adapter_props, "Discoverable");
    let pairable = dict_bool(adapter_props, "Pairable");

    let mut connected = Vec::new();
    let mut paired_devices = Vec::new();
    let mut discovered = Vec::new();

    if powered {
        for ifaces_val in objects.values() {
            let Some(ifaces) = ifaces_val.as_dict() else {
                continue;
            };
            let Some(dev) = ifaces.get("org.bluez.Device1").and_then(DbusVal::as_dict) else {
                continue;
            };
            let dev_adapter = dict_str(dev, "Adapter");
            if !dev_adapter.is_empty() && dev_adapter != adapter_path {
                continue;
            }
            let mac = dict_str(dev, "Address").to_string();
            if mac.is_empty() {
                continue;
            }
            let raw_name = dict_str(dev, "Name");
            let raw_alias = dict_str(dev, "Alias");
            let name = if !raw_name.is_empty() {
                raw_name.to_string()
            } else if !raw_alias.is_empty() {
                raw_alias.to_string()
            } else {
                mac.clone()
            };
            let alias = if !raw_alias.is_empty() {
                raw_alias.to_string()
            } else {
                name.clone()
            };

            let is_connected = dict_bool(dev, "Connected");
            let is_paired = dict_bool(dev, "Paired");

            if is_connected || is_paired {
                let battery = ifaces
                    .get("org.bluez.Battery1")
                    .and_then(DbusVal::as_dict)
                    .and_then(|b| b.get("Percentage"))
                    .and_then(DbusVal::as_u32)
                    .map(|p| p as i32)
                    .unwrap_or(-1);
                let rec = BtDevice {
                    mac,
                    name,
                    alias,
                    paired: is_paired,
                    trusted: dict_bool(dev, "Trusted"),
                    connected: is_connected,
                    blocked: dict_bool(dev, "Blocked"),
                    icon: dict_str(dev, "Icon").to_string(),
                    battery,
                };
                if is_connected {
                    connected.push(rec);
                } else {
                    paired_devices.push(rec);
                }
            } else if has_human_name(&name) {
                discovered.push(BtDevice {
                    mac,
                    name: name.clone(),
                    alias: name,
                    paired: false,
                    trusted: false,
                    connected: false,
                    blocked: false,
                    icon: String::new(),
                    battery: -1,
                });
            }
        }
    }

    sort_bt_devices(&mut connected);
    sort_bt_devices(&mut paired_devices);
    sort_bt_devices(&mut discovered);

    let text = if powered { "" } else { "󰂲" };
    let tooltip = if !powered {
        "Bluetooth desligado".to_string()
    } else if connected.is_empty() {
        "Bluetooth: Nenhum dispositivo".to_string()
    } else if connected.len() == 1 {
        let dev = &connected[0];
        let label = if dev.alias.is_empty() { &dev.name } else { &dev.alias };
        if dev.battery >= 0 {
            format!("Bluetooth: {label} • {}%", dev.battery)
        } else {
            format!("Bluetooth: {label}")
        }
    } else {
        let names: Vec<&str> = connected
            .iter()
            .take(2)
            .map(|d| if d.alias.is_empty() { d.name.as_str() } else { d.alias.as_str() })
            .collect();
        if connected.len() > 2 {
            format!("Bluetooth: {} +{}", names.join(", "), connected.len() - 2)
        } else {
            format!("Bluetooth: {}", names.join(", "))
        }
    };

    let conn_json: Vec<String> = connected.iter().map(format_bt_device_json).collect();
    let paired_json: Vec<String> = paired_devices.iter().map(format_bt_device_json).collect();
    let disc_json: Vec<String> = discovered.iter().map(format_bt_device_json).collect();

    format!(
        "{{\"ok\":true,\"version\":{},\"available\":true,\"error\":null,\"powered\":{},\"discoverable\":{},\"pairable\":{},\"controller\":\"{}\",\"controller_alias\":\"{}\",\"connected_count\":{},\"connected\":[{}],\"paired_devices\":[{}],\"discovered\":[{}],\"text\":\"{}\",\"tooltip\":\"{}\"}}",
        VERSION,
        powered,
        discoverable,
        pairable,
        escape_json(&controller),
        escape_json(&controller_alias),
        connected.len(),
        conn_json.join(","),
        paired_json.join(","),
        disc_json.join(","),
        escape_json(text),
        escape_json(&tooltip),
    )
}

pub fn bluetooth_status_json() -> String {
    use lume_bluetooth_core::{AgentConfig, BluetoothCore, LibdbusTransport};
    let transport = match LibdbusTransport::connect() {
        Ok(transport) => transport,
        Err(err) => return bt_error_json(&err.message),
    };
    let mut core = BluetoothCore::new(transport, AgentConfig::default());
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    match core.init(now_ms) {
        Ok(_) => core.snapshot().to_legacy_popup_value().to_string(),
        Err(err) => bt_error_json(&err.detail),
    }
}

fn wifi_icon_5level(signal: u8) -> &'static str {
    if signal >= 80 {
        "󰤨"
    } else if signal >= 60 {
        "󰤥"
    } else if signal >= 40 {
        "󰤢"
    } else if signal >= 20 {
        "󰤟"
    } else {
        "󰤯"
    }
}

fn freq_band_label(freq_mhz: u32) -> &'static str {
    if (2400..=2500).contains(&freq_mhz) {
        "2.4 GHz"
    } else if (5000..=5900).contains(&freq_mhz) {
        "5 GHz"
    } else if freq_mhz > 5900 {
        "6 GHz"
    } else {
        ""
    }
}

fn ap_security(flags: u32, wpa_flags: u32, rsn_flags: u32) -> (String, bool) {
    let mut parts = Vec::new();
    if wpa_flags != 0 {
        parts.push("WPA1");
    }
    if rsn_flags != 0 {
        let has_wpa2_or_ent =
            (rsn_flags & (NM_AP_SEC_KEY_MGMT_PSK | NM_AP_SEC_KEY_MGMT_802_1X)) != 0
                || (rsn_flags & (NM_AP_SEC_KEY_MGMT_SAE | NM_AP_SEC_KEY_MGMT_OWE)) == 0;
        if has_wpa2_or_ent {
            parts.push("WPA2");
        }
        if (rsn_flags & NM_AP_SEC_KEY_MGMT_SAE) != 0 {
            parts.push("WPA3");
        }
        if (rsn_flags & NM_AP_SEC_KEY_MGMT_OWE) != 0 && parts.is_empty() {
            return ("OWE".to_string(), false);
        }
    }
    if parts.is_empty() && (flags & NM_AP_FLAGS_PRIVACY) != 0 {
        return ("WEP".to_string(), true);
    }
    let sec = parts.join(" ");
    let secure = !sec.is_empty();
    (sec, secure)
}

fn decode_ssid(val: Option<&DbusVal>) -> String {
    match val {
        Some(DbusVal::Bytes(b)) => String::from_utf8_lossy(b).trim().to_string(),
        Some(DbusVal::Str(s)) => s.trim().to_string(),
        _ => String::new(),
    }
}

fn truncate_18(s: &str) -> String {
    if s.chars().count() > 18 {
        let prefix: String = s.chars().take(17).collect();
        format!("{prefix}…")
    } else {
        s.to_string()
    }
}

fn read_net_stat(sys_net_root: &Path, dev: &str, stat_name: &str) -> Option<u64> {
    if dev.is_empty() || dev.contains('/') || dev == "." || dev == ".." {
        return None;
    }
    let path = sys_net_root.join(dev).join("statistics").join(stat_name);
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn extract_ip4_address(objects: &BTreeMap<String, DbusVal>, ip4_path: &str) -> String {
    if ip4_path.is_empty() || ip4_path == "/" {
        return String::new();
    }
    let Some(props) = objects
        .get(ip4_path)
        .and_then(DbusVal::as_dict)
        .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.IP4Config"))
        .and_then(DbusVal::as_dict)
    else {
        return String::new();
    };
    let Some(addrs) = props.get("AddressData").and_then(DbusVal::as_array) else {
        return String::new();
    };
    for entry in addrs {
        if let Some(map) = entry.as_dict() {
            let ip = dict_str(map, "address");
            if !ip.is_empty() {
                return ip.to_string();
            }
        }
    }
    String::new()
}

fn parse_saved_settings_map(
    settings_list: &[BTreeMap<String, DbusVal>],
) -> (BTreeMap<String, SavedConnection>, Vec<SavedConnection>) {
    let mut saved = BTreeMap::new();
    let mut vpns = Vec::new();
    for settings in settings_list {
        let Some(conn) = settings.get("connection").and_then(DbusVal::as_dict) else {
            continue;
        };
        let name = dict_str(conn, "id").to_string();
        let uuid = dict_str(conn, "uuid").to_string();
        let ctype = dict_str(conn, "type").to_string();
        if name.is_empty() || uuid.is_empty() {
            continue;
        }
        let rec = SavedConnection {
            name: name.clone(),
            uuid,
            ctype: ctype.clone(),
        };
        if ctype == "802-11-wireless" || ctype == "wifi" {
            let ssid = settings
                .get("802-11-wireless")
                .and_then(DbusVal::as_dict)
                .map(|w| decode_ssid(w.get("ssid")))
                .unwrap_or_default();
            if !ssid.is_empty() {
                saved.insert(ssid, rec.clone());
            }
            saved.entry(name).or_insert(rec);
        } else if ctype == "vpn" || ctype == "wireguard" {
            vpns.push(rec);
        }
    }
    (saved, vpns)
}

fn nm_error_json(err: &str) -> String {
    format!(
        "{{\"ok\":false,\"version\":{},\"text\":\"󰤭\",\"tooltip\":\"NetworkManager indisponível\",\"wifi_enabled\":false,\"active_ssid\":\"\",\"active_connection\":\"\",\"active_device\":\"\",\"active_type\":\"none\",\"active_ip\":\"\",\"active_signal\":0,\"active_freq\":\"\",\"rx_bytes\":0,\"tx_bytes\":0,\"portal\":false,\"networks\":[],\"vpns\":[],\"status\":\"error\",\"error\":{}}}",
        VERSION,
        opt_json_str(Some(err))
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn network_json_from_objects(
    objects: &BTreeMap<String, DbusVal>,
    saved_settings: &[BTreeMap<String, DbusVal>],
    extra_aps: &[(String, BTreeMap<String, DbusVal>)],
    do_scan: bool,
    portal_override: Option<bool>,
    sys_net_root: &Path,
) -> String {
    let Some(mgr_props) = objects
        .get(NM_MANAGER_PATH)
        .and_then(DbusVal::as_dict)
        .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager"))
        .and_then(DbusVal::as_dict)
    else {
        return nm_error_json("NetworkManager indisponível");
    };

    let wifi_enabled = dict_bool(mgr_props, "WirelessEnabled");
    let portal = portal_override
        .unwrap_or_else(|| dict_u32(mgr_props, "Connectivity") == NM_CONNECTIVITY_PORTAL);
    let primary_path = dict_str(mgr_props, "PrimaryConnection");

    let (saved, vpn_profiles) = parse_saved_settings_map(saved_settings);

    let mut active_paths: Vec<String> = mgr_props
        .get("ActiveConnections")
        .and_then(DbusVal::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(DbusVal::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    if !primary_path.is_empty() && primary_path != "/" {
        if let Some(pos) = active_paths.iter().position(|p| p == primary_path) {
            let p = active_paths.remove(pos);
            active_paths.insert(0, p);
        }
    }

    if active_paths.is_empty() {
        for (path, val) in objects {
            if val
                .as_dict()
                .and_then(|m| m.get("org.freedesktop.NetworkManager.Connection.Active"))
                .is_some()
            {
                active_paths.push(path.clone());
            }
        }
    }

    let mut active_uuids = BTreeSet::new();
    let mut active_connection = String::new();
    let mut active_ssid = String::new();
    let mut active_device = String::new();
    let mut active_device_path = String::new();
    let mut active_ap_path = String::new();
    let mut active_ip4_path = String::new();
    let mut active_type = "none".to_string();

    for path in &active_paths {
        let Some(ac_props) = objects
            .get(path)
            .and_then(DbusVal::as_dict)
            .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.Connection.Active"))
            .and_then(DbusVal::as_dict)
        else {
            continue;
        };
        let uuid = dict_str(ac_props, "Uuid");
        if !uuid.is_empty() {
            active_uuids.insert(uuid.to_string());
        }
        if !active_connection.is_empty() {
            continue;
        }
        let name = dict_str(ac_props, "Id");
        let ctype = dict_str(ac_props, "Type");
        let is_wifi = ctype == "802-11-wireless" || ctype == "wifi";
        let is_eth = ctype == "802-3-ethernet" || ctype == "ethernet";
        if !is_wifi && !is_eth {
            continue;
        }

        let dev_path = ac_props
            .get("Devices")
            .and_then(DbusVal::as_array)
            .and_then(|arr| arr.first())
            .and_then(DbusVal::as_str)
            .unwrap_or("");
        let dev_iface = objects
            .get(dev_path)
            .and_then(DbusVal::as_dict)
            .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.Device"))
            .and_then(DbusVal::as_dict)
            .map(|d| dict_str(d, "Interface"))
            .unwrap_or("");

        active_connection = name.to_string();
        active_ssid = name.to_string();
        active_device = dev_iface.to_string();
        active_device_path = dev_path.to_string();
        active_ap_path = dict_str(ac_props, "SpecificObject").to_string();
        active_ip4_path = dict_str(ac_props, "Ip4Config").to_string();
        active_type = if is_wifi { "wifi" } else { "ethernet" }.to_string();
    }

    let mut active_ip = extract_ip4_address(objects, &active_ip4_path);
    if active_ip.is_empty() && !active_device_path.is_empty() {
        let dev_ip4 = objects
            .get(&active_device_path)
            .and_then(DbusVal::as_dict)
            .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.Device"))
            .and_then(DbusVal::as_dict)
            .map(|d| dict_str(d, "Ip4Config"))
            .unwrap_or("");
        active_ip = extract_ip4_address(objects, dev_ip4);
    }

    let mut rx_bytes = 0u64;
    let mut tx_bytes = 0u64;
    if !active_device.is_empty() {
        let stats_props = objects
            .get(&active_device_path)
            .and_then(DbusVal::as_dict)
            .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.Device.Statistics"))
            .and_then(DbusVal::as_dict);
        rx_bytes = read_net_stat(sys_net_root, &active_device, "rx_bytes")
            .unwrap_or_else(|| stats_props.map(|p| dict_u64(p, "RxBytes")).unwrap_or(0));
        tx_bytes = read_net_stat(sys_net_root, &active_device, "tx_bytes")
            .unwrap_or_else(|| stats_props.map(|p| dict_u64(p, "TxBytes")).unwrap_or(0));
    }

    let mut active_signal = 0u32;
    let mut active_freq = String::new();
    if active_type == "wifi" {
        if active_ap_path.is_empty() || active_ap_path == "/" {
            active_ap_path = objects
                .get(&active_device_path)
                .and_then(DbusVal::as_dict)
                .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.Device.Wireless"))
                .and_then(DbusVal::as_dict)
                .map(|w| dict_str(w, "ActiveAccessPoint").to_string())
                .unwrap_or_default();
        }
        if let Some(ap_props) = objects
            .get(&active_ap_path)
            .and_then(DbusVal::as_dict)
            .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.AccessPoint"))
            .and_then(DbusVal::as_dict)
        {
            active_signal = dict_u32(ap_props, "Strength");
            active_freq = freq_band_label(dict_u32(ap_props, "Frequency")).to_string();
        }
    }

    let mut visible: BTreeMap<String, WifiNetwork> = BTreeMap::new();
    if do_scan && wifi_enabled {
        let mut ap_iter: Vec<(&str, &BTreeMap<String, DbusVal>)> = Vec::new();
        for (path, val) in objects {
            if let Some(ap) = val
                .as_dict()
                .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager.AccessPoint"))
                .and_then(DbusVal::as_dict)
            {
                ap_iter.push((path.as_str(), ap));
            }
        }
        for (path, ap) in extra_aps {
            ap_iter.push((path.as_str(), ap));
        }

        for (ap_path, ap) in ap_iter {
            let ssid = decode_ssid(ap.get("Ssid"));
            if ssid.is_empty() {
                continue;
            }
            let signal = dict_u32(ap, "Strength").min(255) as u8;
            let flags = dict_u32(ap, "Flags");
            let wpa_flags = dict_u32(ap, "WpaFlags");
            let rsn_flags = dict_u32(ap, "RsnFlags");
            let (security, secure) = ap_security(flags, wpa_flags, rsn_flags);
            let is_active =
                (!active_ap_path.is_empty() && ap_path == active_ap_path) || ssid == active_ssid;
            let saved_rec = saved.get(&ssid);

            let replace = match visible.get(&ssid) {
                None => true,
                Some(prev) => (is_active && !prev.active) || signal > prev.signal,
            };
            if replace {
                visible.insert(
                    ssid.clone(),
                    WifiNetwork {
                        ssid,
                        signal,
                        security,
                        secure,
                        active: is_active,
                        saved: saved_rec.is_some(),
                        uuid: saved_rec.map(|r| r.uuid.clone()).unwrap_or_default(),
                    },
                );
            }
        }
    }

    let mut networks: Vec<WifiNetwork> = visible.into_values().collect();
    networks.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });

    let mut vpns: Vec<VpnProfile> = vpn_profiles
        .into_iter()
        .map(|rec| VpnProfile {
            active: active_uuids.contains(&rec.uuid),
            name: rec.name,
            uuid: rec.uuid,
            ctype: rec.ctype,
        })
        .collect();
    vpns.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let (text, tooltip) = if active_type == "wifi" && !active_ssid.is_empty() {
        let short = truncate_18(&active_ssid);
        let icon = wifi_icon_5level(active_signal.min(255) as u8);
        let mut extra = Vec::new();
        if !active_freq.is_empty() {
            extra.push(active_freq.as_str());
        }
        if !active_ip.is_empty() {
            extra.push(active_ip.as_str());
        }
        let extra_str = if extra.is_empty() {
            String::new()
        } else {
            format!(" • {}", extra.join(" • "))
        };
        (
            format!("{icon} {short}"),
            format!("Wi‑Fi: {active_ssid}{extra_str}"),
        )
    } else if active_type == "ethernet" {
        let short = if active_connection.is_empty() {
            active_device.as_str()
        } else {
            active_connection.as_str()
        };
        let extra_ip = if active_ip.is_empty() {
            String::new()
        } else {
            format!(" • {active_ip}")
        };
        (
            format!("󰈀 {short}"),
            format!("Ethernet: {short}{extra_ip}"),
        )
    } else if wifi_enabled {
        ("󰤯".to_string(), "Wi‑Fi: Desconectado".to_string())
    } else {
        ("󰤮".to_string(), "Rede desconectada".to_string())
    };

    let networks_json: Vec<String> = networks
        .iter()
        .map(|n| {
            format!(
                "{{\"ssid\":\"{}\",\"signal\":{},\"security\":\"{}\",\"secure\":{},\"active\":{},\"saved\":{},\"uuid\":\"{}\"}}",
                escape_json(&n.ssid),
                n.signal,
                escape_json(&n.security),
                n.secure,
                n.active,
                n.saved,
                escape_json(&n.uuid),
            )
        })
        .collect();

    let vpns_json: Vec<String> = vpns
        .iter()
        .map(|v| {
            format!(
                "{{\"name\":\"{}\",\"uuid\":\"{}\",\"type\":\"{}\",\"active\":{}}}",
                escape_json(&v.name),
                escape_json(&v.uuid),
                escape_json(&v.ctype),
                v.active,
            )
        })
        .collect();

    let effective_portal = if active_device.is_empty() { false } else { portal };

    format!(
        "{{\"ok\":true,\"version\":{},\"text\":\"{}\",\"tooltip\":\"{}\",\"wifi_enabled\":{},\"active_ssid\":\"{}\",\"active_connection\":\"{}\",\"active_device\":\"{}\",\"active_type\":\"{}\",\"active_ip\":\"{}\",\"active_signal\":{},\"active_freq\":\"{}\",\"rx_bytes\":{},\"tx_bytes\":{},\"portal\":{},\"networks\":[{}],\"vpns\":[{}],\"status\":\"ok\",\"error\":null}}",
        VERSION,
        escape_json(&text),
        escape_json(&tooltip),
        wifi_enabled,
        escape_json(&active_ssid),
        escape_json(&active_connection),
        escape_json(&active_device),
        escape_json(&active_type),
        escape_json(&active_ip),
        active_signal,
        escape_json(&active_freq),
        rx_bytes,
        tx_bytes,
        effective_portal,
        networks_json.join(","),
        vpns_json.join(","),
    )
}

fn fetch_saved_settings(
    bus: &SystemBus,
    objects: &BTreeMap<String, DbusVal>,
) -> Vec<BTreeMap<String, DbusVal>> {
    let mut out = Vec::new();
    for (path, val) in objects {
        let is_setting = val
            .as_dict()
            .and_then(|m| m.get("org.freedesktop.NetworkManager.Settings.Connection"))
            .is_some();
        if !is_setting {
            continue;
        }
        if let Ok(Some(DbusVal::Dict(settings))) = bus.call_no_args(
            NM_BUS,
            path,
            "org.freedesktop.NetworkManager.Settings.Connection",
            "GetSettings",
            2000,
        ) {
            out.push(settings);
        }
    }
    out
}

fn scan_wireless_devices(
    bus: &SystemBus,
    objects: &BTreeMap<String, DbusVal>,
) -> Vec<(String, BTreeMap<String, DbusVal>)> {
    let mut wifi_devs = Vec::new();
    let mut has_cached_ap = false;
    for (path, val) in objects {
        let Some(ifaces) = val.as_dict() else {
            continue;
        };
        if ifaces.contains_key("org.freedesktop.NetworkManager.AccessPoint") {
            has_cached_ap = true;
        }
        let is_wifi = ifaces
            .get("org.freedesktop.NetworkManager.Device")
            .and_then(DbusVal::as_dict)
            .map(|d| dict_u32(d, "DeviceType") == NM_DEVICE_TYPE_WIFI)
            .unwrap_or(false);
        if is_wifi {
            wifi_devs.push(path.clone());
        }
    }

    for dev in &wifi_devs {
        let _ = bus.call_empty_vardict(
            NM_BUS,
            dev,
            "org.freedesktop.NetworkManager.Device.Wireless",
            "RequestScan",
            2500,
        );
    }

    if has_cached_ap || wifi_devs.is_empty() {
        return Vec::new();
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut ap_paths = Vec::new();
    while Instant::now() < deadline {
        for dev in &wifi_devs {
            if let Ok(Some(DbusVal::Array(arr))) = bus.call_no_args(
                NM_BUS,
                dev,
                "org.freedesktop.NetworkManager.Device.Wireless",
                "GetAllAccessPoints",
                2000,
            ) {
                for entry in arr {
                    if let Some(p) = entry.as_str() {
                        ap_paths.push(p.to_string());
                    }
                }
            }
        }
        if !ap_paths.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(350));
    }

    let mut extra = Vec::new();
    for path in ap_paths {
        if objects.contains_key(&path) {
            continue;
        }
        if let Ok(props) = bus.get_all_props(
            NM_BUS,
            &path,
            "org.freedesktop.NetworkManager.AccessPoint",
            1500,
        ) {
            extra.push((path, props));
        }
    }
    extra
}

pub fn network_status_json(do_scan: bool) -> String {
    let bus = match SystemBus::connect() {
        Ok(b) => b,
        Err(err) => return nm_error_json(&err),
    };
    let objects = match bus.get_managed_objects(NM_BUS, NM_ROOT_PATH, 4000) {
        Ok(o) => o,
        Err(err) => return nm_error_json(&err),
    };

    let mgr_props = objects
        .get(NM_MANAGER_PATH)
        .and_then(DbusVal::as_dict)
        .and_then(|ifaces| ifaces.get("org.freedesktop.NetworkManager"))
        .and_then(DbusVal::as_dict);

    let wifi_enabled = mgr_props
        .map(|m| dict_bool(m, "WirelessEnabled"))
        .unwrap_or(false);
    let check_enabled = mgr_props
        .map(|m| dict_bool(m, "ConnectivityCheckEnabled"))
        .unwrap_or(false);

    let portal_override = if check_enabled {
        bus.call_no_args(
            NM_BUS,
            NM_MANAGER_PATH,
            "org.freedesktop.NetworkManager",
            "CheckConnectivity",
            2000,
        )
        .ok()
        .flatten()
        .and_then(|v| v.as_u32())
        .map(|code| code == NM_CONNECTIVITY_PORTAL)
    } else {
        None
    };

    let saved_settings = fetch_saved_settings(&bus, &objects);
    let extra_aps = if do_scan && wifi_enabled {
        scan_wireless_devices(&bus, &objects)
    } else {
        Vec::new()
    };

    network_json_from_objects(
        &objects,
        &saved_settings,
        &extra_aps,
        do_scan,
        portal_override,
        Path::new("/sys/class/net"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(pairs: Vec<(&str, DbusVal)>) -> DbusVal {
        let mut map = BTreeMap::new();
        for (k, v) in pairs {
            map.insert(k.to_string(), v);
        }
        DbusVal::Dict(map)
    }

    #[test]
    fn human_name_filters_macs_uuids_and_hex_prefixes() {
        assert!(!has_human_name(""));
        assert!(!has_human_name("  "));
        assert!(!has_human_name("14:5A:FC:18:15:D2"));
        assert!(!has_human_name("14-5a-fc-18-15-d2"));
        assert!(!has_human_name("550e8400-e29b-41d4-a716-446655440000"));
        assert!(!has_human_name("550e8400e29b41d4a716446655440000"));
        assert!(!has_human_name("68-45-78-90-AB-CD-EF"));
        assert!(has_human_name("Moondrop Space Travel"));
        assert!(has_human_name("CAR BT"));
    }

    #[test]
    fn bluetooth_missing_adapter_returns_error_contract() {
        let empty = BTreeMap::new();
        let json = bluetooth_json_from_objects(&empty);
        assert!(json.contains(r#""ok":false"#));
        assert!(json.contains(r#""available":false"#));
        assert!(json.contains(r#""tooltip":"Bluetooth indisponível""#));
    }

    #[test]
    fn bluetooth_powered_formats_connected_paired_and_discovered() {
        let mut objects = BTreeMap::new();
        objects.insert(
            "/org/bluez/hci0".to_string(),
            dict(vec![(
                "org.bluez.Adapter1",
                dict(vec![
                    ("Address", DbusVal::Str("14:5A:FC:18:15:D2".into())),
                    ("Alias", DbusVal::Str("t14".into())),
                    ("Powered", DbusVal::Bool(true)),
                    ("Discoverable", DbusVal::Bool(false)),
                    ("Pairable", DbusVal::Bool(true)),
                ]),
            )]),
        );
        objects.insert(
            "/org/bluez/hci0/dev_1".to_string(),
            dict(vec![
                (
                    "org.bluez.Device1",
                    dict(vec![
                        ("Address", DbusVal::Str("AA:BB:CC:DD:EE:01".into())),
                        ("Name", DbusVal::Str("Headphones".into())),
                        ("Alias", DbusVal::Str("My Headphones".into())),
                        ("Adapter", DbusVal::Str("/org/bluez/hci0".into())),
                        ("Paired", DbusVal::Bool(true)),
                        ("Trusted", DbusVal::Bool(true)),
                        ("Connected", DbusVal::Bool(true)),
                        ("Blocked", DbusVal::Bool(false)),
                        ("Icon", DbusVal::Str("audio-headphones".into())),
                    ]),
                ),
                (
                    "org.bluez.Battery1",
                    dict(vec![("Percentage", DbusVal::Byte(85))]),
                ),
            ]),
        );
        objects.insert(
            "/org/bluez/hci0/dev_2".to_string(),
            dict(vec![(
                "org.bluez.Device1",
                dict(vec![
                    ("Address", DbusVal::Str("AA:BB:CC:DD:EE:02".into())),
                    ("Name", DbusVal::Str("Speaker".into())),
                    ("Alias", DbusVal::Str("Speaker".into())),
                    ("Adapter", DbusVal::Str("/org/bluez/hci0".into())),
                    ("Paired", DbusVal::Bool(true)),
                    ("Trusted", DbusVal::Bool(false)),
                    ("Connected", DbusVal::Bool(false)),
                    ("Blocked", DbusVal::Bool(false)),
                    ("Icon", DbusVal::Str("audio-card".into())),
                ]),
            )]),
        );
        objects.insert(
            "/org/bluez/hci0/dev_3".to_string(),
            dict(vec![(
                "org.bluez.Device1",
                dict(vec![
                    ("Address", DbusVal::Str("AA:BB:CC:DD:EE:03".into())),
                    ("Name", DbusVal::Str("AA:BB:CC:DD:EE:03".into())),
                    ("Adapter", DbusVal::Str("/org/bluez/hci0".into())),
                    ("Paired", DbusVal::Bool(false)),
                    ("Connected", DbusVal::Bool(false)),
                ]),
            )]),
        );

        let json = bluetooth_json_from_objects(&objects);
        assert!(json.contains(r#""ok":true"#), "{json}");
        assert!(json.contains(r#""connected_count":1"#), "{json}");
        assert!(json.contains(r#""battery":85"#), "{json}");
        assert!(json.contains(r#""tooltip":"Bluetooth: My Headphones • 85%""#), "{json}");
        assert!(json.contains(r#""discovered":[]"#), "{json}");
        assert!(json.contains(r#""paired_devices":[{"mac":"AA:BB:CC:DD:EE:02""#), "{json}");
    }

    #[test]
    fn bluetooth_unpowered_and_multi_adapter_contracts() {
        let mut objects = BTreeMap::new();
        objects.insert(
            "/org/bluez/hci0".to_string(),
            dict(vec![(
                "org.bluez.Adapter1",
                dict(vec![
                    ("Address", DbusVal::Str("14:5A:FC:18:15:D2".into())),
                    ("Alias", DbusVal::Str("hci0".into())),
                    ("Powered", DbusVal::Bool(false)),
                ]),
            )]),
        );
        objects.insert(
            "/org/bluez/hci0/dev_1".to_string(),
            dict(vec![(
                "org.bluez.Device1",
                dict(vec![
                    ("Address", DbusVal::Str("AA:BB:CC:DD:EE:10".into())),
                    ("Alias", DbusVal::Str("Mouse".into())),
                    ("Adapter", DbusVal::Str("/org/bluez/hci0".into())),
                    ("Paired", DbusVal::Bool(true)),
                    ("Connected", DbusVal::Bool(true)),
                ]),
            )]),
        );
        let off_json = bluetooth_json_from_objects(&objects);
        assert!(off_json.contains(r#""powered":false"#), "{off_json}");
        assert!(off_json.contains(r#""connected_count":0"#), "{off_json}");
        assert!(off_json.contains(r#""tooltip":"Bluetooth desligado""#), "{off_json}");

        // Turn hci0 on, add 2 more connected devs + 1 device on secondary hci1 adapter.
        objects.insert(
            "/org/bluez/hci0".to_string(),
            dict(vec![(
                "org.bluez.Adapter1",
                dict(vec![
                    ("Address", DbusVal::Str("14:5A:FC:18:15:D2".into())),
                    ("Alias", DbusVal::Str("hci0".into())),
                    ("Powered", DbusVal::Bool(true)),
                ]),
            )]),
        );
        for (path, mac, alias) in [
            ("/org/bluez/hci0/dev_2", "AA:BB:CC:DD:EE:11", "Alfa"),
            ("/org/bluez/hci0/dev_3", "AA:BB:CC:DD:EE:12", "Beta"),
        ] {
            objects.insert(
                path.to_string(),
                dict(vec![(
                    "org.bluez.Device1",
                    dict(vec![
                        ("Address", DbusVal::Str(mac.into())),
                        ("Alias", DbusVal::Str(alias.into())),
                        ("Adapter", DbusVal::Str("/org/bluez/hci0".into())),
                        ("Paired", DbusVal::Bool(true)),
                        ("Connected", DbusVal::Bool(true)),
                    ]),
                )]),
            );
        }
        objects.insert(
            "/org/bluez/hci1/dev_4".to_string(),
            dict(vec![(
                "org.bluez.Device1",
                dict(vec![
                    ("Address", DbusVal::Str("AA:BB:CC:DD:EE:99".into())),
                    ("Alias", DbusVal::Str("OtherAdapterDev".into())),
                    ("Adapter", DbusVal::Str("/org/bluez/hci1".into())),
                    ("Paired", DbusVal::Bool(true)),
                    ("Connected", DbusVal::Bool(true)),
                ]),
            )]),
        );

        let multi_json = bluetooth_json_from_objects(&objects);
        assert!(multi_json.contains(r#""connected_count":3"#), "{multi_json}");
        assert!(multi_json.contains(r#""tooltip":"Bluetooth: Alfa, Beta +1""#), "{multi_json}");
        assert!(!multi_json.contains("OtherAdapterDev"), "{multi_json}");
    }

    #[test]
    fn network_missing_manager_returns_error_contract() {
        let empty = BTreeMap::new();
        let json = network_json_from_objects(&empty, &[], &[], false, None, Path::new("/nonexistent"));
        assert!(json.contains(r#""ok":false"#));
        assert!(json.contains(r#""status":"error""#));
        assert!(json.contains(r#""tooltip":"NetworkManager indisponível""#));
    }

    #[test]
    fn network_wifi_active_scan_and_vpn_contract() {
        let mut objects = BTreeMap::new();
        objects.insert(
            NM_MANAGER_PATH.to_string(),
            dict(vec![(
                "org.freedesktop.NetworkManager",
                dict(vec![
                    ("WirelessEnabled", DbusVal::Bool(true)),
                    ("Connectivity", DbusVal::U32(NM_CONNECTIVITY_PORTAL)),
                    (
                        "PrimaryConnection",
                        DbusVal::Str("/org/freedesktop/NetworkManager/ActiveConnection/1".into()),
                    ),
                    (
                        "ActiveConnections",
                        DbusVal::Array(vec![DbusVal::Str(
                            "/org/freedesktop/NetworkManager/ActiveConnection/1".into(),
                        )]),
                    ),
                ]),
            )]),
        );
        objects.insert(
            "/org/freedesktop/NetworkManager/ActiveConnection/1".to_string(),
            dict(vec![(
                "org.freedesktop.NetworkManager.Connection.Active",
                dict(vec![
                    ("Id", DbusVal::Str("SuperLongCorporateWiFiName".into())),
                    ("Uuid", DbusVal::Str("uuid-wifi".into())),
                    ("Type", DbusVal::Str("802-11-wireless".into())),
                    (
                        "Devices",
                        DbusVal::Array(vec![DbusVal::Str(
                            "/org/freedesktop/NetworkManager/Devices/4".into(),
                        )]),
                    ),
                    (
                        "SpecificObject",
                        DbusVal::Str("/org/freedesktop/NetworkManager/AccessPoint/10".into()),
                    ),
                    (
                        "Ip4Config",
                        DbusVal::Str("/org/freedesktop/NetworkManager/IP4Config/4".into()),
                    ),
                ]),
            )]),
        );
        objects.insert(
            "/org/freedesktop/NetworkManager/Devices/4".to_string(),
            dict(vec![
                (
                    "org.freedesktop.NetworkManager.Device",
                    dict(vec![
                        ("Interface", DbusVal::Str("wlp3s0".into())),
                        ("DeviceType", DbusVal::U32(NM_DEVICE_TYPE_WIFI)),
                    ]),
                ),
                (
                    "org.freedesktop.NetworkManager.Device.Statistics",
                    dict(vec![
                        ("RxBytes", DbusVal::U64(1234)),
                        ("TxBytes", DbusVal::U64(5678)),
                    ]),
                ),
            ]),
        );
        objects.insert(
            "/org/freedesktop/NetworkManager/IP4Config/4".to_string(),
            dict(vec![(
                "org.freedesktop.NetworkManager.IP4Config",
                dict(vec![(
                    "AddressData",
                    DbusVal::Array(vec![dict(vec![("address", DbusVal::Str("10.0.0.42".into()))])]),
                )]),
            )]),
        );
        objects.insert(
            "/org/freedesktop/NetworkManager/AccessPoint/10".to_string(),
            dict(vec![(
                "org.freedesktop.NetworkManager.AccessPoint",
                dict(vec![
                    ("Ssid", DbusVal::Bytes(b"SuperLongCorporateWiFiName".to_vec())),
                    ("Strength", DbusVal::Byte(82)),
                    ("Frequency", DbusVal::U32(5500)),
                    ("Flags", DbusVal::U32(1)),
                    ("WpaFlags", DbusVal::U32(0)),
                    ("RsnFlags", DbusVal::U32(NM_AP_SEC_KEY_MGMT_PSK)),
                ]),
            )]),
        );
        objects.insert(
            "/org/freedesktop/NetworkManager/AccessPoint/11".to_string(),
            dict(vec![(
                "org.freedesktop.NetworkManager.AccessPoint",
                dict(vec![
                    ("Ssid", DbusVal::Bytes(b"GuestOpen".to_vec())),
                    ("Strength", DbusVal::Byte(45)),
                    ("Frequency", DbusVal::U32(2412)),
                    ("Flags", DbusVal::U32(0)),
                    ("WpaFlags", DbusVal::U32(0)),
                    ("RsnFlags", DbusVal::U32(0)),
                ]),
            )]),
        );

        let settings = vec![
            {
                let mut m = BTreeMap::new();
                m.insert(
                    "connection".to_string(),
                    dict(vec![
                        ("id", DbusVal::Str("SuperLongCorporateWiFiName".into())),
                        ("uuid", DbusVal::Str("uuid-wifi".into())),
                        ("type", DbusVal::Str("802-11-wireless".into())),
                    ]),
                );
                m
            },
            {
                let mut m = BTreeMap::new();
                m.insert(
                    "connection".to_string(),
                    dict(vec![
                        ("id", DbusVal::Str("WorkVPN".into())),
                        ("uuid", DbusVal::Str("uuid-vpn".into())),
                        ("type", DbusVal::Str("wireguard".into())),
                    ]),
                );
                m
            },
        ];

        let json = network_json_from_objects(
            &objects,
            &settings,
            &[],
            true,
            None,
            Path::new("/nonexistent"),
        );
        assert!(json.contains(r#""ok":true"#), "{json}");
        assert!(json.contains(r#""text":"󰤨 SuperLongCorporat…""#), "{json}");
        assert!(
            json.contains(r#""tooltip":"Wi‑Fi: SuperLongCorporateWiFiName • 5 GHz • 10.0.0.42""#),
            "{json}"
        );
        assert!(json.contains(r#""active_freq":"5 GHz""#), "{json}");
        assert!(json.contains(r#""rx_bytes":1234"#), "{json}");
        assert!(json.contains(r#""portal":true"#), "{json}");
        assert!(json.contains(r#""ssid":"GuestOpen","signal":45,"security":"","secure":false"#), "{json}");
        assert!(json.contains(r#""name":"WorkVPN","uuid":"uuid-vpn","type":"wireguard","active":false"#), "{json}");
    }
}

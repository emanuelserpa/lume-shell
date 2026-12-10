use crate::dbus::{DbusVal, SystemBus};
use crate::telemetry::escape_json;
use std::collections::BTreeSet;
use std::env;
use std::ffi::CString;
use std::fs;
use std::os::raw::{c_char, c_int};
use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION: u32 = 1;
const KDECONNECT_BUS: &str = "org.kde.kdeconnect";
const KDECONNECT_DAEMON_PATH: &str = "/modules/kdeconnect";
const KDECONNECT_DAEMON_IFACE: &str = "org.kde.kdeconnect.daemon";
const KDECONNECT_DEVICE_IFACE: &str = "org.kde.kdeconnect.device";
const KDECONNECT_BATTERY_IFACE: &str = "org.kde.kdeconnect.device.battery";

const W_OK: c_int = 2;
const X_OK: c_int = 1;

extern "C" {
    fn access(pathname: *const c_char, mode: c_int) -> c_int;
    fn getuid() -> u32;
}

pub(crate) fn is_writable(path: &Path) -> bool {
    let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else {
        return false;
    };
    unsafe { access(cpath.as_ptr(), W_OK) == 0 }
}

pub(crate) fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_env = env::var_os("PATH")?;
    for dir in env::split_paths(&path_env) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            if let Ok(cpath) = CString::new(candidate.to_string_lossy().as_bytes()) {
                if unsafe { access(cpath.as_ptr(), X_OK) == 0 } {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub(crate) fn read_u64_file(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn opt_json_str(value: Option<&str>) -> String {
    match value {
        Some(s) => format!("\"{}\"", escape_json(s)),
        None => "null".to_string(),
    }
}

fn sorted_dir_names(root: &Path, prefix: Option<&str>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| prefix.is_none_or(|p| name.starts_with(p)))
        .collect();
    names.sort();
    names
}

pub(crate) fn parse_brightnessctl_m(output: &str, returncode: i32, err: &str) -> String {
    if returncode != 0 {
        let msg = if err.trim().is_empty() {
            "Não foi possível ler o brilho."
        } else {
            err.trim()
        };
        return format!(
            "{{\"ok\":false,\"version\":{},\"available\":false,\"brightness\":0,\"device\":\"\",\"error\":{}}}",
            VERSION,
            opt_json_str(Some(msg))
        );
    }

    let line = output.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let fields: Vec<&str> = line.split(',').collect();
    let device = fields.first().map(|s| s.trim()).unwrap_or("");
    let percent = fields
        .iter()
        .find_map(|f| {
            let trimmed = f.trim();
            trimmed
                .strip_suffix('%')
                .and_then(|num| num.parse::<i32>().ok())
        })
        .unwrap_or(-1);

    if !(0..=100).contains(&percent) {
        return format!(
            "{{\"ok\":false,\"version\":{},\"available\":false,\"brightness\":0,\"device\":\"{}\",\"error\":\"Saída inválida do brightnessctl.\"}}",
            VERSION,
            escape_json(device)
        );
    }

    format!(
        "{{\"ok\":true,\"version\":{},\"available\":true,\"brightness\":{},\"device\":\"{}\",\"error\":null}}",
        VERSION,
        percent,
        escape_json(device)
    )
}

pub fn brightness_status_json(backlight_root: &Path) -> String {
    for dev in sorted_dir_names(backlight_root, None) {
        let base = backlight_root.join(&dev);
        let cur = read_u64_file(&base.join("brightness"));
        let max = read_u64_file(&base.join("max_brightness"));
        if let (Some(c), Some(m)) = (cur, max) {
            if m > 0 {
                let pct = ((c as f64 / m as f64) * 100.0).round().clamp(0.0, 100.0) as u32;
                return format!(
                    "{{\"ok\":true,\"version\":{},\"available\":true,\"brightness\":{},\"device\":\"{}\",\"error\":null}}",
                    VERSION,
                    pct,
                    escape_json(&dev)
                );
            }
        }
    }

    if backlight_root == Path::new("/sys/class/backlight") {
        if let Ok(out) = Command::new("brightnessctl").arg("-m").output() {
            let code = out.status.code().unwrap_or(1);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            return parse_brightnessctl_m(&stdout, code, &stderr);
        }
    }

    format!(
        "{{\"ok\":false,\"version\":{},\"available\":false,\"brightness\":0,\"device\":\"\",\"error\":\"Não foi possível ler o brilho.\"}}",
        VERSION
    )
}

fn run_brightnessctl(args: &[String], fail_msg: &str, reported_brightness: Option<i32>) -> (String, i32) {
    let b_json = match reported_brightness {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    match Command::new("brightnessctl").args(args).output() {
        Ok(out) if out.status.success() => (
            format!(
                "{{\"ok\":true,\"version\":{},\"brightness\":{},\"error\":null}}",
                VERSION, b_json
            ),
            0,
        ),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let msg = if err.is_empty() { fail_msg } else { &err };
            (
                format!(
                    "{{\"ok\":false,\"version\":{},\"brightness\":{},\"error\":{}}}",
                    VERSION,
                    b_json,
                    opt_json_str(Some(msg))
                ),
                1,
            )
        }
        Err(err) => (
            format!(
                "{{\"ok\":false,\"version\":{},\"brightness\":{},\"error\":{}}}",
                VERSION,
                b_json,
                opt_json_str(Some(&err.to_string()))
            ),
            1,
        ),
    }
}

pub fn brightness_action(args: &[String]) -> (String, i32) {
    match args {
        [op, val] if op == "set" || op == "dim" => {
            let Ok(pct) = val.parse::<i32>() else {
                return (
                    format!(
                        "{{\"ok\":false,\"version\":{},\"brightness\":null,\"error\":\"Brilho inválido.\"}}",
                        VERSION
                    ),
                    2,
                );
            };
            if !(1..=100).contains(&pct) {
                return (
                    format!(
                        "{{\"ok\":false,\"version\":{},\"brightness\":null,\"error\":\"O brilho deve ficar entre 1 e 100.\"}}",
                        VERSION
                    ),
                    2,
                );
            }
            let pct_arg = format!("{pct}%");
            if op == "set" {
                run_brightnessctl(
                    &["set".to_string(), pct_arg],
                    "Não foi possível alterar o brilho.",
                    Some(pct),
                )
            } else {
                run_brightnessctl(
                    &["-s".to_string(), "set".to_string(), pct_arg],
                    "Não foi possível reduzir o brilho.",
                    Some(pct),
                )
            }
        }
        [op] if op == "restore" => run_brightnessctl(
            &["-r".to_string()],
            "Não foi possível restaurar o brilho.",
            None,
        ),
        _ => (
            format!(
                "{{\"ok\":false,\"version\":{},\"brightness\":null,\"error\":\"Uso: brightness-action <set|dim> <1-100> | restore\"}}",
                VERSION
            ),
            2,
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KdeDevice {
    pub id: String,
    pub name: String,
    pub reachable: bool,
    pub paired: bool,
    pub battery: i32,
    pub charging: bool,
}

pub(crate) fn build_kdeconnect_payload(
    devices: &[KdeDevice],
    ok: bool,
    available: bool,
    daemon: bool,
    error: Option<&str>,
) -> String {
    let mut reachable: Vec<KdeDevice> = devices.iter().filter(|d| d.reachable).cloned().collect();
    let mut offline: Vec<KdeDevice> = devices.iter().filter(|d| !d.reachable).cloned().collect();
    reachable.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    offline.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let reachable_count = reachable.len();
    let ordered: Vec<KdeDevice> = reachable.iter().chain(offline.iter()).cloned().collect();

    let (text, tooltip) = if !available {
        ("󰏲".to_string(), "KDE Connect não instalado".to_string())
    } else if !daemon {
        (
            "󰏲".to_string(),
            "KDE Connect indisponível (daemon parado?)".to_string(),
        )
    } else if ordered.is_empty() {
        ("󰏲".to_string(), "Nenhum aparelho KDE Connect".to_string())
    } else if reachable_count == 1 {
        let d = &reachable[0];
        let label = if d.name.is_empty() { &d.id } else { &d.name };
        let bat = if d.battery >= 0 {
            format!(" • {}%", d.battery)
        } else {
            String::new()
        };
        ("󰏲".to_string(), format!("KDE Connect: {label}{bat}"))
    } else if !reachable.is_empty() {
        let names: Vec<&str> = reachable
            .iter()
            .take(2)
            .map(|d| if d.name.is_empty() { d.id.as_str() } else { d.name.as_str() })
            .collect();
        let extra = if reachable_count > 2 {
            format!(" +{}", reachable_count - 2)
        } else {
            String::new()
        };
        (
            format!("󰏲 {reachable_count}"),
            format!("KDE Connect: {}{extra}", names.join(", ")),
        )
    } else {
        (
            "󰏲".to_string(),
            format!("KDE Connect: {} pareado(s), nenhum alcançável", ordered.len()),
        )
    };

    let devs_json: Vec<String> = ordered
        .iter()
        .map(|d| {
            format!(
                "{{\"id\":\"{}\",\"name\":\"{}\",\"reachable\":{},\"paired\":{},\"battery\":{},\"charging\":{}}}",
                escape_json(&d.id),
                escape_json(&d.name),
                d.reachable,
                d.paired,
                d.battery,
                d.charging,
            )
        })
        .collect();

    format!(
        "{{\"ok\":{},\"version\":{},\"available\":{},\"daemon\":{},\"visible\":{},\"reachable_count\":{},\"devices\":[{}],\"text\":\"{}\",\"tooltip\":\"{}\",\"error\":{}}}",
        ok,
        VERSION,
        available,
        daemon,
        available,
        reachable_count,
        devs_json.join(","),
        escape_json(&text),
        escape_json(&tooltip),
        opt_json_str(error)
    )
}

pub fn kdeconnect_status_json() -> String {
    if find_in_path("kdeconnect-cli").is_none() {
        return build_kdeconnect_payload(&[], false, false, false, Some("kdeconnect-cli não encontrado"));
    }

    let bus = match SystemBus::connect_session() {
        Ok(b) => b,
        Err(err) => {
            return build_kdeconnect_payload(&[], false, true, false, Some(&err));
        }
    };

    let ids = match bus.call_two_bools(
        KDECONNECT_BUS,
        KDECONNECT_DAEMON_PATH,
        KDECONNECT_DAEMON_IFACE,
        "devices",
        false,
        false,
        4000,
    ) {
        Ok(Some(DbusVal::Array(arr))) => arr
            .into_iter()
            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>(),
        Ok(_) => Vec::new(),
        Err(err) => {
            let short = err.lines().next().unwrap_or("Falha ao listar aparelhos.");
            let clipped: String = short.chars().take(180).collect();
            return build_kdeconnect_payload(&[], false, true, false, Some(&clipped));
        }
    };

    let mut devices = Vec::with_capacity(ids.len());
    let mut battery_queries = 0usize;
    for dev_id in ids {
        if dev_id.is_empty() {
            continue;
        }
        let dev_path = format!("/modules/kdeconnect/devices/{dev_id}");
        let props = bus
            .get_all_props(KDECONNECT_BUS, &dev_path, KDECONNECT_DEVICE_IFACE, 2000)
            .unwrap_or_default();
        let name = props
            .get("name")
            .and_then(DbusVal::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&dev_id)
            .to_string();
        let reachable = props
            .get("isReachable")
            .and_then(DbusVal::as_bool)
            .unwrap_or(false);
        let paired = props
            .get("isPaired")
            .and_then(DbusVal::as_bool)
            .unwrap_or(false);

        let mut battery = -1i32;
        let mut charging = false;
        if reachable && battery_queries < 5 {
            battery_queries += 1;
            let bat_path = format!("{dev_path}/battery");
            if let Ok(bprops) =
                bus.get_all_props(KDECONNECT_BUS, &bat_path, KDECONNECT_BATTERY_IFACE, 1500)
            {
                if let Some(c) = bprops.get("charge").and_then(DbusVal::as_i32) {
                    if (0..=100).contains(&c) {
                        battery = c;
                    }
                }
                charging = bprops
                    .get("isCharging")
                    .and_then(DbusVal::as_bool)
                    .unwrap_or(false);
            }
        }

        devices.push(KdeDevice {
            id: dev_id,
            name,
            reachable,
            paired,
            battery,
            charging,
        });
    }

    build_kdeconnect_payload(&devices, true, true, true, None)
}

fn detect_battery_name(power_supply_root: &Path, prefer_bat0: bool) -> Option<String> {
    let names = sorted_dir_names(power_supply_root, Some("BAT"));
    if names.is_empty() {
        return None;
    }
    if prefer_bat0 && names.iter().any(|n| n == "BAT0") {
        return Some("BAT0".to_string());
    }
    Some(names.into_iter().next().unwrap())
}

pub fn battery_health_json(power_supply_root: &Path) -> String {
    let Some(bat) = detect_battery_name(power_supply_root, false) else {
        return format!(
            "{{\"ok\":true,\"version\":{},\"available\":false,\"health_percentage\":0,\"error\":null}}",
            VERSION
        );
    };
    let base = power_supply_root.join(&bat);
    let full = read_u64_file(&base.join("energy_full"));
    let design = read_u64_file(&base.join("energy_full_design"));
    match (full, design) {
        (Some(f), Some(d)) if f > 0 && d > 0 => {
            let pct = ((f as f64 / d as f64) * 100.0).clamp(0.0, 100.0);
            let rounded = (pct * 10.0).round() / 10.0;
            format!(
                "{{\"ok\":true,\"version\":{},\"available\":true,\"battery\":\"{}\",\"health_percentage\":{rounded:.1},\"error\":null}}",
                VERSION,
                escape_json(&bat)
            )
        }
        _ => format!(
            "{{\"ok\":true,\"version\":{},\"available\":false,\"health_percentage\":0,\"error\":null}}",
            VERSION
        ),
    }
}

pub(crate) fn power_supply_on_ac(power_supply_root: &Path) -> bool {
    for name in sorted_dir_names(power_supply_root, Some("AC")) {
        if read_u64_file(&power_supply_root.join(name).join("online")) == Some(1) {
            return true;
        }
    }
    false
}

pub fn battery_charge_limit_status_json(power_supply_root: &Path) -> String {
    let on_ac = power_supply_on_ac(power_supply_root);
    let Some(bat) = detect_battery_name(power_supply_root, true) else {
        return format!(
            "{{\"ok\":false,\"version\":{},\"available\":false,\"limit\":0,\"on_ac\":{},\"error\":\"Sensor de limite de carga não encontrado.\"}}",
            VERSION, on_ac
        );
    };
    let limit = read_u64_file(
        &power_supply_root
            .join(&bat)
            .join("charge_control_end_threshold"),
    );
    match limit {
        Some(lim) => format!(
            "{{\"ok\":true,\"version\":{},\"available\":true,\"battery\":\"{}\",\"limit\":{},\"on_ac\":{},\"error\":null}}",
            VERSION,
            escape_json(&bat),
            lim,
            on_ac
        ),
        None => format!(
            "{{\"ok\":false,\"version\":{},\"available\":false,\"limit\":0,\"on_ac\":{},\"error\":\"Sensor de limite de carga não encontrado.\"}}",
            VERSION, on_ac
        ),
    }
}

pub fn cpu_boost_status_json(sys_root: &Path) -> String {
    let backends = [
        ("cpufreq", sys_root.join("devices/system/cpu/cpufreq/boost"), false),
        (
            "intel-pstate",
            sys_root.join("devices/system/cpu/intel_pstate/no_turbo"),
            true,
        ),
    ];
    let Some((name, path, inverted)) = backends.into_iter().find(|(_, p, _)| p.is_file()) else {
        return format!(
            "{{\"ok\":true,\"version\":{},\"available\":false,\"enabled\":false,\"requires_auth\":false,\"error\":null}}",
            VERSION
        );
    };

    let raw = match fs::read_to_string(&path) {
        Ok(s) => s.trim().to_string(),
        Err(err) => {
            return format!(
                "{{\"ok\":false,\"version\":{},\"available\":true,\"enabled\":false,\"requires_auth\":false,\"error\":{}}}",
                VERSION,
                opt_json_str(Some(&err.to_string()))
            );
        }
    };
    if raw != "0" && raw != "1" {
        return format!(
            "{{\"ok\":false,\"version\":{},\"available\":true,\"enabled\":false,\"requires_auth\":false,\"error\":\"valor sysfs inválido\"}}",
            VERSION
        );
    }

    let val = raw == "1";
    let enabled = if inverted { !val } else { val };
    let requires_auth = !is_writable(&path);
    format!(
        "{{\"ok\":true,\"version\":{},\"available\":true,\"enabled\":{},\"requires_auth\":{},\"backend\":\"{}\",\"error\":null}}",
        VERSION, enabled, requires_auth, name
    )
}

pub(crate) fn extract_steam_app_ids(raw: &[u8]) -> Vec<u64> {
    let needle = b"steam_app_";
    let mut ids = BTreeSet::new();
    let mut i = 0usize;
    while i + needle.len() < raw.len() {
        if raw[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            let start = i + needle.len();
            let mut end = start;
            while end < raw.len() && raw[end].is_ascii_digit() {
                end += 1;
            }
            if end > start {
                if let Ok(s) = std::str::from_utf8(&raw[start..end]) {
                    if let Ok(id) = s.parse::<u64>() {
                        ids.insert(id);
                    }
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    ids.into_iter().collect()
}

pub(crate) fn parse_acf_name(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("\"name\"") else {
            continue;
        };
        let rest = rest.trim_start();
        if let Some(after_quote) = rest.strip_prefix('"') {
            if let Some(end) = after_quote.find('"') {
                return Some(after_quote[..end].trim().to_string());
            }
        }
    }
    None
}

pub fn game_status_json(proc_root: &Path, steamapps_dir: &Path) -> String {
    let mut all_ids = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(proc_root) {
        for entry in entries.filter_map(Result::ok) {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(raw) = fs::read(entry.path().join("cmdline")) {
                for id in extract_steam_app_ids(&raw) {
                    all_ids.insert(id);
                }
            }
        }
    }

    let mut games = Vec::with_capacity(all_ids.len());
    for id in &all_ids {
        let manifest = steamapps_dir.join(format!("appmanifest_{id}.acf"));
        let name = fs::read_to_string(manifest)
            .ok()
            .and_then(|t| parse_acf_name(&t))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("App {id}"));
        games.push(format!(
            "{{\"app_id\":\"{id}\",\"name\":\"{}\"}}",
            escape_json(&name)
        ));
    }

    format!(
        "{{\"ok\":true,\"version\":{},\"available\":true,\"active\":{},\"count\":{},\"games\":[{}],\"error\":null}}",
        VERSION,
        !games.is_empty(),
        games.len(),
        games.join(",")
    )
}

pub fn default_game_paths() -> (PathBuf, PathBuf) {
    let proc_root = env::var_os("QSGAME_PROC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/proc"));
    let steamapps = env::var_os("QSGAME_STEAMAPPS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"));
            home.join(".local/share/Steam/steamapps")
        });
    (proc_root, steamapps)
}

pub fn recording_state_file() -> PathBuf {
    let base = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/lume-shell-{}", unsafe { getuid() })));
    base.join("lume-shell-recording").join("state.json")
}

pub fn recording_status_json(script_fallback: Option<&Path>) -> String {
    let state = recording_state_file();
    if !state.exists() {
        return format!("{{\"ok\":true,\"version\":{},\"active\":false}}", VERSION);
    }
    if let Some(script) = script_fallback {
        if let Ok(out) = Command::new("python3")
            .args(["-B", &script.to_string_lossy(), "status"])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !text.is_empty() {
                    return text;
                }
            }
        }
    }
    format!("{{\"ok\":true,\"version\":{},\"active\":false}}", VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("lumeshell_hw_{tag}_{nanos}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn brightness_sysfs_and_parser_contracts() {
        let tmp = TempDir::new("bl");
        let bl = tmp.0.join("amdgpu_bl1");
        fs::create_dir_all(&bl).unwrap();
        fs::write(bl.join("brightness"), "52432\n").unwrap();
        fs::write(bl.join("max_brightness"), "65535\n").unwrap();

        let json = brightness_status_json(&tmp.0);
        assert_eq!(
            json,
            r#"{"ok":true,"version":1,"available":true,"brightness":80,"device":"amdgpu_bl1","error":null}"#
        );

        assert!(parse_brightnessctl_m("amdgpu_bl1,backlight,44,67%,65", 0, "").contains(r#""brightness":67"#));
        assert!(parse_brightnessctl_m("", 1, "no device").contains(r#""ok":false"#));
    }

    #[test]
    fn brightness_action_rejects_out_of_range() {
        let (json, code) = brightness_action(&["set".into(), "0".into()]);
        assert_eq!(code, 2);
        assert!(json.contains(r#""ok":false"#));
        let (json2, code2) = brightness_action(&["dim".into(), "101".into()]);
        assert_eq!(code2, 2);
        assert!(json2.contains(r#""ok":false"#));
    }

    #[test]
    fn battery_health_and_charge_limit_contracts() {
        let tmp = TempDir::new("bat");
        let bat = tmp.0.join("BAT0");
        let ac = tmp.0.join("AC");
        fs::create_dir_all(&bat).unwrap();
        fs::create_dir_all(&ac).unwrap();
        fs::write(bat.join("energy_full"), "43360000\n").unwrap();
        fs::write(bat.join("energy_full_design"), "50450000\n").unwrap();
        fs::write(bat.join("charge_control_end_threshold"), "80\n").unwrap();
        fs::write(ac.join("online"), "1\n").unwrap();

        let health = battery_health_json(&tmp.0);
        assert!(health.contains(r#""health_percentage":85.9"#), "{health}");

        let limit = battery_charge_limit_status_json(&tmp.0);
        assert!(limit.contains(r#""limit":80,"on_ac":true"#), "{limit}");
    }

    #[test]
    fn cpu_boost_supports_inverted_intel_pstate() {
        let tmp = TempDir::new("boost");
        let dir = tmp.0.join("devices/system/cpu/intel_pstate");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("no_turbo"), "0\n").unwrap();

        let json = cpu_boost_status_json(&tmp.0);
        assert!(json.contains(r#""enabled":true"#), "{json}");
        assert!(json.contains(r#""backend":"intel-pstate""#), "{json}");
    }

    #[test]
    fn game_status_scans_proc_and_manifest() {
        let tmp = TempDir::new("game");
        let proc = tmp.0.join("proc");
        let pid = proc.join("4242");
        let steam = tmp.0.join("steamapps");
        fs::create_dir_all(&pid).unwrap();
        fs::create_dir_all(&steam).unwrap();
        fs::write(pid.join("cmdline"), b"/bin/reaper\0steam_app_1245620\0--arg").unwrap();
        fs::write(
            steam.join("appmanifest_1245620.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1245620\"\n\t\"name\"\t\t\"ELDEN RING\"\n}\n",
        )
        .unwrap();

        let json = game_status_json(&proc, &steam);
        assert!(json.contains(r#""active":true,"count":1"#), "{json}");
        assert!(json.contains(r#""app_id":"1245620","name":"ELDEN RING""#), "{json}");
    }

    #[test]
    fn kdeconnect_payload_orders_reachable_first() {
        let devs = vec![
            KdeDevice {
                id: "b".into(),
                name: "Beta".into(),
                reachable: false,
                paired: true,
                battery: -1,
                charging: false,
            },
            KdeDevice {
                id: "a".into(),
                name: "Alpha".into(),
                reachable: true,
                paired: true,
                battery: 80,
                charging: false,
            },
        ];
        let json = build_kdeconnect_payload(&devs, true, true, true, None);
        assert!(json.contains(r#""reachable_count":1"#), "{json}");
        assert!(json.contains(r#""tooltip":"KDE Connect: Alpha • 80%""#), "{json}");
        let idx_a = json.find(r#""id":"a""#).unwrap();
        let idx_b = json.find(r#""id":"b""#).unwrap();
        assert!(idx_a < idx_b, "{json}");
    }
}

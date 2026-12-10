//! Native power-profile, CPU boost, battery charge-limit controls, and multi-call privileged writers.

use crate::bounded::run_command_bounded;
use crate::hw::{battery_charge_limit_status_json, cpu_boost_status_json, is_writable, power_supply_on_ac, read_u64_file};
use crate::paths;
use crate::power_policy::{load_user_automations, run_bounded_status, user_automations_path};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const VERSION: u32 = 1;
const EXTRA_LOW_POWER_ID: &str = "extra-low-power";
const EXTRA_LOW_POWER_CAP_KHZ: u64 = 1_600_000;

const SYS_ROOT: &str = "/sys";
const SYS_POWER_SUPPLY: &str = "/sys/class/power_supply";

const CPU_BOOST_HELPER: &str = "/usr/lib/lumeshell/lumeshell-cpu-boost";
const POWER_PROFILE_HELPER: &str = "/usr/lib/lumeshell/lumeshell-power-profile";
const CHARGE_LIMIT_HELPER: &str = "/usr/lib/lumeshell/lumeshell-battery-charge-limit";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedPowerProfileState {
    extra_low_power: bool,
    auto: bool,
    previous_profile: Option<String>,
    previous_boost: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CpuBoostPreference {
    version: u32,
    enabled: bool,
}

fn label_for_profile(id: &str) -> Option<&'static str> {
    match id {
        EXTRA_LOW_POWER_ID => Some("Ultra Eco"),
        "power-saver" => Some("Economia"),
        "balanced" => Some("Equilibrado"),
        "performance" => Some("Desempenho"),
        _ => None,
    }
}

fn ppd_to_canon(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "power-saver" => Some("power-saver"),
        "balanced" => Some("balanced"),
        "performance" => Some("performance"),
        _ => None,
    }
}

fn platform_to_canon(raw: &str) -> &'static str {
    match raw.trim() {
        "low-power" | "quiet" => "power-saver",
        "balanced" => "balanced",
        "balanced-performance" | "performance" => "performance",
        _ => "balanced",
    }
}

fn canon_to_platform_prefs(canon: &str) -> &'static [&'static str] {
    match canon {
        EXTRA_LOW_POWER_ID | "power-saver" => &["low-power", "quiet"],
        "balanced" => &["balanced"],
        "performance" => &["performance", "balanced-performance"],
        _ => &[],
    }
}

fn detect_cpu_boost_backend(sys_root: &Path) -> Option<(&'static str, PathBuf, bool)> {
    let generic = sys_root.join("devices/system/cpu/cpufreq/boost");
    if generic.is_file() {
        return Some(("cpufreq", generic, false));
    }
    let intel = sys_root.join("devices/system/cpu/intel_pstate/no_turbo");
    if intel.is_file() {
        return Some(("intel-pstate", intel, true));
    }
    None
}

fn read_hardware_boost(sys_root: &Path) -> Option<bool> {
    let (_, path, inverted) = detect_cpu_boost_backend(sys_root)?;
    let v = read_u64_file(&path)?;
    match v {
        0 => Some(inverted),
        1 => Some(!inverted),
        _ => None,
    }
}

fn write_boost_sysfs(sys_root: &Path, enabled: bool) -> Result<(), String> {
    let Some((_, path, inverted)) = detect_cpu_boost_backend(sys_root) else {
        return Err("CPU boost runtime control is unavailable".to_string());
    };
    let raw_one = if inverted { !enabled } else { enabled };
    let val = if raw_one { "1" } else { "0" };
    fs::write(&path, val).map_err(|err| format!("failed to write {}: {err}", path.display()))
}

// -----------------------------------------------------------------------------
// Multi-call privileged entrypoints (invoked via pkexec on /usr/lib/lumeshell/*)
// -----------------------------------------------------------------------------

pub fn run_cpu_boost_privileged_at(sys_root: &Path, args: &[String]) -> (i32, String) {
    if args.len() != 1 {
        return (2, "usage: lumeshell-cpu-boost on|off".to_string());
    }
    let enabled = match args[0].as_str() {
        "on" => true,
        "off" => false,
        _ => return (2, "invalid boost state".to_string()),
    };
    match write_boost_sysfs(sys_root, enabled) {
        Ok(()) => (0, String::new()),
        Err(err) => (1, err),
    }
}

pub fn run_cpu_boost_privileged_cli(args: &[String]) -> ExitCode {
    let (code, err) = run_cpu_boost_privileged_at(Path::new(SYS_ROOT), args);
    if !err.is_empty() {
        eprintln!("{err}");
    }
    ExitCode::from(code as u8)
}

fn apply_cpufreq_cap_at(sys_root: &Path, cap_mode: &str) -> Result<(), String> {
    let cpufreq_dir = sys_root.join("devices/system/cpu/cpufreq");
    let Ok(entries) = fs::read_dir(&cpufreq_dir) else {
        return Ok(());
    };
    let mut policies: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("policy"))
        })
        .collect();
    policies.sort();

    for policy in policies {
        let min_path = policy.join("cpuinfo_min_freq");
        let max_path = policy.join("cpuinfo_max_freq");
        let cur_max_path = policy.join("scaling_max_freq");
        let avail_gov = policy.join("scaling_available_governors");
        let cur_gov = policy.join("scaling_governor");

        match cap_mode {
            "cap-1600000" => {
                if avail_gov.is_file() && cur_gov.is_file() {
                    if let Ok(avail) = fs::read_to_string(&avail_gov) {
                        if avail.split_whitespace().any(|g| g == "schedutil") {
                            fs::write(&cur_gov, "schedutil").map_err(|e| {
                                format!("failed to write {}: {e}", cur_gov.display())
                            })?;
                        }
                    }
                }
                if min_path.is_file() && max_path.is_file() && cur_max_path.is_file() {
                    if let (Some(min_f), Some(max_f)) =
                        (read_u64_file(&min_path), read_u64_file(&max_path))
                    {
                        let target = EXTRA_LOW_POWER_CAP_KHZ.clamp(min_f, max_f);
                        fs::write(&cur_max_path, target.to_string()).map_err(|e| {
                            format!("failed to write {}: {e}", cur_max_path.display())
                        })?;
                    }
                }
            }
            "max" => {
                if max_path.is_file() && cur_max_path.is_file() {
                    if let Some(max_f) = read_u64_file(&max_path) {
                        fs::write(&cur_max_path, max_f.to_string()).map_err(|e| {
                            format!("failed to write {}: {e}", cur_max_path.display())
                        })?;
                    }
                }
                if avail_gov.is_file() && cur_gov.is_file() {
                    if let (Ok(cur), Ok(avail)) =
                        (fs::read_to_string(&cur_gov), fs::read_to_string(&avail_gov))
                    {
                        if cur.trim() == "powersave"
                            && avail.split_whitespace().any(|g| g == "schedutil")
                        {
                            fs::write(&cur_gov, "schedutil").map_err(|e| {
                                format!("failed to write {}: {e}", cur_gov.display())
                            })?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn run_power_profile_privileged_at(sys_root: &Path, args: &[String]) -> (i32, String) {
    if args.len() != 4 || args[0] != "apply" {
        return (
            2,
            "usage: lumeshell-power-profile apply <platform|skip> <cap-1600000|max|keep> <boost-on|boost-off|keep>".to_string(),
        );
    }
    let platform_value = args[1].as_str();
    let cap_mode = args[2].as_str();
    let boost_mode = args[3].as_str();

    // Validate all arguments before mutating any sysfs attribute.
    if !matches!(
        platform_value,
        "low-power" | "quiet" | "balanced" | "balanced-performance" | "performance" | "skip"
    ) {
        return (2, format!("invalid platform profile: {platform_value}"));
    }
    if !matches!(cap_mode, "cap-1600000" | "max" | "keep") {
        return (2, format!("invalid cpu cap mode: {cap_mode}"));
    }
    if !matches!(boost_mode, "boost-on" | "boost-off" | "keep") {
        return (2, format!("invalid boost mode: {boost_mode}"));
    }

    if platform_value != "skip" {
        let p = sys_root.join("firmware/acpi/platform_profile");
        if p.is_file() {
            if let Err(err) = fs::write(&p, platform_value) {
                return (1, format!("failed to write {}: {err}", p.display()));
            }
        }
    }

    if cap_mode != "keep" {
        if let Err(err) = apply_cpufreq_cap_at(sys_root, cap_mode) {
            return (1, err);
        }
    }

    match boost_mode {
        "boost-on" => {
            if detect_cpu_boost_backend(sys_root).is_some() {
                if let Err(err) = write_boost_sysfs(sys_root, true) {
                    return (1, err);
                }
            }
        }
        "boost-off" => {
            if detect_cpu_boost_backend(sys_root).is_some() {
                if let Err(err) = write_boost_sysfs(sys_root, false) {
                    return (1, err);
                }
            }
        }
        _ => {}
    }

    (0, String::new())
}

pub fn run_power_profile_privileged_cli(args: &[String]) -> ExitCode {
    let (code, err) = run_power_profile_privileged_at(Path::new(SYS_ROOT), args);
    if !err.is_empty() {
        eprintln!("{err}");
    }
    ExitCode::from(code as u8)
}

// -----------------------------------------------------------------------------
// Energy profile helpers (power-profiles-daemon / platform_profile + Ultra Eco)
// -----------------------------------------------------------------------------

fn energy_state_file_path() -> PathBuf {
    let target = paths::config_dir().join("power/power-profile.json");
    paths::migrate_file(&target);
    target
}

fn boost_preference_path() -> PathBuf {
    let target = paths::config_dir().join("power/cpu-boost.json");
    paths::migrate_file(&target);
    target
}

fn read_saved_energy_state(path: &Path) -> SavedPowerProfileState {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<SavedPowerProfileState>(&s).ok())
        .unwrap_or_default()
}

fn write_saved_energy_state(state: &SavedPowerProfileState, path: &Path) -> io::Result<()> {
    let mut text = serde_json::to_string_pretty(state)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    text.push('\n');
    paths::write_atomic_private(path, text.as_bytes())
}

fn read_boost_preference_at(path: &Path) -> Option<bool> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let v: Value = serde_json::from_str(&raw).ok()?;
            if v.get("version").and_then(Value::as_u64) != Some(VERSION as u64) {
                return None;
            }
            v.get("enabled").and_then(Value::as_bool)
        }
        Err(_) => None,
    }
}

fn write_boost_preference_at(enabled: bool, path: &Path) -> io::Result<()> {
    let payload = CpuBoostPreference {
        version: VERSION,
        enabled,
    };
    let mut text = serde_json::to_string(&payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    text.push('\n');
    paths::write_atomic_private(path, text.as_bytes())
}

pub(crate) fn cpufreq_cap_supported(sys_root: &Path) -> bool {
    let cpufreq = sys_root.join("devices/system/cpu/cpufreq");
    let Ok(entries) = fs::read_dir(cpufreq) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|e| {
        let p = e.path();
        p.is_dir()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("policy"))
            && p.join("scaling_max_freq").is_file()
    })
}

pub(crate) fn cpufreq_is_capped(sys_root: &Path, cap_khz: u64) -> bool {
    let cpufreq = sys_root.join("devices/system/cpu/cpufreq");
    let Ok(entries) = fs::read_dir(cpufreq) else {
        return false;
    };
    let mut found = false;
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        let is_pol = p
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("policy"));
        if !is_pol || !p.is_dir() {
            continue;
        }
        let Some(cur) = read_u64_file(&p.join("scaling_max_freq")) else {
            continue;
        };
        let cpu_max = read_u64_file(&p.join("cpuinfo_max_freq"));
        found = true;
        if let Some(mx) = cpu_max {
            if mx <= cap_khz {
                continue;
            }
        }
        if cur > cap_khz {
            return false;
        }
    }
    found
}

fn service_active(name: &str) -> bool {
    let Some(systemctl) = paths::which("systemctl") else {
        return false;
    };
    let prog = systemctl.to_string_lossy().to_string();
    let Ok(out) = run_command_bounded(&prog, &["is-active", name], Duration::from_millis(1500), true) else {
        return false;
    };
    out.exit_code == 0 && out.stdout_text().trim() == "active"
}

#[derive(Clone, Debug)]
struct RawProfileBackend {
    backend: String,
    backend_label: String,
    active: String,
    profiles: Vec<(String, String)>,
    requires_auth: bool,
    choices_raw: Vec<String>,
}

fn ppd_state() -> Option<RawProfileBackend> {
    let cmd = paths::which("powerprofilesctl")?;
    if !service_active("power-profiles-daemon.service") {
        return None;
    }
    let prog = cmd.to_string_lossy().to_string();
    let active_out = run_command_bounded(&prog, &["get"], Duration::from_secs(3), true).ok()?;
    if active_out.exit_code != 0 {
        return None;
    }
    let active_canon = ppd_to_canon(&active_out.stdout_text())?.to_string();

    let list_out = run_command_bounded(&prog, &["list"], Duration::from_secs(3), true).ok();
    let list_txt = list_out.map(|o| o.stdout_text()).unwrap_or_default();
    let mut available = Vec::new();
    for name in ["power-saver", "balanced", "performance"] {
        if list_txt.contains(name) {
            available.push((
                name.to_string(),
                label_for_profile(name).unwrap_or(name).to_string(),
            ));
        }
    }
    if available.is_empty() {
        for name in ["power-saver", "balanced", "performance"] {
            available.push((
                name.to_string(),
                label_for_profile(name).unwrap_or(name).to_string(),
            ));
        }
    }
    Some(RawProfileBackend {
        backend: "power-profiles-daemon".to_string(),
        backend_label: "Power Profiles".to_string(),
        active: active_canon,
        profiles: available,
        requires_auth: false,
        choices_raw: Vec::new(),
    })
}

fn platform_state_at(sys_root: &Path) -> Option<RawProfileBackend> {
    let prof_path = sys_root.join("firmware/acpi/platform_profile");
    if !prof_path.is_file() {
        return None;
    }
    let active_raw = fs::read_to_string(&prof_path).ok()?.trim().to_string();
    let active = platform_to_canon(&active_raw).to_string();
    let choices_path = sys_root.join("firmware/acpi/platform_profile_choices");
    let choices: Vec<String> = fs::read_to_string(&choices_path)
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .unwrap_or_else(|_| {
            if active_raw.is_empty() {
                Vec::new()
            } else {
                vec![active_raw.clone()]
            }
        });

    let mut available = Vec::new();
    for canon in ["power-saver", "balanced", "performance"] {
        let prefs = canon_to_platform_prefs(canon);
        if choices.iter().any(|c| prefs.contains(&c.as_str())) {
            available.push((
                canon.to_string(),
                label_for_profile(canon).unwrap_or(canon).to_string(),
            ));
        }
    }
    if available.is_empty() {
        available.push((
            active.clone(),
            label_for_profile(&active).unwrap_or(&active).to_string(),
        ));
    }

    Some(RawProfileBackend {
        backend: "platform-profile".to_string(),
        backend_label: "Platform profile".to_string(),
        active,
        profiles: available,
        requires_auth: !is_writable(&prof_path),
        choices_raw: choices,
    })
}

fn build_energy_status_json(
    raw_backend: Option<RawProfileBackend>,
    sys_root: &Path,
    state_path: &Path,
    override_ok: Option<bool>,
    override_err: Option<&str>,
) -> Value {
    let Some(raw) = raw_backend else {
        return json!({
            "ok": false,
            "version": VERSION,
            "available": false,
            "backend": "none",
            "backend_label": "Perfis indisponíveis",
            "active": "",
            "profiles": [],
            "extra_low_power": false,
            "auto_activated": false,
            "previous_profile": "",
            "requires_auth": false,
            "error": override_err.unwrap_or("Nenhum backend de perfil de energia disponível."),
        });
    };

    let saved = read_saved_energy_state(state_path);
    let has_cap_hw = cpufreq_cap_supported(sys_root);
    let capped = if has_cap_hw {
        cpufreq_is_capped(sys_root, EXTRA_LOW_POWER_CAP_KHZ)
    } else {
        false
    };

    let mut extra_active = false;
    if saved.extra_low_power {
        if has_cap_hw && !capped {
            let _ = write_saved_energy_state(&SavedPowerProfileState::default(), state_path);
        } else if raw.active == "power-saver" {
            extra_active = true;
        }
    } else if capped && raw.active == "power-saver" {
        extra_active = true;
    }

    let mut profiles_json = Vec::with_capacity(raw.profiles.len() + 1);
    if !raw.profiles.iter().any(|(id, _)| id == EXTRA_LOW_POWER_ID) {
        profiles_json.push(json!({
            "id": EXTRA_LOW_POWER_ID,
            "label": "Ultra Eco",
            "icon": "leaf",
        }));
    }
    for (id, label) in &raw.profiles {
        profiles_json.push(json!({
            "id": id,
            "label": label,
        }));
    }

    let active = if extra_active {
        EXTRA_LOW_POWER_ID.to_string()
    } else {
        raw.active
    };
    let prev = if extra_active {
        saved
            .previous_profile
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "balanced".to_string())
    } else {
        String::new()
    };

    let mut out = json!({
        "ok": override_ok.unwrap_or(true),
        "version": VERSION,
        "available": true,
        "backend": raw.backend,
        "backend_label": raw.backend_label,
        "active": active,
        "profiles": profiles_json,
        "extra_low_power": extra_active,
        "auto_activated": if extra_active { saved.auto } else { false },
        "previous_profile": prev,
        "requires_auth": raw.requires_auth,
        "error": override_err,
    });
    if !raw.choices_raw.is_empty() {
        if let Some(map) = out.as_object_mut() {
            map.insert("choices_raw".to_string(), json!(raw.choices_raw));
        }
    }
    out
}

fn set_ppd(profile: &str) -> Result<(), String> {
    let Some(cmd) = paths::which("powerprofilesctl") else {
        return Err("powerprofilesctl não encontrado.".to_string());
    };
    let target = if profile == EXTRA_LOW_POWER_ID {
        "power-saver"
    } else {
        profile
    };
    let prog = cmd.to_string_lossy().to_string();
    let (rc, stderr) = run_bounded_status(&prog, &["set", target], Duration::from_secs(6), true)?;
    if rc == 0 {
        Ok(())
    } else if stderr.trim().is_empty() {
        Err("Não foi possível alterar o perfil.".to_string())
    } else {
        Err(stderr.trim().to_string())
    }
}

fn run_privileged_power_apply(platform_value: &str, cap_mode: &str, boost_mode: &str) -> Result<(), String> {
    if !Path::new(POWER_PROFILE_HELPER).is_file() {
        return Err("Helper administrativo lumeshell-power-profile não instalado.".to_string());
    }
    let Some(pkexec) = paths::which("pkexec") else {
        return Err("É necessária autorização administrativa (pkexec não encontrado).".to_string());
    };
    let prog = pkexec.to_string_lossy().to_string();
    let (rc, stderr) = run_bounded_status(
        &prog,
        &[POWER_PROFILE_HELPER, "apply", platform_value, cap_mode, boost_mode],
        Duration::from_secs(60),
        false,
    )?;
    if rc == 0 {
        Ok(())
    } else if stderr.trim().is_empty() {
        Err("A alteração foi cancelada ou não autorizada.".to_string())
    } else {
        Err(stderr.trim().to_string())
    }
}

fn apply_energy_profile(
    profile: &str,
    auto: bool,
    sys_root: &Path,
    state_path: &Path,
    boost_pref_path: &Path,
) -> Result<(), String> {
    let raw_backend = ppd_state().or_else(|| platform_state_at(sys_root));
    let Some(raw) = raw_backend.clone() else {
        return Err("Nenhum backend de perfil de energia disponível.".to_string());
    };
    let status_val = build_energy_status_json(Some(raw.clone()), sys_root, state_path, None, None);
    let was_extra = status_val
        .get("extra_low_power")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let saved = read_saved_energy_state(state_path);

    if profile == EXTRA_LOW_POWER_ID {
        let (prev_profile, prev_boost) = if was_extra {
            (
                saved
                    .previous_profile
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "balanced".to_string()),
                saved.previous_boost,
            )
        } else {
            let cur = status_val
                .get("active")
                .and_then(Value::as_str)
                .unwrap_or("balanced");
            let prev_p = if ppd_to_canon(cur).is_some() {
                cur.to_string()
            } else {
                "balanced".to_string()
            };
            let prev_b = read_boost_preference_at(boost_pref_path)
                .or_else(|| read_hardware_boost(sys_root));
            (prev_p, prev_b)
        };

        if raw.backend == "power-profiles-daemon" {
            set_ppd(EXTRA_LOW_POWER_ID)?;
            if let Err(err) = run_privileged_power_apply("skip", "cap-1600000", "boost-off") {
                if prev_profile != "power-saver" {
                    if let Err(rb_err) = set_ppd(&prev_profile) {
                        return Err(format!("{err} (falha ao reverter perfil PPD: {rb_err})"));
                    }
                }
                return Err(err);
            }
        } else {
            let target = canon_to_platform_prefs(EXTRA_LOW_POWER_ID)
                .iter()
                .find(|c| raw.choices_raw.is_empty() || raw.choices_raw.iter().any(|r| r == **c))
                .copied()
                .ok_or_else(|| "Este perfil não é suportado pelo firmware.".to_string())?;
            run_privileged_power_apply(target, "cap-1600000", "boost-off")?;
        }

        write_saved_energy_state(
            &SavedPowerProfileState {
                extra_low_power: true,
                auto,
                previous_profile: Some(prev_profile),
                previous_boost: prev_boost,
            },
            state_path,
        )
        .map_err(|e| format!("Perfil alterado, mas não foi possível salvar o estado: {e}"))?;
        return Ok(());
    }

    let cap_mode = if was_extra { "max" } else { "keep" };
    let boost_mode = if was_extra {
        let restore_boost =
            read_boost_preference_at(boost_pref_path).or(saved.previous_boost);
        match restore_boost {
            Some(true) => "boost-on",
            Some(false) => "boost-off",
            None => "keep",
        }
    } else {
        "keep"
    };

    if raw.backend == "power-profiles-daemon" {
        set_ppd(profile)?;
        if was_extra {
            if let Err(err) = run_privileged_power_apply("skip", cap_mode, boost_mode) {
                if let Err(rb_err) = set_ppd("power-saver") {
                    return Err(format!("{err} (falha ao reverter perfil PPD: {rb_err})"));
                }
                return Err(err);
            }
        }
    } else {
        let target = canon_to_platform_prefs(profile)
            .iter()
            .find(|c| raw.choices_raw.is_empty() || raw.choices_raw.iter().any(|r| r == **c))
            .copied()
            .ok_or_else(|| "Este perfil não é suportado pelo firmware.".to_string())?;
        if cap_mode == "keep" && boost_mode == "keep" {
            let p = sys_root.join("firmware/acpi/platform_profile");
            match fs::write(&p, target) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    run_privileged_power_apply(target, "keep", "keep")?;
                }
                Err(e) => return Err(e.to_string()),
            }
        } else {
            run_privileged_power_apply(target, cap_mode, boost_mode)?;
        }
    }

    if was_extra {
        write_saved_energy_state(&SavedPowerProfileState::default(), state_path)
            .map_err(|e| format!("Perfil restaurado, mas falhou ao limpar estado Ultra Eco: {e}"))?;
    }
    Ok(())
}

pub fn energy_profile_cli(args: &[String]) -> (String, i32) {
    let sys_root = Path::new(SYS_ROOT);
    let state_path = energy_state_file_path();
    let boost_pref = boost_preference_path();
    let sub = args.first().map(String::as_str).unwrap_or("status");

    match sub {
        "status" => {
            let raw = ppd_state().or_else(|| platform_state_at(sys_root));
            let val = build_energy_status_json(raw, sys_root, &state_path, None, None);
            (val.to_string(), 0)
        }
        "set" => {
            let Some(profile) = args.get(1).map(String::as_str) else {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Perfil inválido."}).to_string(),
                    2,
                );
            };
            if label_for_profile(profile).is_none() {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Perfil inválido."}).to_string(),
                    2,
                );
            }
            let auto = args.iter().skip(2).any(|a| a == "--auto");
            let apply_res = apply_energy_profile(profile, auto, sys_root, &state_path, &boost_pref);
            let raw = ppd_state().or_else(|| platform_state_at(sys_root));
            let (ok, err_str, code) = match apply_res {
                Ok(()) => (Some(true), None, 0),
                Err(err) => (Some(false), Some(err), 1),
            };
            let val = build_energy_status_json(
                raw,
                sys_root,
                &state_path,
                ok,
                err_str.as_deref(),
            );
            (val.to_string(), code)
        }
        _ => (
            json!({"ok": false, "version": VERSION, "error": "Comando desconhecido."}).to_string(),
            2,
        ),
    }
}

// -----------------------------------------------------------------------------
// CPU boost session CLI (status / set / restore / initialize-default)
// -----------------------------------------------------------------------------

fn set_cpu_boost_at(
    enabled: bool,
    sys_root: &Path,
    pref_path: &Path,
    save_preference: bool,
) -> Result<(), String> {
    if detect_cpu_boost_backend(sys_root).is_none() {
        return Err("O controle de boost não está disponível neste sistema.".to_string());
    }
    let write_res = write_boost_sysfs(sys_root, enabled);
    if let Err(err) = write_res {
        // Retry via pkexec + allowlisted helper when sysfs rejects unprivileged write.
        let (_, path, _) = detect_cpu_boost_backend(sys_root).unwrap();
        let is_perm_denied = !is_writable(&path) || err.contains("Permission denied");
        if !is_perm_denied {
            return Err(err);
        }
        if !Path::new(CPU_BOOST_HELPER).is_file() {
            return Err("Helper administrativo ausente; instale a integração de boost.".to_string());
        }
        let Some(pkexec) = paths::which("pkexec") else {
            return Err("É necessária autorização administrativa (pkexec não encontrado).".to_string());
        };
        let prog = pkexec.to_string_lossy().to_string();
        let (rc, stderr) = run_bounded_status(
            &prog,
            &[CPU_BOOST_HELPER, if enabled { "on" } else { "off" }],
            Duration::from_secs(60),
            false,
        )?;
        if rc != 0 {
            return Err(if stderr.trim().is_empty() {
                "A alteração foi cancelada ou não autorizada.".to_string()
            } else {
                stderr.trim().to_string()
            });
        }
    }

    if save_preference {
        write_boost_preference_at(enabled, pref_path)
            .map_err(|e| format!("Boost alterado, mas não foi possível salvar a preferência: {e}"))?;
    }
    Ok(())
}

pub fn cpu_boost_cli(args: &[String]) -> (String, i32) {
    let sys_root = Path::new(SYS_ROOT);
    let pref_path = boost_preference_path();
    let sub = args.first().map(String::as_str).unwrap_or("status");

    match sub {
        "status" => (cpu_boost_status_json(sys_root), 0),
        "set" if args.len() == 2 && matches!(args[1].as_str(), "on" | "off") => {
            let enabled = args[1] == "on";
            let res = set_cpu_boost_at(enabled, sys_root, &pref_path, true);
            let mut val: Value = serde_json::from_str(&cpu_boost_status_json(sys_root))
                .unwrap_or_else(|_| json!({"ok": false, "version": VERSION}));
            let code = match res {
                Ok(()) => {
                    if let Some(m) = val.as_object_mut() {
                        m.insert("ok".to_string(), json!(true));
                        m.insert("version".to_string(), json!(VERSION));
                        m.insert("error".to_string(), Value::Null);
                    }
                    0
                }
                Err(err) => {
                    if let Some(m) = val.as_object_mut() {
                        m.insert("ok".to_string(), json!(false));
                        m.insert("version".to_string(), json!(VERSION));
                        m.insert("error".to_string(), json!(err));
                    }
                    1
                }
            };
            (val.to_string(), code)
        }
        "restore" if args.len() == 1 => {
            let auto_cfg = load_user_automations(&user_automations_path());
            let available = detect_cpu_boost_backend(sys_root).is_some();
            if !auto_cfg.restore_cpu_boost_on_login {
                return (
                    json!({"ok": true, "version": VERSION, "restored": false, "available": available, "error": null}).to_string(),
                    0,
                );
            }
            let Some(saved_enabled) = read_boost_preference_at(&pref_path) else {
                return (
                    json!({"ok": true, "version": VERSION, "restored": false, "available": available, "error": null}).to_string(),
                    0,
                );
            };
            let current_val: Value = serde_json::from_str(&cpu_boost_status_json(sys_root))
                .unwrap_or_else(|_| json!({"ok": false, "available": false}));
            if !current_val.get("available").and_then(Value::as_bool).unwrap_or(false)
                || !current_val.get("ok").and_then(Value::as_bool).unwrap_or(false)
            {
                let mut v = current_val;
                if let Some(m) = v.as_object_mut() {
                    m.insert("restored".to_string(), json!(false));
                }
                return (v.to_string(), 1);
            }
            if current_val.get("enabled").and_then(Value::as_bool) == Some(saved_enabled) {
                let mut v = current_val;
                if let Some(m) = v.as_object_mut() {
                    m.insert("restored".to_string(), json!(false));
                    m.insert("error".to_string(), Value::Null);
                }
                return (v.to_string(), 0);
            }
            let apply_res = set_cpu_boost_at(saved_enabled, sys_root, &pref_path, false);
            let mut after: Value = serde_json::from_str(&cpu_boost_status_json(sys_root))
                .unwrap_or_else(|_| json!({"ok": false, "version": VERSION}));
            let restored = apply_res.is_ok()
                && after.get("ok").and_then(Value::as_bool).unwrap_or(false)
                && after.get("enabled").and_then(Value::as_bool) == Some(saved_enabled);
            let err_msg = match apply_res {
                Ok(()) if restored => None,
                Ok(()) => Some("Não foi possível restaurar o boost salvo.".to_string()),
                Err(e) => Some(e),
            };
            if let Some(m) = after.as_object_mut() {
                m.insert("ok".to_string(), json!(restored));
                m.insert("version".to_string(), json!(VERSION));
                m.insert("restored".to_string(), json!(restored));
                m.insert("error".to_string(), json!(err_msg));
            }
            (after.to_string(), if restored { 0 } else { 1 })
        }
        "initialize-default" if args.len() == 1 => {
            if let Some(existing) = read_boost_preference_at(&pref_path) {
                return (
                    json!({"ok": true, "version": VERSION, "saved": false, "enabled": existing, "error": null}).to_string(),
                    0,
                );
            }
            match write_boost_preference_at(false, &pref_path) {
                Ok(()) => (
                    json!({"ok": true, "version": VERSION, "saved": true, "enabled": false, "error": null}).to_string(),
                    0,
                ),
                Err(e) => (
                    json!({"ok": false, "version": VERSION, "saved": false, "enabled": false, "error": e.to_string()}).to_string(),
                    1,
                ),
            }
        }
        _ => (
            json!({"ok": false, "version": VERSION, "error": "Use status ou set on|off."}).to_string(),
            2,
        ),
    }
}

// -----------------------------------------------------------------------------
// Battery charge-limit session CLI (status / set 80|100)
// -----------------------------------------------------------------------------

pub fn battery_charge_limit_cli(args: &[String]) -> (String, i32) {
    let supply_root = Path::new(SYS_POWER_SUPPLY);
    let sub = args.first().map(String::as_str).unwrap_or("status");
    match sub {
        "status" => (battery_charge_limit_status_json(supply_root), 0),
        "set" => {
            let Some(lim_str) = args.get(1).map(String::as_str) else {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Limite inválido (use 80 ou 100)."}).to_string(),
                    2,
                );
            };
            if !matches!(lim_str, "80" | "100") {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Limite inválido (use 80 ou 100)."}).to_string(),
                    2,
                );
            }

            let apply_res: Result<(), String> = if !power_supply_on_ac(supply_root) {
                Err("Conecte o carregador para alterar o limite de carga.".to_string())
            } else if !Path::new(CHARGE_LIMIT_HELPER).is_file() {
                Err("A integração segura de limite de carga não está instalada.".to_string())
            } else if let Some(pkexec) = paths::which("pkexec") {
                let prog = pkexec.to_string_lossy().to_string();
                run_bounded_status(
                    &prog,
                    &[CHARGE_LIMIT_HELPER, lim_str],
                    Duration::from_secs(60),
                    false,
                )
                .and_then(|(rc, stderr)| {
                    if rc == 0 {
                        Ok(())
                    } else if stderr.trim().is_empty() {
                        Err("A alteração foi cancelada ou não autorizada.".to_string())
                    } else {
                        Err(stderr.trim().to_string())
                    }
                })
            } else {
                Err("É necessária autorização administrativa (pkexec não encontrado).".to_string())
            };

            let mut val: Value = serde_json::from_str(&battery_charge_limit_status_json(supply_root))
                .unwrap_or_else(|_| json!({"ok": false, "version": VERSION}));
            let code = match apply_res {
                Ok(()) => {
                    if let Some(m) = val.as_object_mut() {
                        m.insert("ok".to_string(), json!(true));
                        m.insert("error".to_string(), Value::Null);
                    }
                    0
                }
                Err(err) => {
                    if let Some(m) = val.as_object_mut() {
                        m.insert("ok".to_string(), json!(false));
                        m.insert("error".to_string(), json!(err));
                    }
                    1
                }
            };
            (val.to_string(), code)
        }
        _ => (
            json!({"ok": false, "version": VERSION, "error": "Comando desconhecido."}).to_string(),
            2,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lume_power_ctrl_{label}_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_fake_sys(root: &Path, scaling_max: u64, boost: &str) {
        let pol = root.join("devices/system/cpu/cpufreq/policy0");
        fs::create_dir_all(&pol).unwrap();
        fs::write(pol.join("cpuinfo_min_freq"), "1400000\n").unwrap();
        fs::write(pol.join("cpuinfo_max_freq"), "4000000\n").unwrap();
        fs::write(pol.join("scaling_max_freq"), format!("{scaling_max}\n")).unwrap();
        fs::write(pol.join("scaling_available_governors"), "powersave schedutil\n").unwrap();
        fs::write(pol.join("scaling_governor"), "powersave\n").unwrap();
        fs::write(root.join("devices/system/cpu/cpufreq/boost"), format!("{boost}\n")).unwrap();
    }

    #[test]
    fn cpu_boost_privileged_validates_args_and_handles_inverted_pstate() {
        let root = temp_dir("priv_boost");
        let intel = root.join("devices/system/cpu/intel_pstate");
        fs::create_dir_all(&intel).unwrap();
        fs::write(intel.join("no_turbo"), "1\n").unwrap();

        let (code, err) = run_cpu_boost_privileged_at(&root, &["invalid".to_string()]);
        assert_eq!(code, 2);
        assert!(err.contains("invalid"));
        assert_eq!(fs::read_to_string(intel.join("no_turbo")).unwrap().trim(), "1");

        let (code_on, _) = run_cpu_boost_privileged_at(&root, &["on".to_string()]);
        assert_eq!(code_on, 0);
        assert_eq!(fs::read_to_string(intel.join("no_turbo")).unwrap().trim(), "0");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn power_profile_privileged_validates_all_args_before_touching_sysfs() {
        let root = temp_dir("priv_pp");
        build_fake_sys(&root, 4_000_000, "1");
        let acpi = root.join("firmware/acpi");
        fs::create_dir_all(&acpi).unwrap();
        fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();

        let (code, err) = run_power_profile_privileged_at(
            &root,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "invalid-boost".to_string(),
            ],
        );
        assert_eq!(code, 2);
        assert!(err.contains("invalid boost mode"));
        assert_eq!(
            fs::read_to_string(acpi.join("platform_profile")).unwrap().trim(),
            "balanced"
        );
        assert_eq!(
            fs::read_to_string(root.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"))
                .unwrap()
                .trim(),
            "4000000"
        );

        let (ok_code, ok_err) = run_power_profile_privileged_at(
            &root,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
        );
        assert_eq!(ok_code, 0, "{ok_err}");
        assert!(cpufreq_is_capped(&root, EXTRA_LOW_POWER_CAP_KHZ));
        assert_eq!(read_hardware_boost(&root), Some(false));
        assert_eq!(
            fs::read_to_string(root.join("devices/system/cpu/cpufreq/policy0/scaling_governor"))
                .unwrap()
                .trim(),
            "schedutil"
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn energy_status_synthesizes_ultra_eco_and_clears_stale_flag() {
        let root = temp_dir("energy_status");
        let sys = root.join("sys");
        build_fake_sys(&sys, 1_600_000, "0");
        let acpi = sys.join("firmware/acpi");
        fs::create_dir_all(&acpi).unwrap();
        fs::write(acpi.join("platform_profile"), "low-power\n").unwrap();
        fs::write(
            acpi.join("platform_profile_choices"),
            "low-power balanced performance\n",
        )
        .unwrap();

        let state_file = root.join("power-profile.json");
        write_saved_energy_state(
            &SavedPowerProfileState {
                extra_low_power: true,
                auto: true,
                previous_profile: Some("balanced".to_string()),
                previous_boost: Some(true),
            },
            &state_file,
        )
        .unwrap();

        let backend = platform_state_at(&sys);
        let status = build_energy_status_json(backend, &sys, &state_file, None, None);
        assert_eq!(status["active"], EXTRA_LOW_POWER_ID);
        assert_eq!(status["extra_low_power"], true);
        assert_eq!(status["auto_activated"], true);
        assert_eq!(status["previous_profile"], "balanced");
        assert_eq!(status["profiles"][0]["id"], EXTRA_LOW_POWER_ID);

        // Clearing cpufreq cap clears stale Ultra Eco flag cleanly.
        fs::write(sys.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"), "4000000\n").unwrap();
        let cleared =
            build_energy_status_json(platform_state_at(&sys), &sys, &state_file, None, None);
        assert_eq!(cleared["active"], "power-saver");
        assert_eq!(cleared["extra_low_power"], false);
        assert!(!read_saved_energy_state(&state_file).extra_low_power);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cpu_boost_preference_and_battery_charge_limit_validation() {
        let root = temp_dir("boost_pref");
        let sys = root.join("sys");
        build_fake_sys(&sys, 4_000_000, "0");
        let pref = root.join("power/cpu-boost.json");

        set_cpu_boost_at(true, &sys, &pref, true).unwrap();
        assert_eq!(read_hardware_boost(&sys), Some(true));
        assert_eq!(read_boost_preference_at(&pref), Some(true));

        let (_, bad_rc) = battery_charge_limit_cli(&["set".to_string(), "90".to_string()]);
        assert_eq!(bad_rc, 2);

        let _ = fs::remove_dir_all(root);
    }
}

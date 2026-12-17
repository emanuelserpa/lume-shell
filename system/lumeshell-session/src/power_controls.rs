//! Native power-profile, CPU boost, battery charge-limit controls, and multi-call privileged writers.

use crate::bounded::run_command_bounded;
use crate::compositor::{CompositorClient, EcoVisuals};
use crate::hw::{
    battery_charge_limit_status_json, brightness_action, brightness_status_json,
    cpu_boost_status_json, is_writable, power_supply_on_ac, read_u64_file,
};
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
const EXTRA_LOW_POWER_BRIGHTNESS_PCT: u64 = 40;
const EXTRA_LOW_POWER_BLUR_PASSES: i64 = 1;
const EXTRA_LOW_POWER_BLUR_SIZE: i64 = 6;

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
    previous_blur: Option<bool>,
    previous_blur_passes: Option<i64>,
    previous_blur_size: Option<i64>,
    previous_animations: Option<bool>,
    previous_brightness: Option<u64>,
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

fn write_boost_sysfs_with(
    sys_root: &Path,
    enabled: bool,
    undo: Option<&mut SysfsUndo>,
    writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
) -> Result<(), String> {
    let Some((_, path, inverted)) = detect_cpu_boost_backend(sys_root) else {
        return Err("CPU boost runtime control is unavailable".to_string());
    };
    let raw_one = if inverted { !enabled } else { enabled };
    let val = if raw_one { "1" } else { "0" };
    match undo {
        Some(journal) => journal.record_and_write(&path, val, writer),
        None => writer(&path, val)
            .map_err(|err| format!("failed to write {}: {err}", path.display())),
    }
}

fn write_boost_sysfs(sys_root: &Path, enabled: bool) -> Result<(), String> {
    write_boost_sysfs_with(sys_root, enabled, None, &mut |p, v| fs::write(p, v))
}

#[derive(Default)]
struct SysfsUndo {
    entries: Vec<(PathBuf, String)>,
}

impl SysfsUndo {
    fn record_and_write(
        &mut self,
        path: &Path,
        new_val: &str,
        writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
    ) -> Result<(), String> {
        let prev = fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let trimmed_prev = prev.trim_end_matches('\n').to_string();
        if trimmed_prev == new_val.trim_end_matches('\n') {
            return Ok(());
        }
        writer(path, new_val)
            .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        self.entries.push((path.to_path_buf(), trimmed_prev));
        Ok(())
    }

    fn record_and_write_optional(
        &mut self,
        path: &Path,
        prev_val: String,
        new_val: &str,
        writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
    ) -> Result<(), String> {
        if prev_val.trim() == new_val.trim() {
            return Ok(());
        }
        match writer(path, new_val) {
            Ok(()) => {
                self.entries.push((path.to_path_buf(), prev_val));
                Ok(())
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::PermissionDenied
                        | io::ErrorKind::Unsupported
                        | io::ErrorKind::InvalidInput
                ) =>
            {
                // Some kernels/firmwares (e.g. lockdown=integrity or BIOS-locked ASPM)
                // expose writable-looking sysfs nodes that return EPERM/EINVAL at runtime.
                Ok(())
            }
            Err(e) => Err(format!("failed to write {}: {e}", path.display())),
        }
    }

    fn rollback_with(self, writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>) -> Vec<String> {
        let mut errors = Vec::new();
        for (path, prev) in self.entries.into_iter().rev() {
            if let Err(err) = writer(&path, &prev) {
                errors.push(format!("{} -> '{}': {err}", path.display(), prev));
            }
        }
        errors
    }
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

fn apply_cpufreq_cap_at(
    sys_root: &Path,
    cap_mode: &str,
    undo: &mut SysfsUndo,
    writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
) -> Result<(), String> {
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

        let epp_avail_path = policy.join("energy_performance_available_preferences");
        let epp_cur_path = policy.join("energy_performance_preference");

        match cap_mode {
            "cap-1600000" => {
                if avail_gov.is_file() && cur_gov.is_file() {
                    if let Ok(avail) = fs::read_to_string(&avail_gov) {
                        if avail.split_whitespace().any(|g| g == "schedutil") {
                            undo.record_and_write(&cur_gov, "schedutil", writer)?;
                        }
                    }
                }
                if epp_avail_path.is_file() && epp_cur_path.is_file() {
                    if let Ok(avail) = fs::read_to_string(&epp_avail_path) {
                        if avail.split_whitespace().any(|p| p == "power") {
                            undo.record_and_write(&epp_cur_path, "power", writer)?;
                        }
                    }
                }
                if min_path.is_file() && max_path.is_file() && cur_max_path.is_file() {
                    if let (Some(min_f), Some(max_f)) =
                        (read_u64_file(&min_path), read_u64_file(&max_path))
                    {
                        let target = EXTRA_LOW_POWER_CAP_KHZ.clamp(min_f, max_f);
                        undo.record_and_write(&cur_max_path, &target.to_string(), writer)?;
                    }
                }
            }
            "max" => {
                if max_path.is_file() && cur_max_path.is_file() {
                    if let Some(max_f) = read_u64_file(&max_path) {
                        undo.record_and_write(&cur_max_path, &max_f.to_string(), writer)?;
                    }
                }
                if epp_avail_path.is_file() && epp_cur_path.is_file() {
                    if let (Ok(cur), Ok(avail)) = (
                        fs::read_to_string(&epp_cur_path),
                        fs::read_to_string(&epp_avail_path),
                    ) {
                        if cur.trim() == "power" {
                            let target_epp = ["balance_performance", "default", "balance_power"]
                                .into_iter()
                                .find(|cand| avail.split_whitespace().any(|a| a == *cand));
                            if let Some(epp) = target_epp {
                                undo.record_and_write(&epp_cur_path, epp, writer)?;
                            }
                        }
                    }
                }
                if avail_gov.is_file() && cur_gov.is_file() {
                    if let (Ok(cur), Ok(avail)) =
                        (fs::read_to_string(&cur_gov), fs::read_to_string(&avail_gov))
                    {
                        if cur.trim() == "powersave"
                            && avail.split_whitespace().any(|g| g == "schedutil")
                        {
                            undo.record_and_write(&cur_gov, "schedutil", writer)?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn resolve_platform_profile_paths(sys_root: &Path) -> Option<(PathBuf, PathBuf)> {
    let legacy = sys_root.join("firmware/acpi/platform_profile");
    if legacy.is_file() {
        return Some((legacy, sys_root.join("firmware/acpi/platform_profile_choices")));
    }
    let class_dir = sys_root.join("class/platform-profile");
    let entries = fs::read_dir(&class_dir).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("platform-profile-"))
        })
        .collect();
    dirs.sort();
    for dir in dirs {
        let prof = dir.join("profile");
        if prof.is_file() {
            return Some((prof, dir.join("choices")));
        }
    }
    None
}

fn parse_active_bracketed_token(raw: &str) -> Option<String> {
    raw.split_whitespace().find_map(|tok| {
        tok.strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn has_policy_choice(raw: &str, choice: &str) -> bool {
    raw.split_whitespace()
        .any(|tok| tok.trim_matches(|c| c == '[' || c == ']') == choice)
}

fn apply_gpu_and_aspm_at(
    sys_root: &Path,
    cap_mode: &str,
    undo: &mut SysfsUndo,
    writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
) -> Result<(), String> {
    let drm_dir = sys_root.join("class/drm");
    if let Ok(entries) = fs::read_dir(&drm_dir) {
        let mut cards: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("card") && !n.contains('-'))
            })
            .collect();
        cards.sort();

        for card in cards {
            let dpm = card.join("device/power_dpm_force_performance_level");
            if !dpm.is_file() {
                continue;
            }
            match cap_mode {
                "cap-1600000" => {
                    if let Ok(cur) = fs::read_to_string(&dpm) {
                        undo.record_and_write_optional(
                            &dpm,
                            cur.trim().to_string(),
                            "low",
                            writer,
                        )?;
                    }
                }
                "max" => {
                    if let Ok(cur) = fs::read_to_string(&dpm) {
                        if cur.trim() == "low" {
                            undo.record_and_write_optional(
                                &dpm,
                                "low".to_string(),
                                "auto",
                                writer,
                            )?;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let aspm = sys_root.join("module/pcie_aspm/parameters/policy");
    if aspm.is_file() {
        if let Ok(raw) = fs::read_to_string(&aspm) {
            let active = parse_active_bracketed_token(&raw);
            match cap_mode {
                "cap-1600000" => {
                    if has_policy_choice(&raw, "powersave") {
                        if let Some(prev) = active.filter(|p| p != "powersave") {
                            undo.record_and_write_optional(&aspm, prev, "powersave", writer)?;
                        }
                    }
                }
                "max" => {
                    if active.as_deref() == Some("powersave") && has_policy_choice(&raw, "default") {
                        undo.record_and_write_optional(
                            &aspm,
                            "powersave".to_string(),
                            "default",
                            writer,
                        )?;
                    }
                }
                _ => {}
            }
        }
    }

    Ok(())
}

fn run_power_profile_privileged_inner(
    sys_root: &Path,
    args: &[String],
    writer: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
) -> (i32, String) {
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

    let mut undo = SysfsUndo::default();
    let apply_res: Result<(), String> = (|| {
        if platform_value != "skip" {
            if let Some((p, _)) = resolve_platform_profile_paths(sys_root) {
                undo.record_and_write(&p, platform_value, writer)?;
            }
        }

        if cap_mode != "keep" {
            apply_cpufreq_cap_at(sys_root, cap_mode, &mut undo, writer)?;
            apply_gpu_and_aspm_at(sys_root, cap_mode, &mut undo, writer)?;
        }

        match boost_mode {
            "boost-on" => {
                if detect_cpu_boost_backend(sys_root).is_some() {
                    write_boost_sysfs_with(sys_root, true, Some(&mut undo), writer)?;
                }
            }
            "boost-off" => {
                if detect_cpu_boost_backend(sys_root).is_some() {
                    write_boost_sysfs_with(sys_root, false, Some(&mut undo), writer)?;
                }
            }
            _ => {}
        }
        Ok(())
    })();

    if let Err(err) = apply_res {
        let rb_errors = undo.rollback_with(writer);
        let full_err = if rb_errors.is_empty() {
            err
        } else {
            format!("{err} (falha ao reverter: {})", rb_errors.join("; "))
        };
        return (1, full_err);
    }

    (0, String::new())
}

pub fn run_power_profile_privileged_at(sys_root: &Path, args: &[String]) -> (i32, String) {
    run_power_profile_privileged_inner(sys_root, args, &mut |p, v| fs::write(p, v))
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
    let (prof_path, choices_path) = resolve_platform_profile_paths(sys_root)?;
    let active_raw = fs::read_to_string(&prof_path).ok()?.trim().to_string();
    let active = platform_to_canon(&active_raw).to_string();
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

fn build_energy_status_json_inner(
    raw_backend: Option<RawProfileBackend>,
    sys_root: &Path,
    state_path: &Path,
    override_ok: Option<bool>,
    override_err: Option<&str>,
    clear_stale: bool,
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
            if clear_stale {
                let _ = write_saved_energy_state(&SavedPowerProfileState::default(), state_path);
            }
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

fn build_energy_status_json(
    raw_backend: Option<RawProfileBackend>,
    sys_root: &Path,
    state_path: &Path,
    override_ok: Option<bool>,
    override_err: Option<&str>,
) -> Value {
    build_energy_status_json_inner(raw_backend, sys_root, state_path, override_ok, override_err, true)
}

fn restore_eco_session_overrides(ops: &dyn PowerBackendOps, saved: &SavedPowerProfileState) {
    ops.set_compositor_visuals(EcoVisuals {
        blur_enabled: saved.previous_blur,
        blur_passes: saved.previous_blur_passes,
        blur_size: saved.previous_blur_size,
        animations: saved.previous_animations,
    });
    if let Some(prev_b) = saved.previous_brightness {
        if ops
            .query_brightness_pct()
            .is_none_or(|cur| cur <= EXTRA_LOW_POWER_BRIGHTNESS_PCT + 5)
        {
            ops.set_brightness_pct(prev_b);
        }
    }
}

fn reconcile_energy_status_with(
    ops: &dyn PowerBackendOps,
    raw_backend: Option<RawProfileBackend>,
    sys_root: &Path,
    state_path: &Path,
) -> Value {
    let saved_before = read_saved_energy_state(state_path);
    let val = build_energy_status_json(raw_backend, sys_root, state_path, None, None);
    let still_extra = val
        .get("extra_low_power")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if saved_before.extra_low_power && !still_extra {
        let _ = write_saved_energy_state(&SavedPowerProfileState::default(), state_path);
        restore_eco_session_overrides(ops, &saved_before);
    }
    val
}

trait PowerBackendOps {
    fn ppd_state(&self) -> Option<RawProfileBackend>;
    fn set_ppd(&self, profile: &str) -> Result<(), String>;
    fn run_privileged_power_apply(
        &self,
        platform_value: &str,
        cap_mode: &str,
        boost_mode: &str,
    ) -> Result<(), String>;
    fn run_privileged_cpu_boost(&self, enabled: bool) -> Result<(), String>;
    fn run_privileged_charge_limit(&self, limit: &str) -> Result<(), String>;
    fn query_compositor_visuals(&self) -> EcoVisuals {
        EcoVisuals::default()
    }
    fn set_compositor_visuals(&self, _visuals: EcoVisuals) {}
    fn query_brightness_pct(&self) -> Option<u64> {
        None
    }
    fn set_brightness_pct(&self, _pct: u64) {}
}

struct RealPowerOps;

fn run_pkexec_helper(helper_path: &str, missing_msg: &str, args: &[&str]) -> Result<(), String> {
    if !Path::new(helper_path).is_file() {
        return Err(missing_msg.to_string());
    }
    let Some(pkexec) = paths::which("pkexec") else {
        return Err("É necessária autorização administrativa (pkexec não encontrado).".to_string());
    };
    let prog = pkexec.to_string_lossy().to_string();
    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push(helper_path);
    full_args.extend_from_slice(args);
    let (rc, stderr) = run_bounded_status(&prog, &full_args, Duration::from_secs(60), false)?;
    if rc == 0 {
        Ok(())
    } else if stderr.trim().is_empty() {
        Err("A alteração foi cancelada ou não autorizada.".to_string())
    } else {
        Err(stderr.trim().to_string())
    }
}

impl PowerBackendOps for RealPowerOps {
    fn ppd_state(&self) -> Option<RawProfileBackend> {
        ppd_state()
    }

    fn set_ppd(&self, profile: &str) -> Result<(), String> {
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

    fn run_privileged_power_apply(
        &self,
        platform_value: &str,
        cap_mode: &str,
        boost_mode: &str,
    ) -> Result<(), String> {
        run_pkexec_helper(
            POWER_PROFILE_HELPER,
            "Helper administrativo lumeshell-power-profile não instalado.",
            &["apply", platform_value, cap_mode, boost_mode],
        )
    }

    fn run_privileged_cpu_boost(&self, enabled: bool) -> Result<(), String> {
        run_pkexec_helper(
            CPU_BOOST_HELPER,
            "Helper administrativo ausente; instale a integração de boost.",
            &[if enabled { "on" } else { "off" }],
        )
    }

    fn run_privileged_charge_limit(&self, limit: &str) -> Result<(), String> {
        run_pkexec_helper(
            CHARGE_LIMIT_HELPER,
            "A integração segura de limite de carga não está instalada.",
            &[limit],
        )
    }

    fn query_compositor_visuals(&self) -> EcoVisuals {
        CompositorClient::query_eco_visuals()
    }

    fn set_compositor_visuals(&self, visuals: EcoVisuals) {
        CompositorClient::apply_eco_visuals(visuals);
    }

    fn query_brightness_pct(&self) -> Option<u64> {
        let raw = brightness_status_json(Path::new("/sys/class/backlight"));
        let v: Value = serde_json::from_str(&raw).ok()?;
        if v.get("ok").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        v.get("brightness").and_then(Value::as_u64)
    }

    fn set_brightness_pct(&self, pct: u64) {
        let _ = brightness_action(&["set".to_string(), pct.clamp(1, 100).to_string()]);
    }
}

fn write_or_privileged_boost(
    ops: &dyn PowerBackendOps,
    sys_root: &Path,
    enabled: bool,
) -> Result<(), String> {
    match write_boost_sysfs(sys_root, enabled) {
        Ok(()) => Ok(()),
        Err(err) => {
            let Some((_, path, _)) = detect_cpu_boost_backend(sys_root) else {
                return Err(err);
            };
            let is_perm_denied = !is_writable(&path) || err.contains("Permission denied");
            if !is_perm_denied {
                return Err(err);
            }
            ops.run_privileged_cpu_boost(enabled)
        }
    }
}

/// Best-effort compensating rollback across sysfs/PPD boundaries when persistence or a later step
/// fails. Not atomic across abrupt process termination (SIGKILL) or concurrent external daemons.
fn rollback_power_apply_and_ppd(
    ops: &dyn PowerBackendOps,
    raw: &RawProfileBackend,
    prev_canon_profile: &str,
    cap_mode: &str,
    boost_mode: &str,
) -> Vec<String> {
    let mut rb_errs = Vec::new();
    let platform_target = if raw.backend == "power-profiles-daemon" {
        "skip"
    } else {
        canon_to_platform_prefs(prev_canon_profile)
            .iter()
            .find(|c| raw.choices_raw.is_empty() || raw.choices_raw.iter().any(|r| r == **c))
            .copied()
            .unwrap_or("skip")
    };
    if let Err(e) = ops.run_privileged_power_apply(platform_target, cap_mode, boost_mode) {
        rb_errs.push(e);
    }
    if raw.backend == "power-profiles-daemon" {
        if let Err(e) = ops.set_ppd(prev_canon_profile) {
            rb_errs.push(format!("PPD: {e}"));
        }
    }
    rb_errs
}

fn apply_energy_profile_with(
    ops: &dyn PowerBackendOps,
    profile: &str,
    auto: bool,
    sys_root: &Path,
    state_path: &Path,
    boost_pref_path: &Path,
) -> Result<(), String> {
    let raw_backend = ops.ppd_state().or_else(|| platform_state_at(sys_root));
    let Some(raw) = raw_backend.clone() else {
        return Err("Nenhum backend de perfil de energia disponível.".to_string());
    };
    let status_val = build_energy_status_json_inner(
        Some(raw.clone()),
        sys_root,
        state_path,
        None,
        None,
        false,
    );
    let was_extra = status_val
        .get("extra_low_power")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let saved = read_saved_energy_state(state_path);

    if profile == EXTRA_LOW_POWER_ID {
        let (prev_profile, prev_boost, prev_blur_passes, prev_blur_size, prev_anim, prev_brightness) = if was_extra {
            (
                saved
                    .previous_profile
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "balanced".to_string()),
                saved.previous_boost,
                saved.previous_blur_passes,
                saved.previous_blur_size,
                saved.previous_animations,
                saved.previous_brightness,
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
            let vis = ops.query_compositor_visuals();
            let prev_bright = ops
                .query_brightness_pct()
                .filter(|&b| b > EXTRA_LOW_POWER_BRIGHTNESS_PCT);
            (
                prev_p,
                prev_b,
                vis.blur_passes.filter(|&p| p > EXTRA_LOW_POWER_BLUR_PASSES),
                vis.blur_size.filter(|&s| s > EXTRA_LOW_POWER_BLUR_SIZE),
                vis.animations,
                prev_bright,
            )
        };

        if raw.backend == "power-profiles-daemon" {
            ops.set_ppd(EXTRA_LOW_POWER_ID)?;
            if let Err(err) = ops.run_privileged_power_apply("skip", "cap-1600000", "boost-off") {
                if prev_profile != "power-saver" {
                    if let Err(rb_err) = ops.set_ppd(&prev_profile) {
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
            ops.run_privileged_power_apply(target, "cap-1600000", "boost-off")?;
        }

        if let Err(e) = write_saved_energy_state(
            &SavedPowerProfileState {
                extra_low_power: true,
                auto,
                previous_profile: Some(prev_profile.clone()),
                previous_boost: prev_boost,
                previous_blur: None,
                previous_blur_passes: prev_blur_passes,
                previous_blur_size: prev_blur_size,
                previous_animations: prev_anim,
                previous_brightness: prev_brightness,
            },
            state_path,
        ) {
            if !was_extra {
                let prev_boost_mode = match prev_boost {
                    Some(true) => "boost-on",
                    Some(false) => "boost-off",
                    None => "keep",
                };
                let rb_errs = rollback_power_apply_and_ppd(
                    ops,
                    &raw,
                    &prev_profile,
                    "max",
                    prev_boost_mode,
                );
                if rb_errs.is_empty() {
                    return Err(format!(
                        "Falha ao salvar o estado de energia ({e}); alterações no hardware foram revertidas."
                    ));
                }
                return Err(format!(
                    "Perfil alterado, mas falhou ao salvar o estado ({e}) e ao reverter o hardware ({}).",
                    rb_errs.join("; ")
                ));
            }
            return Err(format!(
                "Perfil alterado, mas não foi possível salvar o estado: {e}"
            ));
        }
        ops.set_compositor_visuals(EcoVisuals {
            blur_enabled: None,
            blur_passes: prev_blur_passes.map(|_| EXTRA_LOW_POWER_BLUR_PASSES),
            blur_size: prev_blur_size.map(|_| EXTRA_LOW_POWER_BLUR_SIZE),
            animations: prev_anim.map(|_| false),
        });
        if prev_brightness.is_some() {
            ops.set_brightness_pct(EXTRA_LOW_POWER_BRIGHTNESS_PCT);
        }
        return Ok(());
    }

    let exiting_extra = was_extra || saved.extra_low_power;
    let cap_mode = if exiting_extra { "max" } else { "keep" };
    let boost_mode = if exiting_extra {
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
        ops.set_ppd(profile)?;
        if exiting_extra {
            if let Err(err) = ops.run_privileged_power_apply("skip", cap_mode, boost_mode) {
                if let Err(rb_err) = ops.set_ppd("power-saver") {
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
            if let Some((p, _)) = resolve_platform_profile_paths(sys_root) {
                match fs::write(&p, target) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                        ops.run_privileged_power_apply(target, "keep", "keep")?;
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
        } else {
            ops.run_privileged_power_apply(target, cap_mode, boost_mode)?;
        }
    }

    if exiting_extra {
        if let Err(e) = write_saved_energy_state(&SavedPowerProfileState::default(), state_path) {
            let rb_errs = rollback_power_apply_and_ppd(
                ops,
                &raw,
                EXTRA_LOW_POWER_ID,
                "cap-1600000",
                "boost-off",
            );
            if rb_errs.is_empty() {
                return Err(format!(
                    "Falha ao limpar estado Ultra Eco ({e}); alterações no hardware foram revertidas."
                ));
            }
            return Err(format!(
                "Perfil restaurado, mas falhou ao limpar estado Ultra Eco ({e}) e ao reverter o hardware ({}).",
                rb_errs.join("; ")
            ));
        }
        restore_eco_session_overrides(ops, &saved);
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
            let val = reconcile_energy_status_with(&RealPowerOps, raw, sys_root, &state_path);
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
            let apply_res = apply_energy_profile_with(
                &RealPowerOps,
                profile,
                auto,
                sys_root,
                &state_path,
                &boost_pref,
            );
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

fn set_cpu_boost_with(
    ops: &dyn PowerBackendOps,
    enabled: bool,
    sys_root: &Path,
    pref_path: &Path,
    save_preference: bool,
) -> Result<(), String> {
    if detect_cpu_boost_backend(sys_root).is_none() {
        return Err("O controle de boost não está disponível neste sistema.".to_string());
    }
    let prev_hw_boost = if save_preference {
        read_hardware_boost(sys_root)
    } else {
        None
    };
    write_or_privileged_boost(ops, sys_root, enabled)?;

    if save_preference {
        if let Err(e) = write_boost_preference_at(enabled, pref_path) {
            if let Some(prev) = prev_hw_boost.filter(|&p| p != enabled) {
                return match write_or_privileged_boost(ops, sys_root, prev) {
                    Ok(()) => Err(format!(
                        "Não foi possível salvar a preferência ({e}); alteração de boost no hardware revertida."
                    )),
                    Err(rb_err) => Err(format!(
                        "Boost alterado, mas falhou ao salvar a preferência ({e}) e ao reverter o hardware ({rb_err})."
                    )),
                };
            }
            return Err(format!(
                "Boost alterado, mas não foi possível salvar a preferência: {e}"
            ));
        }
    }
    Ok(())
}

fn restore_cpu_boost_with(
    ops: &dyn PowerBackendOps,
    sys_root: &Path,
    pref_path: &Path,
    automations_path: &Path,
) -> (Value, i32) {
    let auto_cfg = load_user_automations(automations_path);
    let available = detect_cpu_boost_backend(sys_root).is_some();
    if !auto_cfg.restore_cpu_boost_on_login {
        return (
            json!({"ok": true, "version": VERSION, "restored": false, "available": available, "error": null}),
            0,
        );
    }
    let Some(saved_enabled) = read_boost_preference_at(pref_path) else {
        return (
            json!({"ok": true, "version": VERSION, "restored": false, "available": available, "error": null}),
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
        return (v, 1);
    }
    if current_val.get("enabled").and_then(Value::as_bool) == Some(saved_enabled) {
        let mut v = current_val;
        if let Some(m) = v.as_object_mut() {
            m.insert("restored".to_string(), json!(false));
            m.insert("error".to_string(), Value::Null);
        }
        return (v, 0);
    }
    let apply_res = set_cpu_boost_with(ops, saved_enabled, sys_root, pref_path, false);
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
    (after, if restored { 0 } else { 1 })
}

pub fn cpu_boost_cli(args: &[String]) -> (String, i32) {
    let sys_root = Path::new(SYS_ROOT);
    let pref_path = boost_preference_path();
    let sub = args.first().map(String::as_str).unwrap_or("status");

    match sub {
        "status" => (cpu_boost_status_json(sys_root), 0),
        "set" if args.len() == 2 && matches!(args[1].as_str(), "on" | "off") => {
            let enabled = args[1] == "on";
            let res = set_cpu_boost_with(&RealPowerOps, enabled, sys_root, &pref_path, true);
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
            let (val, code) =
                restore_cpu_boost_with(&RealPowerOps, sys_root, &pref_path, &user_automations_path());
            (val.to_string(), code)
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

fn apply_charge_limit_with(
    ops: &dyn PowerBackendOps,
    supply_root: &Path,
    lim_str: &str,
) -> Result<(), String> {
    if !power_supply_on_ac(supply_root) {
        return Err("Conecte o carregador para alterar o limite de carga.".to_string());
    }
    ops.run_privileged_charge_limit(lim_str)
}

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

            let apply_res = apply_charge_limit_with(&RealPowerOps, supply_root, lim_str);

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
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::os::unix::fs::PermissionsExt;

    struct FakePowerOps {
        ppd: Option<RawProfileBackend>,
        ppd_calls: RefCell<Vec<String>>,
        priv_power_calls: RefCell<Vec<(String, String, String)>>,
        priv_power_result: Result<(), String>,
        priv_power_results: RefCell<VecDeque<Result<(), String>>>,
        boost_calls: RefCell<Vec<bool>>,
        boost_sys_path_to_update: Option<PathBuf>,
        charge_calls: RefCell<Vec<String>>,
        charge_result: Result<(), String>,
        visuals_initial: EcoVisuals,
        visual_calls: RefCell<Vec<EcoVisuals>>,
        brightness_cur: RefCell<Option<u64>>,
        brightness_calls: RefCell<Vec<u64>>,
    }

    impl FakePowerOps {
        fn new() -> Self {
            Self {
                ppd: None,
                ppd_calls: RefCell::new(Vec::new()),
                priv_power_calls: RefCell::new(Vec::new()),
                priv_power_result: Ok(()),
                priv_power_results: RefCell::new(VecDeque::new()),
                boost_calls: RefCell::new(Vec::new()),
                boost_sys_path_to_update: None,
                charge_calls: RefCell::new(Vec::new()),
                charge_result: Ok(()),
                visuals_initial: EcoVisuals::default(),
                visual_calls: RefCell::new(Vec::new()),
                brightness_cur: RefCell::new(None),
                brightness_calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl PowerBackendOps for FakePowerOps {
        fn ppd_state(&self) -> Option<RawProfileBackend> {
            self.ppd.clone()
        }

        fn set_ppd(&self, profile: &str) -> Result<(), String> {
            self.ppd_calls.borrow_mut().push(profile.to_string());
            Ok(())
        }

        fn run_privileged_power_apply(
            &self,
            platform_value: &str,
            cap_mode: &str,
            boost_mode: &str,
        ) -> Result<(), String> {
            self.priv_power_calls.borrow_mut().push((
                platform_value.to_string(),
                cap_mode.to_string(),
                boost_mode.to_string(),
            ));
            if let Some(next) = self.priv_power_results.borrow_mut().pop_front() {
                return next;
            }
            self.priv_power_result.clone()
        }

        fn run_privileged_cpu_boost(&self, enabled: bool) -> Result<(), String> {
            self.boost_calls.borrow_mut().push(enabled);
            if let Some(p) = &self.boost_sys_path_to_update {
                fs::write(p, if enabled { "1" } else { "0" }).map_err(|e| e.to_string())?;
            }
            Ok(())
        }

        fn run_privileged_charge_limit(&self, limit: &str) -> Result<(), String> {
            self.charge_calls.borrow_mut().push(limit.to_string());
            self.charge_result.clone()
        }

        fn query_compositor_visuals(&self) -> EcoVisuals {
            self.visuals_initial
        }

        fn set_compositor_visuals(&self, visuals: EcoVisuals) {
            self.visual_calls.borrow_mut().push(visuals);
        }

        fn query_brightness_pct(&self) -> Option<u64> {
            *self.brightness_cur.borrow()
        }

        fn set_brightness_pct(&self, pct: u64) {
            *self.brightness_cur.borrow_mut() = Some(pct);
            self.brightness_calls.borrow_mut().push(pct);
        }
    }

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
        assert_eq!(fs::read_to_string(acpi.join("platform_profile")).unwrap().trim(), "balanced");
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
    fn power_profile_privileged_rolls_back_all_steps_on_partial_policy_or_boost_failure() {
        let root = temp_dir("priv_rollback");
        build_fake_sys(&root, 4_000_000, "1");
        let pol1 = root.join("devices/system/cpu/cpufreq/policy1");
        fs::create_dir_all(&pol1).unwrap();
        fs::write(pol1.join("cpuinfo_min_freq"), "1400000\n").unwrap();
        fs::write(pol1.join("cpuinfo_max_freq"), "4000000\n").unwrap();
        fs::write(pol1.join("scaling_max_freq"), "4000000\n").unwrap();
        fs::write(pol1.join("scaling_available_governors"), "powersave schedutil\n").unwrap();
        fs::write(pol1.join("scaling_governor"), "powersave\n").unwrap();

        let acpi = root.join("firmware/acpi");
        fs::create_dir_all(&acpi).unwrap();
        fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();

        // Fail mid-loop on policy1/scaling_max_freq -> policy0 and platform_profile must revert.
        let fail_pol1 = pol1.join("scaling_max_freq");
        let (rc1, err1) = run_power_profile_privileged_inner(
            &root,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
            &mut |p, v| {
                if p == fail_pol1 {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "injected"));
                }
                fs::write(p, v)
            },
        );
        assert_eq!(rc1, 1);
        assert!(err1.contains("scaling_max_freq"));
        assert_eq!(fs::read_to_string(acpi.join("platform_profile")).unwrap().trim(), "balanced");
        assert_eq!(
            fs::read_to_string(root.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"))
                .unwrap()
                .trim(),
            "4000000"
        );
        assert_eq!(
            fs::read_to_string(root.join("devices/system/cpu/cpufreq/policy0/scaling_governor"))
                .unwrap()
                .trim(),
            "powersave"
        );

        // Fail at step 3 (boost) -> platform_profile + both policies must revert.
        let fail_boost = root.join("devices/system/cpu/cpufreq/boost");
        let (rc2, err2) = run_power_profile_privileged_inner(
            &root,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
            &mut |p, v| {
                if p == fail_boost {
                    return Err(io::Error::new(io::ErrorKind::Other, "boost write failed"));
                }
                fs::write(p, v)
            },
        );
        assert_eq!(rc2, 1);
        assert!(err2.contains("boost"));
        assert_eq!(fs::read_to_string(acpi.join("platform_profile")).unwrap().trim(), "balanced");
        assert_eq!(fs::read_to_string(&fail_pol1).unwrap().trim(), "4000000");
        assert_eq!(
            fs::read_to_string(root.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"))
                .unwrap()
                .trim(),
            "4000000"
        );

        // If rollback itself fails while reverting platform_profile, report it explicitly.
        let mut boost_failed = false;
        let (rc3, err3) = run_power_profile_privileged_inner(
            &root,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
            &mut |p, v| {
                if p == fail_boost {
                    boost_failed = true;
                    return Err(io::Error::new(io::ErrorKind::Other, "boost write failed"));
                }
                if boost_failed && p == acpi.join("platform_profile") {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "rollback denied"));
                }
                fs::write(p, v)
            },
        );
        assert_eq!(rc3, 1);
        assert!(err3.contains("falha ao reverter"), "{err3}");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn entering_and_exiting_extra_low_power_via_platform_helper() {
        let root = temp_dir("extra_lp");
        let sys = root.join("sys");
        build_fake_sys(&sys, 4_000_000, "1");
        let acpi = sys.join("firmware/acpi");
        fs::create_dir_all(&acpi).unwrap();
        fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();
        fs::write(
            acpi.join("platform_profile_choices"),
            "low-power balanced performance\n",
        )
        .unwrap();

        let state_file = root.join("power-profile.json");
        let boost_pref = root.join("cpu-boost.json");
        write_boost_preference_at(true, &boost_pref).unwrap();

        let ops = FakePowerOps::new();
        apply_energy_profile_with(&ops, EXTRA_LOW_POWER_ID, true, &sys, &state_file, &boost_pref)
            .unwrap();
        assert_eq!(
            ops.priv_power_calls.borrow().as_slice(),
            &[(
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            )]
        );
        let saved = read_saved_energy_state(&state_file);
        assert!(saved.extra_low_power);
        assert!(saved.auto);
        assert_eq!(saved.previous_profile.as_deref(), Some("balanced"));

        // Simulate hardware capped + low-power active, then exit back to balanced.
        fs::write(sys.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"), "1600000\n").unwrap();
        fs::write(acpi.join("platform_profile"), "low-power\n").unwrap();
        let cur = build_energy_status_json(platform_state_at(&sys), &sys, &state_file, None, None);
        assert_eq!(cur["active"], EXTRA_LOW_POWER_ID);
        assert_eq!(cur["auto_activated"], true);

        ops.priv_power_calls.borrow_mut().clear();
        apply_energy_profile_with(&ops, "balanced", false, &sys, &state_file, &boost_pref).unwrap();
        assert_eq!(
            ops.priv_power_calls.borrow().as_slice(),
            &[(
                "balanced".to_string(),
                "max".to_string(),
                "boost-on".to_string(),
            )]
        );
        assert!(!read_saved_energy_state(&state_file).extra_low_power);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn extra_low_power_rolls_back_ppd_when_privileged_cap_fails() {
        let root = temp_dir("ppd_rollback");
        let sys = root.join("sys");
        build_fake_sys(&sys, 4_000_000, "1");
        let state_file = root.join("power-profile.json");
        let boost_pref = root.join("boost.json");

        let mut ops = FakePowerOps::new();
        ops.ppd = Some(RawProfileBackend {
            backend: "power-profiles-daemon".to_string(),
            backend_label: "Power Profiles".to_string(),
            active: "balanced".to_string(),
            profiles: vec![
                ("power-saver".to_string(), "Economia".to_string()),
                ("balanced".to_string(), "Equilibrado".to_string()),
            ],
            requires_auth: false,
            choices_raw: Vec::new(),
        });
        ops.priv_power_result = Err("Polkit recusado".to_string());

        let err = apply_energy_profile_with(
            &ops,
            EXTRA_LOW_POWER_ID,
            false,
            &sys,
            &state_file,
            &boost_pref,
        )
        .unwrap_err();
        assert!(err.contains("Polkit recusado"));
        assert_eq!(
            ops.ppd_calls.borrow().as_slice(),
            &[EXTRA_LOW_POWER_ID.to_string(), "balanced".to_string()]
        );
        assert!(!read_saved_energy_state(&state_file).extra_low_power);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn energy_status_synthesizes_ultra_eco_and_clears_stale_flag_and_unavailable() {
        let root = temp_dir("energy_status");
        let sys = root.join("sys");
        build_fake_sys(&sys, 1_600_000, "0");
        let acpi = sys.join("firmware/acpi");
        fs::create_dir_all(&acpi).unwrap();
        fs::write(acpi.join("platform_profile"), "low-power\n").unwrap();
        fs::write(acpi.join("platform_profile_choices"), "low-power balanced performance\n").unwrap();

        let state_file = root.join("power-profile.json");
        write_saved_energy_state(
            &SavedPowerProfileState {
                extra_low_power: true,
                auto: true,
                previous_profile: Some("balanced".to_string()),
                previous_boost: Some(true),
                ..Default::default()
            },
            &state_file,
        )
        .unwrap();

        let status = build_energy_status_json(platform_state_at(&sys), &sys, &state_file, None, None);
        assert_eq!(status["active"], EXTRA_LOW_POWER_ID);
        assert_eq!(status["extra_low_power"], true);
        assert_eq!(status["profiles"][0]["id"], EXTRA_LOW_POWER_ID);

        fs::write(sys.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"), "4000000\n").unwrap();
        let cleared = build_energy_status_json(platform_state_at(&sys), &sys, &state_file, None, None);
        assert_eq!(cleared["active"], "power-saver");
        assert_eq!(cleared["extra_low_power"], false);
        assert!(!read_saved_energy_state(&state_file).extra_low_power);

        let unavail = build_energy_status_json(None, &sys, &state_file, None, None);
        assert_eq!(unavail["ok"], false);
        assert_eq!(unavail["available"], false);
        assert_eq!(unavail["backend"], "none");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cpu_boost_preference_0600_inverted_write_and_restore_opt_in() {
        let root = temp_dir("boost_pref");
        let sys = root.join("sys");
        build_fake_sys(&sys, 4_000_000, "0");
        let pref = root.join("power/cpu-boost.json");
        let automations = root.join("power/automations.json");

        set_cpu_boost_with(&RealPowerOps, true, &sys, &pref, true).unwrap();
        assert_eq!(read_hardware_boost(&sys), Some(true));
        assert_eq!(read_boost_preference_at(&pref), Some(true));
        assert_eq!(fs::metadata(&pref).unwrap().permissions().mode() & 0o777, 0o600);

        // Inverted intel_pstate write
        let intel_sys = root.join("intel_sys");
        let intel = intel_sys.join("devices/system/cpu/intel_pstate");
        fs::create_dir_all(&intel).unwrap();
        fs::write(intel.join("no_turbo"), "1\n").unwrap();
        set_cpu_boost_with(&RealPowerOps, true, &intel_sys, &pref, false).unwrap();
        assert_eq!(fs::read_to_string(intel.join("no_turbo")).unwrap().trim(), "0");

        // Reset hardware boost off and verify restore respects opt-in only.
        fs::write(sys.join("devices/system/cpu/cpufreq/boost"), "0\n").unwrap();
        let mut ops = FakePowerOps::new();
        ops.boost_sys_path_to_update = Some(sys.join("devices/system/cpu/cpufreq/boost"));

        // Missing automations.json -> does not restore or prompt
        let (v_missing, rc_missing) = restore_cpu_boost_with(&ops, &sys, &pref, &automations);
        assert_eq!(rc_missing, 0);
        assert_eq!(v_missing["restored"], false);
        assert!(ops.boost_calls.borrow().is_empty());

        // Explicitly disabled -> does not restore
        fs::write(&automations, r#"{"restore_cpu_boost_on_login":false}"#).unwrap();
        let (v_off, _) = restore_cpu_boost_with(&ops, &sys, &pref, &automations);
        assert_eq!(v_off["restored"], false);
        assert!(ops.boost_calls.borrow().is_empty());

        // Opted in + writable sysfs -> restores without error
        fs::write(&automations, r#"{"restore_cpu_boost_on_login":true}"#).unwrap();
        let (v_on, rc_on) = restore_cpu_boost_with(&ops, &sys, &pref, &automations);
        assert_eq!(rc_on, 0);
        assert_eq!(v_on["restored"], true);
        assert_eq!(read_hardware_boost(&sys), Some(true));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn battery_charge_limit_rejects_on_battery_and_runs_on_ac() {
        let root = temp_dir("charge_lim");
        let supply = root.join("power_supply");
        fs::create_dir_all(supply.join("AC")).unwrap();
        fs::create_dir_all(supply.join("BAT0")).unwrap();
        fs::write(supply.join("AC/online"), "0\n").unwrap();
        fs::write(supply.join("BAT0/charge_control_end_threshold"), "80\n").unwrap();

        let ops = FakePowerOps::new();
        let err_bat = apply_charge_limit_with(&ops, &supply, "100").unwrap_err();
        assert!(err_bat.contains("carregador"));
        assert!(ops.charge_calls.borrow().is_empty());

        fs::write(supply.join("AC/online"), "1\n").unwrap();
        apply_charge_limit_with(&ops, &supply, "100").unwrap();
        assert_eq!(ops.charge_calls.borrow().as_slice(), &["100".to_string()]);

        let mut ops_missing = FakePowerOps::new();
        ops_missing.charge_result =
            Err("A integração segura de limite de carga não está instalada.".to_string());
        let err_missing = apply_charge_limit_with(&ops_missing, &supply, "80").unwrap_err();
        assert!(err_missing.contains("integração segura"));

        let (_, bad_rc) = battery_charge_limit_cli(&["set".to_string(), "90".to_string()]);
        assert_eq!(bad_rc, 2);

        // Missing charge_control_end_threshold reports unavailable contract.
        fs::remove_file(supply.join("BAT0/charge_control_end_threshold")).unwrap();
        let unavail: Value = serde_json::from_str(&battery_charge_limit_status_json(&supply)).unwrap();
        assert_eq!(unavail["ok"], false);
        assert_eq!(unavail["available"], false);
        assert_eq!(unavail["limit"], 0);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn persistence_failure_after_hardware_apply_compensates_and_reports_partial_rollback_failures() {
        let root = temp_dir("persist_fail_rb");
        let sys = root.join("sys");
        build_fake_sys(&sys, 4_000_000, "1");
        let acpi = sys.join("firmware/acpi");
        fs::create_dir_all(&acpi).unwrap();
        fs::write(acpi.join("platform_profile"), "balanced\n").unwrap();
        fs::write(
            acpi.join("platform_profile_choices"),
            "low-power balanced performance\n",
        )
        .unwrap();

        let boost_pref = root.join("boost-ok.json");
        write_boost_preference_at(true, &boost_pref).unwrap();

        // Regular file as parent causes deterministic ENOTDIR even under UID 0 containers.
        let blocker = root.join("not-a-dir");
        fs::write(&blocker, "block\n").unwrap();
        let bad_state = blocker.join("power-profile.json");

        // 1. Entering Ultra Eco: hardware succeeds, state write fails -> compensates hardware + PPD.
        let mut ops_enter = FakePowerOps::new();
        ops_enter.ppd = Some(RawProfileBackend {
            backend: "power-profiles-daemon".to_string(),
            backend_label: "Power Profiles".to_string(),
            active: "balanced".to_string(),
            profiles: vec![
                ("power-saver".to_string(), "Economia".to_string()),
                ("balanced".to_string(), "Equilibrado".to_string()),
            ],
            requires_auth: false,
            choices_raw: Vec::new(),
        });
        let err_enter = apply_energy_profile_with(
            &ops_enter,
            EXTRA_LOW_POWER_ID,
            true,
            &sys,
            &bad_state,
            &boost_pref,
        )
        .unwrap_err();
        assert!(err_enter.contains("hardware foram revertidas"), "{err_enter}");
        assert_eq!(
            ops_enter.ppd_calls.borrow().as_slice(),
            &[EXTRA_LOW_POWER_ID.to_string(), "balanced".to_string()]
        );
        assert_eq!(
            ops_enter.priv_power_calls.borrow().as_slice(),
            &[
                ("skip".to_string(), "cap-1600000".to_string(), "boost-off".to_string()),
                ("skip".to_string(), "max".to_string(), "boost-on".to_string()),
            ]
        );

        // 2. Entering Ultra Eco: persistence fails AND hardware rollback also fails -> surfaces both.
        let ops_enter_rb_fail = FakePowerOps::new();
        ops_enter_rb_fail.priv_power_results.borrow_mut().push_back(Ok(()));
        ops_enter_rb_fail
            .priv_power_results
            .borrow_mut()
            .push_back(Err("polkit negado no rollback".to_string()));
        let err_both = apply_energy_profile_with(
            &ops_enter_rb_fail,
            EXTRA_LOW_POWER_ID,
            false,
            &sys,
            &bad_state,
            &boost_pref,
        )
        .unwrap_err();
        assert!(err_both.contains("falhou ao salvar"), "{err_both}");
        assert!(err_both.contains("polkit negado no rollback"), "{err_both}");

        // 3. Exiting Ultra Eco: state exists beforehand, clearing fails when parent is directory -> compensates back to Ultra Eco.
        let exit_state = root.join("dir_as_state");
        fs::create_dir_all(&exit_state).unwrap();
        // Seed sysfs as capped low-power so build_energy_status_json treats Ultra Eco as active.
        fs::write(sys.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"), "1600000\n").unwrap();
        fs::write(acpi.join("platform_profile"), "low-power\n").unwrap();
        let ops_exit = FakePowerOps::new();
        let err_exit = apply_energy_profile_with(
            &ops_exit,
            "balanced",
            false,
            &sys,
            &exit_state,
            &boost_pref,
        )
        .unwrap_err();
        assert!(err_exit.contains("limpar estado Ultra Eco"), "{err_exit}");
        assert!(err_exit.contains("hardware foram revertidas"), "{err_exit}");
        assert_eq!(
            ops_exit.priv_power_calls.borrow().as_slice(),
            &[
                ("balanced".to_string(), "max".to_string(), "boost-on".to_string()),
                ("low-power".to_string(), "cap-1600000".to_string(), "boost-off".to_string()),
            ]
        );

        // 4. CPU boost preference write failure compensates sysfs back to previous state.
        fs::write(sys.join("devices/system/cpu/cpufreq/boost"), "1\n").unwrap();
        let bad_boost_pref = blocker.join("cpu-boost.json");
        let err_boost = set_cpu_boost_with(&RealPowerOps, false, &sys, &bad_boost_pref, true)
            .unwrap_err();
        assert!(err_boost.contains("hardware revertida"), "{err_boost}");
        assert_eq!(read_hardware_boost(&sys), Some(true));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn ultra_eco_manages_gpu_dpm_aspm_epp_class_profile_and_compositor_visuals() {
        let root = temp_dir("eco_hw_visuals");
        let sys = root.join("sys");
        build_fake_sys(&sys, 4_000_000, "1");

        // Modern Linux 6.13+ class/platform-profile path + EPP
        let pclass = sys.join("class/platform-profile/platform-profile-0");
        fs::create_dir_all(&pclass).unwrap();
        fs::write(pclass.join("profile"), "balanced\n").unwrap();
        fs::write(pclass.join("choices"), "low-power balanced performance\n").unwrap();

        let pol0 = sys.join("devices/system/cpu/cpufreq/policy0");
        fs::write(
            pol0.join("energy_performance_available_preferences"),
            "default performance balance_performance balance_power power\n",
        )
        .unwrap();
        fs::write(pol0.join("energy_performance_preference"), "balance_performance\n").unwrap();

        // AMD GPU DPM + connector dir (connector dir has no device/power_dpm_force_performance_level)
        let card = sys.join("class/drm/card1/device");
        fs::create_dir_all(&card).unwrap();
        fs::write(card.join("power_dpm_force_performance_level"), "auto\n").unwrap();
        fs::create_dir_all(sys.join("class/drm/card1-eDP-1")).unwrap();

        // PCIe ASPM policy
        let aspm = sys.join("module/pcie_aspm/parameters/policy");
        fs::create_dir_all(aspm.parent().unwrap()).unwrap();
        fs::write(&aspm, "[default] performance powersave powersupersave\n").unwrap();

        // Privileged apply cap-1600000 updates platform, EPP, GPU DPM, ASPM
        let (rc_on, err_on) = run_power_profile_privileged_at(
            &sys,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
        );
        assert_eq!(rc_on, 0, "{err_on}");
        assert_eq!(fs::read_to_string(pclass.join("profile")).unwrap().trim(), "low-power");
        assert_eq!(
            fs::read_to_string(pol0.join("energy_performance_preference")).unwrap().trim(),
            "power"
        );
        assert_eq!(
            fs::read_to_string(card.join("power_dpm_force_performance_level"))
                .unwrap()
                .trim(),
            "low"
        );
        assert_eq!(fs::read_to_string(&aspm).unwrap().trim(), "powersave");

        // Rollback when ASPM is bracketed: verify plain token "default" is restored on failure
        fs::write(&aspm, "[default] performance powersave powersupersave\n").unwrap();
        fs::write(card.join("power_dpm_force_performance_level"), "auto\n").unwrap();
        fs::write(pol0.join("energy_performance_preference"), "balance_performance\n").unwrap();
        fs::write(pclass.join("profile"), "balanced\n").unwrap();
        fs::write(sys.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"), "4000000\n").unwrap();
        fs::write(sys.join("devices/system/cpu/cpufreq/boost"), "1\n").unwrap();
        let boost_path = sys.join("devices/system/cpu/cpufreq/boost");
        let (rc_rb, _) = run_power_profile_privileged_inner(
            &sys,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
            &mut |p, v| {
                if p == boost_path {
                    return Err(io::Error::new(io::ErrorKind::Other, "injected boost fail"));
                }
                fs::write(p, v)
            },
        );
        assert_eq!(rc_rb, 1);
        assert_eq!(fs::read_to_string(&aspm).unwrap().trim(), "default");
        assert_eq!(
            fs::read_to_string(card.join("power_dpm_force_performance_level"))
                .unwrap()
                .trim(),
            "auto"
        );

        // Exiting via max restores EPP, GPU DPM, ASPM
        fs::write(&aspm, "default performance [powersave] powersupersave\n").unwrap();
        fs::write(card.join("power_dpm_force_performance_level"), "low\n").unwrap();
        fs::write(pol0.join("energy_performance_preference"), "power\n").unwrap();
        let (rc_off, err_off) = run_power_profile_privileged_at(
            &sys,
            &[
                "apply".to_string(),
                "balanced".to_string(),
                "max".to_string(),
                "boost-on".to_string(),
            ],
        );
        assert_eq!(rc_off, 0, "{err_off}");
        assert_eq!(fs::read_to_string(pclass.join("profile")).unwrap().trim(), "balanced");
        assert_eq!(
            fs::read_to_string(pol0.join("energy_performance_preference")).unwrap().trim(),
            "balance_performance"
        );
        assert_eq!(
            fs::read_to_string(card.join("power_dpm_force_performance_level"))
                .unwrap()
                .trim(),
            "auto"
        );
        assert_eq!(fs::read_to_string(&aspm).unwrap().trim(), "default");

        // If kernel/BIOS locks pcie_aspm with EPERM (PermissionDenied), Ultra Eco must still succeed.
        fs::write(&aspm, "[default] performance powersave powersupersave\n").unwrap();
        fs::write(card.join("power_dpm_force_performance_level"), "auto\n").unwrap();
        fs::write(sys.join("devices/system/cpu/cpufreq/policy0/scaling_max_freq"), "4000000\n").unwrap();
        fs::write(sys.join("devices/system/cpu/cpufreq/boost"), "1\n").unwrap();
        let (rc_eperm, err_eperm) = run_power_profile_privileged_inner(
            &sys,
            &[
                "apply".to_string(),
                "low-power".to_string(),
                "cap-1600000".to_string(),
                "boost-off".to_string(),
            ],
            &mut |p, v| {
                if p == aspm {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Operation not permitted"));
                }
                fs::write(p, v)
            },
        );
        assert_eq!(rc_eperm, 0, "{err_eperm}");
        assert_eq!(
            fs::read_to_string(card.join("power_dpm_force_performance_level"))
                .unwrap()
                .trim(),
            "low"
        );
        assert!(cpufreq_is_capped(&sys, EXTRA_LOW_POWER_CAP_KHZ));

        // Compositor blur quality (passes/size) & animations are saved on enter and restored on exit
        fs::write(pol0.join("scaling_max_freq"), "4000000\n").unwrap();
        fs::write(pclass.join("profile"), "balanced\n").unwrap();
        fs::write(sys.join("devices/system/cpu/cpufreq/boost"), "1\n").unwrap();
        let state_file = root.join("power-profile.json");
        let boost_pref = root.join("cpu-boost.json");
        let mut ops = FakePowerOps::new();
        ops.visuals_initial = EcoVisuals {
            blur_enabled: None,
            blur_passes: Some(3),
            blur_size: Some(14),
            animations: Some(true),
        };
        apply_energy_profile_with(&ops, EXTRA_LOW_POWER_ID, false, &sys, &state_file, &boost_pref)
            .unwrap();
        assert_eq!(
            ops.visual_calls.borrow().as_slice(),
            &[EcoVisuals {
                blur_enabled: None,
                blur_passes: Some(1),
                blur_size: Some(6),
                animations: Some(false),
            }]
        );
        let saved = read_saved_energy_state(&state_file);
        assert_eq!(saved.previous_blur, None);
        assert_eq!(saved.previous_blur_passes, Some(3));
        assert_eq!(saved.previous_blur_size, Some(14));
        assert_eq!(saved.previous_animations, Some(true));

        fs::write(pol0.join("scaling_max_freq"), "1600000\n").unwrap();
        fs::write(pclass.join("profile"), "low-power\n").unwrap();
        ops.visual_calls.borrow_mut().clear();
        apply_energy_profile_with(&ops, "balanced", false, &sys, &state_file, &boost_pref).unwrap();
        assert_eq!(
            ops.visual_calls.borrow().as_slice(),
            &[EcoVisuals {
                blur_enabled: None,
                blur_passes: Some(3),
                blur_size: Some(14),
                animations: Some(true),
            }]
        );

        // Brightness > 40% is lowered to 40% and restored even if AC policy already uncapped CPU/PPD.
        fs::write(pol0.join("scaling_max_freq"), "4000000\n").unwrap();
        fs::write(pclass.join("profile"), "balanced\n").unwrap();
        let mut ops_ac = FakePowerOps::new();
        ops_ac.ppd = Some(RawProfileBackend {
            backend: "power-profiles-daemon".to_string(),
            backend_label: "Power Profiles".to_string(),
            active: "power-saver".to_string(),
            profiles: vec![
                ("power-saver".to_string(), "Economia".to_string()),
                ("balanced".to_string(), "Equilibrado".to_string()),
            ],
            requires_auth: false,
            choices_raw: Vec::new(),
        });
        ops_ac.visuals_initial = EcoVisuals {
            blur_enabled: None,
            blur_passes: Some(3),
            blur_size: Some(14),
            animations: Some(true),
        };
        *ops_ac.brightness_cur.borrow_mut() = Some(80);
        apply_energy_profile_with(&ops_ac, EXTRA_LOW_POWER_ID, false, &sys, &state_file, &boost_pref)
            .unwrap();
        assert_eq!(ops_ac.brightness_calls.borrow().as_slice(), &[40]);
        assert_eq!(read_saved_energy_state(&state_file).previous_brightness, Some(80));

        // Simulate AC daemon already switching PPD to balanced and uncapping CPU before session exit runs.
        ops_ac.ppd.as_mut().unwrap().active = "balanced".to_string();
        ops_ac.visual_calls.borrow_mut().clear();
        ops_ac.brightness_calls.borrow_mut().clear();
        apply_energy_profile_with(&ops_ac, "balanced", false, &sys, &state_file, &boost_pref).unwrap();
        assert_eq!(
            ops_ac.visual_calls.borrow().as_slice(),
            &[EcoVisuals {
                blur_enabled: None,
                blur_passes: Some(3),
                blur_size: Some(14),
                animations: Some(true),
            }]
        );
        assert_eq!(ops_ac.brightness_calls.borrow().as_slice(), &[80]);
        assert!(!read_saved_energy_state(&state_file).extra_low_power);

        // Also test reconcile_energy_status_with when status runs after AC daemon cleared CPU cap.
        *ops_ac.brightness_cur.borrow_mut() = Some(40);
        ops_ac.visual_calls.borrow_mut().clear();
        ops_ac.brightness_calls.borrow_mut().clear();
        write_saved_energy_state(
            &SavedPowerProfileState {
                extra_low_power: true,
                auto: true,
                previous_profile: Some("balanced".to_string()),
                previous_boost: Some(true),
                previous_blur: Some(true),
                previous_blur_passes: Some(3),
                previous_blur_size: Some(14),
                previous_animations: Some(true),
                previous_brightness: Some(75),
            },
            &state_file,
        )
        .unwrap();
        let st = reconcile_energy_status_with(&ops_ac, ops_ac.ppd.clone(), &sys, &state_file);
        assert_eq!(st["extra_low_power"], false);
        assert_eq!(
            ops_ac.visual_calls.borrow().as_slice(),
            &[EcoVisuals {
                blur_enabled: Some(true),
                blur_passes: Some(3),
                blur_size: Some(14),
                animations: Some(true),
            }]
        );
        assert_eq!(ops_ac.brightness_calls.borrow().as_slice(), &[75]);

        // Manual brightness raise above cap during Ultra Eco is preserved on exit; <=40% isn't touched.
        *ops_ac.brightness_cur.borrow_mut() = Some(30);
        ops_ac.brightness_calls.borrow_mut().clear();
        ops_ac.ppd.as_mut().unwrap().active = "power-saver".to_string();
        apply_energy_profile_with(&ops_ac, EXTRA_LOW_POWER_ID, false, &sys, &state_file, &boost_pref)
            .unwrap();
        assert!(ops_ac.brightness_calls.borrow().is_empty());
        assert_eq!(read_saved_energy_state(&state_file).previous_brightness, None);

        *ops_ac.brightness_cur.borrow_mut() = Some(85);
        ops_ac.ppd.as_mut().unwrap().active = "balanced".to_string();
        apply_energy_profile_with(&ops_ac, "balanced", false, &sys, &state_file, &boost_pref).unwrap();
        // Now simulate manual raise while Ultra Eco had saved 80 -> 40 -> user set 75
        *ops_ac.brightness_cur.borrow_mut() = Some(80);
        ops_ac.ppd.as_mut().unwrap().active = "power-saver".to_string();
        ops_ac.brightness_calls.borrow_mut().clear();
        apply_energy_profile_with(&ops_ac, EXTRA_LOW_POWER_ID, false, &sys, &state_file, &boost_pref)
            .unwrap();
        *ops_ac.brightness_cur.borrow_mut() = Some(75);
        ops_ac.brightness_calls.borrow_mut().clear();
        ops_ac.ppd.as_mut().unwrap().active = "balanced".to_string();
        apply_energy_profile_with(&ops_ac, "balanced", false, &sys, &state_file, &boost_pref).unwrap();
        assert!(ops_ac.brightness_calls.borrow().is_empty());

        let _ = fs::remove_dir_all(root);
    }
}

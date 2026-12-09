//! Opt-in system/user power automation policy and ThinkPad battery charge thresholds.

use crate::netlink::{KernelUeventSocket, UeventSubsystem};
use crate::paths;
use crate::sysfs::{LinuxSysfs, SystemState};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SYS_POWER_SUPPLY: &str = "/sys/class/power_supply";
const MEM_SLEEP_PATH: &str = "/sys/power/mem_sleep";
const POWER_PROFILE_BIN: &str = "/usr/lib/lumeshell/lumeshell-power-profile";
const CHARGE_LIMIT_BIN: &str = "/usr/lib/lumeshell/lumeshell-battery-charge-limit";
const POWER_POLICY_CONFIG: &str = "/etc/lume-shell/power-policy.json";
const POLICY_SERVICE: &str = "lumeshell-power-source-policy.service";
const BOOST_USER_SERVICE: &str = "lumeshell-cpu-boost-restore.service";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SystemPowerPolicy {
    pub version: u32,
    pub ac_profile_switch: bool,
    pub restore_charge_limit_80: bool,
    pub prefer_deep_sleep: bool,
    pub previous_mem_sleep: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UserPowerAutomations {
    pub version: u32,
    pub auto_ultra_eco_15: bool,
    pub restore_cpu_boost_on_login: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct IdlePowerConfig {
    pub enabled: bool,
    pub dim_seconds: i64,
    pub dim_percent: i64,
    pub lock_seconds: i64,
    pub dpms_seconds: i64,
    pub suspend_battery_seconds: i64,
}

impl Default for IdlePowerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            dim_seconds: 270,
            dim_percent: 10,
            lock_seconds: 300,
            dpms_seconds: 305,
            suspend_battery_seconds: 420,
        }
    }
}

fn clamp_idle_seconds(val: i64) -> i64 {
    if val <= 0 {
        0
    } else {
        val.clamp(10, 86400)
    }
}

pub fn user_automations_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths::home_dir().join(".config"))
        .join("lume-shell")
        .join("power")
        .join("automations.json")
}

pub fn idle_config_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths::home_dir().join(".config"))
        .join("lume-shell")
        .join("idle-power.json")
}

pub fn load_system_policy(path: &Path) -> SystemPowerPolicy {
    let Ok(raw) = fs::read_to_string(path) else {
        return SystemPowerPolicy {
            version: 1,
            ..Default::default()
        };
    };
    let mut cfg = serde_json::from_str::<SystemPowerPolicy>(&raw).unwrap_or_default();
    cfg.version = 1;
    cfg
}

pub fn load_user_automations(path: &Path) -> UserPowerAutomations {
    let Ok(raw) = fs::read_to_string(path) else {
        return UserPowerAutomations {
            version: 1,
            ..Default::default()
        };
    };
    let mut cfg = serde_json::from_str::<UserPowerAutomations>(&raw).unwrap_or_default();
    cfg.version = 1;
    cfg
}

pub fn load_idle_config(path: &Path) -> IdlePowerConfig {
    let Ok(raw) = fs::read_to_string(path) else {
        return IdlePowerConfig::default();
    };
    let mut cfg = serde_json::from_str::<IdlePowerConfig>(&raw).unwrap_or_default();
    cfg.dim_seconds = clamp_idle_seconds(cfg.dim_seconds);
    cfg.dim_percent = cfg.dim_percent.clamp(1, 100);
    cfg.lock_seconds = clamp_idle_seconds(cfg.lock_seconds);
    cfg.dpms_seconds = clamp_idle_seconds(cfg.dpms_seconds);
    cfg.suspend_battery_seconds = clamp_idle_seconds(cfg.suspend_battery_seconds);
    cfg
}

fn save_system_policy(path: &Path, cfg: &SystemPowerPolicy) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err("invalid system policy path".to_string());
    };
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o755));

    let tmp = paths::unique_temp_path(parent, "power-policy.json");
    let encoded = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())? + "\n";
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&tmp)?;
        f.write_all(encoded.as_bytes())?;
        f.flush()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err.to_string());
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err.to_string());
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o644));
    Ok(())
}

fn battery_end_threshold_paths(power_supply_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(power_supply_dir) else {
        return Vec::new();
    };
    let mut paths_list: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let s = name.to_str()?;
            if !s.starts_with("BAT") {
                return None;
            }
            let p = entry.path().join("charge_control_end_threshold");
            p.exists().then_some(p)
        })
        .collect();
    paths_list.sort();
    paths_list
}

pub fn write_thresholds(power_supply_dir: &Path, limit: u32) -> Result<(), String> {
    let batteries = battery_end_threshold_paths(power_supply_dir);
    let Some(end_path) = batteries.first() else {
        return Err("No supported battery charge threshold was found".to_string());
    };
    let start_path = end_path.with_file_name("charge_control_start_threshold");
    if !start_path.exists() {
        return Err("The battery does not expose a start threshold".to_string());
    }
    if limit == 100 {
        fs::write(end_path, "100\n").map_err(|e| e.to_string())?;
        fs::write(&start_path, "0\n").map_err(|e| e.to_string())?;
    } else {
        fs::write(&start_path, "75\n").map_err(|e| e.to_string())?;
        fs::write(end_path, "80\n").map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn restore_eco_if_needed(power_supply_dir: &Path, on_ac: bool) -> Result<bool, String> {
    if on_ac {
        return Ok(false);
    }
    let batteries = battery_end_threshold_paths(power_supply_dir);
    if let Some(end_path) = batteries.first() {
        if let Ok(raw) = fs::read_to_string(end_path) {
            if raw.trim() == "100" {
                write_thresholds(power_supply_dir, 80)?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn supports_sleep_mode(mem_sleep_contents: &str, mode: &str) -> bool {
    mem_sleep_contents
        .split_whitespace()
        .any(|token| token.trim_matches(['[', ']']) == mode)
}

pub fn active_sleep_mode(mem_sleep_contents: &str) -> Option<String> {
    mem_sleep_contents
        .split_whitespace()
        .find(|token| token.starts_with('[') && token.ends_with(']'))
        .map(|token| token.trim_matches(['[', ']']).to_string())
}

pub fn apply_power_source_policy(
    policy: &SystemPowerPolicy,
    ac_power: bool,
    mem_sleep_path: &Path,
) {
    if policy.ac_profile_switch {
        let profile = if ac_power { "balanced" } else { "power-saver" };
        if let Err(err) = Command::new("/usr/bin/powerprofilesctl")
            .args(["set", profile])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            eprintln!("lumeshell-battery-charge-limit: could not select {profile}: {err}");
        }

        if ac_power {
            if let Ok(meta) = fs::metadata(POWER_PROFILE_BIN) {
                if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                    let _ = Command::new(POWER_PROFILE_BIN)
                        .args(["apply", "skip", "max", "keep"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            }
        }
    }

    if policy.prefer_deep_sleep {
        if let Ok(supported) = fs::read_to_string(mem_sleep_path) {
            if supports_sleep_mode(&supported, "deep")
                && active_sleep_mode(&supported).as_deref() != Some("deep")
            {
                if let Err(err) = fs::write(mem_sleep_path, "deep") {
                    eprintln!(
                        "lumeshell-battery-charge-limit: could not select deep sleep: {err}"
                    );
                }
            }
        }
    }
}

fn run_cmd_timeout(program: &str, args: &[&str], timeout: Duration) -> Result<(i32, String), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Falha ao executar {program}: {e}"))?;

    let stderr_reader = child.stderr.take().map(|mut err_pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err_pipe.by_ref().take(8192).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).trim().to_string()
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!(
                        "{program} excedeu o tempo limite de {}s.",
                        timeout.as_secs()
                    ));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("Falha ao aguardar {program}: {e}"));
            }
        }
    };

    let stderr_text = stderr_reader
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let st = status?;
    Ok((st.code().unwrap_or(1), stderr_text))
}

fn run_systemctl_system(args: &[&str]) -> Result<(), String> {
    let (code, stderr) = run_cmd_timeout("/usr/bin/systemctl", args, Duration::from_secs(10))?;
    if code == 0 {
        Ok(())
    } else if !stderr.is_empty() {
        Err(stderr)
    } else {
        Err(format!("systemctl {:?} falhou (código {code}).", args))
    }
}

pub fn set_policy_at(
    policy_path: &Path,
    mem_sleep_path: &Path,
    supply_dir: &Path,
    ac_switch: bool,
    charge80: bool,
    deep_sleep: bool,
    current_ac: bool,
    manage_systemd: bool,
) -> Result<SystemPowerPolicy, String> {
    set_policy_with(
        policy_path,
        mem_sleep_path,
        supply_dir,
        ac_switch,
        charge80,
        deep_sleep,
        current_ac,
        manage_systemd,
        &run_systemctl_system,
    )
}

pub fn set_policy_with(
    policy_path: &Path,
    mem_sleep_path: &Path,
    supply_dir: &Path,
    ac_switch: bool,
    charge80: bool,
    deep_sleep: bool,
    current_ac: bool,
    manage_systemd: bool,
    systemd_runner: &dyn Fn(&[&str]) -> Result<(), String>,
) -> Result<SystemPowerPolicy, String> {
    let prior_file = fs::read(policy_path).ok();
    let existing = load_system_policy(policy_path);
    let mem_before_raw = fs::read_to_string(mem_sleep_path).ok();
    let active_mem_before = mem_before_raw.as_deref().and_then(active_sleep_mode);

    let mut next = SystemPowerPolicy {
        version: 1,
        ac_profile_switch: ac_switch,
        restore_charge_limit_80: charge80,
        prefer_deep_sleep: deep_sleep,
        previous_mem_sleep: existing.previous_mem_sleep.clone(),
    };

    let mut wrote_mem_sleep = false;
    if deep_sleep && !existing.prefer_deep_sleep {
        if let Some(ref supported) = mem_before_raw {
            if next.previous_mem_sleep.is_none() {
                if let Some(prev) = active_sleep_mode(supported) {
                    if prev != "deep" {
                        next.previous_mem_sleep = Some(prev);
                    }
                }
            }
            if supports_sleep_mode(supported, "deep") && active_mem_before.as_deref() != Some("deep") {
                fs::write(mem_sleep_path, "deep").map_err(|e| e.to_string())?;
                wrote_mem_sleep = true;
            }
        }
    } else if !deep_sleep && existing.prefer_deep_sleep {
        if let Some(ref prev) = existing.previous_mem_sleep {
            if let Some(ref supported) = mem_before_raw {
                if active_mem_before.as_deref() == Some("deep") && supports_sleep_mode(supported, prev) {
                    fs::write(mem_sleep_path, prev).map_err(|e| e.to_string())?;
                    wrote_mem_sleep = true;
                }
            }
        }
        next.previous_mem_sleep = None;
    }

    let rollback = |restore_mem: bool| {
        if let Some(ref bytes) = prior_file {
            if let Some(parent) = policy_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(policy_path, bytes);
        } else {
            let _ = fs::remove_file(policy_path);
        }
        if restore_mem {
            if let (Some(ref prev_mode), Some(ref supported)) = (&active_mem_before, &mem_before_raw) {
                if supports_sleep_mode(supported, prev_mode) {
                    let _ = fs::write(mem_sleep_path, prev_mode);
                }
            }
        }
    };

    if let Err(err) = save_system_policy(policy_path, &next) {
        rollback(wrote_mem_sleep);
        return Err(err);
    }

    if manage_systemd {
        let any_enabled =
            next.ac_profile_switch || next.restore_charge_limit_80 || next.prefer_deep_sleep;
        let args: &[&str] = if any_enabled {
            &["enable", "--now", POLICY_SERVICE]
        } else {
            &["disable", "--now", POLICY_SERVICE]
        };
        if let Err(err) = systemd_runner(args) {
            rollback(wrote_mem_sleep);
            return Err(err);
        }
        if any_enabled {
            if let Err(err) = systemd_runner(&["restart", POLICY_SERVICE]) {
                rollback(wrote_mem_sleep);
                return Err(err);
            }
        }
    }

    if charge80 && !current_ac {
        let _ = restore_eco_if_needed(supply_dir, false);
    }

    Ok(next)
}

pub fn reset_policy_at(policy_path: &Path, mem_sleep_path: &Path) -> Result<(), String> {
    if !policy_path.exists() {
        return Ok(());
    }
    let existing = load_system_policy(policy_path);
    if existing.prefer_deep_sleep {
        if let Some(ref prev) = existing.previous_mem_sleep {
            if let Ok(supported) = fs::read_to_string(mem_sleep_path) {
                if active_sleep_mode(&supported).as_deref() == Some("deep")
                    && supports_sleep_mode(&supported, prev)
                {
                    let _ = fs::write(mem_sleep_path, prev);
                }
            }
        }
    }
    let _ = fs::remove_file(policy_path);
    if let Some(parent) = policy_path.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

fn watch_power_source() -> Result<(), String> {
    let sys = LinuxSysfs;
    let sock = KernelUeventSocket::open().map_err(|e| e.to_string())?;
    let supply_dir = Path::new(SYS_POWER_SUPPLY);
    let policy_path = Path::new(POWER_POLICY_CONFIG);
    let mem_sleep_path = Path::new(MEM_SLEEP_PATH);

    let mut previous = sys.is_on_ac();
    let initial_policy = load_system_policy(policy_path);
    apply_power_source_policy(&initial_policy, previous, mem_sleep_path);
    if !previous && initial_policy.restore_charge_limit_80 {
        let _ = restore_eco_if_needed(supply_dir, false);
    }
    eprintln!(
        "Power source policy watcher started ({})",
        if previous { "AC" } else { "battery" }
    );

    loop {
        let event = sock.next_relevant().map_err(|e| e.to_string())?;
        if !matches!(event, UeventSubsystem::PowerSupply) {
            continue;
        }
        let current = sys.is_on_ac();
        if current != previous {
            let policy = load_system_policy(policy_path);
            apply_power_source_policy(&policy, current, mem_sleep_path);
            if !current && policy.restore_charge_limit_80 {
                if let Ok(true) = restore_eco_if_needed(supply_dir, false) {
                    eprintln!("Restored battery charge threshold to 75/80 after unplug");
                }
            }
            eprintln!(
                "Power source changed to {}",
                if current { "AC" } else { "battery" }
            );
            previous = current;
        }
    }
}

fn parse_bool_flag(s: &str) -> Result<bool, ()> {
    match s {
        "0" | "false" => Ok(false),
        "1" | "true" => Ok(true),
        _ => Err(()),
    }
}

pub fn run_charge_limit_cli(args: &[String]) -> ExitCode {
    let supply_dir = Path::new(SYS_POWER_SUPPLY);
    let policy_path = Path::new(POWER_POLICY_CONFIG);
    let mem_sleep_path = Path::new(MEM_SLEEP_PATH);
    let sys = LinuxSysfs;

    if let Some("set-policy") = args.first().map(String::as_str) {
        if args.len() != 4 {
            eprintln!("usage: lumeshell-battery-charge-limit set-policy <0|1> <0|1> <0|1>");
            return ExitCode::from(2);
        }
        let (Ok(ac), Ok(c80), Ok(deep)) = (
            parse_bool_flag(&args[1]),
            parse_bool_flag(&args[2]),
            parse_bool_flag(&args[3]),
        ) else {
            eprintln!("usage: lumeshell-battery-charge-limit set-policy <0|1> <0|1> <0|1>");
            return ExitCode::from(2);
        };
        let euid = unsafe { geteuid() };
        if euid != 0 {
            eprintln!("set-policy requires root privileges");
            return ExitCode::FAILURE;
        }
        if let Err(err) = set_policy_at(
            policy_path,
            mem_sleep_path,
            supply_dir,
            ac,
            c80,
            deep,
            sys.is_on_ac(),
            true,
        ) {
            eprintln!("Could not update power policy: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    if let Some("reset-policy") = args.first().map(String::as_str) {
        if args.len() != 1 {
            eprintln!("usage: lumeshell-battery-charge-limit reset-policy");
            return ExitCode::from(2);
        }
        let euid = unsafe { geteuid() };
        if euid != 0 {
            eprintln!("reset-policy requires root privileges");
            return ExitCode::FAILURE;
        }
        if let Err(err) = reset_policy_at(policy_path, mem_sleep_path) {
            eprintln!("Could not reset power policy: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    if args.len() != 1 || !matches!(args[0].as_str(), "80" | "100" | "restore" | "watch") {
        eprintln!("usage: lumeshell-battery-charge-limit 80|100|restore|watch|set-policy|reset-policy");
        return ExitCode::from(2);
    }

    match args[0].as_str() {
        "watch" => {
            let euid = unsafe { geteuid() };
            if euid != 0 || env::var_os("PKEXEC_UID").is_some() {
                eprintln!("watch mode is restricted to the system service");
                return ExitCode::FAILURE;
            }
            if let Err(err) = watch_power_source() {
                eprintln!("Power source watcher failed: {err}");
                return ExitCode::FAILURE;
            }
        }
        "restore" => {
            if let Err(err) = restore_eco_if_needed(supply_dir, sys.is_on_ac()) {
                eprintln!("Could not restore the charge threshold: {err}");
                return ExitCode::FAILURE;
            }
        }
        limit_str => {
            let limit: u32 = limit_str.parse().unwrap_or(80);
            if limit == 100 && !sys.is_on_ac() {
                eprintln!("Connect external power before changing the charge limit.");
                return ExitCode::FAILURE;
            }
            if let Err(err) = write_thresholds(supply_dir, limit) {
                eprintln!("Could not update the charge threshold: {err}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn systemctl_unit_enabled_or_active(unit: &str) -> bool {
    for sub in ["is-active", "is-enabled"] {
        if let Ok((0, _)) =
            run_cmd_timeout("/usr/bin/systemctl", &[sub, "--quiet", unit], Duration::from_secs(2))
        {
            return true;
        }
    }
    false
}

fn detect_conflict_service() -> Option<&'static str> {
    for unit in [
        "tlp.service",
        "auto-cpufreq.service",
        "tuned.service",
        "tuned-ppd.service",
    ] {
        if systemctl_unit_enabled_or_active(unit) {
            return Some(unit);
        }
    }
    None
}

pub fn policy_status_json() -> String {
    let sys_policy = load_system_policy(Path::new(POWER_POLICY_CONFIG));
    let user_auto = load_user_automations(&user_automations_path());
    let mem_sleep_raw = fs::read_to_string(MEM_SLEEP_PATH).unwrap_or_default();
    let mem_sleep_supported = supports_sleep_mode(&mem_sleep_raw, "deep");
    let mem_sleep_active = active_sleep_mode(&mem_sleep_raw).unwrap_or_default();
    let charge_limit_supported = !battery_end_threshold_paths(Path::new(SYS_POWER_SUPPLY)).is_empty();
    let conflict = detect_conflict_service();
    let service_active = matches!(
        run_cmd_timeout(
            "/usr/bin/systemctl",
            &["is-active", "--quiet", POLICY_SERVICE],
            Duration::from_secs(2),
        ),
        Ok((0, _))
    );

    json!({
        "ok": true,
        "version": 1,
        "ac_profile_switch": sys_policy.ac_profile_switch,
        "restore_charge_limit_80": sys_policy.restore_charge_limit_80,
        "prefer_deep_sleep": sys_policy.prefer_deep_sleep,
        "auto_ultra_eco_15": user_auto.auto_ultra_eco_15,
        "restore_cpu_boost_on_login": user_auto.restore_cpu_boost_on_login,
        "mem_sleep_supported": mem_sleep_supported,
        "mem_sleep_active": mem_sleep_active,
        "charge_limit_supported": charge_limit_supported,
        "conflict_service": conflict,
        "service_active": service_active,
        "helper_installed": Path::new(CHARGE_LIMIT_BIN).is_file(),
    })
    .to_string()
}

pub fn set_user_automations(args: &[String]) -> (String, i32) {
    if args.len() != 2 {
        return (
            json!({
                "ok": false,
                "version": 1,
                "error": "Use <auto_ultra_eco_15:0|1> <restore_cpu_boost:0|1>."
            })
            .to_string(),
            2,
        );
    }
    let (Ok(ultra), Ok(boost_login)) =
        (parse_bool_flag(&args[0]), parse_bool_flag(&args[1]))
    else {
        return (
            json!({
                "ok": false,
                "version": 1,
                "error": "Valores inválidos para automações."
            })
            .to_string(),
            2,
        );
    };

    let cfg = UserPowerAutomations {
        version: 1,
        auto_ultra_eco_15: ultra,
        restore_cpu_boost_on_login: boost_login,
    };
    let path = user_automations_path();
    let prev_file = fs::read(&path).ok();
    let prev_cfg = load_user_automations(&path);
    let encoded = match serde_json::to_string_pretty(&cfg) {
        Ok(s) => s + "\n",
        Err(e) => {
            return (
                json!({ "ok": false, "version": 1, "error": e.to_string() }).to_string(),
                1,
            );
        }
    };
    if let Err(err) = paths::write_atomic_private(&path, encoded.as_bytes()) {
        return (
            json!({ "ok": false, "version": 1, "error": err.to_string() }).to_string(),
            1,
        );
    }

    if boost_login != prev_cfg.restore_cpu_boost_on_login {
        let unit_action = if boost_login { "enable" } else { "disable" };
        let res = run_cmd_timeout(
            "/usr/bin/systemctl",
            &["--user", unit_action, BOOST_USER_SERVICE],
            Duration::from_secs(8),
        );
        let failed = match res {
            Ok((0, _)) => None,
            Ok((code, stderr)) => Some(if stderr.is_empty() {
                format!(
                    "systemctl --user {unit_action} {BOOST_USER_SERVICE} falhou (código {code})."
                )
            } else {
                stderr
            }),
            Err(err) => Some(err),
        };
        if let Some(err_msg) = failed {
            if let Some(bytes) = prev_file {
                let _ = paths::write_atomic_private(&path, &bytes);
            } else {
                let _ = fs::remove_file(&path);
            }
            return (
                json!({ "ok": false, "version": 1, "error": err_msg }).to_string(),
                1,
            );
        }
    }

    (policy_status_json(), 0)
}

pub fn set_system_policy_via_helper(args: &[String]) -> (String, i32) {
    if args.len() != 3 {
        return (
            json!({
                "ok": false,
                "version": 1,
                "error": "Use <ac_switch:0|1> <charge80:0|1> <deep_sleep:0|1>."
            })
            .to_string(),
            2,
        );
    }
    let (Ok(ac), Ok(c80), Ok(deep)) = (
        parse_bool_flag(&args[0]),
        parse_bool_flag(&args[1]),
        parse_bool_flag(&args[2]),
    ) else {
        return (
            json!({
                "ok": false,
                "version": 1,
                "error": "Valores inválidos para política de energia."
            })
            .to_string(),
            2,
        );
    };

    if !Path::new(CHARGE_LIMIT_BIN).is_file() {
        return (
            json!({
                "ok": false,
                "version": 1,
                "error": "Helper privilegiado não instalado."
            })
            .to_string(),
            1,
        );
    }

    let ac_s = if ac { "1" } else { "0" };
    let c80_s = if c80 { "1" } else { "0" };
    let deep_s = if deep { "1" } else { "0" };

    let outcome = if unsafe { geteuid() } == 0 {
        run_cmd_timeout(
            CHARGE_LIMIT_BIN,
            &["set-policy", ac_s, c80_s, deep_s],
            Duration::from_secs(15),
        )
    } else {
        let Some(pkexec) = paths::which("pkexec") else {
            return (
                json!({
                    "ok": false,
                    "version": 1,
                    "error": "pkexec não encontrado."
                })
                .to_string(),
                1,
            );
        };
        run_cmd_timeout(
            &pkexec.to_string_lossy(),
            &[CHARGE_LIMIT_BIN, "set-policy", ac_s, c80_s, deep_s],
            Duration::from_secs(90),
        )
    };

    match outcome {
        Ok((0, _)) => (policy_status_json(), 0),
        Ok((code, stderr)) => {
            let msg = if (code == 126 || code == 127) && stderr.is_empty() {
                "A alteração da política de energia foi cancelada ou recusada.".to_string()
            } else if !stderr.is_empty() {
                stderr
            } else {
                format!("Falha ao atualizar a política de energia (código {code}).")
            };
            (
                json!({
                    "ok": false,
                    "version": 1,
                    "error": msg
                })
                .to_string(),
                1,
            )
        }
        Err(err) => (
            json!({
                "ok": false,
                "version": 1,
                "error": err
            })
            .to_string(),
            1,
        ),
    }
}

pub fn idle_config_get_json() -> String {
    let cfg = load_idle_config(&idle_config_path());
    json!({
        "ok": true,
        "version": 1,
        "config": cfg,
    })
    .to_string()
}

pub fn idle_config_set(args: &[String]) -> (String, i32) {
    if args.len() != 6 {
        return (
            json!({
                "ok": false,
                "version": 1,
                "error": "Use <enabled:0|1> <dim_s> <dim_pct> <lock_s> <dpms_s> <suspend_bat_s>."
            })
            .to_string(),
            2,
        );
    }
    let Ok(enabled) = parse_bool_flag(&args[0]) else {
        return (
            json!({ "ok": false, "version": 1, "error": "enabled inválido." }).to_string(),
            2,
        );
    };
    let (Ok(dim_s), Ok(dim_pct), Ok(lock_s), Ok(dpms_s), Ok(suspend_s)) = (
        args[1].parse::<i64>(),
        args[2].parse::<i64>(),
        args[3].parse::<i64>(),
        args[4].parse::<i64>(),
        args[5].parse::<i64>(),
    ) else {
        return (
            json!({ "ok": false, "version": 1, "error": "Valores de inatividade inválidos." })
                .to_string(),
            2,
        );
    };

    let cfg = IdlePowerConfig {
        enabled,
        dim_seconds: clamp_idle_seconds(dim_s),
        dim_percent: dim_pct.clamp(1, 100),
        lock_seconds: clamp_idle_seconds(lock_s),
        dpms_seconds: clamp_idle_seconds(dpms_s),
        suspend_battery_seconds: clamp_idle_seconds(suspend_s),
    };
    let encoded = match serde_json::to_string_pretty(&cfg) {
        Ok(s) => s + "\n",
        Err(e) => {
            return (
                json!({ "ok": false, "version": 1, "error": e.to_string() }).to_string(),
                1,
            );
        }
    };
    if let Err(err) = paths::write_atomic_private(&idle_config_path(), encoded.as_bytes()) {
        return (
            json!({ "ok": false, "version": 1, "error": err.to_string() }).to_string(),
            1,
        );
    }
    (
        json!({
            "ok": true,
            "version": 1,
            "config": cfg,
        })
        .to_string(),
        0,
    )
}

extern "C" {
    fn geteuid() -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "lume_power_policy_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn parses_mem_sleep_modes() {
        assert!(supports_sleep_mode("[s2idle] deep", "deep"));
        assert!(!supports_sleep_mode("[s2idle]", "deep"));
        assert_eq!(active_sleep_mode("[s2idle] deep").as_deref(), Some("s2idle"));
        assert_eq!(active_sleep_mode("s2idle [deep]").as_deref(), Some("deep"));
    }

    #[test]
    fn writes_and_restores_thresholds() {
        let root = temp_dir("thresh");
        let bat = root.join("BAT0");
        fs::create_dir_all(&bat).unwrap();
        let start = bat.join("charge_control_start_threshold");
        let end = bat.join("charge_control_end_threshold");
        fs::write(&start, "0\n").unwrap();
        fs::write(&end, "100\n").unwrap();

        assert!(restore_eco_if_needed(&root, true).unwrap() == false);
        assert!(restore_eco_if_needed(&root, false).unwrap());
        assert_eq!(fs::read_to_string(&start).unwrap(), "75\n");
        assert_eq!(fs::read_to_string(&end).unwrap(), "80\n");

        write_thresholds(&root, 100).unwrap();
        assert_eq!(fs::read_to_string(&start).unwrap(), "0\n");
        assert_eq!(fs::read_to_string(&end).unwrap(), "100\n");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn default_system_policy_is_opt_in_and_does_not_touch_mem_sleep() {
        let root = temp_dir("optin");
        let policy_path = root.join("power-policy.json");
        let mem_sleep = root.join("mem_sleep");
        let supply = root.join("power_supply");
        fs::create_dir_all(&supply).unwrap();
        fs::write(&mem_sleep, "[s2idle] deep\n").unwrap();

        let policy = load_system_policy(&policy_path);
        assert!(!policy.ac_profile_switch);
        assert!(!policy.restore_charge_limit_80);
        assert!(!policy.prefer_deep_sleep);

        apply_power_source_policy(&policy, false, &mem_sleep);
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "[s2idle] deep\n");

        // Enabling deep sleep saves previous_mem_sleep and switches to deep.
        let enabled = set_policy_at(
            &policy_path,
            &mem_sleep,
            &supply,
            false,
            false,
            true,
            true,
            false,
        )
        .unwrap();
        assert!(enabled.prefer_deep_sleep);
        assert_eq!(enabled.previous_mem_sleep.as_deref(), Some("s2idle"));
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "deep");

        // Simulate kernel showing [deep] active, then disable deep sleep and verify restore.
        fs::write(&mem_sleep, "s2idle [deep]\n").unwrap();
        let disabled = set_policy_at(
            &policy_path,
            &mem_sleep,
            &supply,
            false,
            false,
            false,
            true,
            false,
        )
        .unwrap();
        assert!(!disabled.prefer_deep_sleep);
        assert_eq!(disabled.previous_mem_sleep, None);
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "s2idle");

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn disabling_deep_sleep_and_reset_do_not_overwrite_external_mem_sleep() {
        let root = temp_dir("extsleep");
        let policy_dir = root.join("etc-lume-shell");
        let policy_path = policy_dir.join("power-policy.json");
        let mem_sleep = root.join("mem_sleep");
        let supply = root.join("power_supply");
        fs::create_dir_all(&supply).unwrap();
        fs::write(&mem_sleep, "[s2idle] deep\n").unwrap();

        set_policy_at(&policy_path, &mem_sleep, &supply, false, false, true, true, false).unwrap();
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "deep");

        // External tool switched active sleep mode back to s2idle.
        fs::write(&mem_sleep, "[s2idle] deep\n").unwrap();
        set_policy_at(&policy_path, &mem_sleep, &supply, false, false, false, true, false).unwrap();
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "[s2idle] deep\n");

        // Re-enable deep sleep and simulate uninstall reset after external change away from deep.
        set_policy_at(&policy_path, &mem_sleep, &supply, false, false, true, true, false).unwrap();
        fs::write(&mem_sleep, "[s2idle] deep\n").unwrap();
        reset_policy_at(&policy_path, &mem_sleep).unwrap();
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "[s2idle] deep\n");
        assert!(!policy_path.exists());
        assert!(!policy_dir.exists());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn set_policy_rolls_back_config_and_mem_sleep_when_systemd_fails() {
        let root = temp_dir("rollback");
        let policy_path = root.join("power-policy.json");
        let mem_sleep = root.join("mem_sleep");
        let supply = root.join("power_supply");
        fs::create_dir_all(&supply).unwrap();
        fs::write(&mem_sleep, "[s2idle] deep\n").unwrap();

        let err = set_policy_with(
            &policy_path,
            &mem_sleep,
            &supply,
            true,
            true,
            true,
            true,
            true,
            &|_| Err("mock systemd failure".to_string()),
        )
        .unwrap_err();
        assert!(err.contains("mock systemd failure"));
        assert!(!policy_path.exists());
        assert_eq!(fs::read_to_string(&mem_sleep).unwrap(), "s2idle");

        // Now verify rollback restores a previously saved valid policy instead of deleting it.
        set_policy_at(&policy_path, &mem_sleep, &supply, true, false, false, true, false).unwrap();
        let err2 = set_policy_with(
            &policy_path,
            &mem_sleep,
            &supply,
            true,
            true,
            true,
            true,
            true,
            &|_| Err("mock restart failure".to_string()),
        )
        .unwrap_err();
        assert!(err2.contains("mock restart failure"));
        let restored = load_system_policy(&policy_path);
        assert!(restored.ac_profile_switch);
        assert!(!restored.restore_charge_limit_80);
        assert!(!restored.prefer_deep_sleep);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn run_cmd_timeout_terminates_hung_process() {
        let start = Instant::now();
        let err = run_cmd_timeout("/bin/sh", &["-c", "sleep 5"], Duration::from_millis(120))
            .unwrap_err();
        assert!(err.contains("excedeu o tempo limite"));
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}

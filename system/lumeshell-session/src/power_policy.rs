use crate::netlink::{KernelUeventSocket, UeventSubsystem};
use crate::sysfs::{LinuxSysfs, SystemState};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const SYS_POWER_SUPPLY: &str = "/sys/class/power_supply";
const MEM_SLEEP_PATH: &str = "/sys/power/mem_sleep";
const POWER_PROFILE_BIN: &str = "/usr/lib/lumeshell/lumeshell-power-profile";

fn battery_end_threshold_paths(power_supply_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(power_supply_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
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
    paths.sort();
    paths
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

fn set_power_source_policy(ac_power: bool) {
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

    if let Ok(supported) = fs::read_to_string(MEM_SLEEP_PATH) {
        if supports_sleep_mode(&supported, "deep") {
            if let Err(err) = fs::write(MEM_SLEEP_PATH, "deep") {
                eprintln!("lumeshell-battery-charge-limit: could not select deep sleep: {err}");
            }
        }
    }
}

fn watch_power_source() -> Result<(), String> {
    let sys = LinuxSysfs;
    let sock = KernelUeventSocket::open().map_err(|e| e.to_string())?;
    let supply_dir = Path::new(SYS_POWER_SUPPLY);

    let mut previous = sys.is_on_ac();
    set_power_source_policy(previous);
    if !previous {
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
            set_power_source_policy(current);
            if !current {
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

pub fn run_charge_limit_cli(args: &[String]) -> ExitCode {
    if args.len() != 1 || !matches!(args[0].as_str(), "80" | "100" | "restore" | "watch") {
        eprintln!("usage: lumeshell-battery-charge-limit 80|100|restore|watch");
        return ExitCode::from(2);
    }

    let supply_dir = Path::new(SYS_POWER_SUPPLY);
    let sys = LinuxSysfs;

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

extern "C" {
    fn geteuid() -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_supply(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lumeshell_bat_{label}_{nanos}"));
        fs::create_dir_all(dir.join("BAT0")).unwrap();
        fs::write(dir.join("BAT0/charge_control_start_threshold"), "75\n").unwrap();
        fs::write(dir.join("BAT0/charge_control_end_threshold"), "80\n").unwrap();
        dir
    }

    #[test]
    fn writes_and_restores_thresholds() {
        let dir = temp_supply("thresh");
        write_thresholds(&dir, 100).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("BAT0/charge_control_end_threshold")).unwrap(),
            "100\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("BAT0/charge_control_start_threshold")).unwrap(),
            "0\n"
        );

        assert!(!restore_eco_if_needed(&dir, true).unwrap());
        assert!(restore_eco_if_needed(&dir, false).unwrap());
        assert_eq!(
            fs::read_to_string(dir.join("BAT0/charge_control_end_threshold")).unwrap(),
            "80\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("BAT0/charge_control_start_threshold")).unwrap(),
            "75\n"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn parses_mem_sleep_modes() {
        assert!(supports_sleep_mode("s2idle [deep]", "deep"));
        assert!(supports_sleep_mode("[s2idle] deep", "deep"));
        assert!(!supports_sleep_mode("[s2idle]", "deep"));
    }
}

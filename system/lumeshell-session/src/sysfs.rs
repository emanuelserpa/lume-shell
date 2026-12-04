use std::env;
use std::fs;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

const POWER_SUPPLY_DIR: &str = "/sys/class/power_supply";
const DRM_DIR: &str = "/sys/class/drm";
const ACPI_LID_DIR: &str = "/proc/acpi/button/lid";
const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

pub trait SystemState: Send + Sync {
    fn is_on_ac(&self) -> bool;
    fn is_lid_closed(&self) -> bool;
    fn has_external_drm(&self) -> bool;
}

pub struct LinuxSysfs;

impl SystemState for LinuxSysfs {
    fn is_on_ac(&self) -> bool {
        let Ok(entries) = fs::read_dir(POWER_SUPPLY_DIR) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let kind = fs::read_to_string(path.join("type")).unwrap_or_default();
            let online = fs::read_to_string(path.join("online")).unwrap_or_default();
            if parse_power_supply_ac(&kind, &online) {
                return true;
            }
        }
        false
    }

    fn is_lid_closed(&self) -> bool {
        let Ok(entries) = fs::read_dir(ACPI_LID_DIR) else {
            return false;
        };
        for entry in entries.flatten() {
            let state_path = entry.path().join("state");
            if let Ok(content) = fs::read_to_string(state_path) {
                if parse_lid_closed(&content) {
                    return true;
                }
            }
        }
        false
    }

    fn has_external_drm(&self) -> bool {
        let Ok(entries) = fs::read_dir(DRM_DIR) else {
            return false;
        };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(connector) = parse_drm_card_connector(&name) else {
                continue;
            };
            if is_internal_connector(connector) {
                continue;
            }
            let status_path = Path::new(DRM_DIR).join(&name).join("status");
            if let Ok(status) = fs::read_to_string(status_path) {
                if status.trim() == "connected" {
                    return true;
                }
            }
        }
        false
    }
}

pub fn runtime_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_RUNTIME_DIR") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg);
        }
    }
    let uid = unsafe { getuid() };
    PathBuf::from(format!("/run/user/{uid}"))
}

pub fn lock_ready_path() -> PathBuf {
    runtime_dir().join("lume-shell-lock.ready")
}

pub fn mark_lock_ready() {
    let _ = fs::write(lock_ready_path(), b"1\n");
}

pub fn clear_lock_ready() {
    let _ = fs::remove_file(lock_ready_path());
}

pub fn is_lume_lock_ready() -> bool {
    is_lume_lock_held() && lock_ready_path().exists()
}

pub fn is_lume_lock_held() -> bool {
    let lock_path = runtime_dir().join("lume-shell-lock.lock");
    let Ok(file) = fs::File::open(lock_path) else {
        return false;
    };
    let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if rc == 0 {
        // Lock was free (unlocked cleanly when `file` drops).
        false
    } else {
        let err = std::io::Error::last_os_error();
        err.kind() == std::io::ErrorKind::WouldBlock
    }
}

pub fn parse_power_supply_ac(kind: &str, online: &str) -> bool {
    kind.trim() == "Mains" && online.trim() == "1"
}

pub fn parse_lid_closed(content: &str) -> bool {
    match content.split_once(':') {
        Some((_, value)) => value.trim() == "closed",
        None => content.trim() == "closed",
    }
}

pub fn is_internal_connector(connector: &str) -> bool {
    connector.starts_with("eDP-")
        || connector.starts_with("LVDS-")
        || connector.starts_with("DSI-")
}

pub fn parse_drm_card_connector(dir_name: &str) -> Option<&str> {
    let (card, connector) = dir_name.split_once('-')?;
    if card.starts_with("card") && card.len() > 4 {
        Some(connector)
    } else {
        None
    }
}

extern "C" {
    fn getuid() -> u32;
    fn flock(fd: i32, operation: i32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac_detection_requires_mains_and_online_one() {
        assert!(parse_power_supply_ac("Mains\n", "1\n"));
        assert!(!parse_power_supply_ac("Mains\n", "0\n"));
        assert!(!parse_power_supply_ac("Battery\n", "1\n"));
        assert!(!parse_power_supply_ac("", ""));
    }

    #[test]
    fn lid_state_parses_acpi_format() {
        assert!(parse_lid_closed("state:      closed\n"));
        assert!(!parse_lid_closed("state:      open\n"));
        assert!(parse_lid_closed("closed"));
        assert!(!parse_lid_closed(""));
    }

    #[test]
    fn drm_connector_filters_internal_panels() {
        assert_eq!(parse_drm_card_connector("card1-HDMI-A-1"), Some("HDMI-A-1"));
        assert_eq!(parse_drm_card_connector("card0-DP-2"), Some("DP-2"));
        assert_eq!(parse_drm_card_connector("card1"), None);
        assert_eq!(parse_drm_card_connector("renderD128"), None);

        assert!(is_internal_connector("eDP-1"));
        assert!(is_internal_connector("LVDS-1"));
        assert!(is_internal_connector("DSI-1"));
        assert!(!is_internal_connector("DP-1"));
        assert!(!is_internal_connector("HDMI-A-1"));
    }
}

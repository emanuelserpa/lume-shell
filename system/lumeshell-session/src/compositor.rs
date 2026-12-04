use crate::sysfs::{is_lume_lock_held, runtime_dir};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub const INTERNAL_MONITOR: &str = "eDP-1";

pub trait Actions: Send + Sync {
    fn query_monitors(&self) -> Vec<String>;
    fn set_animations(&self, enabled: bool);
    fn set_monitor_disabled(&self, output: &str, disabled: bool);
    fn set_monitor_position(&self, output: &str, position: &str);
    fn dpms(&self, on: bool);
    fn pause_media_and_lock(&self);
    fn lock_and_wait_for_sleep(&self);
    fn suspend(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopKind {
    Hyprland,
    Labwc,
    Mango,
    Other,
}

pub fn detect_desktop(desktop_env: &str, labwc_pid: &str) -> DesktopKind {
    if !labwc_pid.trim().is_empty() {
        return DesktopKind::Labwc;
    }
    let lower = desktop_env.to_ascii_lowercase();
    if lower.contains("labwc") {
        DesktopKind::Labwc
    } else if lower.contains("mango") {
        DesktopKind::Mango
    } else if lower.contains("hyprland") {
        DesktopKind::Hyprland
    } else {
        DesktopKind::Other
    }
}

pub struct CompositorClient;

impl CompositorClient {
    fn desktop_kind() -> DesktopKind {
        let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let labwc_pid = env::var("LABWC_PID").unwrap_or_default();
        detect_desktop(&desktop, &labwc_pid)
    }

    fn hypr_socket_path() -> Option<PathBuf> {
        let base = runtime_dir().join("hypr");
        if let Ok(sig) = env::var("HYPRLAND_INSTANCE_SIGNATURE") {
            let direct = base.join(sig).join(".socket.sock");
            if direct.exists() {
                return Some(direct);
            }
        }
        let entries = fs::read_dir(&base).ok()?;
        let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let sock = entry.path().join(".socket.sock");
            if let Ok(meta) = fs::metadata(&sock) {
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                candidates.push((modified, sock));
            }
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0));
        candidates.into_iter().next().map(|(_, path)| path)
    }

    fn send_hypr(command: &str) -> Result<String, std::io::Error> {
        let Some(path) = Self::hypr_socket_path() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Hyprland socket not found",
            ));
        };
        let mut stream = UnixStream::connect(path)?;
        stream.write_all(command.as_bytes())?;
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        Ok(response)
    }

    fn wlroots_dpms(on: bool) {
        let flag = if on { "--on" } else { "--off" };
        let ok_wlopm = Command::new("wlopm")
            .args([flag, "*"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok_wlopm {
            return;
        }
        let randr_flag = if on { "--on" } else { "--off" };
        let _ = Command::new("wlr-randr")
            .args(["--output", INTERNAL_MONITOR, randr_flag])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn lume_shell_bin() -> PathBuf {
        if let Ok(custom) = env::var("LUME_SHELL_BIN") {
            if !custom.is_empty() {
                return PathBuf::from(custom);
            }
        }
        PathBuf::from("/usr/bin/lume-shell")
    }
}

impl Actions for CompositorClient {
    fn query_monitors(&self) -> Vec<String> {
        match Self::desktop_kind() {
            DesktopKind::Hyprland | DesktopKind::Other if Self::hypr_socket_path().is_some() => {
                match Self::send_hypr("monitors") {
                    Ok(out) => parse_monitor_names(&out),
                    Err(_) => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    fn set_animations(&self, enabled: bool) {
        if Self::hypr_socket_path().is_none() {
            return;
        }
        let val = if enabled { "true" } else { "false" };
        let cmd = format!("eval hl.config({{animations={{enabled={val}}}}})");
        if let Err(err) = Self::send_hypr(&cmd) {
            eprintln!("lumeshell-session: failed animations={val}: {err}");
        }
    }

    fn set_monitor_disabled(&self, output: &str, disabled: bool) {
        if Self::hypr_socket_path().is_some() {
            let val = if disabled { "true" } else { "false" };
            let cmd = format!("eval hl.monitor({{output=\"{output}\", disabled={val}}})");
            if let Err(err) = Self::send_hypr(&cmd) {
                eprintln!("lumeshell-session: failed monitor {output} disabled={val}: {err}");
            }
        } else {
            let flag = if disabled { "--off" } else { "--on" };
            let _ = Command::new("wlr-randr")
                .args(["--output", output, flag])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    fn set_monitor_position(&self, output: &str, position: &str) {
        if Self::hypr_socket_path().is_none() {
            return;
        }
        let cmd = format!("eval hl.monitor({{output=\"{output}\", position=\"{position}\"}})");
        if let Err(err) = Self::send_hypr(&cmd) {
            eprintln!("lumeshell-session: failed monitor {output} pos {position}: {err}");
        }
    }

    fn dpms(&self, on: bool) {
        if Self::hypr_socket_path().is_some() {
            let action = if on { "on" } else { "off" };
            let cmd = format!("dispatch hl.dsp.dpms({{action=\"{action}\"}})");
            if let Err(err) = Self::send_hypr(&cmd) {
                eprintln!("lumeshell-session: dpms {action} error: {err}");
            }
        } else {
            Self::wlroots_dpms(on);
        }
    }

    fn pause_media_and_lock(&self) {
        let _ = Command::new("playerctl")
            .args(["-a", "pause"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        if is_lume_lock_held() {
            return;
        }

        let bin = Self::lume_shell_bin();
        if let Err(err) = Command::new(bin)
            .arg("lock")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            eprintln!("lumeshell-session: failed to launch lume-shell lock: {err}");
        }
    }

    fn lock_and_wait_for_sleep(&self) {
        let already_locked = is_lume_lock_held();
        self.pause_media_and_lock();
        if already_locked {
            return;
        }

        let deadline = Instant::now() + Duration::from_millis(1600);
        while Instant::now() < deadline {
            if is_lume_lock_held() {
                // Give Quickshell lock surface a short frame window to commit ext_session_lock_v1.
                thread::sleep(Duration::from_millis(250));
                return;
            }
            thread::sleep(Duration::from_millis(30));
        }
    }

    fn suspend(&self) {
        match Command::new("/usr/bin/systemctl")
            .arg("suspend")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
        {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("lumeshell-session: systemctl suspend exited {status}"),
            Err(err) => eprintln!("lumeshell-session: systemctl suspend failed: {err}"),
        }
    }
}

pub fn parse_monitor_names(monitors_output: &str) -> Vec<String> {
    monitors_output
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("Monitor ")?;
            rest.split_whitespace().next().map(str::to_owned)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hypr_monitors_output() {
        let sample = "\
Monitor eDP-1 (ID 0):
\t1920x1080@60.04900 at 0x0
Monitor DP-1 (ID 1):
\t2560x1440@75.00000 at 1920x0
";
        assert_eq!(
            parse_monitor_names(sample),
            vec!["eDP-1".to_string(), "DP-1".to_string()]
        );
    }

    #[test]
    fn detects_desktop_kind_cleanly() {
        assert_eq!(detect_desktop("Hyprland", ""), DesktopKind::Hyprland);
        assert_eq!(detect_desktop("labwc:wlroots", ""), DesktopKind::Labwc);
        assert_eq!(detect_desktop("Hyprland", "4321"), DesktopKind::Labwc);
        assert_eq!(detect_desktop("mango", ""), DesktopKind::Mango);
    }
}

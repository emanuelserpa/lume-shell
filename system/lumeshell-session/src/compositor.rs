use crate::sysfs::{is_lume_lock_held, is_lume_lock_ready, runtime_dir};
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
        if is_lume_lock_ready() {
            return;
        }
        self.pause_media_and_lock();

        // Wait until WlSessionLock.secure signals that the lock surface is active
        // on the compositor, staying inside systemd-logind's 5s sleep delay budget.
        let deadline = Instant::now() + Duration::from_millis(4300);
        while Instant::now() < deadline {
            if is_lume_lock_ready() {
                thread::sleep(Duration::from_millis(80));
                return;
            }
            thread::sleep(Duration::from_millis(25));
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

pub fn is_valid_hypr_workspace(value: &str) -> bool {
    if value.is_empty() || value.len() > 72 {
        return false;
    }
    if let Some(rest) = value.strip_prefix("special:") {
        return !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    }
    if value == "special" {
        return true;
    }
    if let Some(rest) = value.strip_prefix("name:") {
        return !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    }
    if let Some(first) = value.chars().next() {
        if first.is_ascii_digit() && value.bytes().all(|b| b.is_ascii_digit()) {
            return value != "0";
        }
        if matches!(first, 'e' | 'r' | 'm' | '+' | '-') {
            let rest = value.trim_start_matches(['e', 'r', 'm']);
            if let Some(num) = rest.strip_prefix('+').or_else(|| rest.strip_prefix('-')) {
                if !num.is_empty() && num != "0" && num.bytes().all(|b| b.is_ascii_digit()) {
                    return true;
                }
            }
        }
        if first.is_ascii_alphabetic() {
            return value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'));
        }
    }
    false
}

pub fn is_valid_hypr_address(value: &str) -> bool {
    let hex = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    !hex.is_empty() && hex.len() <= 32 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn dispatch_hypr_or_fallback(lua_cmd: &str, fallback_cmd: &str) -> Result<(), String> {
    let lua_full = format!("dispatch {lua_cmd}");
    if let Ok(resp) = CompositorClient::send_hypr(&lua_full) {
        if resp.trim() == "ok" {
            return Ok(());
        }
    }
    let fb_full = format!("dispatch {fallback_cmd}");
    CompositorClient::send_hypr(&fb_full)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn dispatch_compositor(args: &[String]) -> Result<Option<String>, String> {
    let Some(action) = args.first().map(String::as_str) else {
        return Err("Usage: lumeshell-session dispatch <workspace|window|close-window|submap|dpms> [args...]".to_string());
    };
    let desktop = CompositorClient::desktop_kind();

    match desktop {
        DesktopKind::Mango => match action {
            "workspace" => {
                let target = args.get(1).map(String::as_str).unwrap_or("1");
                if target.len() != 1 || !matches!(target.as_bytes()[0], b'1'..=b'9') {
                    return Err(format!(
                        "mango: only numeric tags 1-9 are supported (got '{target}')"
                    ));
                }
                let cmd_arg = match args.get(2).map(String::as_str).filter(|s| !s.is_empty()) {
                    Some(out) => {
                        if !out
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
                        {
                            return Err("mango: invalid output name".to_string());
                        }
                        format!("viewcrossmon,{target},{out}")
                    }
                    None => format!("view,{target}"),
                };
                Command::new("mmsg")
                    .args(["dispatch", &cmd_arg])
                    .status()
                    .map_err(|e| e.to_string())?;
                Ok(None)
            }
            "dpms" => {
                let state = args.get(1).map(String::as_str).unwrap_or("on");
                if state != "on" && state != "off" {
                    return Err("mango: dpms expects on or off".to_string());
                }
                CompositorClient::wlroots_dpms(state == "on");
                Ok(None)
            }
            other => Err(format!("Unknown action: {other}")),
        },
        DesktopKind::Labwc => match action {
            "workspace" => {
                let mut target = args.get(1).map(String::as_str).unwrap_or("1");
                let num: u32 = target
                    .parse()
                    .map_err(|_| format!("labwc: only numeric desktops supported (got '{target}')"))?;
                if !(1..=10).contains(&num) {
                    return Err(format!("labwc: only numeric desktops supported (got '{target}')"));
                }
                if target == "10" {
                    target = "0";
                }
                Command::new("wtype")
                    .args(["-M", "logo", "-k", target])
                    .status()
                    .map_err(|e| e.to_string())?;
                Ok(None)
            }
            "dpms" => {
                let state = args.get(1).map(String::as_str).unwrap_or("on");
                if state != "on" && state != "off" {
                    return Err("labwc: dpms expects on or off".to_string());
                }
                CompositorClient::wlroots_dpms(state == "on");
                Ok(None)
            }
            "window" => Err("labwc: direct window focus unsupported".to_string()),
            other => Err(format!("Unknown action: {other}")),
        },
        DesktopKind::Hyprland | DesktopKind::Other => {
            if CompositorClient::hypr_socket_path().is_none() {
                return Err("No supported compositor detected or command failed.".to_string());
            }
            match action {
                "submap" => {
                    let resp = CompositorClient::send_hypr("submap").map_err(|e| e.to_string())?;
                    Ok(Some(resp))
                }
                "workspace" => {
                    let target = args.get(1).map(String::as_str).unwrap_or("1");
                    if !is_valid_hypr_workspace(target) {
                        return Err(format!("hyprland: invalid workspace target '{target}'"));
                    }
                    let lua = format!("hl.dsp.focus({{ workspace = \"{target}\" }})");
                    let fb = format!("workspace {target}");
                    dispatch_hypr_or_fallback(&lua, &fb)?;
                    Ok(None)
                }
                "window" => {
                    let addr = args.get(1).map(String::as_str).unwrap_or("");
                    let ws = args.get(2).map(String::as_str).unwrap_or("");
                    if !is_valid_hypr_address(addr) {
                        return Err(format!("hyprland: invalid window address '{addr}'"));
                    }
                    if !ws.is_empty() && !is_valid_hypr_workspace(ws) {
                        return Err(format!("hyprland: invalid workspace '{ws}'"));
                    }
                    if !ws.is_empty() && ws != "special" && !ws.starts_with("special:") {
                        let lua = format!(
                            "(function() hl.dispatch(hl.dsp.focus({{ workspace = \"{ws}\" }})); return hl.dsp.focus({{ window = \"address:{addr}\" }}) end)()"
                        );
                        if let Ok(resp) = CompositorClient::send_hypr(&format!("dispatch {lua}")) {
                            if resp.trim() == "ok" {
                                return Ok(None);
                            }
                        }
                        let _ = CompositorClient::send_hypr(&format!("dispatch workspace {ws}"));
                    } else {
                        let lua = format!("hl.dsp.focus({{ window = \"address:{addr}\" }})");
                        if let Ok(resp) = CompositorClient::send_hypr(&format!("dispatch {lua}")) {
                            if resp.trim() == "ok" {
                                return Ok(None);
                            }
                        }
                    }
                    CompositorClient::send_hypr(&format!("dispatch focuswindow address:{addr}"))
                        .map_err(|e| e.to_string())?;
                    Ok(None)
                }
                "close-window" => {
                    let addr = args.get(1).map(String::as_str).unwrap_or("");
                    if !is_valid_hypr_address(addr) {
                        return Err(format!("hyprland: invalid window address '{addr}'"));
                    }
                    CompositorClient::send_hypr(&format!("dispatch killwindow address:{addr}"))
                        .map_err(|e| e.to_string())?;
                    Ok(None)
                }
                "dpms" => {
                    let state = args.get(1).map(String::as_str).unwrap_or("on");
                    if state != "on" && state != "off" {
                        return Err("hyprland: dpms expects on or off".to_string());
                    }
                    let lua = format!("hl.dsp.dpms({{ action = \"{state}\" }})");
                    let fb = format!("dpms {state}");
                    dispatch_hypr_or_fallback(&lua, &fb)?;
                    Ok(None)
                }
                other => Err(format!("Unknown action: {other}")),
            }
        }
    }
}

pub fn run_session_action(action: Option<&str>) -> Result<(), String> {
    let Some(act) = action else {
        return Err("Usage: session-action.sh <lock|suspend|logout|reboot|poweroff>".to_string());
    };
    let desktop = CompositorClient::desktop_kind();
    match act {
        "lock" => {
            let bin = CompositorClient::lume_shell_bin();
            if bin.exists() {
                Command::new(bin)
                    .arg("lock")
                    .status()
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            Command::new("loginctl")
                .arg("lock-session")
                .status()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        "suspend" => {
            Command::new("/usr/bin/systemctl")
                .arg("suspend")
                .status()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        "logout" => match desktop {
            DesktopKind::Labwc => {
                Command::new("labwc")
                    .arg("--exit")
                    .status()
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            DesktopKind::Mango => {
                Command::new("mmsg")
                    .args(["dispatch", "quit"])
                    .status()
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            DesktopKind::Hyprland if CompositorClient::hypr_socket_path().is_some() => {
                CompositorClient::send_hypr("dispatch exit").map_err(|e| e.to_string())?;
                Ok(())
            }
            _ => Err("Compositor sem ação de saída configurada.".to_string()),
        },
        "reboot" => {
            Command::new("/usr/bin/systemctl")
                .arg("reboot")
                .status()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        "poweroff" | "shutdown" => {
            Command::new("/usr/bin/systemctl")
                .arg("poweroff")
                .status()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        other => Err(format!(
            "Unknown session action: {other}\nValid actions: lock, suspend, logout, reboot, poweroff"
        )),
    }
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

    #[test]
    fn validates_hypr_workspace_and_address_selectors() {
        assert!(is_valid_hypr_workspace("1"));
        assert!(is_valid_hypr_workspace("e+1"));
        assert!(is_valid_hypr_workspace("special:scratch"));
        assert!(is_valid_hypr_workspace("name:work"));
        assert!(!is_valid_hypr_workspace("0"));
        assert!(!is_valid_hypr_workspace("1;rm -rf"));

        assert!(is_valid_hypr_address("0x55a12bc"));
        assert!(is_valid_hypr_address("55a12bc"));
        assert!(!is_valid_hypr_address("bad-addr!"));
    }
}

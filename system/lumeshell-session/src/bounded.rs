use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::raw::c_int;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const TERMINATE_GRACE: Duration = Duration::from_millis(250);
const KILL_DRAIN: Duration = Duration::from_millis(250);

const F_GETFL: c_int = 3;
const F_SETFL: c_int = 4;
const O_NONBLOCK: c_int = 0o4000;
const POLLIN: i16 = 0x001;
const SIGTERM: c_int = 15;
const SIGKILL: c_int = 9;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

extern "C" {
    fn setpgid(pid: c_int, pgid: c_int) -> c_int;
    fn killpg(pgrp: c_int, sig: c_int) -> c_int;
    fn kill(pid: c_int, sig: c_int) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
}

fn set_nonblocking(fd: c_int) {
    unsafe {
        let flags = fcntl(fd, F_GETFL, 0);
        if flags >= 0 {
            fcntl(fd, F_SETFL, flags | O_NONBLOCK);
        }
    }
}

/// Signals either the child's isolated process group or the direct PID.
/// Returns false when signalling is refused due to privilege boundary (`EPERM`).
fn send_managed_signal(pid: i32, use_process_group: bool, sig: c_int) -> bool {
    if pid <= 0 {
        return true;
    }
    let rc = unsafe {
        if use_process_group {
            killpg(pid, sig)
        } else {
            kill(pid, sig)
        }
    };
    if rc == 0 {
        return true;
    }
    !matches!(io::Error::last_os_error().raw_os_error(), Some(code) if code == libc::EPERM)
}

fn format_timeout_seconds(timeout_ms: u64) -> String {
    let secs = timeout_ms as f64 / 1000.0;
    if (secs - secs.round()).abs() < 1e-9 {
        format!("{}", secs.round() as u64)
    } else {
        let s = format!("{secs:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[derive(Debug)]
pub struct BoundedOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub failure: Option<String>,
    pub exit_code: i32,
    pub timed_out: bool,
    pub output_exceeded: bool,
}

impl BoundedOutput {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_string()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).trim().to_string()
    }
}

#[allow(clippy::too_many_arguments)]
fn drain_pipe<R: Read>(
    pipe_opt: &mut Option<R>,
    buf: &mut Vec<u8>,
    chunk: &mut [u8],
    name: &str,
    pid: i32,
    use_process_group: bool,
    failure: &mut Option<String>,
    output_exceeded: &mut bool,
    terminate_at: &mut Option<Instant>,
) {
    loop {
        let read_res = match pipe_opt.as_mut() {
            Some(p) => p.read(chunk),
            None => break,
        };
        match read_res {
            Ok(0) => {
                *pipe_opt = None;
                break;
            }
            Ok(n) => {
                if failure.is_none() {
                    let remaining = MAX_OUTPUT_BYTES.saturating_sub(buf.len());
                    if n > remaining {
                        if remaining > 0 {
                            buf.extend_from_slice(&chunk[..remaining]);
                        }
                        *output_exceeded = true;
                        *failure = Some(format!(
                            "command {name} exceeded the 64 KiB output limit\n"
                        ));
                        *terminate_at = Some(Instant::now() + TERMINATE_GRACE);
                        if !send_managed_signal(pid, use_process_group, SIGTERM) {
                            *terminate_at = Some(Instant::now());
                        }
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                *pipe_opt = None;
                break;
            }
        }
    }
}

fn capture_bounded(mut child: Child, timeout_ms: u64, use_process_group: bool) -> BoundedOutput {
    let pid = child.id() as i32;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    if let Some(ref s) = stdout_pipe {
        set_nonblocking(s.as_raw_fd());
    }
    if let Some(ref s) = stderr_pipe {
        set_nonblocking(s.as_raw_fd());
    }

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    let mut exit_status = None;
    let timeout_clamped = timeout_ms.max(1);
    let deadline = Instant::now() + Duration::from_millis(timeout_clamped);
    let mut terminate_at: Option<Instant> = None;
    let mut kill_drain_at: Option<Instant> = None;
    let mut failure: Option<String> = None;
    let mut timed_out = false;
    let mut output_exceeded = false;
    let mut chunk = [0u8; 8192];

    loop {
        let now = Instant::now();
        if failure.is_none() && now >= deadline {
            timed_out = true;
            failure = Some(format!(
                "command exceeded its {} s time limit\n",
                format_timeout_seconds(timeout_clamped)
            ));
            if send_managed_signal(pid, use_process_group, SIGTERM) {
                terminate_at = Some(now + TERMINATE_GRACE);
            } else {
                // Privileged child (e.g. SUID pkexec) cannot be signalled by us; detach pipes immediately.
                drop(stdout_pipe.take());
                drop(stderr_pipe.take());
                break;
            }
        } else if terminate_at.is_some_and(|t| now >= t) {
            if !send_managed_signal(pid, use_process_group, SIGKILL) {
                drop(stdout_pipe.take());
                drop(stderr_pipe.take());
                break;
            }
            terminate_at = None;
            kill_drain_at = Some(now + KILL_DRAIN);
        }

        if kill_drain_at.is_some_and(|k| now >= k) {
            drop(stdout_pipe.take());
            drop(stderr_pipe.take());
            break;
        }

        if exit_status.is_none() {
            if let Ok(Some(status)) = child.try_wait() {
                exit_status = Some(status);
            }
        }

        if stdout_pipe.is_none() && stderr_pipe.is_none() && exit_status.is_some() {
            break;
        }

        let mut poll_fds: Vec<PollFd> = Vec::with_capacity(2);
        let stdout_idx = stdout_pipe.as_ref().map(|p| {
            poll_fds.push(PollFd {
                fd: p.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            });
            poll_fds.len() - 1
        });
        let stderr_idx = stderr_pipe.as_ref().map(|p| {
            poll_fds.push(PollFd {
                fd: p.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            });
            poll_fds.len() - 1
        });

        let mut wait_dur = Duration::from_millis(25);
        if failure.is_none() {
            wait_dur = wait_dur.min(deadline.saturating_duration_since(now));
        } else if let Some(t) = terminate_at {
            wait_dur = wait_dur.min(t.saturating_duration_since(now));
        } else if let Some(k) = kill_drain_at {
            wait_dur = wait_dur.min(k.saturating_duration_since(now));
        }

        if !poll_fds.is_empty() {
            let wait_ms = wait_dur.as_millis().min(i32::MAX as u128) as c_int;
            unsafe {
                poll(poll_fds.as_mut_ptr(), poll_fds.len(), wait_ms);
            }

            if let Some(idx) = stdout_idx {
                if poll_fds[idx].revents != 0 {
                    drain_pipe(
                        &mut stdout_pipe,
                        &mut stdout_buf,
                        &mut chunk,
                        "stdout",
                        pid,
                        use_process_group,
                        &mut failure,
                        &mut output_exceeded,
                        &mut terminate_at,
                    );
                }
            }
            if let Some(idx) = stderr_idx {
                if poll_fds[idx].revents != 0 {
                    drain_pipe(
                        &mut stderr_pipe,
                        &mut stderr_buf,
                        &mut chunk,
                        "stderr",
                        pid,
                        use_process_group,
                        &mut failure,
                        &mut output_exceeded,
                        &mut terminate_at,
                    );
                }
            }
        } else {
            std::thread::sleep(wait_dur);
        }
    }

    if exit_status.is_none() {
        let can_kill = send_managed_signal(pid, use_process_group, SIGKILL);
        if can_kill {
            let drain_end = Instant::now() + KILL_DRAIN;
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exit_status = Some(status);
                        break;
                    }
                    Ok(None) if Instant::now() < drain_end => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    _ => break,
                }
            }
        } else {
            let _ = child.try_wait().map(|opt| {
                if let Some(st) = opt {
                    exit_status = Some(st);
                }
            });
        }
    } else if failure.is_some() {
        // Ensure any remaining process-group descendants are cleaned up when parent exited earlier.
        let _ = send_managed_signal(pid, use_process_group, SIGKILL);
    }

    let exit_code = if timed_out {
        124
    } else if output_exceeded {
        125
    } else if let Some(status) = exit_status {
        if let Some(code) = status.code() {
            code
        } else if let Some(sig) = status.signal() {
            (128 + sig).min(255)
        } else {
            1
        }
    } else {
        1
    };

    BoundedOutput {
        stdout: stdout_buf,
        stderr: stderr_buf,
        failure,
        exit_code,
        timed_out,
        output_exceeded,
    }
}

pub fn run_command_bounded(
    program: &str,
    args: &[&str],
    timeout: Duration,
    use_process_group: bool,
) -> Result<BoundedOutput, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if use_process_group {
        unsafe {
            cmd.pre_exec(|| {
                if setpgid(0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    let child = cmd
        .spawn()
        .map_err(|err| format!("Falha ao executar {program}: {err}"))?;
    let timeout_ms = timeout.as_millis().clamp(1, u64::MAX as u128) as u64;
    Ok(capture_bounded(child, timeout_ms, use_process_group))
}

pub fn exec_bounded(args: &[String]) -> i32 {
    if args.len() < 2 {
        let _ = io::stderr().write_all(b"bounded-command: expected TIMEOUT_MS and COMMAND\n");
        return 2;
    }
    let Ok(raw_timeout) = args[0].parse::<u64>() else {
        let _ = io::stderr().write_all(b"bounded-command: invalid timeout\n");
        return 2;
    };
    let timeout_ms = raw_timeout.max(1);
    let command = &args[1..];
    if command.is_empty() || command[0].is_empty() {
        let _ = io::stderr().write_all(b"bounded-command: empty command\n");
        return 2;
    }

    let arg_refs: Vec<&str> = command[1..].iter().map(String::as_str).collect();
    let result = match run_command_bounded(
        &command[0],
        &arg_refs,
        Duration::from_millis(timeout_ms),
        true,
    ) {
        Ok(res) => res,
        Err(msg) => {
            let _ = writeln!(io::stderr(), "{msg}");
            return 127;
        }
    };

    if let Some(msg) = result.failure {
        let _ = io::stderr().write_all(msg.as_bytes());
        return result.exit_code;
    }

    if !result.stdout.is_empty() {
        let _ = io::stdout().write_all(&result.stdout);
        let _ = io::stdout().flush();
    }
    if !result.stderr.is_empty() {
        let _ = io::stderr().write_all(&result.stderr);
        let _ = io::stderr().flush();
    }
    result.exit_code
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn spawn_sh(script: &str) -> Child {
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(|| {
                let _ = setpgid(0, 0);
                Ok(())
            });
        }
        cmd.spawn().expect("spawn sh")
    }

    #[test]
    fn passes_through_stdout_and_stderr() {
        let res = capture_bounded(spawn_sh("printf 'ola\\n'; printf 'aviso\\n' >&2"), 2000, true);
        assert_eq!(res.exit_code, 0);
        assert_eq!(res.stdout, b"ola\n");
        assert_eq!(res.stderr, b"aviso\n");
        assert!(res.failure.is_none());
    }

    #[test]
    fn preserves_nonzero_exit_status_and_stderr() {
        let res = run_command_bounded("sh", &["-c", "printf 'boom\\n' >&2; exit 42"], Duration::from_secs(2), true)
            .unwrap();
        assert_eq!(res.exit_code, 42);
        assert!(!res.timed_out);
        assert!(!res.output_exceeded);
        assert!(res.failure.is_none());
        assert_eq!(res.stderr_text(), "boom");
    }

    #[test]
    fn kills_process_after_deadline() {
        let started = Instant::now();
        let res = capture_bounded(spawn_sh("sleep 20"), 150, true);
        assert_eq!(res.exit_code, 124);
        assert!(res.timed_out);
        assert!(res.failure.as_deref().unwrap_or("").contains("time limit"));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    fn is_process_alive_non_zombie(pid: c_int) -> bool {
        if unsafe { kill(pid, 0) } != 0 {
            return false;
        }
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some(rparen) = stat.rfind(')') else {
            return false;
        };
        let state = stat[rparen + 1..].trim_start().chars().next();
        !matches!(state, Some('Z' | 'X'))
    }

    #[test]
    fn kills_process_group_descendant_retaining_pipe_and_cleans_up() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let pid_file = std::env::temp_dir().join(format!(
            "lume_bounded_descendant_{}_{}",
            std::process::id(),
            nanos
        ));
        let script = format!("sleep 30 & pid=$!; printf '%s\\n' \"$pid\" > \"{}\"; wait", pid_file.display());
        let started = Instant::now();
        let res = run_command_bounded("sh", &["-c", &script], Duration::from_millis(180), true)
            .unwrap();
        assert_eq!(res.exit_code, 124);
        assert!(res.timed_out);
        assert!(started.elapsed() < Duration::from_secs(2));

        let raw = fs::read_to_string(&pid_file).expect("descendant pid written");
        let child_pid = raw.trim().parse::<c_int>().expect("valid descendant pid");
        let reap_deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < reap_deadline && is_process_alive_non_zombie(child_pid) {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(
            !is_process_alive_non_zombie(child_pid),
            "descendant process {child_pid} survived timeout cleanup"
        );
        let _ = fs::remove_file(&pid_file);
    }

    #[test]
    fn stops_command_exceeding_64kib_output_budget_on_stdout_and_stderr() {
        let res_out = capture_bounded(
            spawn_sh("head -c 200000 /dev/zero | tr '\\0' 'x'"),
            2000,
            true,
        );
        assert_eq!(res_out.exit_code, 125);
        assert!(res_out.output_exceeded);
        assert!(res_out.stdout.len() <= MAX_OUTPUT_BYTES);
        assert!(res_out.failure.as_deref().unwrap_or("").contains("output limit"));

        let res_err = capture_bounded(
            spawn_sh("head -c 200000 /dev/zero | tr '\\0' 'e' >&2"),
            2000,
            true,
        );
        assert_eq!(res_err.exit_code, 125);
        assert!(res_err.output_exceeded);
        assert!(res_err.stderr.len() <= MAX_OUTPUT_BYTES);
        assert!(res_err.failure.as_deref().unwrap_or("").contains("stderr exceeded"));
    }

    #[test]
    fn invalid_args_and_missing_binary_return_expected_codes() {
        assert_eq!(exec_bounded(&["100".to_string()]), 2);
        assert_eq!(
            exec_bounded(&["bad".to_string(), "true".to_string()]),
            2
        );
        assert_eq!(
            exec_bounded(&["500".to_string(), "/nonexistent-bin-xyz".to_string()]),
            127
        );
        assert!(run_command_bounded("/nonexistent-bin-xyz", &[], Duration::from_secs(1), true).is_err());
    }
}

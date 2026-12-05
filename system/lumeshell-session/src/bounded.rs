use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::raw::c_int;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const TERMINATE_GRACE: Duration = Duration::from_millis(500);
const KILL_DRAIN: Duration = Duration::from_millis(1000);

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

fn send_pg_signal(pid: i32, sig: c_int) {
    if pid > 0 {
        unsafe {
            let _ = killpg(pid, sig);
        }
    }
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

struct CaptureResult {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    failure: Option<String>,
    exit_code: i32,
}

fn drain_pipe<R: Read>(
    pipe_opt: &mut Option<R>,
    buf: &mut Vec<u8>,
    chunk: &mut [u8],
    name: &str,
    pid: i32,
    failure: &mut Option<String>,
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
                        *failure = Some(format!(
                            "command {name} exceeded the 64 KiB output limit\n"
                        ));
                        *terminate_at = Some(Instant::now() + TERMINATE_GRACE);
                        send_pg_signal(pid, SIGTERM);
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

fn capture_bounded(mut child: Child, timeout_ms: u64) -> CaptureResult {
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
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1));
    let mut terminate_at: Option<Instant> = None;
    let mut kill_drain_at: Option<Instant> = None;
    let mut failure: Option<String> = None;
    let mut chunk = [0u8; 8192];

    loop {
        let now = Instant::now();
        if failure.is_none() && now >= deadline {
            failure = Some(format!(
                "command exceeded its {} s time limit\n",
                format_timeout_seconds(timeout_ms.max(1))
            ));
            terminate_at = Some(now + TERMINATE_GRACE);
            send_pg_signal(pid, SIGTERM);
        } else if terminate_at.is_some_and(|t| now >= t) {
            send_pg_signal(pid, SIGKILL);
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

        let mut wait_dur = Duration::from_millis(50);
        if failure.is_none() {
            wait_dur = wait_dur.min(deadline.saturating_duration_since(now));
        } else if let Some(t) = terminate_at {
            wait_dur = wait_dur.min(t.saturating_duration_since(now));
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
                        &mut failure,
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
                        &mut failure,
                        &mut terminate_at,
                    );
                }
            }
        } else {
            std::thread::sleep(wait_dur);
        }
    }

    if exit_status.is_none() {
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
                _ => {
                    send_pg_signal(pid, SIGKILL);
                    exit_status = child.wait().ok();
                    break;
                }
            }
        }
    }

    let exit_code = if let Some(ref msg) = failure {
        if msg.contains("time limit") {
            124
        } else {
            125
        }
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

    CaptureResult {
        stdout: stdout_buf,
        stderr: stderr_buf,
        failure,
        exit_code,
    }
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

    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    unsafe {
        cmd.pre_exec(|| {
            if setpgid(0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(io::stderr(), "{err}");
            return 127;
        }
    };

    let result = capture_bounded(child, timeout_ms);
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
        let res = capture_bounded(spawn_sh("printf 'ola\\n'; printf 'aviso\\n' >&2"), 2000);
        assert_eq!(res.exit_code, 0);
        assert_eq!(res.stdout, b"ola\n");
        assert_eq!(res.stderr, b"aviso\n");
        assert!(res.failure.is_none());
    }

    #[test]
    fn kills_process_after_deadline() {
        let started = Instant::now();
        let res = capture_bounded(spawn_sh("sleep 20"), 150);
        assert_eq!(res.exit_code, 124);
        assert!(res.failure.as_deref().unwrap_or("").contains("time limit"));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stops_command_exceeding_64kib_output_budget() {
        let res = capture_bounded(
            spawn_sh("head -c 200000 /dev/zero | tr '\\0' 'x'"),
            2000,
        );
        assert_eq!(res.exit_code, 125);
        assert!(res.stdout.len() <= MAX_OUTPUT_BYTES);
        assert!(res.failure.as_deref().unwrap_or("").contains("output limit"));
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
    }
}

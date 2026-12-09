//! Persistent Wayland clipboard daemon and capture callback.

use crate::clipboard_store::{
    clipboard_capture_paused, ensure_dirs, get_snapshot, image_extension_for_mime, init_db,
    record_item, save_blob, sha256_hex, ClipboardPaths, MAX_BLOB_BYTES, MAX_TEXT_BYTES,
};
use crate::paths;
use std::env;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const IMAGE_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/bmp",
    "image/svg+xml",
];

const TEXT_MIMES: &[&str] = &[
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "text/uri-list",
    "text/html",
];

const LIST_RETRY_ATTEMPTS: usize = 3;
const PASTE_RETRY_ATTEMPTS: usize = 3;
const PASTE_RETRY_DELAY: Duration = Duration::from_millis(200);
const CAPTURE_ROUNDS: usize = 3;
const IMAGE_PASTE_TIMEOUT: Duration = Duration::from_secs(3);
const TEXT_PASTE_TIMEOUT: Duration = Duration::from_secs(2);

static DAEMON_RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn handle_stop_signal(_sig: libc::c_int) {
    DAEMON_RUNNING.store(false, Ordering::SeqCst);
}

fn run_capture_cmd(args: &[&str], timeout: Duration) -> Option<(i32, Vec<u8>)> {
    let mut child = Command::new("wl-paste")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let mut stdout_pipe = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break None,
        }
    };

    let bytes = reader.join().unwrap_or_default();
    status.map(|st| (st.code().unwrap_or(1), bytes))
}

fn paste_once(mime: &str, timeout: Duration) -> Vec<u8> {
    match run_capture_cmd(&["--type", mime, "--no-newline"], timeout) {
        Some((0, bytes)) => bytes,
        _ => Vec::new(),
    }
}

fn paste_with_retry(mime: &str, timeout: Duration) -> Vec<u8> {
    for _ in 0..PASTE_RETRY_ATTEMPTS {
        let data = paste_once(mime, timeout);
        if !data.is_empty() {
            return data;
        }
        thread::sleep(PASTE_RETRY_DELAY);
    }
    Vec::new()
}

fn list_types_with_retry() -> Vec<String> {
    for _ in 0..LIST_RETRY_ATTEMPTS {
        if let Some((0, raw)) = run_capture_cmd(&["--list-types"], Duration::from_secs(2)) {
            let text = String::from_utf8_lossy(&raw);
            let types: Vec<String> = text
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
            if !types.is_empty() {
                return types;
            }
        }
        thread::sleep(PASTE_RETRY_DELAY);
    }
    Vec::new()
}

fn capture_bytes(
    mime: &str,
    timeout: Duration,
    initial_types: &[String],
) -> (Vec<u8>, Vec<String>) {
    let mut types = initial_types.to_vec();
    for round in 0..CAPTURE_ROUNDS {
        if round > 0 {
            types = list_types_with_retry();
        }
        if !types.iter().any(|t| t == mime) {
            continue;
        }
        let data = paste_with_retry(mime, timeout);
        if !data.is_empty() {
            return (data, types);
        }
    }
    (Vec::new(), types)
}

pub fn drain_watch_stdin() {
    let mut stdin = io::stdin().lock();
    let mut buf = [0u8; 65536];
    while let Ok(n) = stdin.read(&mut buf) {
        if n == 0 {
            break;
        }
    }
}

pub fn capture_clipboard(cfg: &ClipboardPaths) {
    if clipboard_capture_paused(cfg) {
        return;
    }
    if paths::which("wl-paste").is_none() {
        return;
    }

    let available_types = list_types_with_retry();
    if available_types.is_empty() {
        return;
    }

    if let Some(&matched_image) = IMAGE_MIMES
        .iter()
        .find(|m| available_types.iter().any(|t| t == **m))
    {
        let (raw_bytes, updated_types) =
            capture_bytes(matched_image, IMAGE_PASTE_TIMEOUT, &available_types);
        if raw_bytes.is_empty() {
            return;
        }
        if raw_bytes.len() > MAX_BLOB_BYTES {
            eprintln!(
                "lume-shell-clipboard: ignoring image exceeding size limit ({} bytes)",
                raw_bytes.len()
            );
            return;
        }
        let ext = image_extension_for_mime(matched_image);
        let Ok((blob_path, content_hash)) = save_blob(cfg, &raw_bytes, ext) else {
            return;
        };
        let label = matched_image
            .rsplit('/')
            .next()
            .unwrap_or("IMAGE")
            .to_ascii_uppercase()
            .replace("+XML", "");
        let preview = format!("Imagem {label}");
        let full_text = format!("[Imagem {label}]");
        let _ = record_item(
            cfg,
            "image",
            Some(matched_image),
            &updated_types,
            &preview,
            &full_text,
            1,
            0,
            Some(&blob_path),
            &content_hash,
        );
        return;
    }

    if let Some(&matched_text) = TEXT_MIMES
        .iter()
        .find(|m| available_types.iter().any(|t| t == **m))
    {
        let (raw_bytes, updated_types) =
            capture_bytes(matched_text, TEXT_PASTE_TIMEOUT, &available_types);
        if raw_bytes.is_empty() {
            return;
        }
        if raw_bytes.len() > MAX_TEXT_BYTES {
            eprintln!(
                "lume-shell-clipboard: ignoring text exceeding size limit ({} bytes)",
                raw_bytes.len()
            );
            return;
        }
        let clean_text = String::from_utf8_lossy(&raw_bytes)
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        if clean_text.trim().is_empty() {
            return;
        }
        let collapsed: String = clean_text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let preview = if collapsed.chars().count() > 80 {
            let mut s: String = collapsed.chars().take(77).collect();
            s.push('…');
            s
        } else {
            collapsed
        };
        let line_count = (clean_text.lines().count().max(1)) as i64;
        let char_count = clean_text.chars().count() as i64;
        let content_hash = sha256_hex(clean_text.as_bytes());
        let _ = record_item(
            cfg,
            "text",
            Some(matched_text),
            &updated_types,
            &preview,
            &clean_text,
            line_count,
            char_count,
            None,
            &content_hash,
        );
    }
}

pub fn run_daemon(cfg: &ClipboardPaths) -> ExitCode {
    if paths::which("wl-paste").is_none() {
        eprintln!("lume-shell-clipboard: error: wl-paste is not available on PATH");
        return ExitCode::FAILURE;
    }

    if let Err(err) = ensure_dirs(cfg) {
        eprintln!("lume-shell-clipboard: failed to prepare directories: {err}");
        return ExitCode::FAILURE;
    }

    let lock_path = cfg.base_dir.join("daemon.lock");
    let lock_file = match paths::open_exclusive_lock(&lock_path) {
        Ok(f) => f,
        Err(err) => {
            eprintln!("lume-shell-clipboard: failed to open daemon lock: {err}");
            return ExitCode::FAILURE;
        }
    };
    let locked = unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if locked != 0 {
        eprintln!("lume-shell-clipboard: daemon already running");
        return ExitCode::SUCCESS;
    }

    if let Err(err) = init_db(cfg) {
        eprintln!("lume-shell-clipboard: failed to initialize db: {err}");
        return ExitCode::FAILURE;
    }

    capture_clipboard(cfg);

    DAEMON_RUNNING.store(true, Ordering::SeqCst);
    unsafe {
        libc::signal(
            libc::SIGTERM,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGINT,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGHUP,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
    }

    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("lumeshell-session"));
    let exe_str = exe.to_string_lossy().into_owned();

    let mut child: Option<Child> = None;
    while DAEMON_RUNNING.load(Ordering::SeqCst) {
        match Command::new("wl-paste")
            .args(["--watch", &exe_str, "clipboard-capture"])
            .spawn()
        {
            Ok(mut proc_child) => {
                while DAEMON_RUNNING.load(Ordering::SeqCst) {
                    match proc_child.try_wait() {
                        Ok(Some(_)) | Err(_) => break,
                        Ok(None) => thread::sleep(Duration::from_millis(200)),
                    }
                }
                if !DAEMON_RUNNING.load(Ordering::SeqCst) {
                    child = Some(proc_child);
                    break;
                }
            }
            Err(_) => {
                if !DAEMON_RUNNING.load(Ordering::SeqCst) {
                    break;
                }
            }
        }
        thread::sleep(Duration::from_secs(1));
    }

    if let Some(mut c) = child {
        if matches!(c.try_wait(), Ok(None)) {
            unsafe {
                libc::kill(c.id() as libc::pid_t, libc::SIGTERM);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if !matches!(c.try_wait(), Ok(None)) {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            if matches!(c.try_wait(), Ok(None)) {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    drop(lock_file);
    ExitCode::SUCCESS
}

pub fn status_json(cfg: &ClipboardPaths) -> String {
    let recent = get_snapshot(cfg, 5).unwrap_or_default();
    serde_json::to_string_pretty(&serde_json::json!({
        "count": recent.len(),
        "recent": recent,
    }))
    .unwrap_or_else(|_| r#"{"count":0,"recent":[]}"#.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn write_fake_wl_paste(dir: &Path, list_types: &str, payload: &[u8]) {
        let bin = dir.join("wl-paste");
        let payload_file = dir.join("payload.bin");
        fs::write(&payload_file, payload).unwrap();
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--list-types\" ]; then\n\
               printf '%s\\n' '{list_types}'\n\
               exit 0\n\
             fi\n\
             cat '{}'\n",
            payload_file.display()
        );
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn paused_capture_does_not_create_db() {
        let root = std::env::temp_dir().join(format!(
            "lume_clip_daemon_paused_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let cfg = ClipboardPaths::from_roots(
            &root.join("data"),
            &root.join("state"),
            &root.join("cache"),
        );
        fs::create_dir_all(&cfg.state_dir).unwrap();
        fs::write(&cfg.capture_settings_file, r#"{"paused":true}"#).unwrap();

        capture_clipboard(&cfg);
        assert!(!cfg.db_path.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn captures_with_mocked_wl_paste_path() {
        let root = std::env::temp_dir().join(format!(
            "lume_clip_daemon_mock_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let bin_dir = root.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        write_fake_wl_paste(&bin_dir, "text/plain;charset=utf-8", b"hello from rust\r\nline 2");

        let old_path = env::var_os("PATH");
        env::set_var("PATH", format!("{}:/usr/bin:/bin", bin_dir.display()));
        let cfg = ClipboardPaths::from_roots(
            &root.join("data"),
            &root.join("state"),
            &root.join("cache"),
        );
        capture_clipboard(&cfg);
        if let Some(prev) = old_path {
            env::set_var("PATH", prev);
        }

        let snap = get_snapshot(&cfg, 10).unwrap();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].full_text, "hello from rust\nline 2");
        assert_eq!(snap[0].line_count, 2);
        let _ = fs::remove_dir_all(root);
    }
}

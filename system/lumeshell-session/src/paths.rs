//! Canonical XDG directories, private file creation, and legacy migration helpers.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_NAME: &str = "lume-shell";
pub const LEGACY_APP_NAMES: &[&str] = &["quickshell", "lumeshell"];

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        return home_dir();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(raw)
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn env_dir(var: &str, default_rel: &str) -> PathBuf {
    match env::var(var) {
        Ok(val) if !val.trim().is_empty() => expand_tilde(val.trim()),
        _ => home_dir().join(default_rel),
    }
}

pub fn config_home() -> PathBuf {
    env_dir("XDG_CONFIG_HOME", ".config")
}

pub fn config_dir() -> PathBuf {
    config_home().join(APP_NAME)
}

pub fn state_dir() -> PathBuf {
    env_dir("XDG_STATE_HOME", ".local/state").join(APP_NAME)
}

pub fn data_dir() -> PathBuf {
    env_dir("XDG_DATA_HOME", ".local/share").join(APP_NAME)
}

pub fn env_or_xdg_data_applications() -> PathBuf {
    env_dir("XDG_DATA_HOME", ".local/share").join("applications")
}

pub fn cache_home() -> PathBuf {
    env_dir("XDG_CACHE_HOME", ".cache")
}

pub fn cache_dir() -> PathBuf {
    cache_home().join(APP_NAME)
}

pub fn legacy_siblings(target: &Path) -> Vec<PathBuf> {
    let comps: Vec<Component<'_>> = target.components().collect();
    let Some(pos) = comps
        .iter()
        .rposition(|c| matches!(c, Component::Normal(s) if *s == APP_NAME))
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for legacy in LEGACY_APP_NAMES {
        if *legacy == APP_NAME {
            continue;
        }
        let mut p = PathBuf::new();
        for (i, comp) in comps.iter().enumerate() {
            if i == pos {
                p.push(legacy);
            } else {
                p.push(comp.as_os_str());
            }
        }
        out.push(p);
    }
    out
}

pub fn ensure_mode(path: &Path, expected_mode: u32) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing to chmod symlink",
        ));
    }
    let current = meta.permissions().mode() & 0o777;
    if current != expected_mode {
        fs::set_permissions(path, fs::Permissions::from_mode(expected_mode))?;
    }
    Ok(())
}

pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    if is_symlink(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("directory must not be a symlink: {}", path.display()),
        ));
    }
    fs::create_dir_all(path)?;
    ensure_mode(path, 0o700)
}

pub fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_symlink() {
            let link_target = fs::read_link(&from)?;
            std::os::unix::fs::symlink(link_target, &to)?;
        } else if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

pub fn unique_temp_path(dir: &Path, prefix: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    dir.join(format!(".{prefix}.{}.{}.{nanos}", std::process::id(), seq))
}

pub fn write_atomic_private(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let Some(parent) = target.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "target path has no parent",
        ));
    };
    ensure_private_dir(parent)?;
    if is_symlink(target) {
        fs::remove_file(target)?;
    }
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmp");
    let tmp = unique_temp_path(parent, name);
    let write_res = (|| -> io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    ensure_mode(target, 0o600)?;
    Ok(())
}

fn move_file_atomic(src: &Path, target: &Path) -> bool {
    if let Some(parent) = target.parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if fs::rename(src, target).is_ok() {
        return true;
    }
    let Some(parent) = target.parent() else {
        return false;
    };
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("migrate");
    let tmp = unique_temp_path(parent, name);
    if fs::copy(src, &tmp).is_ok() && fs::rename(&tmp, target).is_ok() {
        let _ = fs::remove_file(src);
        return true;
    }
    let _ = fs::remove_file(&tmp);
    false
}

pub fn migrate_file(target: &Path) {
    let _ = migrate_file_with_compat(target, false);
}

/// Migrate `target` from any legacy sibling (`quickshell` / `lumeshell`) and
/// optionally maintain a compatibility symlink at the first legacy path.
/// Returns `(migrated, compat_symlink_path)`.
pub fn migrate_file_with_compat(
    target: &Path,
    compat_symlink: bool,
) -> (bool, Option<PathBuf>) {
    let mut migrated = false;
    if !target.exists() && !is_symlink(target) {
        for src in legacy_siblings(target) {
            if src == target || is_symlink(&src) || !src.is_file() {
                continue;
            }
            if move_file_atomic(&src, target) {
                migrated = true;
                break;
            }
        }
    }
    let mut created_symlink = None;
    if compat_symlink && target.exists() {
        if let Some(legacy_primary) = legacy_siblings(target).into_iter().next() {
            if !legacy_primary.exists() && !is_symlink(&legacy_primary) {
                if let Some(parent) = legacy_primary.parent() {
                    if fs::create_dir_all(parent).is_ok()
                        && std::os::unix::fs::symlink(target, &legacy_primary).is_ok()
                    {
                        created_symlink = Some(legacy_primary);
                    }
                }
            } else if is_symlink(&legacy_primary) {
                created_symlink = Some(legacy_primary);
            }
        }
    }
    (migrated, created_symlink)
}

pub fn migrate_dir_tracked(target: &Path) -> bool {
    if target.exists() || is_symlink(target) {
        return false;
    }
    for src in legacy_siblings(target) {
        if src == target || is_symlink(&src) || !src.is_dir() {
            continue;
        }
        let Some(parent) = target.parent() else {
            continue;
        };
        if fs::create_dir_all(parent).is_err() {
            continue;
        }
        if fs::rename(&src, target).is_ok() {
            return true;
        }
        let staging_root = unique_temp_path(parent, "migrate-dir");
        let staged = staging_root.join(target.file_name().unwrap_or_default());
        if copy_dir_recursive(&src, &staged).is_ok() && fs::rename(&staged, target).is_ok() {
            let _ = fs::remove_dir_all(&src);
            let _ = fs::remove_dir_all(&staging_root);
            return true;
        }
        let _ = fs::remove_dir_all(&staging_root);
    }
    false
}

pub fn migrate_dir(target: &Path) {
    let _ = migrate_dir_tracked(target);
}

pub fn which(bin_name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(bin_name);
        if let Ok(meta) = fs::metadata(&candidate) {
            if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn path_to_file_uri(path: &Path) -> String {
    let bytes = path.to_string_lossy();
    let mut uri = String::from("file://");
    for &b in bytes.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
        if unreserved {
            uri.push(b as char);
        } else {
            uri.push('%');
            let hi = (b >> 4) & 0xf;
            let lo = b & 0xf;
            uri.push(char::from_digit(hi as u32, 16).unwrap().to_ascii_uppercase());
            uri.push(char::from_digit(lo as u32, 16).unwrap().to_ascii_uppercase());
        }
    }
    uri
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

pub fn open_exclusive_lock(path: &Path) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
}

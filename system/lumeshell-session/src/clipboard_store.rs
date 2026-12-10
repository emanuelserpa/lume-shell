//! Persistent SQLite + blob storage and thumbnail cache for the native clipboard.

use crate::paths;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Cursor, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const THUMB_MAX_SIDE: u32 = 640;
pub const MAX_UNPINNED_ITEMS: usize = 500;
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_BLOB_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_BLOBS_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
const MAX_THUMB_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_SIDE: u32 = 16_384;
const MAX_IMAGE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

fn bounded_image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    limits
}

fn validate_blob_file(path: &Path) -> io::Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing symlink in clipboard blobs",
        ));
    }
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "clipboard blob is not a regular file",
        ));
    }
    if meta.len() > MAX_BLOB_BYTES as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "clipboard image exceeds maximum size limit",
        ));
    }
    Ok(meta.len())
}

fn valid_cached_thumb(thumb: &Path, src_modified: Option<std::time::SystemTime>) -> bool {
    let Ok(tm) = fs::symlink_metadata(thumb) else {
        return false;
    };
    if tm.file_type().is_symlink() || !tm.is_file() {
        return false;
    }
    let len = tm.len();
    if len == 0 || len > MAX_THUMB_BYTES {
        return false;
    }
    if let (Ok(tt), Some(st)) = (tm.modified(), src_modified) {
        if tt < st {
            return false;
        }
    }
    let Ok(reader) = ImageReader::open(thumb) else {
        return false;
    };
    let Ok(mut reader) = reader.with_guessed_format() else {
        return false;
    };
    if reader.format() != Some(ImageFormat::Jpeg) {
        return false;
    }
    reader.limits(bounded_image_limits());
    let Ok((w, h)) = reader.into_dimensions() else {
        return false;
    };
    if w == 0 || h == 0 || w > THUMB_MAX_SIDE || h > THUMB_MAX_SIDE {
        return false;
    }
    let _ = paths::ensure_mode(thumb, 0o600);
    true
}

#[derive(Clone, Debug)]
pub struct ClipboardPaths {
    pub base_dir: PathBuf,
    pub db_path: PathBuf,
    pub blobs_dir: PathBuf,
    pub state_dir: PathBuf,
    pub capture_settings_file: PathBuf,
    pub cache_dir: PathBuf,
    pub cache_index_file: PathBuf,
    pub change_file: PathBuf,
    pub thumbs_dir: PathBuf,
    pub max_blobs_total_bytes: u64,
}

impl ClipboardPaths {
    pub fn default_xdg() -> Self {
        let data = paths::data_dir();
        let state = paths::state_dir();
        let cache = paths::cache_dir();
        Self::from_roots(&data, &state, &cache)
    }

    pub fn from_roots(data_dir: &Path, state_dir: &Path, cache_dir: &Path) -> Self {
        let base_dir = data_dir.join("clipboard");
        Self {
            db_path: base_dir.join("clipboard.db"),
            blobs_dir: base_dir.join("blobs"),
            base_dir,
            capture_settings_file: state_dir.join("clipboard-capture.json"),
            state_dir: state_dir.to_path_buf(),
            cache_index_file: cache_dir.join("clipboard-index.json"),
            change_file: cache_dir.join("clipboard-change"),
            thumbs_dir: cache_dir.join("clipboard-thumbs"),
            cache_dir: cache_dir.to_path_buf(),
            max_blobs_total_bytes: MAX_BLOBS_TOTAL_BYTES,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotItem {
    pub id: String,
    pub signature: String,
    pub preview: String,
    pub full_text: String,
    pub line_count: i64,
    pub char_count: i64,
    pub subtitle: String,
    pub icon: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub mime: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThumbResult {
    pub id: String,
    pub thumbnail: String,
}

pub fn image_extension_for_mime(mime: &str) -> &'static str {
    match mime {
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/webp" => ".webp",
        "image/gif" => ".gif",
        "image/bmp" => ".bmp",
        "image/svg+xml" => ".svg",
        _ => ".png",
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push(char::from_digit((byte >> 4) as u32, 16).unwrap());
        hex.push(char::from_digit((byte & 0xf) as u32, 16).unwrap());
    }
    hex
}

pub fn ensure_dirs(cfg: &ClipboardPaths) -> io::Result<()> {
    paths::migrate_dir(&cfg.base_dir);
    paths::ensure_private_dir(&cfg.base_dir)?;
    paths::ensure_private_dir(&cfg.blobs_dir)?;
    Ok(())
}

pub fn ensure_cache_dirs(cfg: &ClipboardPaths) -> io::Result<()> {
    if paths::is_symlink(&cfg.cache_dir) || paths::is_symlink(&cfg.thumbs_dir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "clipboard cache directories must not be symlinks",
        ));
    }
    paths::migrate_dir(&cfg.thumbs_dir);
    paths::migrate_file(&cfg.cache_index_file);
    paths::migrate_file(&cfg.change_file);

    paths::ensure_private_dir(&cfg.cache_dir)?;
    paths::ensure_private_dir(&cfg.thumbs_dir)?;

    for private_file in [&cfg.cache_index_file, &cfg.change_file] {
        if paths::is_symlink(private_file) {
            let _ = fs::remove_file(private_file);
        } else if private_file.is_file() {
            // Avoid redundant chmod calls on clipboard-change so FileView watchers do not loop.
            let _ = paths::ensure_mode(private_file, 0o600);
        }
    }
    Ok(())
}

pub fn write_private_cache_file(cfg: &ClipboardPaths, path: &Path, contents: &str) -> io::Result<()> {
    ensure_cache_dirs(cfg)?;
    if path.parent() != Some(cfg.cache_dir.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "cache file must be directly inside the private cache directory",
        ));
    }
    paths::write_atomic_private(path, contents.as_bytes())
}

pub fn get_db(cfg: &ClipboardPaths) -> Result<Connection, String> {
    ensure_dirs(cfg).map_err(|e| format!("failed to prepare clipboard directory: {e}"))?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&cfg.db_path, flags)
        .map_err(|e| format!("failed to open clipboard.db: {e}"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| format!("failed to configure busy_timeout: {e}"))?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
        .map_err(|e| format!("failed to configure clipboard SQLite pragmas: {e}"))?;
    Ok(conn)
}

pub fn init_db(cfg: &ClipboardPaths) -> Result<(), String> {
    let conn = get_db(cfg)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS clipboard_items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            created_at INTEGER NOT NULL,
            content_hash TEXT NOT NULL,
            primary_mime TEXT,
            mime_types TEXT NOT NULL,
            text_preview TEXT,
            full_text TEXT,
            line_count INTEGER DEFAULT 0,
            char_count INTEGER DEFAULT 0,
            item_type TEXT NOT NULL,
            blob_path TEXT,
            pinned INTEGER DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_clipboard_created ON clipboard_items(created_at DESC);
        CREATE INDEX IF NOT EXISTS idx_clipboard_hash ON clipboard_items(content_hash);",
    )
    .map_err(|e| format!("failed to initialize clipboard schema: {e}"))?;
    drop(conn);
    let _ = paths::ensure_mode(&cfg.db_path, 0o600);

    if ensure_cache_dirs(cfg).is_ok() && !cfg.change_file.exists() {
        let _ = write_private_cache_file(cfg, &cfg.change_file, "0");
    }
    Ok(())
}

pub fn notify_change(cfg: &ClipboardPaths) {
    let ts = paths::now_nanos().to_string();
    let _ = write_private_cache_file(cfg, &cfg.change_file, &ts);
}

pub fn clipboard_capture_paused(cfg: &ClipboardPaths) -> bool {
    paths::migrate_file(&cfg.capture_settings_file);
    match fs::read_to_string(&cfg.capture_settings_file) {
        Ok(raw) => match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => map
                .get("paused")
                .map(|v| match v {
                    Value::Bool(b) => *b,
                    Value::Null => false,
                    Value::Number(n) => n.as_i64().unwrap_or(1) != 0,
                    Value::String(s) => !s.is_empty(),
                    Value::Array(a) => !a.is_empty(),
                    Value::Object(o) => !o.is_empty(),
                })
                .unwrap_or(true),
            _ => true,
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

pub fn set_clipboard_capture_paused(cfg: &ClipboardPaths, paused: bool) -> bool {
    paths::migrate_file(&cfg.capture_settings_file);
    if paths::ensure_private_dir(&cfg.state_dir).is_err() {
        return false;
    }
    let payload = format!("{{\"paused\":{}}}\n", if paused { "true" } else { "false" });
    paths::write_atomic_private(&cfg.capture_settings_file, payload.as_bytes()).is_ok()
}

pub fn classify_text(clean_text: &str) -> &'static str {
    let trimmed = clean_text.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return "󰌷";
    }
    if trimmed.contains('{')
        || trimmed.contains("function")
        || trimmed.contains("import ")
        || trimmed.contains("def ")
        || trimmed.contains('<')
    {
        return "󰘐";
    }
    "󰅇"
}

pub fn save_blob(
    cfg: &ClipboardPaths,
    content_bytes: &[u8],
    extension: &str,
) -> Result<(String, String), String> {
    ensure_dirs(cfg).map_err(|e| format!("failed to prepare blob directory: {e}"))?;
    let content_hash = sha256_hex(content_bytes);
    let blob_name = format!("{content_hash}{extension}");
    let blob_file = cfg.blobs_dir.join(&blob_name);
    if !blob_file.exists() {
        paths::write_atomic_private(&blob_file, content_bytes)
            .map_err(|e| format!("failed to write blob file: {e}"))?;
    }
    Ok((blob_name, content_hash))
}

#[allow(clippy::too_many_arguments)]
pub fn record_item(
    cfg: &ClipboardPaths,
    item_type: &str,
    primary_mime: Option<&str>,
    mime_types_list: &[String],
    text_preview: &str,
    full_text: &str,
    line_count: i64,
    char_count: i64,
    blob_path: Option<&str>,
    content_hash: &str,
) -> Result<(i64, bool), String> {
    init_db(cfg)?;
    let mut conn = get_db(cfg)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| format!("failed to begin immediate transaction: {e}"))?;

    let top: Option<(i64, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, content_hash FROM clipboard_items ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            Some((row.get(0).map_err(|e| e.to_string())?, row.get(1).map_err(|e| e.to_string())?))
        } else {
            None
        }
    };

    if let Some((top_id, top_hash)) = top {
        if top_hash == content_hash {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok((top_id, false));
        }
    }

    let max_ts: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(created_at), 0) FROM clipboard_items",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let now_ts = paths::now_millis().max(max_ts + 1);

    let existing_id: Option<i64> = {
        let mut stmt = tx
            .prepare("SELECT id FROM clipboard_items WHERE content_hash = ?1 LIMIT 1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![content_hash]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            Some(row.get(0).map_err(|e| e.to_string())?)
        } else {
            None
        }
    };

    let item_id = if let Some(id) = existing_id {
        tx.execute(
            "UPDATE clipboard_items SET created_at = ?1 WHERE id = ?2",
            params![now_ts, id],
        )
        .map_err(|e| e.to_string())?;
        id
    } else {
        let mimes_json = serde_json::to_string(mime_types_list).unwrap_or_else(|_| "[]".to_string());
        tx.execute(
            "INSERT INTO clipboard_items (
                created_at, content_hash, primary_mime, mime_types,
                text_preview, full_text, line_count, char_count,
                item_type, blob_path, pinned
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
            params![
                now_ts,
                content_hash,
                primary_mime,
                mimes_json,
                text_preview,
                full_text,
                line_count,
                char_count,
                item_type,
                blob_path
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.last_insert_rowid()
    };

    let unpinned_count: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM clipboard_items WHERE pinned = 0",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if unpinned_count > MAX_UNPINNED_ITEMS as i64 {
        let excess = unpinned_count - MAX_UNPINNED_ITEMS as i64;
        let to_del = {
            let mut stmt = tx
                .prepare("SELECT id, blob_path FROM clipboard_items WHERE pinned = 0 ORDER BY created_at ASC LIMIT ?1")
                .map_err(|e| e.to_string())?;
            let mapped = stmt
                .query_map(params![excess], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))
                .map_err(|e| e.to_string())?;
            mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
        };
        delete_rows(cfg, &tx, &to_del)?;
    }

    if blob_path.is_some() {
        enforce_blobs_byte_cap(cfg, &tx)?;
    }

    tx.commit().map_err(|e| e.to_string())?;
    notify_change(cfg);
    Ok((item_id, true))
}

fn delete_rows(
    cfg: &ClipboardPaths,
    tx: &rusqlite::Transaction<'_>,
    rows: &[(i64, Option<String>)],
) -> Result<(), String> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut blobs_to_check = HashSet::new();
    for (id, blob) in rows {
        tx.execute("DELETE FROM clipboard_items WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        if let Some(b) = blob.as_ref().filter(|s| !s.is_empty()) {
            blobs_to_check.insert(b.clone());
        }
    }
    for blob in blobs_to_check {
        let still_referenced: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM clipboard_items WHERE blob_path = ?1)",
                params![blob],
                |r| r.get(0),
            )
            .unwrap_or(true);
        if !still_referenced {
            let _ = fs::remove_file(cfg.blobs_dir.join(blob));
        }
    }
    Ok(())
}

pub fn blobs_total_bytes(cfg: &ClipboardPaths) -> u64 {
    let Ok(entries) = fs::read_dir(&cfg.blobs_dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn enforce_blobs_byte_cap(
    cfg: &ClipboardPaths,
    tx: &rusqlite::Transaction<'_>,
) -> Result<(), String> {
    if blobs_total_bytes(cfg) <= cfg.max_blobs_total_bytes {
        return Ok(());
    }
    let candidates = {
        let mut stmt = tx
            .prepare("SELECT id, blob_path FROM clipboard_items WHERE pinned = 0 ORDER BY created_at ASC")
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))
            .map_err(|e| e.to_string())?;
        mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    for candidate in candidates {
        if blobs_total_bytes(cfg) <= cfg.max_blobs_total_bytes {
            break;
        }
        delete_rows(cfg, tx, &[candidate])?;
    }
    Ok(())
}

pub fn prune_orphan_thumbs(cfg: &ClipboardPaths) -> usize {
    let Ok(entries) = fs::read_dir(&cfg.thumbs_dir) else {
        return 0;
    };
    let thumbs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("jpg"))
        .collect();
    if thumbs.is_empty() {
        return 0;
    }

    let Ok(()) = init_db(cfg) else {
        return 0;
    };
    let Ok(conn) = get_db(cfg) else {
        return 0;
    };
    let Ok(mut stmt) = conn.prepare("SELECT DISTINCT content_hash FROM clipboard_items") else {
        return 0;
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return 0;
    };
    let live: HashSet<String> = rows.flatten().collect();

    let mut pruned = 0;
    for path in thumbs {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if !live.contains(stem) && fs::remove_file(&path).is_ok() {
            pruned += 1;
        }
    }
    pruned
}

pub fn get_snapshot(cfg: &ClipboardPaths, limit: usize) -> Result<Vec<SnapshotItem>, String> {
    init_db(cfg)?;
    let conn = get_db(cfg)?;
    let mut stmt = conn
        .prepare(
            "WITH ranked AS (
                SELECT id, content_hash, primary_mime, text_preview, full_text,
                       line_count, char_count, item_type, blob_path, created_at,
                       ROW_NUMBER() OVER (
                           PARTITION BY content_hash
                           ORDER BY created_at DESC, id DESC
                       ) AS duplicate_rank
                FROM clipboard_items
            )
            SELECT id, content_hash, primary_mime, text_preview, full_text,
                   line_count, char_count, item_type
            FROM ranked
            WHERE duplicate_rank = 1
            ORDER BY created_at DESC, id DESC
            LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(params![limit as i64], |r| {
            let id: i64 = r.get(0)?;
            let hash: String = r.get(1)?;
            let primary_mime: Option<String> = r.get(2)?;
            let text_preview: Option<String> = r.get(3)?;
            let full_text: Option<String> = r.get(4)?;
            let line_count: Option<i64> = r.get(5)?;
            let char_count: Option<i64> = r.get(6)?;
            let item_type: String = r.get(7)?;
            Ok((
                id,
                hash,
                primary_mime,
                text_preview,
                full_text,
                line_count,
                char_count,
                item_type,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut items = Vec::new();
    for row in rows {
        let (id, content_hash, primary_mime, text_preview, full_text, line_count, char_count, item_type) =
            row.map_err(|e| e.to_string())?;
        let preview = text_preview.unwrap_or_default();
        let raw_full = full_text.unwrap_or_default();
        let full_chars = raw_full.chars().count();
        let truncated_full = if full_chars > 8000 {
            let mut s: String = raw_full.chars().take(8000).collect();
            s.push_str("\n\n… [conteúdo truncado no preview]");
            s
        } else {
            raw_full.clone()
        };
        let lc = line_count.filter(|&v| v > 0).unwrap_or(1);
        let cc = char_count.unwrap_or(0);
        let mime = primary_mime.filter(|m| !m.is_empty()).unwrap_or_else(|| {
            if item_type == "image" {
                "image/png".to_string()
            } else {
                "text/plain".to_string()
            }
        });
        let (icon, subtitle) = if item_type == "image" {
            ("󰋩".to_string(), preview.clone())
        } else {
            let ic = classify_text(&raw_full).to_string();
            let sub = if lc > 1 {
                format!("{lc} linhas · {cc} chars")
            } else {
                format!("{cc} chars")
            };
            (ic, sub)
        };
        items.push(SnapshotItem {
            id: id.to_string(),
            signature: content_hash,
            preview,
            full_text: truncated_full,
            line_count: lc,
            char_count: cc,
            subtitle,
            icon,
            item_type,
            mime,
        });
    }
    Ok(items)
}

pub fn restore_image_payload(full_path: &Path, primary_mime: Option<&str>) -> io::Result<(String, Vec<u8>)> {
    validate_blob_file(full_path)?;
    let img_bytes = fs::read(full_path)?;
    if img_bytes.len() > MAX_BLOB_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "clipboard image exceeds maximum size limit",
        ));
    }
    let mime = primary_mime.filter(|s| !s.is_empty()).unwrap_or("image/png");
    if matches!(mime, "image/png" | "image/gif" | "image/svg+xml") {
        return Ok((mime.to_string(), img_bytes));
    }
    if let Ok(mut reader) = ImageReader::new(Cursor::new(&img_bytes)).with_guessed_format() {
        reader.limits(bounded_image_limits());
        match reader.decode() {
            Ok(img) => {
                let mut png_out = Vec::new();
                if img.write_to(&mut Cursor::new(&mut png_out), ImageFormat::Png).is_ok()
                    && png_out.len() <= MAX_BLOB_BYTES
                {
                    return Ok(("image/png".to_string(), png_out));
                }
            }
            Err(image::ImageError::Limits(_)) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "clipboard image exceeds safe decoding limits",
                ));
            }
            Err(_) => {}
        }
    }
    Ok((mime.to_string(), img_bytes))
}

fn spawn_wl_copy(mime: &str, payload: &[u8]) -> Result<(), String> {
    spawn_wl_copy_with_timeout("wl-copy", mime, payload, Duration::from_secs(4))
}

fn spawn_wl_copy_with_timeout(
    program: &str,
    mime: &str,
    payload: &[u8],
    timeout: Duration,
) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Detach wl-copy into a new session so its forked background owner survives exit.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let deadline = Instant::now() + timeout;
    let mut child: Child = cmd.spawn().map_err(|_| "wl-copy falhou".to_string())?;
    let writer = child.stdin.take().map(|mut stdin| {
        let data = payload.to_vec();
        std::thread::spawn(move || -> io::Result<()> {
            stdin.write_all(&data)?;
            stdin.flush()?;
            Ok(())
        })
    });

    let pgid = child.id() as libc::pid_t;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    // Terminate the entire session created by setsid() so children holding stdin exit too.
                    unsafe {
                        libc::kill(-pgid, libc::SIGKILL);
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                unsafe {
                    libc::kill(-pgid, libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let write_ok = match writer {
        Some(handle) => matches!(handle.join(), Ok(Ok(()))),
        None => false,
    };

    match status {
        Some(st) if st.success() && write_ok => Ok(()),
        _ => Err("wl-copy falhou".to_string()),
    }
}

pub fn restore_item(
    cfg: &ClipboardPaths,
    item_id_str: &str,
    signature: Option<&str>,
) -> Result<(), String> {
    init_db(cfg)?;
    let item_id: i64 = item_id_str
        .trim()
        .parse()
        .map_err(|_| "Item não encontrado".to_string())?;
    let conn = get_db(cfg)?;
    let row = {
        let mut stmt = conn
            .prepare(
                "SELECT id, content_hash, primary_mime, full_text, item_type, blob_path
                 FROM clipboard_items WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![item_id]).map_err(|e| e.to_string())?;
        let Some(r) = rows.next().map_err(|e| e.to_string())? else {
            return Err("Item não encontrado".to_string());
        };
        (
            r.get::<_, String>(1).map_err(|e| e.to_string())?,
            r.get::<_, Option<String>>(2).map_err(|e| e.to_string())?,
            r.get::<_, Option<String>>(3).map_err(|e| e.to_string())?,
            r.get::<_, String>(4).map_err(|e| e.to_string())?,
            r.get::<_, Option<String>>(5).map_err(|e| e.to_string())?,
        )
    };

    let (content_hash, primary_mime, full_text, item_type, blob_path) = row;
    if let Some(sig) = signature.filter(|s| !s.is_empty()) {
        if content_hash != sig {
            return Err("Item modificado".to_string());
        }
    }

    if item_type == "image" {
        let Some(rel_blob) = blob_path.filter(|b| !b.is_empty()) else {
            return Err("Imagem ausente".to_string());
        };
        let full_path = cfg.blobs_dir.join(rel_blob);
        if !full_path.exists() {
            return Err("Arquivo de imagem ausente".to_string());
        }
        let (mime, img_bytes) = restore_image_payload(&full_path, primary_mime.as_deref())
            .map_err(|_| "Arquivo de imagem ausente".to_string())?;
        spawn_wl_copy(&mime, &img_bytes)?;
    } else {
        let text = full_text.unwrap_or_default();
        let mime = match primary_mime.as_deref() {
            Some(m) if !m.is_empty() && m != "text/plain" && m != "UTF8_STRING" => m,
            _ => "text/plain;charset=utf-8",
        };
        spawn_wl_copy(mime, text.as_bytes())?;
    }

    let now_ts = paths::now_millis();
    conn.execute(
        "UPDATE clipboard_items SET created_at = ?1 WHERE id = ?2",
        params![now_ts, item_id],
    )
    .map_err(|e| e.to_string())?;
    notify_change(cfg);
    Ok(())
}

/// Resolve and verify an image clipboard item's blob path before launching external tools.
fn resolve_image_blob(
    cfg: &ClipboardPaths,
    item_id_str: &str,
    signature: Option<&str>,
) -> Result<PathBuf, String> {
    init_db(cfg)?;
    let item_id: i64 = item_id_str
        .trim()
        .parse()
        .map_err(|_| "Item não encontrado".to_string())?;
    let conn = get_db(cfg)?;
    let row = {
        let mut stmt = conn
            .prepare(
                "SELECT content_hash, item_type, blob_path FROM clipboard_items WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![item_id]).map_err(|e| e.to_string())?;
        let Some(r) = rows.next().map_err(|e| e.to_string())? else {
            return Err("Item não encontrado".to_string());
        };
        (
            r.get::<_, String>(0).map_err(|e| e.to_string())?,
            r.get::<_, String>(1).map_err(|e| e.to_string())?,
            r.get::<_, Option<String>>(2).map_err(|e| e.to_string())?,
        )
    };

    let (content_hash, item_type, blob_path) = row;
    if let Some(sig) = signature.filter(|s| !s.is_empty()) {
        if content_hash != sig {
            return Err("Item modificado".to_string());
        }
    }
    let Some(rel_blob) = blob_path.filter(|b| !b.is_empty()) else {
        return Err("O item não contém uma imagem".to_string());
    };
    if item_type != "image" {
        return Err("O item não contém uma imagem".to_string());
    }

    let blob_root = fs::canonicalize(&cfg.blobs_dir).map_err(|_| "Caminho de imagem inválido")?;
    let candidate = cfg.blobs_dir.join(&rel_blob);
    let image_path = fs::canonicalize(&candidate).map_err(|_| "Arquivo de imagem ausente")?;
    if !image_path.starts_with(&blob_root) {
        return Err("Caminho de imagem inválido".to_string());
    }
    if !image_path.is_file() {
        return Err("Arquivo de imagem ausente".to_string());
    }
    Ok(image_path)
}

fn spawn_detached_image_cmd(
    program: &str,
    prefix_args: &[&str],
    image_path: &Path,
    err_msg: &str,
) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(prefix_args)
        .arg(image_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn().map_err(|_| err_msg.to_string())?;
    Ok(())
}

pub fn open_image(
    cfg: &ClipboardPaths,
    item_id_str: &str,
    signature: Option<&str>,
) -> Result<(), String> {
    let image_path = resolve_image_blob(cfg, item_id_str, signature)?;
    spawn_detached_image_cmd(
        "xdg-open",
        &[],
        &image_path,
        "Não foi possível abrir o visualizador de imagens",
    )
}

/// Open a validated clipboard image blob in Swappy for non-destructive annotation/editing.
pub fn edit_image(
    cfg: &ClipboardPaths,
    item_id_str: &str,
    signature: Option<&str>,
) -> Result<(), String> {
    let image_path = resolve_image_blob(cfg, item_id_str, signature)?;
    let swappy_bin = crate::paths::which("swappy")
        .ok_or_else(|| "Swappy não encontrado; instale o pacote swappy para editar imagens".to_string())?;
    let swappy_str = swappy_bin.to_string_lossy();
    spawn_detached_image_cmd(
        &swappy_str,
        &["-f"],
        &image_path,
        "Não foi possível abrir a imagem no Swappy",
    )
}

pub fn remove_item(
    cfg: &ClipboardPaths,
    item_id_str: &str,
    signature: Option<&str>,
) -> Result<(), String> {
    init_db(cfg)?;
    let parsed_id: Option<i64> = item_id_str.trim().parse().ok();
    let Some(item_id) = parsed_id else {
        remove_item_from_cache(cfg, item_id_str);
        return Ok(());
    };

    let mut conn = get_db(cfg)?;
    let row = {
        let mut stmt = conn
            .prepare("SELECT id, content_hash, blob_path FROM clipboard_items WHERE id = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![item_id]).map_err(|e| e.to_string())?;
        rows.next().map_err(|e| e.to_string())?.map(|r| {
            (
                r.get::<_, String>(1).unwrap_or_default(),
                r.get::<_, Option<String>>(2).unwrap_or(None),
            )
        })
    };

    let Some((content_hash, blob_path)) = row else {
        remove_item_from_cache(cfg, item_id_str);
        return Ok(());
    };

    if let Some(sig) = signature.filter(|s| !s.is_empty()) {
        if content_hash != sig {
            return Err("Item modificado".to_string());
        }
    }

    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM clipboard_items WHERE id = ?1", params![item_id])
        .map_err(|e| e.to_string())?;
    let has_same_content: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM clipboard_items WHERE content_hash = ?1)",
            params![content_hash],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if let Some(ref b) = blob_path.as_ref().filter(|s| !s.is_empty()) {
        let still_ref: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM clipboard_items WHERE blob_path = ?1)",
                params![b],
                |r| r.get(0),
            )
            .unwrap_or(true);
        if !still_ref {
            let _ = fs::remove_file(cfg.blobs_dir.join(b));
        }
    }
    tx.commit().map_err(|e| e.to_string())?;

    if !has_same_content {
        let _ = fs::remove_file(cfg.thumbs_dir.join(format!("{content_hash}.jpg")));
    }
    remove_item_from_cache(cfg, item_id_str);
    notify_change(cfg);
    Ok(())
}

fn remove_item_from_cache(cfg: &ClipboardPaths, item_id: &str) {
    if ensure_cache_dirs(cfg).is_err() || !cfg.cache_index_file.exists() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&cfg.cache_index_file) else {
        return;
    };
    let Ok(mut cached) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let Some(obj) = cached.as_object_mut() else {
        return;
    };
    let Some(items) = obj.get_mut("items").and_then(Value::as_array_mut) else {
        return;
    };
    items.retain(|entry| {
        entry
            .as_object()
            .and_then(|o| o.get("id"))
            .and_then(|id| match id {
                Value::String(s) => Some(s.as_str() != item_id),
                Value::Number(n) => Some(n.to_string() != item_id),
                _ => None,
            })
            .unwrap_or(true)
    });
    if let Ok(encoded) = serde_json::to_string(&cached) {
        let _ = write_private_cache_file(cfg, &cfg.cache_index_file, &encoded);
    }
}

pub fn thumb_for_blob(
    cfg: &ClipboardPaths,
    content_hash: &str,
    blob_path: Option<&str>,
) -> Option<String> {
    let rel = blob_path.filter(|s| !s.is_empty())?;
    let src = cfg.blobs_dir.join(rel);
    if validate_blob_file(&src).is_err() {
        return None;
    }
    let src_modified = fs::metadata(&src).ok().and_then(|m| m.modified().ok());
    if ensure_cache_dirs(cfg).is_err() {
        return None;
    }

    let thumb = cfg.thumbs_dir.join(format!("{content_hash}.jpg"));
    if paths::is_symlink(&thumb) && fs::remove_file(&thumb).is_err() {
        return None;
    }

    if valid_cached_thumb(&thumb, src_modified) {
        return Some(paths::path_to_file_uri(&thumb));
    }

    let generated = (|| -> Result<(), ()> {
        let mut reader = ImageReader::open(&src)
            .map_err(|_| ())?
            .with_guessed_format()
            .map_err(|_| ())?;
        reader.limits(bounded_image_limits());
        let img = reader.decode().map_err(|_| ())?;
        let resized = if img.width() > THUMB_MAX_SIDE || img.height() > THUMB_MAX_SIDE {
            img.resize(THUMB_MAX_SIDE, THUMB_MAX_SIDE, FilterType::Lanczos3)
        } else {
            img
        };
        let rgb = resized.to_rgb8();
        let mut jpg_bytes = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut jpg_bytes, 72);
        encoder
            .encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|_| ())?;
        if jpg_bytes.is_empty() || jpg_bytes.len() > MAX_THUMB_BYTES as usize {
            return Err(());
        }
        paths::write_atomic_private(&thumb, &jpg_bytes).map_err(|_| ())?;
        let _ = fs::set_permissions(&thumb, fs::Permissions::from_mode(0o600));
        Ok(())
    })();
    if generated.is_err() {
        let _ = fs::remove_file(&thumb);
        return None;
    }

    Some(paths::path_to_file_uri(&thumb))
}

pub fn get_thumbnails(cfg: &ClipboardPaths, request_items: &[Value]) -> Vec<ThumbResult> {
    let mut ids = Vec::new();
    for entry in request_items {
        if let Some(id_val) = entry.as_object().and_then(|m| m.get("id")) {
            let s = match id_val {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => continue,
            };
            if !s.is_empty() {
                if let Ok(parsed) = s.parse::<i64>() {
                    ids.push(parsed);
                }
            }
        }
    }
    if ids.is_empty() {
        return Vec::new();
    }

    let _ = prune_orphan_thumbs(cfg);
    if init_db(cfg).is_err() {
        return Vec::new();
    }
    let Ok(conn) = get_db(cfg) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for id in ids {
        let row: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT content_hash, blob_path FROM clipboard_items WHERE id = ?1 AND item_type = 'image'",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((hash, blob)) = row {
            if let Some(uri) = thumb_for_blob(cfg, &hash, blob.as_deref()) {
                out.push(ThumbResult {
                    id: id.to_string(),
                    thumbnail: uri,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};
    use std::sync::{Arc, Barrier};

    fn temp_cfg(label: &str) -> (PathBuf, ClipboardPaths) {
        let root = std::env::temp_dir().join(format!(
            "lume_clip_rust_test_{label}_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let cfg = ClipboardPaths::from_roots(
            &root.join("data"),
            &root.join("state"),
            &root.join("cache"),
        );
        (root, cfg)
    }

    #[test]
    fn simple_text_and_classification_roundtrip() {
        let (root, cfg) = temp_cfg("text");
        let text = "https://example.com/test";
        let hash = sha256_hex(text.as_bytes());
        let (id, created) = record_item(
            &cfg,
            "text",
            Some("text/plain"),
            &["text/plain".to_string()],
            text,
            text,
            1,
            text.chars().count() as i64,
            None,
            &hash,
        )
        .unwrap();
        assert!(created);
        let snap = get_snapshot(&cfg, 10).unwrap();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].id, id.to_string());
        assert_eq!(snap[0].icon, "󰌷");
        assert_eq!(classify_text("function foo() { return 1; }"), "󰘐");
        assert_eq!(classify_text("plain text"), "󰅇");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn concurrent_captures_keep_one_item() {
        let (root, cfg) = temp_cfg("concurrent");
        init_db(&cfg).unwrap();
        let workers = 3;
        let barrier = Arc::new(Barrier::new(workers));
        let mut handles = Vec::new();
        for _ in 0..workers {
            let b = Arc::clone(&barrier);
            let c = cfg.clone();
            handles.push(std::thread::spawn(move || {
                b.wait();
                record_item(
                    &c,
                    "image",
                    Some("image/png"),
                    &["image/png".to_string()],
                    "Imagem PNG",
                    "[Imagem PNG]",
                    1,
                    0,
                    Some("same.png"),
                    "same-image-hash",
                )
                .unwrap()
            }));
        }
        let results: Vec<(i64, bool)> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let unique_ids: HashSet<i64> = results.iter().map(|r| r.0).collect();
        let created_count = results.iter().filter(|r| r.1).count();
        assert_eq!(unique_ids.len(), 1);
        assert_eq!(created_count, 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn pause_preference_fails_closed_and_persists() {
        let (root, cfg) = temp_cfg("pause");
        assert!(!clipboard_capture_paused(&cfg));
        assert!(set_clipboard_capture_paused(&cfg, true));
        assert!(clipboard_capture_paused(&cfg));
        fs::write(&cfg.capture_settings_file, "{bad json").unwrap();
        assert!(clipboard_capture_paused(&cfg));
        assert!(set_clipboard_capture_paused(&cfg, false));
        assert!(!clipboard_capture_paused(&cfg));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn thumbnail_and_png_conversion_work_without_pil() {
        let (root, cfg) = temp_cfg("thumb");
        let img = ImageBuffer::from_pixel(1200, 800, Rgba([40u8, 120u8, 220u8, 255u8]));
        let mut jpg_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .to_rgb8()
            .write_to(&mut Cursor::new(&mut jpg_bytes), ImageFormat::Jpeg)
            .unwrap();

        let (blob, hash) = save_blob(&cfg, &jpg_bytes, ".jpg").unwrap();
        let (id, _) = record_item(
            &cfg,
            "image",
            Some("image/jpeg"),
            &["image/jpeg".to_string()],
            "Imagem JPEG",
            "[Imagem JPEG]",
            1,
            0,
            Some(&blob),
            &hash,
        )
        .unwrap();

        let (restore_mime, png_bytes) =
            restore_image_payload(&cfg.blobs_dir.join(&blob), Some("image/jpeg")).unwrap();
        assert_eq!(restore_mime, "image/png");
        assert_eq!(&png_bytes[..4], b"\x89PNG");

        let req = vec![serde_json::json!({ "id": id.to_string(), "mime": "image/jpeg" })];
        let thumbs = get_thumbnails(&cfg, &req);
        assert_eq!(thumbs.len(), 1);
        let thumb_path = thumbs[0].thumbnail.strip_prefix("file://").unwrap();
        let decoded = ImageReader::open(thumb_path).unwrap().decode().unwrap();
        assert!(decoded.width().max(decoded.height()) <= THUMB_MAX_SIDE);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn prune_unpinned_retention_and_blob_cap() {
        let (root, mut cfg) = temp_cfg("cap");
        cfg.max_blobs_total_bytes = 2000;
        for i in 0..4 {
            let payload = vec![b'A' + i as u8; 900];
            let (blob, hash) = save_blob(&cfg, &payload, ".png").unwrap();
            record_item(
                &cfg,
                "image",
                Some("image/png"),
                &["image/png".to_string()],
                "Img",
                "[Img]",
                1,
                0,
                Some(&blob),
                &hash,
            )
            .unwrap();
        }
        assert!(blobs_total_bytes(&cfg) <= cfg.max_blobs_total_bytes + 900);
        assert!(get_snapshot(&cfg, 10).unwrap().len() <= 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn restore_fails_within_timeout_when_wl_copy_ignores_large_stdin() {
        let root = std::env::temp_dir().join(format!(
            "lume_clip_wl_copy_hang_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let hanging_script = root.join("fake-wl-copy-hang");
        fs::write(&hanging_script, "#!/bin/sh\nsleep 10\n").unwrap();
        fs::set_permissions(&hanging_script, fs::Permissions::from_mode(0o755)).unwrap();

        let early_exit_script = root.join("fake-wl-copy-drop");
        fs::write(&early_exit_script, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&early_exit_script, fs::Permissions::from_mode(0o755)).unwrap();

        let payload = vec![b'x'; 1024 * 1024];
        let start = Instant::now();
        let err1 = spawn_wl_copy_with_timeout(
            hanging_script.to_str().unwrap(),
            "text/plain;charset=utf-8",
            &payload,
            Duration::from_millis(250),
        );
        assert!(err1.is_err());
        assert!(start.elapsed() < Duration::from_secs(2));

        let err2 = spawn_wl_copy_with_timeout(
            early_exit_script.to_str().unwrap(),
            "text/plain;charset=utf-8",
            &payload,
            Duration::from_millis(250),
        );
        assert!(err2.is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn init_db_enforces_private_0600_mode() {
        let (root, cfg) = temp_cfg("perm");
        init_db(&cfg).unwrap();
        let mode = fs::metadata(&cfg.db_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bounded_image_limits_reject_valid_oversized_malformed_and_oversized_blobs_without_raw_fallback() {
        let (root, cfg) = temp_cfg("img_safety");
        ensure_dirs(&cfg).unwrap();

        // 1) Valid encoded 17000x1 RGBA PNG exceeding MAX_IMAGE_SIDE (16384): must trigger Limits error
        //    on decode and return None from thumb_for_blob (never falling back to raw blob URI).
        let huge_img = ImageBuffer::from_pixel(17_000, 1, Rgba([10u8, 20u8, 30u8, 255u8]));
        let mut valid_oversized_png = Vec::new();
        image::DynamicImage::ImageRgba8(huge_img)
            .write_to(&mut Cursor::new(&mut valid_oversized_png), ImageFormat::Png)
            .unwrap();
        let (blob_huge, hash_huge) = save_blob(&cfg, &valid_oversized_png, ".png").unwrap();

        let mut reader_huge = ImageReader::new(Cursor::new(&valid_oversized_png))
            .with_guessed_format()
            .unwrap();
        reader_huge.limits(bounded_image_limits());
        assert!(matches!(reader_huge.decode(), Err(image::ImageError::Limits(_))));
        assert_eq!(thumb_for_blob(&cfg, &hash_huge, Some(&blob_huge)), None);

        // 2) Valid non-PNG/GIF raster (17000x1 BMP) in restore_image_payload triggers Limits error too.
        let huge_bmp_img = ImageBuffer::from_pixel(17_000, 1, Rgba([1u8, 2u8, 3u8, 255u8]));
        let mut huge_bmp_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(huge_bmp_img)
            .write_to(&mut Cursor::new(&mut huge_bmp_bytes), ImageFormat::Bmp)
            .unwrap();
        let (blob_bmp, _) = save_blob(&cfg, &huge_bmp_bytes, ".bmp").unwrap();
        let restore_err = restore_image_payload(&cfg.blobs_dir.join(&blob_bmp), Some("image/bmp"))
            .unwrap_err();
        assert_eq!(restore_err.kind(), io::ErrorKind::InvalidData);

        // 3) Malformed PNG bytes: fails decoding (Decoding/IoError, not Limits) and returns None (no raw fallback).
        let malformed = b"\x89PNG\r\n\x1a\ncorrupt-payload".to_vec();
        let (blob_bad, hash_bad) = save_blob(&cfg, &malformed, ".png").unwrap();
        let mut reader_bad = ImageReader::new(Cursor::new(&malformed))
            .with_guessed_format()
            .unwrap();
        reader_bad.limits(bounded_image_limits());
        assert!(!matches!(reader_bad.decode(), Ok(_) | Err(image::ImageError::Limits(_))));
        assert_eq!(thumb_for_blob(&cfg, &hash_bad, Some(&blob_bad)), None);

        // 4) SVG image: thumb_for_blob returns None (no raw SVG ever returned to Qt Image).
        let svg_bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\"/>";
        let (blob_svg, hash_svg) = save_blob(&cfg, svg_bytes, ".svg").unwrap();
        assert_eq!(thumb_for_blob(&cfg, &hash_svg, Some(&blob_svg)), None);

        // 5) Oversized blob (> MAX_BLOB_BYTES) created via truncate/sparse file: rejected before read.
        let oversized_path = cfg.blobs_dir.join("oversized.png");
        let f = fs::File::create(&oversized_path).unwrap();
        f.set_len((MAX_BLOB_BYTES as u64) + 1024).unwrap();
        assert_eq!(thumb_for_blob(&cfg, "oversizedhash", Some("oversized.png")), None);
        let oversized_err = restore_image_payload(&oversized_path, Some("image/png")).unwrap_err();
        assert_eq!(oversized_err.kind(), io::ErrorKind::InvalidData);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn corrupt_cached_thumbnail_is_invalidated_never_returned() {
        let (root, cfg) = temp_cfg("thumb_cache_validate");
        ensure_dirs(&cfg).unwrap();
        ensure_cache_dirs(&cfg).unwrap();

        let img = ImageBuffer::from_pixel(64, 64, Rgba([1u8, 2u8, 3u8, 255u8]));
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();
        let (blob, hash) = save_blob(&cfg, &png_bytes, ".png").unwrap();

        // Plant a corrupt non-JPEG file at the cached thumb path; thumb_for_blob must regenerate a valid JPEG.
        let cached = cfg.thumbs_dir.join(format!("{hash}.jpg"));
        fs::write(&cached, b"not-a-jpeg").unwrap();
        let uri = thumb_for_blob(&cfg, &hash, Some(&blob)).unwrap();
        let restored_path = uri.strip_prefix("file://").unwrap();
        assert!(restored_path.contains("/clipboard-thumbs/"));
        let decoded = ImageReader::open(restored_path).unwrap().with_guessed_format().unwrap();
        assert_eq!(decoded.format(), Some(ImageFormat::Jpeg));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resolve_image_blob_validates_signature_type_and_edit_missing() {
        let (root, cfg) = temp_cfg("resolve_edit_image");
        ensure_dirs(&cfg).unwrap();
        init_db(&cfg).unwrap();
        let img = ImageBuffer::from_pixel(16, 16, Rgba([10u8, 20u8, 30u8, 255u8]));
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();
        let (blob, hash) = save_blob(&cfg, &png_bytes, ".png").unwrap();
        let (row_num, _) = record_item(
            &cfg,
            "image",
            Some("image/png"),
            &["image/png".to_string()],
            "img",
            "",
            0,
            0,
            Some(&blob),
            &hash,
        )
        .unwrap();
        let row_id = row_num.to_string();

        let resolved = resolve_image_blob(&cfg, &row_id, Some(&hash)).unwrap();
        assert!(resolved.is_file());
        assert!(resolve_image_blob(&cfg, &row_id, Some("wrong-sig")).is_err());
        assert!(edit_image(&cfg, "999999", None).is_err());

        let _ = fs::remove_dir_all(root);
    }
}

//! Persistent line-delimited JSON notification history store (SQLite/WAL).

use crate::clipboard_store::sha256_hex;
use crate::paths;
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};

pub const MAX_HISTORY: i64 = 2000;
pub const MAX_PER_APP: i64 = 20;
pub const LOAD_LIMIT: i64 = 500;
pub const MAX_TEXT_LENGTH: usize = 32768;
pub const EXCLUDED_HISTORY_APPS: &[&str] = &["battery", "bateria", "upower"];
pub const MAX_IMAGE_CACHE_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_CACHED_NOTIFICATION_IMAGES: usize = 2000;
pub const ORPHAN_IMAGE_MAX_AGE_SECS: u64 = 15 * 60;
pub const IMAGE_CLEANUP_INTERVAL_SECS: u64 = 10 * 60;
pub const IMAGE_CLEANUP_BATCH: usize = 100;

#[derive(Clone, Debug)]
pub struct NotificationPaths {
    pub base_dir: PathBuf,
    pub db_path: PathBuf,
    pub image_dir: PathBuf,
    pub max_history: i64,
    pub max_per_app: i64,
    pub max_image_cache_bytes: u64,
    pub max_cached_images: usize,
}

impl NotificationPaths {
    pub fn default_xdg() -> Self {
        Self::from_data_dir(&paths::data_dir())
    }

    pub fn from_data_dir(data_dir: &Path) -> Self {
        let base_dir = data_dir.join("notifications");
        Self {
            db_path: base_dir.join("notifications.db"),
            image_dir: base_dir.join("images"),
            base_dir,
            max_history: MAX_HISTORY,
            max_per_app: MAX_PER_APP,
            max_image_cache_bytes: MAX_IMAGE_CACHE_BYTES,
            max_cached_images: MAX_CACHED_NOTIFICATION_IMAGES,
        }
    }
}

#[derive(Default)]
pub struct CleanupTracker {
    pub last_cleanup: Option<Instant>,
    pub calls: usize,
}

pub fn is_excluded_from_history(app_name: &str) -> bool {
    let lower = app_name.trim().to_lowercase();
    EXCLUDED_HISTORY_APPS.iter().any(|&ex| ex == lower)
}

fn value_as_text(val: Option<&Value>, limit: usize) -> String {
    let s = match val {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(other) => other.to_string(),
    };
    s.chars().take(limit).collect()
}

fn value_as_i64(val: Option<&Value>, default: i64) -> Result<i64, String> {
    match val {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .ok_or_else(|| "invalid integer".to_string()),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| "invalid integer".to_string()),
        _ => Err("invalid integer".to_string()),
    }
}

pub fn fingerprint(payload: &Map<String, Value>) -> String {
    let app = value_as_text(payload.get("appName"), MAX_TEXT_LENGTH);
    let summary = value_as_text(payload.get("summary"), MAX_TEXT_LENGTH);
    let body = value_as_text(payload.get("body"), MAX_TEXT_LENGTH);
    let image = value_as_text(payload.get("image"), MAX_TEXT_LENGTH);
    let identity = format!("{}\n{summary}\n{body}\n{image}", app.trim());
    sha256_hex(identity.as_bytes())
}

fn rewrite_legacy_image_prefixes(conn: &Connection, notifications_dir: &Path) {
    let Ok(canonical_img) = fs::canonicalize(notifications_dir.join("images")) else {
        return;
    };
    let new_dir = canonical_img.to_string_lossy().into_owned();
    for old_base in paths::legacy_siblings(notifications_dir) {
        let old_prefix = format!("{}/images", old_base.display());
        let like_pattern = format!("{old_prefix}%");
        let _ = conn.execute(
            "UPDATE notifications SET image = replace(image, ?1, ?2) WHERE image LIKE ?3",
            params![old_prefix, new_dir, like_pattern],
        );
    }
}

pub fn prune_per_app_history(conn: &Connection, limit: i64) -> usize {
    let cap = limit.max(1);
    conn.execute(
        "DELETE FROM notifications
         WHERE id IN (
             SELECT id FROM (
                 SELECT id,
                        ROW_NUMBER() OVER (
                            PARTITION BY CASE
                                WHEN TRIM(desktop_entry) != '' THEN 'd:' || TRIM(desktop_entry)
                                ELSE 'n:' || TRIM(app_name)
                            END
                            ORDER BY received_at DESC, id DESC
                        ) AS rn
                 FROM notifications
                 WHERE TRIM(desktop_entry) != '' OR TRIM(app_name) != ''
             )
             WHERE rn > ?1
         )",
        params![cap],
    )
    .unwrap_or(0)
}

fn enforce_per_app_limit(conn: &Connection, desktop_entry: &str, app_name: &str, limit: i64) {
    let cap = limit.max(1);
    let desktop = desktop_entry.trim();
    let app = app_name.trim();
    if !desktop.is_empty() {
        let _ = conn.execute(
            "DELETE FROM notifications
             WHERE id IN (
                 SELECT id FROM notifications
                 WHERE TRIM(desktop_entry) = ?1
                 ORDER BY received_at DESC, id DESC
                 LIMIT -1 OFFSET ?2
             )",
            params![desktop, cap],
        );
    } else if !app.is_empty() {
        let _ = conn.execute(
            "DELETE FROM notifications
             WHERE id IN (
                 SELECT id FROM notifications
                 WHERE TRIM(desktop_entry) = '' AND TRIM(app_name) = ?1
                 ORDER BY received_at DESC, id DESC
                 LIMIT -1 OFFSET ?2
             )",
            params![app, cap],
        );
    }
}

pub fn get_db(cfg: &NotificationPaths) -> Result<Connection, String> {
    paths::migrate_dir(&cfg.base_dir);
    paths::ensure_private_dir(&cfg.base_dir)
        .map_err(|e| format!("failed to prepare notifications dir: {e}"))?;
    paths::ensure_private_dir(&cfg.image_dir)
        .map_err(|e| format!("failed to prepare notifications image dir: {e}"))?;

    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&cfg.db_path, flags)
        .map_err(|e| format!("failed to open notifications.db: {e}"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| format!("failed to configure busy_timeout: {e}"))?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
        .map_err(|e| format!("failed to configure pragmas: {e}"))?;
    rewrite_legacy_image_prefixes(&conn, &cfg.base_dir);
    Ok(conn)
}

pub fn init_db(cfg: &NotificationPaths, conn_opt: Option<&mut Connection>) -> Result<(), String> {
    let mut owned;
    let conn = match conn_opt {
        Some(c) => c,
        None => {
            owned = get_db(cfg)?;
            &mut owned
        }
    };

    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS notifications (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            received_at INTEGER NOT NULL,
            fingerprint TEXT NOT NULL,
            app_name TEXT NOT NULL DEFAULT '',
            desktop_entry TEXT NOT NULL DEFAULT '',
            app_icon TEXT NOT NULL DEFAULT '',
            image TEXT NOT NULL DEFAULT '',
            summary TEXT NOT NULL DEFAULT '',
            body TEXT NOT NULL DEFAULT '',
            urgency INTEGER NOT NULL DEFAULT 1,
            hints_json TEXT NOT NULL DEFAULT '{}'
        );
        CREATE INDEX IF NOT EXISTS idx_notifications_received
            ON notifications(received_at DESC, id DESC);
        CREATE INDEX IF NOT EXISTS idx_notifications_fingerprint
            ON notifications(fingerprint, received_at DESC);
        CREATE INDEX IF NOT EXISTS idx_notifications_group
            ON notifications(desktop_entry, app_name, received_at DESC, id DESC);",
    )
    .map_err(|e| e.to_string())?;
    prune_per_app_history(&tx, cfg.max_per_app);

    let to_update: Vec<(i64, String, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, fingerprint, app_name, summary, body, image FROM notifications")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        let mut updates = Vec::new();
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let id: i64 = r.get(0).map_err(|e| e.to_string())?;
            let old_fp: String = r.get(1).map_err(|e| e.to_string())?;
            let app_name: String = r.get(2).map_err(|e| e.to_string())?;
            let summary: String = r.get(3).map_err(|e| e.to_string())?;
            let body: String = r.get(4).map_err(|e| e.to_string())?;
            let raw_img: String = r.get(5).map_err(|e| e.to_string())?;
            let img = if raw_img.starts_with("image://qsimage/") {
                String::new()
            } else {
                raw_img.clone()
            };
            let mut m = Map::new();
            m.insert("appName".to_string(), Value::String(app_name));
            m.insert("summary".to_string(), Value::String(summary));
            m.insert("body".to_string(), Value::String(body));
            m.insert("image".to_string(), Value::String(img.clone()));
            let fp = fingerprint(&m);
            if img != raw_img || fp != old_fp {
                updates.push((id, img, fp));
            }
        }
        updates
    };

    for (id, img, fp) in to_update {
        tx.execute(
            "UPDATE notifications SET image = ?1, fingerprint = ?2 WHERE id = ?3",
            params![img, fp, id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;

    let _ = paths::ensure_mode(&cfg.db_path, 0o600);
    Ok(())
}

fn row_to_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = r.get(0)?;
    let received_at: i64 = r.get(1)?;
    let app_name: String = r.get(3)?;
    let desktop_entry: String = r.get(4)?;
    let app_icon: String = r.get(5)?;
    let mut image: String = r.get(6)?;
    let summary: String = r.get(7)?;
    let body: String = r.get(8)?;
    let urgency: i64 = r.get(9)?;
    let hints_json: String = r.get(10)?;

    if image.starts_with("image://qsimage/") {
        image.clear();
    }
    let hints: Value = serde_json::from_str(&hints_json).unwrap_or_else(|_| json!({}));

    Ok(json!({
        "id": format!("archive-{id}"),
        "receivedAt": received_at,
        "appName": app_name,
        "desktopEntry": desktop_entry,
        "appIcon": app_icon,
        "image": image,
        "summary": summary,
        "body": body,
        "urgency": urgency,
        "hints": hints,
        "actions": [],
        "tracked": true,
        "archived": true,
    }))
}

pub fn cleanup_image_cache(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
    force: bool,
) {
    tracker.calls += 1;
    let now = Instant::now();
    if !force {
        if let Some(last) = tracker.last_cleanup {
            if tracker.calls < IMAGE_CLEANUP_BATCH
                && now.duration_since(last) < Duration::from_secs(IMAGE_CLEANUP_INTERVAL_SECS)
            {
                return;
            }
        }
    }
    tracker.last_cleanup = Some(now);
    tracker.calls = 0;

    let Ok(image_root) = fs::canonicalize(&cfg.image_dir) else {
        return;
    };
    let prefix = format!("{}/", image_root.display());
    let prefix_chars = prefix.chars().count() as i64;

    let rows: Vec<(i64, String, String, String, String)> = {
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, app_name, summary, body, image
             FROM notifications
             WHERE substr(image, 1, ?1) = ?2
             ORDER BY received_at DESC, id DESC",
        ) else {
            return;
        };
        let Ok(mapped) = stmt.query_map(params![prefix_chars, prefix], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        }) else {
            return;
        };
        mapped.flatten().collect()
    };

    let mut referenced = HashSet::new();
    let mut removed_paths = Vec::new();
    let mut updates: Vec<(i64, String)> = Vec::new();
    let mut retained_bytes: u64 = 0;
    let mut retained_count: usize = 0;

    for (id, app_name, summary, body, image_str) in rows {
        let cleared_fp = || {
            let mut m = Map::new();
            m.insert("appName".to_string(), Value::String(app_name.clone()));
            m.insert("summary".to_string(), Value::String(summary.clone()));
            m.insert("body".to_string(), Value::String(body.clone()));
            m.insert("image".to_string(), Value::String(String::new()));
            fingerprint(&m)
        };

        let raw_path = Path::new(&image_str);
        let valid_resolved = (|| -> Option<(PathBuf, u64)> {
            let resolved = fs::canonicalize(raw_path).ok()?;
            if !resolved.starts_with(&image_root) {
                return None;
            }
            let name = resolved.file_name()?.to_str()?;
            if !name.starts_with("notification-") || !name.ends_with(".png") {
                return None;
            }
            let meta = fs::metadata(&resolved).ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((resolved, meta.len()))
        })();

        let Some((resolved, size)) = valid_resolved else {
            updates.push((id, cleared_fp()));
            if let Some(parent) = raw_path.parent().and_then(|p| fs::canonicalize(p).ok()) {
                let name = raw_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if parent == image_root
                    && name.starts_with("notification-")
                    && name.ends_with(".png")
                    && paths::is_symlink(raw_path)
                {
                    let _ = fs::remove_file(raw_path);
                }
            }
            continue;
        };

        let within_budget = retained_count < cfg.max_cached_images
            && retained_bytes.saturating_add(size) <= cfg.max_image_cache_bytes;
        if within_budget {
            referenced.insert(resolved);
            retained_count += 1;
            retained_bytes = retained_bytes.saturating_add(size);
        } else {
            updates.push((id, cleared_fp()));
            removed_paths.push(resolved);
        }
    }

    if !updates.is_empty() {
        if let Ok(tx) = conn.transaction() {
            for (id, fp) in updates {
                let _ = tx.execute(
                    "UPDATE notifications SET image = '', fingerprint = ?1 WHERE id = ?2",
                    params![fp, id],
                );
            }
            let _ = tx.commit();
        }
    }

    for p in removed_paths {
        let _ = fs::remove_file(p);
    }

    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(ORPHAN_IMAGE_MAX_AGE_SECS))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    if let Ok(entries) = fs::read_dir(&cfg.image_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if !name_str.starts_with("notification-") || !name_str.ends_with(".png") {
                continue;
            }
            let Ok(resolved) = fs::canonicalize(&p) else {
                continue;
            };
            if !resolved.starts_with(&image_root) || referenced.contains(&resolved) {
                continue;
            }
            if let Ok(meta) = fs::metadata(&p) {
                if let Ok(modified) = meta.modified() {
                    if modified < cutoff {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

pub fn record_notification(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
    payload: &Map<String, Value>,
) -> Result<(Value, bool), String> {
    let received_at = value_as_i64(payload.get("receivedAt"), paths::now_millis())?;
    let fp = fingerprint(payload);
    let app_name = value_as_text(payload.get("appName"), 512);
    if is_excluded_from_history(&app_name) {
        return Ok((Value::Null, false));
    }
    let desktop_entry = value_as_text(payload.get("desktopEntry"), 512);
    let app_icon = value_as_text(payload.get("appIcon"), 2048);
    let image = value_as_text(payload.get("image"), 4096);
    let summary = value_as_text(payload.get("summary"), MAX_TEXT_LENGTH);
    let body = value_as_text(payload.get("body"), MAX_TEXT_LENGTH);
    let urgency = value_as_i64(payload.get("urgency"), 1)?;
    let hints = match payload.get("hints") {
        Some(Value::Object(m)) => Value::Object(m.clone()),
        _ => json!({}),
    };
    let hints_json = serde_json::to_string(&hints).unwrap_or_else(|_| "{}".to_string());

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;

    let existing: Option<Value> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, received_at, fingerprint, app_name, desktop_entry, app_icon,
                        image, summary, body, urgency, hints_json
                 FROM notifications
                 WHERE fingerprint = ?1 AND received_at BETWEEN ?2 AND ?3
                 ORDER BY received_at DESC, id DESC LIMIT 1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query(params![fp, received_at - 2000, received_at + 2000])
            .map_err(|e| e.to_string())?;
        rows.next()
            .map_err(|e| e.to_string())?
            .map(|r| row_to_item(r))
            .transpose()
            .map_err(|e| e.to_string())?
    };

    if let Some(item) = existing {
        tx.commit().map_err(|e| e.to_string())?;
        return Ok((item, false));
    }

    tx.execute(
        "INSERT INTO notifications (
            received_at, fingerprint, app_name, desktop_entry, app_icon,
            image, summary, body, urgency, hints_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            received_at,
            fp,
            app_name,
            desktop_entry,
            app_icon,
            image,
            summary,
            body,
            urgency,
            hints_json
        ],
    )
    .map_err(|e| e.to_string())?;
    let row_id = tx.last_insert_rowid();

    enforce_per_app_limit(&tx, &desktop_entry, &app_name, cfg.max_per_app);
    tx.execute(
        "DELETE FROM notifications
         WHERE id IN (
             SELECT id FROM notifications
             ORDER BY received_at DESC, id DESC
             LIMIT -1 OFFSET ?1
         )",
        params![cfg.max_history],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;

    cleanup_image_cache(cfg, conn, tracker, false);

    let saved = conn
        .query_row(
            "SELECT id, received_at, fingerprint, app_name, desktop_entry, app_icon,
                    image, summary, body, urgency, hints_json
             FROM notifications WHERE id = ?1",
            params![row_id],
            row_to_item,
        )
        .map_err(|e| e.to_string())?;
    Ok((saved, true))
}

pub fn get_history(cfg: &NotificationPaths, conn: &Connection, limit: i64) -> Result<Vec<Value>, String> {
    let clamped = limit.clamp(1, cfg.max_history.max(1));
    let mut stmt = conn
        .prepare(
            "SELECT id, received_at, fingerprint, app_name, desktop_entry, app_icon,
                    image, summary, body, urgency, hints_json
             FROM notifications
             ORDER BY received_at DESC, id DESC LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![clamped], row_to_item)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

pub fn clear_history(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
) -> Result<(), String> {
    conn.execute("DELETE FROM notifications", [])
        .map_err(|e| e.to_string())?;
    cleanup_image_cache(cfg, conn, tracker, true);
    Ok(())
}

pub fn delete_notification(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
    request: &Map<String, Value>,
) -> Result<Value, String> {
    let item_id = value_as_text(request.get("id"), 256);
    if let Some(raw_num) = item_id.strip_prefix("archive-") {
        let Ok(row_id) = raw_num.parse::<i64>() else {
            return Ok(json!({ "type": "deleted", "id": item_id, "deleted": false }));
        };
        let count = conn
            .execute("DELETE FROM notifications WHERE id = ?1", params![row_id])
            .map_err(|e| e.to_string())?;
        cleanup_image_cache(cfg, conn, tracker, true);
        return Ok(json!({ "type": "deleted", "id": item_id, "deleted": count > 0 }));
    }

    let payload = request
        .get("notification")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let received_at = value_as_i64(payload.get("receivedAt"), 0)?;
    let fp = fingerprint(&payload);
    let row_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM notifications
             WHERE fingerprint = ?1 AND received_at BETWEEN ?2 AND ?3
             ORDER BY ABS(received_at - ?4) ASC, id DESC LIMIT 1",
            params![fp, received_at - 5000, received_at + 5000, received_at],
            |r| r.get(0),
        )
        .ok();
    let Some(id) = row_id else {
        return Ok(json!({ "type": "deleted", "id": "", "deleted": false }));
    };
    conn.execute("DELETE FROM notifications WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    cleanup_image_cache(cfg, conn, tracker, true);
    Ok(json!({
        "type": "deleted",
        "id": format!("archive-{id}"),
        "deleted": true,
    }))
}

pub fn delete_notification_group(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
    request: &Map<String, Value>,
) -> Result<Value, String> {
    let group_key = value_as_text(request.get("groupKey"), 1024);
    let deleted = if let Some(val) = group_key.strip_prefix("desktop:") {
        conn.execute(
            "DELETE FROM notifications WHERE desktop_entry = ?1",
            params![val],
        )
        .map_err(|e| e.to_string())?
    } else if let Some(val) = group_key.strip_prefix("name:") {
        conn.execute(
            "DELETE FROM notifications WHERE desktop_entry = '' AND app_name = ?1",
            params![val],
        )
        .map_err(|e| e.to_string())?
    } else {
        return Ok(json!({
            "type": "group-deleted",
            "groupKey": group_key,
            "deleted": 0,
        }));
    };
    cleanup_image_cache(cfg, conn, tracker, true);
    Ok(json!({
        "type": "group-deleted",
        "groupKey": group_key,
        "deleted": deleted,
    }))
}

pub fn update_notification_image(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
    request: &Map<String, Value>,
) -> Result<Value, String> {
    let mut payload = request
        .get("notification")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let source_image = value_as_text(payload.get("sourceImage"), 4096);
    let target_raw = value_as_text(payload.get("image"), 4096);
    let target_path = PathBuf::from(&target_raw);

    let Ok(image_root) = fs::canonicalize(&cfg.image_dir) else {
        return Ok(json!({ "type": "error", "error": "Caminho de imagem fora do cache" }));
    };
    let Ok(resolved_target) = fs::canonicalize(&target_path) else {
        return Ok(json!({ "type": "error", "error": "Imagem arquivada não encontrada" }));
    };
    if !resolved_target.starts_with(&image_root) {
        return Ok(json!({ "type": "error", "error": "Caminho de imagem fora do cache" }));
    }
    if !resolved_target.is_file() {
        return Ok(json!({ "type": "error", "error": "Imagem arquivada não encontrada" }));
    }

    let mut lookup = payload.clone();
    lookup.insert("image".to_string(), Value::String(source_image));
    let lookup_fp = fingerprint(&lookup);
    let received_at = value_as_i64(payload.get("receivedAt"), 0)?;

    let row_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM notifications
             WHERE fingerprint = ?1 AND received_at BETWEEN ?2 AND ?3
             ORDER BY ABS(received_at - ?4) ASC, id DESC LIMIT 1",
            params![lookup_fp, received_at - 5000, received_at + 5000, received_at],
            |r| r.get(0),
        )
        .ok();

    let Some(id) = row_id else {
        let _ = fs::remove_file(&target_path);
        cleanup_image_cache(cfg, conn, tracker, false);
        return Ok(json!({ "type": "image-updated", "updated": false }));
    };

    payload.insert("image".to_string(), Value::String(target_raw.clone()));
    let new_fp = fingerprint(&payload);
    conn.execute(
        "UPDATE notifications SET image = ?1, fingerprint = ?2 WHERE id = ?3",
        params![target_raw, new_fp, id],
    )
    .map_err(|e| e.to_string())?;
    cleanup_image_cache(cfg, conn, tracker, false);

    let saved = conn
        .query_row(
            "SELECT id, received_at, fingerprint, app_name, desktop_entry,
                    app_icon, image, summary, body, urgency, hints_json
             FROM notifications WHERE id = ?1",
            params![id],
            row_to_item,
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({ "type": "image-updated", "updated": true, "item": saved }))
}

pub fn handle_request(
    cfg: &NotificationPaths,
    conn: &mut Connection,
    tracker: &mut CleanupTracker,
    request: &Map<String, Value>,
) -> Result<Value, String> {
    let op = request.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "load" => {
            let limit = value_as_i64(request.get("limit"), LOAD_LIMIT)?;
            let items = get_history(cfg, conn, limit)?;
            Ok(json!({ "type": "loaded", "items": items }))
        }
        "append" => {
            let payload = request
                .get("notification")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let (item, inserted) = record_notification(cfg, conn, tracker, &payload)?;
            Ok(json!({ "type": "stored", "item": item, "inserted": inserted }))
        }
        "update_image" => update_notification_image(cfg, conn, tracker, request),
        "clear" => {
            clear_history(cfg, conn, tracker)?;
            Ok(json!({ "type": "cleared" }))
        }
        "delete" => delete_notification(cfg, conn, tracker, request),
        "delete_group" => delete_notification_group(cfg, conn, tracker, request),
        _ => Ok(json!({ "type": "error", "error": "Operação inválida" })),
    }
}

pub fn serve(cfg: &NotificationPaths) -> ExitCode {
    let mut conn = match get_db(cfg) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("notification_store: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = init_db(cfg, Some(&mut conn)) {
        eprintln!("notification_store: {err}");
        return ExitCode::FAILURE;
    }
    let mut tracker = CleanupTracker::default();
    cleanup_image_cache(cfg, &mut conn, &mut tracker, true);

    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Object(req)) => match handle_request(cfg, &mut conn, &mut tracker, &req) {
                Ok(val) => val,
                Err(err) => json!({ "type": "error", "error": err }),
            },
            Ok(_) => json!({
                "type": "error",
                "error": "A solicitação precisa ser um objeto JSON",
            }),
            Err(err) => json!({ "type": "error", "error": err.to_string() }),
        };
        let serialized = serde_json::to_string(&response)
            .unwrap_or_else(|_| r#"{"type":"error","error":"serialize failure"}"#.to_string());
        if writeln!(stdout, "{serialized}").is_err() || stdout.flush().is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cfg(label: &str) -> (PathBuf, NotificationPaths) {
        let root = std::env::temp_dir().join(format!(
            "lume_notif_rust_test_{label}_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let cfg = NotificationPaths::from_data_dir(&root.join("data"));
        (root, cfg)
    }

    fn notif_payload(received_at: i64, summary: &str) -> Map<String, Value> {
        json!({
            "receivedAt": received_at,
            "appName": "Elecwhat",
            "desktopEntry": "elecwhat",
            "appIcon": "elecwhat",
            "image": "",
            "summary": summary,
            "body": "Conteúdo da notificação",
            "urgency": 1,
            "hints": { "image-path": "/tmp/avatar.png" }
        })
        .as_object()
        .unwrap()
        .clone()
    }

    #[test]
    fn records_deduplicates_and_loads_newest_first() {
        let (root, cfg) = temp_cfg("basic");
        let mut conn = get_db(&cfg).unwrap();
        init_db(&cfg, Some(&mut conn)).unwrap();
        let mut tracker = CleanupTracker::default();

        let (old, ins1) =
            record_notification(&cfg, &mut conn, &mut tracker, &notif_payload(10000, "Antiga"))
                .unwrap();
        let (replay, ins2) =
            record_notification(&cfg, &mut conn, &mut tracker, &notif_payload(11000, "Antiga"))
                .unwrap();
        assert!(ins1);
        assert!(!ins2);
        assert_eq!(replay["id"], old["id"]);

        let (newer, ins3) =
            record_notification(&cfg, &mut conn, &mut tracker, &notif_payload(13001, "Nova"))
                .unwrap();
        assert!(ins3);

        let items = get_history(&cfg, &conn, 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], newer["id"]);
        assert_eq!(items[1]["id"], old["id"]);
        assert_eq!(items[0]["archived"], true);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn enforces_max_history_and_excludes_battery_apps() {
        let (root, mut cfg) = temp_cfg("limits");
        cfg.max_history = 3;
        let mut conn = get_db(&cfg).unwrap();
        init_db(&cfg, Some(&mut conn)).unwrap();
        let mut tracker = CleanupTracker::default();

        for i in 0..5 {
            record_notification(
                &cfg,
                &mut conn,
                &mut tracker,
                &notif_payload(20000 + i * 3000, &format!("Msg {i}")),
            )
            .unwrap();
        }
        let mut battery = notif_payload(50000, "Bateria baixa");
        battery.insert("appName".to_string(), Value::String("Battery".to_string()));
        let (_, inserted) = record_notification(&cfg, &mut conn, &mut tracker, &battery).unwrap();
        assert!(!inserted);

        let items = get_history(&cfg, &conn, 10).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["summary"], "Msg 4");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn update_image_and_delete_group_work() {
        let (root, cfg) = temp_cfg("img");
        let mut conn = get_db(&cfg).unwrap();
        init_db(&cfg, Some(&mut conn)).unwrap();
        let mut tracker = CleanupTracker::default();

        let (item, inserted) =
            record_notification(&cfg, &mut conn, &mut tracker, &notif_payload(30000, "Foto"))
                .unwrap();
        assert!(inserted);
        assert_eq!(item["image"], "");

        let archived_img = cfg.image_dir.join("notification-abc.png");
        fs::write(&archived_img, b"pngdata").unwrap();
        let upd_req = json!({
            "op": "update_image",
            "notification": {
                "receivedAt": 30000,
                "appName": "Elecwhat",
                "summary": "Foto",
                "body": "Conteúdo da notificação",
                "sourceImage": "",
                "image": archived_img.to_string_lossy()
            }
        });
        let res = handle_request(&cfg, &mut conn, &mut tracker, upd_req.as_object().unwrap()).unwrap();
        assert_eq!(res["updated"], true);
        assert_eq!(res["item"]["image"], archived_img.to_string_lossy().as_ref());

        let del_req = json!({ "op": "delete_group", "groupKey": "desktop:elecwhat" });
        let del_res = handle_request(&cfg, &mut conn, &mut tracker, del_req.as_object().unwrap()).unwrap();
        assert_eq!(del_res["deleted"], 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn image_budget_symlink_safety_and_per_app_cap() {
        let (root, mut cfg) = temp_cfg("security_cap");
        cfg.max_image_cache_bytes = 10;
        let mut conn = get_db(&cfg).unwrap();
        init_db(&cfg, Some(&mut conn)).unwrap();
        let mut tracker = CleanupTracker::default();

        // Image byte budget keeps only newest within budget
        let mut img_paths = Vec::new();
        for idx in 0..3 {
            let p = cfg.image_dir.join(format!("notification-{idx}.png"));
            fs::write(&p, b"123456").unwrap();
            let mut pl = notif_payload(80000 + idx * 3000, &format!("Img {idx}"));
            pl.insert("image".to_string(), Value::String(p.to_string_lossy().into_owned()));
            record_notification(&cfg, &mut conn, &mut tracker, &pl).unwrap();
            img_paths.push(p);
        }
        cleanup_image_cache(&cfg, &mut conn, &mut tracker, true);
        let hist = get_history(&cfg, &conn, 10).unwrap();
        assert_eq!(hist[0]["image"], img_paths[2].to_string_lossy().as_ref());
        assert_eq!(hist[1]["image"], "");
        assert_eq!(hist[2]["image"], "");
        assert!(img_paths[2].is_file());
        assert!(!img_paths[0].exists());
        assert!(!img_paths[1].exists());

        // Symlink inside cache pointing outside must unlink symlink ONLY, never external target
        let external = root.join("private-external.png");
        fs::write(&external, b"secret").unwrap();
        let link = cfg.image_dir.join("notification-symlink.png");
        std::os::unix::fs::symlink(&external, &link).unwrap();
        let mut linked_pl = notif_payload(95000, "Symlink test");
        linked_pl.insert("image".to_string(), Value::String(link.to_string_lossy().into_owned()));
        record_notification(&cfg, &mut conn, &mut tracker, &linked_pl).unwrap();
        cleanup_image_cache(&cfg, &mut conn, &mut tracker, true);
        assert!(external.exists());
        assert!(!link.exists());

        // Per-app cap keeps other apps intact during burst
        for i in 0..3 {
            let mut other = notif_payload(100000 + i * 3000, &format!("Email {i}"));
            other.insert("appName".to_string(), Value::String("Thunderbird".to_string()));
            other.insert("desktopEntry".to_string(), Value::String("thunderbird".to_string()));
            record_notification(&cfg, &mut conn, &mut tracker, &other).unwrap();
        }
        for i in 0..25 {
            let mut tg = notif_payload(150000 + i * 3000, &format!("Chat {i}"));
            tg.insert("appName".to_string(), Value::String("Telegram".to_string()));
            tg.insert("desktopEntry".to_string(), Value::String("org.telegram.desktop".to_string()));
            record_notification(&cfg, &mut conn, &mut tracker, &tg).unwrap();
        }
        let all = get_history(&cfg, &conn, 100).unwrap();
        let tg_count = all.iter().filter(|x| x["desktopEntry"] == "org.telegram.desktop").count();
        let tb_count = all.iter().filter(|x| x["desktopEntry"] == "thunderbird").count();
        assert_eq!(tg_count, MAX_PER_APP as usize);
        assert_eq!(tb_count, 3);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn clear_returns_error_and_preserves_rows_when_sqlite_is_locked() {
        let (root, cfg) = temp_cfg("locked_clear");
        let mut conn = get_db(&cfg).unwrap();
        init_db(&cfg, Some(&mut conn)).unwrap();
        let mut tracker = CleanupTracker::default();

        record_notification(
            &cfg,
            &mut conn,
            &mut tracker,
            &notif_payload(40000, "Persistente"),
        )
        .unwrap();

        let locker = get_db(&cfg).unwrap();
        locker.execute_batch("BEGIN EXCLUSIVE").unwrap();
        conn.busy_timeout(Duration::from_millis(50)).unwrap();

        let clear_req = json!({ "op": "clear" });
        let res = handle_request(&cfg, &mut conn, &mut tracker, clear_req.as_object().unwrap());
        assert!(res.is_err());

        locker.execute_batch("ROLLBACK").unwrap();
        let hist = get_history(&cfg, &conn, 10).unwrap();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0]["summary"], "Persistente");
        let _ = fs::remove_dir_all(root);
    }
}

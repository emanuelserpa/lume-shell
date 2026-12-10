//! Native Spotlight data queries and actions (replaces launcher-data.py).

use crate::clipboard_store::{
    clipboard_capture_paused, edit_image, ensure_cache_dirs, get_snapshot, get_thumbnails,
    open_image, remove_item, restore_item, set_clipboard_capture_paused,
    write_private_cache_file, ClipboardPaths,
};
use crate::paths;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

const EMOJI_PRESENTATION_RANGES: &[(u32, u32)] = &[
    (0x231A, 0x231B),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
];

#[derive(Clone, Debug)]
pub struct LauncherPaths {
    pub usage_file: PathBuf,
    pub emoji_usage_file: PathBuf,
    pub emoji_db_file: PathBuf,
    pub clipboard: ClipboardPaths,
}

impl LauncherPaths {
    pub fn default_xdg() -> Self {
        let data = paths::data_dir();
        let state = paths::state_dir();
        let cache = paths::cache_dir();
        let mut cfg = Self::from_roots(&data, &state, &cache);
        if let Some(custom) = env::var_os("LUMESHELL_EMOJI_DB").filter(|v| !v.is_empty()) {
            cfg.emoji_db_file = PathBuf::from(custom);
        } else if let Some(found) = resolve_emoji_db_path() {
            cfg.emoji_db_file = found;
        }
        cfg
    }

    pub fn from_roots(data_dir: &Path, state_dir: &Path, cache_dir: &Path) -> Self {
        Self {
            usage_file: state_dir.join("launcher-usage.json"),
            emoji_usage_file: state_dir.join("launcher-emoji-usage.json"),
            emoji_db_file: PathBuf::from("/usr/share/lume-shell/data/emojis.json"),
            clipboard: ClipboardPaths::from_roots(data_dir, state_dir, cache_dir),
        }
    }
}

fn resolve_emoji_db_path() -> Option<PathBuf> {
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().take(8) {
            let candidate = ancestor.join("data").join("emojis.json");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let pkg = PathBuf::from("/usr/share/lume-shell/data/emojis.json");
    if pkg.is_file() {
        return Some(pkg);
    }
    None
}

fn versioned_json(mut obj: Map<String, Value>) -> Value {
    obj.insert("version".to_string(), Value::from(1));
    Value::Object(obj)
}

fn emit(obj: Map<String, Value>) {
    println!(
        "{}",
        serde_json::to_string(&versioned_json(obj)).unwrap_or_else(|_| r#"{"version":1}"#.to_string())
    );
}

fn load_counts(file: &Path) -> HashMap<String, i64> {
    paths::migrate_file(file);
    let Ok(raw) = fs::read_to_string(file) else {
        return HashMap::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str(&raw) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for (k, v) in map {
        if let Some(n) = v.as_i64() {
            out.insert(k, n);
        }
    }
    out
}

fn trim_top_counts(mut data: HashMap<String, i64>, max_len: usize, keep_len: usize) -> HashMap<String, i64> {
    if data.len() > max_len {
        let mut pairs: Vec<(String, i64)> = data.drain().collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1));
        pairs.truncate(keep_len);
        return pairs.into_iter().collect();
    }
    data
}

pub fn usage(cfg: &LauncherPaths) -> Value {
    let data = load_counts(&cfg.usage_file);
    let mut m = Map::new();
    m.insert("usage".to_string(), json!(data));
    versioned_json(m)
}

pub fn bump(cfg: &LauncherPaths, name: &str) -> Value {
    let key = name.trim();
    let mut data = load_counts(&cfg.usage_file);
    if !key.is_empty() {
        let next = data.get(key).copied().unwrap_or(0) + 1;
        data.insert(key.to_string(), next);
        data = trim_top_counts(data, 250, 200);
        paths::migrate_file(&cfg.usage_file);
        if let Ok(encoded) = serde_json::to_string_pretty(&data) {
            let _ = paths::write_atomic_private(&cfg.usage_file, encoded.as_bytes());
        }
    }
    let mut m = Map::new();
    m.insert("ok".to_string(), Value::Bool(true));
    m.insert("usage".to_string(), json!(data));
    versioned_json(m)
}

pub fn mark_emoji(cfg: &LauncherPaths, value: &str) -> Value {
    let ch = value.trim();
    if !ch.is_empty() {
        let mut data = load_counts(&cfg.emoji_usage_file);
        let prev = data.get(ch).copied().unwrap_or(0).max(0);
        data.insert(ch.to_string(), prev + 1);
        data = trim_top_counts(data, 1000, 800);
        paths::migrate_file(&cfg.emoji_usage_file);
        if let Ok(encoded) = serde_json::to_string(&data) {
            let _ = paths::write_atomic_private(&cfg.emoji_usage_file, encoded.as_bytes());
        }
    }
    let mut m = Map::new();
    m.insert("ok".to_string(), Value::Bool(true));
    versioned_json(m)
}

fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<(i32, String)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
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
    let out = reader.join().unwrap_or_default();
    status.map(|st| (st.code().unwrap_or(1), out))
}

fn walk_fallback(dir: &Path, needle_lower: &str, results: &mut Vec<String>, cap: usize) {
    if results.len() >= cap {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if results.len() >= cap {
            break;
        }
        let path = entry.path();
        let name_lower = entry.file_name().to_string_lossy().to_lowercase();
        if name_lower.contains(needle_lower) {
            results.push(path.to_string_lossy().into_owned());
        }
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            walk_fallback(&path, needle_lower, results, cap);
        }
    }
}

pub fn files(query: &str) -> Value {
    let q = query.trim();
    if q.is_empty() {
        return json!({ "items": [], "version": 1 });
    }
    let home = paths::home_dir();
    let home_str = home.to_string_lossy().into_owned();
    let lines: Vec<String> = if paths::which("fd").is_some() {
        match run_with_timeout(
            "fd",
            &[
                "--absolute-path",
                "--hidden",
                "--exclude",
                ".cache",
                "--exclude",
                ".git",
                "--exclude",
                "node_modules",
                "--max-results",
                "40",
                q,
                &home_str,
            ],
            Duration::from_millis(2500),
        ) {
            Some((_, out)) => out.lines().map(ToString::to_string).collect(),
            None => Vec::new(),
        }
    } else {
        let mut found = Vec::new();
        let needle = q.to_lowercase();
        for name in ["Documents", "Downloads", "Pictures", "Videos", "Music"] {
            let root = home.join(name);
            if root.exists() {
                walk_fallback(&root, &needle, &mut found, 40);
            }
            if found.len() >= 40 {
                break;
            }
        }
        found
    };

    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for raw in lines {
        let path = PathBuf::from(&raw);
        let s = path.to_string_lossy().into_owned();
        if !seen.insert(s.clone()) {
            continue;
        }
        let is_dir = path.is_dir();
        let parent_raw = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let parent = if let Some(rest) = parent_raw.strip_prefix(&home_str) {
            format!("~{rest}")
        } else {
            parent_raw
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| s.clone());
        items.push(json!({
            "path": s,
            "name": name,
            "parent": parent,
            "is_dir": is_dir,
        }));
        if items.len() >= 20 {
            break;
        }
    }

    json!({ "items": items, "version": 1 })
}

fn save_clipboard_index(cfg: &ClipboardPaths, payload: &Value) {
    if let Ok(encoded) = serde_json::to_string(payload) {
        let _ = write_private_cache_file(cfg, &cfg.cache_index_file, &encoded);
    }
}

pub fn clipboard_cache(cfg: &LauncherPaths) -> Value {
    let cached_payload = (|| -> Option<Value> {
        ensure_cache_dirs(&cfg.clipboard).ok()?;
        let raw = fs::read_to_string(&cfg.clipboard.cache_index_file).ok()?;
        let mut payload = serde_json::from_str::<Value>(&raw).ok()?;
        let map = payload.as_object_mut()?;
        map.insert("cached".to_string(), Value::Bool(true));
        map.insert("version".to_string(), Value::from(1));
        Some(Value::Object(map.clone()))
    })();

    if let Some(payload) = cached_payload {
        return payload;
    }

    let items = get_snapshot(&cfg.clipboard, 60).unwrap_or_default();
    json!({
        "available": true,
        "backend": "native",
        "cached": true,
        "items": items,
        "version": 1,
    })
}

pub fn clipboard_snapshot(cfg: &LauncherPaths, limit: usize) -> Value {
    if paths::which("wl-paste").is_none() || paths::which("wl-copy").is_none() {
        return json!({
            "available": false,
            "backend": "native",
            "error": "wl-clipboard não disponível",
            "items": [],
            "version": 1,
        });
    }

    let clamped = limit.clamp(1, 200);
    let payload = match get_snapshot(&cfg.clipboard, clamped) {
        Ok(items) => json!({
            "available": true,
            "backend": "native",
            "cached": false,
            "items": items,
            "version": 1,
        }),
        Err(err) => json!({
            "available": false,
            "backend": "native",
            "error": err,
            "items": [],
            "version": 1,
        }),
    };
    save_clipboard_index(&cfg.clipboard, &payload);
    payload
}

pub fn clipboard_restore(cfg: &LauncherPaths, item_id: &str, signature: &str) -> Value {
    if paths::which("wl-copy").is_none() {
        return json!({ "ok": false, "error": "wl-copy não disponível", "version": 1 });
    }
    let clean_id = item_id.trim();
    if clean_id.is_empty() {
        return json!({ "ok": false, "error": "invalid item", "version": 1 });
    }
    let sig = (!signature.is_empty()).then_some(signature);
    match restore_item(&cfg.clipboard, clean_id, sig) {
        Ok(()) => json!({ "ok": true, "version": 1 }),
        Err(err) => json!({ "ok": false, "error": err, "version": 1 }),
    }
}

pub fn clipboard_remove(cfg: &LauncherPaths, item_id: &str, signature: &str) -> Value {
    let clean_id = item_id.trim();
    if clean_id.is_empty() {
        return json!({ "ok": false, "error": "invalid item", "version": 1 });
    }
    let sig = (!signature.is_empty()).then_some(signature);
    match remove_item(&cfg.clipboard, clean_id, sig) {
        Ok(()) => json!({ "ok": true, "version": 1 }),
        Err(err) => json!({ "ok": false, "error": err, "version": 1 }),
    }
}

fn run_clipboard_image_action<F>(
    cfg: &LauncherPaths,
    item_id: &str,
    signature: &str,
    op: F,
) -> Value
where
    F: FnOnce(&ClipboardPaths, &str, Option<&str>) -> Result<(), String>,
{
    let clean_id = item_id.trim();
    if clean_id.is_empty() {
        return json!({ "ok": false, "error": "invalid item", "version": 1 });
    }
    let sig = (!signature.is_empty()).then_some(signature);
    match op(&cfg.clipboard, clean_id, sig) {
        Ok(()) => json!({ "ok": true, "version": 1 }),
        Err(err) => json!({ "ok": false, "error": err, "version": 1 }),
    }
}

pub fn clipboard_open_image(cfg: &LauncherPaths, item_id: &str, signature: &str) -> Value {
    run_clipboard_image_action(cfg, item_id, signature, open_image)
}

pub fn clipboard_edit_image(cfg: &LauncherPaths, item_id: &str, signature: &str) -> Value {
    run_clipboard_image_action(cfg, item_id, signature, edit_image)
}

pub fn clipboard_thumbnails(cfg: &LauncherPaths, request_json: &str) -> Value {
    let raw = if request_json.is_empty() { "[]" } else { request_json };
    let requests = match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(arr)) => arr,
        _ => Vec::new(),
    };
    let thumb_list = get_thumbnails(&cfg.clipboard, &requests);
    let mut map = Map::new();
    for t in thumb_list {
        map.insert(t.id, Value::String(t.thumbnail));
    }
    json!({
        "available": true,
        "backend": "native",
        "thumbnails": Value::Object(map),
        "version": 1,
    })
}

pub fn clipboard_capture_state(cfg: &LauncherPaths) -> Value {
    json!({
        "ok": true,
        "paused": clipboard_capture_paused(&cfg.clipboard),
        "version": 1,
    })
}

pub fn clipboard_capture_set(cfg: &LauncherPaths, value: &str) -> Value {
    let clean = value.trim().to_lowercase();
    if clean != "pause" && clean != "resume" {
        return json!({ "ok": false, "error": "Use pause ou resume.", "version": 1 });
    }
    let paused = clean == "pause";
    if !set_clipboard_capture_paused(&cfg.clipboard, paused) {
        return json!({
            "ok": false,
            "error": "Não foi possível salvar a preferência de captura.",
            "version": 1,
        });
    }
    json!({ "ok": true, "paused": paused, "version": 1 })
}

fn is_nonspacing_mark(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x0300..=0x036F
            | 0x0483..=0x0487
            | 0x0591..=0x05BD
            | 0x064B..=0x065F
            | 0x0670
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

pub fn norm_emoji(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    text.nfd()
        .filter(|c| !is_nonspacing_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .trim()
        .to_string()
}

pub fn is_emoji_char(value: &str) -> bool {
    let points: Vec<u32> = value.chars().map(|c| c as u32).collect();
    if points.is_empty() {
        return false;
    }
    if points.len() == 1 && (0x1F3FB..=0x1F3FF).contains(&points[0]) {
        return false;
    }
    if points.contains(&0x20E3) {
        return true;
    }
    if points.iter().any(|&p| (0x1F000..=0x1FAFF).contains(&p)) {
        return true;
    }
    if points.contains(&0xFE0F) {
        return true;
    }
    points.iter().any(|&p| {
        EMOJI_PRESENTATION_RANGES
            .iter()
            .any(|&(start, end)| (start..=end).contains(&p))
    })
}

#[derive(Deserialize)]
struct EmojiEntry {
    #[serde(rename = "char", default)]
    ch: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    pop: i64,
}

#[derive(Serialize)]
struct EmojiOut<'a> {
    #[serde(rename = "char")]
    ch: &'a str,
    name: &'a str,
    description: &'a str,
}

pub fn emoji(cfg: &LauncherPaths, query: &str) -> Value {
    let q = norm_emoji(query);
    let usage_map = load_counts(&cfg.emoji_usage_file);
    let usage_bonus = |ch: &str| -> i64 {
        let count = usage_map.get(ch).copied().unwrap_or(0).max(0);
        (count.saturating_mul(200)).min(1000)
    };

    let Ok(raw) = fs::read_to_string(&cfg.emoji_db_file) else {
        return json!({ "available": false, "items": [], "version": 1 });
    };
    let Ok(raw_list) = serde_json::from_str::<Vec<EmojiEntry>>(&raw) else {
        return json!({ "available": false, "items": [], "version": 1 });
    };

    let data: Vec<EmojiEntry> = raw_list
        .into_iter()
        .filter(|item| is_emoji_char(&item.ch))
        .collect();

    if q.is_empty() {
        let mut ranked: Vec<(i64, i64, i64, &EmojiEntry)> = data
            .iter()
            .map(|item| {
                let bonus = usage_bonus(&item.ch);
                (item.pop + bonus, bonus, item.pop, item)
            })
            .collect();
        ranked.sort_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)));
        let items: Vec<EmojiOut<'_>> = ranked
            .into_iter()
            .take(40)
            .map(|(_, _, _, x)| EmojiOut {
                ch: &x.ch,
                name: &x.name,
                description: &x.name,
            })
            .collect();
        return json!({ "available": true, "items": items, "version": 1 });
    }

    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(i64, i64, i64, i64, &EmojiEntry)> = Vec::new();
    for it in &data {
        let norm_name = norm_emoji(&it.name);
        let mut score = 0i64;

        if norm_name == q {
            score += 3000;
        } else if it.keywords.iter().any(|k| k == &q) {
            score += 2200;
        } else if norm_name.starts_with(&q) {
            score += 1500;
        } else if it.keywords.iter().any(|k| k.starts_with(&q)) {
            score += 1000;
        }

        if tokens.len() > 1 {
            let mut all_match = true;
            let mut token_score = 0i64;
            for &t in &tokens {
                if norm_name.contains(t) {
                    token_score += 350;
                } else if it.keywords.iter().any(|k| k.contains(t)) {
                    token_score += 300;
                } else if it.keywords.iter().any(|k| k.starts_with(t)) {
                    token_score += 250;
                } else {
                    all_match = false;
                    break;
                }
            }
            if all_match {
                score += 1200 + token_score;
            }
        } else if norm_name.contains(&q) {
            score += 400;
        } else if it.keywords.iter().any(|k| k.contains(&q)) {
            score += 300;
        }

        if score > 0 {
            let personal = usage_bonus(&it.ch);
            scored.push((score + it.pop + personal, score, personal, it.pop, it));
        }
    }

    scored.sort_by(|a, b| (b.0, b.1, b.2, b.3).cmp(&(a.0, a.1, a.2, a.3)));
    let items: Vec<EmojiOut<'_>> = scored
        .into_iter()
        .take(40)
        .map(|(_, _, _, _, it)| EmojiOut {
            ch: &it.ch,
            name: &it.name,
            description: &it.name,
        })
        .collect();
    json!({ "available": true, "items": items, "version": 1 })
}

pub fn windows() -> Value {
    let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let is_hypr = desktop.split(':').any(|part| part == "hyprland");
    let has_labwc = env::var("LABWC_PID").map(|v| !v.is_empty()).unwrap_or(false);
    if has_labwc || !is_hypr || paths::which("hyprctl").is_none() {
        return json!({ "available": false, "items": [], "version": 1 });
    }

    let Some((_, raw)) = run_with_timeout("hyprctl", &["clients", "-j"], Duration::from_secs(2)) else {
        return json!({ "available": true, "items": [], "version": 1 });
    };
    let Ok(clients) = serde_json::from_str::<Vec<Value>>(&raw) else {
        return json!({ "available": true, "items": [], "version": 1 });
    };

    let mut items = Vec::new();
    for client in clients {
        let Some(obj) = client.as_object() else {
            continue;
        };
        let Some(pid) = obj.get("pid").and_then(Value::as_i64).filter(|&p| p > 0) else {
            continue;
        };
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cls = obj
            .get("class")
            .or_else(|| obj.get("initialClass"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let address = obj
            .get("address")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let ws = obj.get("workspace").and_then(Value::as_object);
        let ws_id = ws.and_then(|w| w.get("id")).cloned().unwrap_or(Value::Null);
        let ws_name = ws
            .and_then(|w| w.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let display_title = if !title.is_empty() {
            title
        } else if !cls.is_empty() {
            cls.clone()
        } else {
            format!("PID {pid}")
        };
        let display_class = if !cls.is_empty() {
            cls
        } else {
            "unknown".to_string()
        };
        items.push(json!({
            "pid": pid,
            "title": display_title,
            "class": display_class,
            "address": address,
            "workspaceId": ws_id,
            "workspaceName": ws_name,
        }));
    }

    json!({ "available": true, "items": items, "version": 1 })
}

pub fn run_cli(args: &[String]) -> ExitCode {
    let cfg = LauncherPaths::default_xdg();
    let Some(action) = args.first().map(String::as_str) else {
        let mut m = Map::new();
        m.insert("error".to_string(), Value::String("missing action".to_string()));
        emit(m);
        return ExitCode::from(1);
    };

    let arg1 = args.get(1).map(String::as_str).unwrap_or("");
    let arg2 = args.get(2).map(String::as_str).unwrap_or("");

    let result = match action {
        "usage" => usage(&cfg),
        "bump" => bump(&cfg, arg1),
        "emoji-mark" => mark_emoji(&cfg, arg1),
        "files" => files(arg1),
        "clipboard-cache" => clipboard_cache(&cfg),
        "clipboard-snapshot" => {
            let limit = arg1.parse::<usize>().unwrap_or(200).clamp(1, 200);
            clipboard_snapshot(&cfg, limit)
        }
        "clipboard-capture-state" => clipboard_capture_state(&cfg),
        "clipboard-capture" => clipboard_capture_set(&cfg, arg1),
        "clipboard-restore" => clipboard_restore(&cfg, arg1, arg2),
        "clipboard-remove" => clipboard_remove(&cfg, arg1, arg2),
        "clipboard-open-image" => clipboard_open_image(&cfg, arg1, arg2),
        "clipboard-edit-image" => clipboard_edit_image(&cfg, arg1, arg2),
        "clipboard-thumbnails" => clipboard_thumbnails(&cfg, if arg1.is_empty() { "[]" } else { arg1 }),
        "emoji" => emoji(&cfg, arg1),
        "windows" => windows(),
        _ => {
            let mut m = Map::new();
            m.insert("error".to_string(), Value::String("unknown action".to_string()));
            emit(m);
            return ExitCode::from(1);
        }
    };

    println!(
        "{}",
        serde_json::to_string(&result).unwrap_or_else(|_| r#"{"version":1}"#.to_string())
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_launcher(label: &str) -> (PathBuf, LauncherPaths) {
        let root = std::env::temp_dir().join(format!(
            "lume_launcher_test_{label}_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let cfg = LauncherPaths::from_roots(
            &root.join("data"),
            &root.join("state"),
            &root.join("cache"),
        );
        (root, cfg)
    }

    #[test]
    fn emoji_ranking_filters_punctuation_and_boosts_usage() {
        let (root, mut cfg) = temp_launcher("emoji");
        fs::create_dir_all(&root).unwrap();
        let catalog = root.join("emojis.json");
        fs::write(
            &catalog,
            r#"[
                {"char": "[", "name": "Abertura", "keywords": ["abertura"], "pop": 9999},
                {"char": "🏽", "name": "Pele morena", "keywords": ["abertura", "pele"], "pop": 8888},
                {"char": "🪟", "name": "Janela", "keywords": ["abertura"], "pop": 0},
                {"char": "❤️", "name": "Coração vermelho", "keywords": ["coracao"], "pop": 500}
            ]"#,
        )
        .unwrap();
        cfg.emoji_db_file = catalog;

        let empty = emoji(&cfg, "");
        let chars: Vec<&str> = empty["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["char"].as_str().unwrap())
            .collect();
        assert_eq!(chars, vec!["❤️", "🪟"]);

        let searched = emoji(&cfg, "coração");
        assert_eq!(searched["items"][0]["char"], "❤️");

        mark_emoji(&cfg, "🪟");
        mark_emoji(&cfg, "🪟");
        mark_emoji(&cfg, "🪟");
        let ranked = emoji(&cfg, "");
        assert_eq!(ranked["items"][0]["char"], "🪟");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn usage_bump_persists_and_bounds() {
        let (root, cfg) = temp_launcher("usage");
        let res = bump(&cfg, "firefox");
        assert_eq!(res["usage"]["firefox"], 1);
        let res2 = usage(&cfg);
        assert_eq!(res2["usage"]["firefox"], 1);
        let _ = fs::remove_dir_all(root);
    }
}

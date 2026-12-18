//! Native XDG path migration (`shell.qml` boot) and lightweight bar/workspace/glass settings.

use crate::compositor::CompositorClient;
use crate::paths;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

const VERSION: u32 = 1;

// -----------------------------------------------------------------------------
// XDG Path Migration (replaces scripts/migrate-paths.py)
// -----------------------------------------------------------------------------

fn rewrite_notification_image_prefixes(notifications_dir: &Path) {
    let db_path = notifications_dir.join("notifications.db");
    if !db_path.is_file() || paths::is_symlink(&db_path) {
        return;
    }
    let resolved_dir = fs::canonicalize(notifications_dir)
        .unwrap_or_else(|_| notifications_dir.to_path_buf())
        .join("images");
    let new_prefix = resolved_dir.to_string_lossy().to_string();
    let old_dirs: Vec<String> = paths::legacy_siblings(notifications_dir)
        .into_iter()
        .map(|p| p.join("images").to_string_lossy().to_string())
        .collect();

    let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_WRITE) else {
        return;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    for old_prefix in &old_dirs {
        let like_pat = format!("{old_prefix}%");
        let _ = conn.execute(
            "UPDATE notifications SET image = replace(image, ?1, ?2) WHERE image LIKE ?3",
            rusqlite::params![old_prefix, &new_prefix, &like_pat],
        );
    }
}

pub fn migrate_all_xdg() -> Value {
    let mut migrated: Vec<String> = Vec::new();
    let mut symlinks: Vec<String> = Vec::new();

    let cfg = paths::config_dir();
    let st = paths::state_dir();
    let dt = paths::data_dir();
    let ca = paths::cache_dir();

    for rel in [
        "bar.json",
        "workspaces.json",
        "power/cpu-boost.json",
        "power/power-profile.json",
    ] {
        let target = cfg.join(rel);
        let (did, _) = paths::migrate_file_with_compat(&target, false);
        if did {
            migrated.push(target.to_string_lossy().to_string());
        }
    }

    let state_files: &[(&str, bool)] = &[
        ("adapters.json", false),
        ("chameleon-palette.json", false),
        ("clipboard-capture.json", false),
        ("current_palette.json", true),
        ("display-projection.json", false),
        ("fonts.json", false),
        ("glass.json", false),
        ("kitty-theme.conf", true),
        ("launcher-emoji-recent.json", false),
        ("launcher-emoji-usage.json", false),
        ("launcher-preferences.json", false),
        ("launcher-usage.json", false),
        ("nightlight.json", false),
        ("theme-manager.lock", false),
        ("theme.json", false),
        ("wallpaper-color-preferences.json", false),
        ("wallpaper.json", false),
        ("weather.json", false),
    ];
    for (rel, compat) in state_files {
        let target = st.join(rel);
        let (did, sym) = paths::migrate_file_with_compat(&target, *compat);
        if did {
            migrated.push(target.to_string_lossy().to_string());
        }
        if let Some(s) = sym {
            symlinks.push(s.to_string_lossy().to_string());
        }
    }

    for target in [
        st.join("ytdlp"),
        dt.join("clipboard"),
        dt.join("notifications"),
        ca.join("clipboard-thumbs"),
        ca.join("wallpaper-previews"),
    ] {
        if paths::migrate_dir_tracked(&target) {
            migrated.push(target.to_string_lossy().to_string());
        }
    }

    rewrite_notification_image_prefixes(&dt.join("notifications"));

    for rel in [
        "clipboard-index.json",
        "clipboard-change",
        "update.log",
        "update.status.json",
    ] {
        let target = ca.join(rel);
        let (did, _) = paths::migrate_file_with_compat(&target, false);
        if did {
            migrated.push(target.to_string_lossy().to_string());
        }
    }

    let legacy_power = paths::config_home().join("lumeshell/power");
    if legacy_power.is_dir() && fs::remove_dir(&legacy_power).is_ok() {
        if let Some(parent) = legacy_power.parent() {
            let _ = fs::remove_dir(parent);
        }
    } else if let Some(parent) = legacy_power.parent() {
        if parent.is_dir() {
            let _ = fs::remove_dir(parent);
        }
    }

    json!({
        "ok": true,
        "version": VERSION,
        "data": {
            "migrated": migrated,
            "symlinks": symlinks,
        },
        "error": Value::Null,
    })
}

pub fn migrate_paths_cli() -> (String, i32) {
    (migrate_all_xdg().to_string(), 0)
}

// -----------------------------------------------------------------------------
// Bar settings (replaces scripts/bar-settings.py)
// -----------------------------------------------------------------------------

const BAR_MODES: &[&str] = &["islands", "continuous", "omarchy", "transparent", "flat"];
const BAR_ZONES: &[&str] = &["left", "center", "right"];
const DEFAULT_ISLAND_SPACING: i64 = 6;
const MIN_ISLAND_SPACING: i64 = 0;
const MAX_ISLAND_SPACING: i64 = 24;
const BAR_MODULES: &[(&str, &str)] = &[
    ("start", "left"),
    ("workspaces", "left"),
    ("weather", "center"),
    ("clock", "center"),
    ("media", "right"),
    ("status", "right"),
    ("tray", "right"),
    ("network", "right"),
    ("bluetooth", "right"),
    ("printer", "right"),
    ("monitor", "right"),
    ("updates", "right"),
    ("battery", "right"),
    ("audio", "right"),
    ("notifications", "right"),
];
const DATE_FORMATS: &[&str] = &["dd/MM", "ddd dd/MM", "dd MMM", "ddd, dd MMM"];

fn is_standalone_default(mod_id: &str) -> bool {
    matches!(mod_id, "media" | "status")
}

fn group_flat_zone_modules(mods: &[String]) -> Vec<Vec<String>> {
    let mut islands: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for id in mods {
        if is_standalone_default(id) {
            if !current.is_empty() {
                islands.push(std::mem::take(&mut current));
            }
            islands.push(vec![id.clone()]);
        } else {
            current.push(id.clone());
        }
    }
    if !current.is_empty() {
        islands.push(current);
    }
    islands
}

fn default_bar_layout() -> Value {
    let mut map = Map::new();
    for zone in BAR_ZONES {
        let flat: Vec<String> = BAR_MODULES
            .iter()
            .filter(|(_, def_zone)| def_zone == zone)
            .map(|(m, _)| (*m).to_string())
            .collect();
        let islands = group_flat_zone_modules(&flat)
            .into_iter()
            .map(|island| Value::Array(island.into_iter().map(Value::String).collect()))
            .collect();
        map.insert((*zone).to_string(), Value::Array(islands));
    }
    map.insert("hidden".to_string(), Value::Array(Vec::new()));
    Value::Object(map)
}

fn default_bar_clock() -> Value {
    json!({
        "format24h": true,
        "showSeconds": false,
        "showDate": true,
        "dateFormat": "dd/MM",
        "showIcons": true,
    })
}

fn normalize_module_id(item: &Value) -> Option<String> {
    let mod_id = match item {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    BAR_MODULES
        .iter()
        .any(|(m, _)| *m == mod_id)
        .then_some(mod_id)
}

fn normalize_bar_layout(raw: Option<&Value>) -> Value {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return default_bar_layout();
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut zones: BTreeMap<&str, Vec<Vec<String>>> =
        BAR_ZONES.iter().map(|z| (*z, Vec::new())).collect();
    let mut hidden: Vec<String> = Vec::new();

    for zone in BAR_ZONES {
        let Some(arr) = obj.get(*zone).and_then(Value::as_array) else {
            continue;
        };
        if arr.iter().any(Value::is_array) {
            for entry in arr {
                let Some(island_arr) = entry.as_array() else {
                    continue;
                };
                let mut island = Vec::new();
                for item in island_arr {
                    if let Some(mod_id) = normalize_module_id(item) {
                        if seen.insert(mod_id.clone()) {
                            island.push(mod_id);
                        }
                    }
                }
                if let Some(list) = zones.get_mut(*zone) {
                    list.push(island);
                }
            }
        } else {
            let mut flat = Vec::new();
            for item in arr {
                if let Some(mod_id) = normalize_module_id(item) {
                    if seen.insert(mod_id.clone()) {
                        flat.push(mod_id);
                    }
                }
            }
            if let Some(list) = zones.get_mut(*zone) {
                *list = group_flat_zone_modules(&flat);
            }
        }
    }

    if let Some(arr) = obj.get("hidden").and_then(Value::as_array) {
        for item in arr {
            if let Some(mod_id) = normalize_module_id(item) {
                if seen.insert(mod_id.clone()) {
                    hidden.push(mod_id);
                }
            }
        }
    }

    for (mod_id, def_zone) in BAR_MODULES {
        if seen.contains(*mod_id) {
            continue;
        }
        seen.insert((*mod_id).to_string());
        if let Some(zone_islands) = zones.get_mut(*def_zone) {
            let last_standalone_only = zone_islands
                .last()
                .is_some_and(|last| !last.is_empty() && last.iter().all(|id| is_standalone_default(id)));
            if is_standalone_default(mod_id) || zone_islands.is_empty() || last_standalone_only {
                zone_islands.push(vec![(*mod_id).to_string()]);
            } else if let Some(last) = zone_islands.last_mut() {
                last.push((*mod_id).to_string());
            }
        }
    }

    let mut out = Map::new();
    for zone in BAR_ZONES {
        let arr = zones
            .remove(zone)
            .unwrap_or_default()
            .into_iter()
            .map(|island| Value::Array(island.into_iter().map(Value::String).collect()))
            .collect();
        out.insert((*zone).to_string(), Value::Array(arr));
    }
    out.insert(
        "hidden".to_string(),
        Value::Array(hidden.into_iter().map(Value::String).collect()),
    );
    Value::Object(out)
}

fn normalize_island_spacing(raw: Option<&Value>) -> i64 {
    let parsed = match raw {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64)),
        _ => None,
    };
    parsed
        .unwrap_or(DEFAULT_ISLAND_SPACING)
        .clamp(MIN_ISLAND_SPACING, MAX_ISLAND_SPACING)
}

fn normalize_bar_clock(raw: Option<&Value>) -> Value {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return default_bar_clock();
    };
    let raw_fmt = obj
        .get("dateFormat")
        .and_then(Value::as_str)
        .unwrap_or("dd/MM");
    let date_format = if DATE_FORMATS.contains(&raw_fmt) {
        raw_fmt
    } else {
        "dd/MM"
    };
    json!({
        "format24h": obj.get("format24h").and_then(json_bool).unwrap_or(true),
        "showSeconds": obj.get("showSeconds").and_then(json_bool).unwrap_or(false),
        "showDate": obj.get("showDate").and_then(json_bool).unwrap_or(true),
        "dateFormat": date_format,
        "showIcons": obj.get("showIcons").and_then(json_bool).unwrap_or(true),
    })
}

fn bar_config_file() -> std::path::PathBuf {
    let target = paths::config_dir().join("bar.json");
    paths::migrate_file(&target);
    target
}

fn read_bar_raw(file: &Path) -> Map<String, Value> {
    paths::migrate_file(file);
    fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn bar_surface_from(raw: &Map<String, Value>) -> String {
    let mode = raw.get("surface").and_then(Value::as_str).unwrap_or("islands");
    if BAR_MODES.contains(&mode) {
        mode.to_string()
    } else {
        "islands".to_string()
    }
}

fn write_bar_payload(
    file: &Path,
    surface: &str,
    layout: Option<Value>,
    clock: Option<Value>,
    island_spacing: i64,
) -> Result<(), String> {
    let mut payload = Map::new();
    payload.insert("version".to_string(), json!(VERSION));
    payload.insert("surface".to_string(), json!(surface));
    if let Some(l) = layout {
        if l != default_bar_layout() {
            payload.insert("layout".to_string(), l);
        }
    }
    if let Some(c) = clock {
        if c != default_bar_clock() {
            payload.insert("clock".to_string(), c);
        }
    }
    if island_spacing != DEFAULT_ISLAND_SPACING {
        payload.insert(
            "islandSpacing".to_string(),
            json!(island_spacing.clamp(MIN_ISLAND_SPACING, MAX_ISLAND_SPACING)),
        );
    }
    let text = format!("{}\n", Value::Object(payload));
    paths::write_atomic_private(file, text.as_bytes()).map_err(|e| e.to_string())
}

fn bar_state_payload(file: &Path, ok: bool, error: Option<&str>) -> Value {
    let raw = read_bar_raw(file);
    let mut map = Map::new();
    map.insert("ok".to_string(), json!(ok));
    map.insert("version".to_string(), json!(VERSION));
    map.insert("surface".to_string(), json!(bar_surface_from(&raw)));
    map.insert("layout".to_string(), normalize_bar_layout(raw.get("layout")));
    map.insert(
        "islandSpacing".to_string(),
        json!(normalize_island_spacing(raw.get("islandSpacing"))),
    );
    map.insert("clock".to_string(), normalize_bar_clock(raw.get("clock")));
    if let Some(err) = error {
        map.insert("error".to_string(), json!(err));
    }
    Value::Object(map)
}

pub fn bar_settings_at(file: &Path, args: &[String]) -> (String, i32) {
    let action = args.first().map(String::as_str).unwrap_or("get");
    match action {
        "get" => (bar_state_payload(file, true, None).to_string(), 0),
        "set" if args.len() == 2 => {
            let mode = args[1].as_str();
            if !BAR_MODES.contains(&mode) {
                return (
                    bar_state_payload(
                        file,
                        false,
                        Some("modo deve ser 'islands', 'continuous', 'omarchy', 'transparent' ou 'flat'"),
                    )
                    .to_string(),
                    1,
                );
            }
            let raw = read_bar_raw(file);
            let existing_layout = raw.get("layout").map(|l| normalize_bar_layout(Some(l)));
            let existing_clock = raw.get("clock").map(|c| normalize_bar_clock(Some(c)));
            let existing_spacing = normalize_island_spacing(raw.get("islandSpacing"));
            match write_bar_payload(file, mode, existing_layout, existing_clock, existing_spacing) {
                Ok(()) => (bar_state_payload(file, true, None).to_string(), 0),
                Err(e) => (bar_state_payload(file, false, Some(&e)).to_string(), 1),
            }
        }
        "set-layout" if args.len() == 2 => {
            let parsed = serde_json::from_str::<Value>(&args[1]);
            let Ok(val) = parsed else {
                return (
                    bar_state_payload(file, false, Some("JSON de layout inválido")).to_string(),
                    1,
                );
            };
            if !val.is_object() {
                return (
                    bar_state_payload(file, false, Some("layout deve ser um objeto JSON")).to_string(),
                    1,
                );
            }
            let raw = read_bar_raw(file);
            let mode = bar_surface_from(&raw);
            let existing_clock = raw.get("clock").map(|c| normalize_bar_clock(Some(c)));
            let existing_spacing = normalize_island_spacing(raw.get("islandSpacing"));
            let normalized = normalize_bar_layout(Some(&val));
            match write_bar_payload(file, &mode, Some(normalized), existing_clock, existing_spacing) {
                Ok(()) => (bar_state_payload(file, true, None).to_string(), 0),
                Err(e) => (bar_state_payload(file, false, Some(&e)).to_string(), 1),
            }
        }
        "set-island-spacing" if args.len() == 2 => {
            let parsed = args[1].trim().parse::<i64>();
            let Ok(spacing) = parsed else {
                return (
                    bar_state_payload(file, false, Some("espaçamento deve ser um número inteiro"))
                        .to_string(),
                    1,
                );
            };
            let raw = read_bar_raw(file);
            let mode = bar_surface_from(&raw);
            let existing_layout = raw.get("layout").map(|l| normalize_bar_layout(Some(l)));
            let existing_clock = raw.get("clock").map(|c| normalize_bar_clock(Some(c)));
            let clamped = spacing.clamp(MIN_ISLAND_SPACING, MAX_ISLAND_SPACING);
            match write_bar_payload(file, &mode, existing_layout, existing_clock, clamped) {
                Ok(()) => (bar_state_payload(file, true, None).to_string(), 0),
                Err(e) => (bar_state_payload(file, false, Some(&e)).to_string(), 1),
            }
        }
        "reset-layout" => {
            let raw = read_bar_raw(file);
            let mode = bar_surface_from(&raw);
            let existing_clock = raw.get("clock").map(|c| normalize_bar_clock(Some(c)));
            match write_bar_payload(file, &mode, None, existing_clock, DEFAULT_ISLAND_SPACING) {
                Ok(()) => (bar_state_payload(file, true, None).to_string(), 0),
                Err(e) => (bar_state_payload(file, false, Some(&e)).to_string(), 1),
            }
        }
        "set-clock" if args.len() == 2 => {
            let parsed = serde_json::from_str::<Value>(&args[1]);
            let Ok(val) = parsed else {
                return (
                    bar_state_payload(file, false, Some("JSON de relógio inválido")).to_string(),
                    1,
                );
            };
            if !val.is_object() {
                return (
                    bar_state_payload(file, false, Some("clock deve ser um objeto JSON")).to_string(),
                    1,
                );
            }
            let raw = read_bar_raw(file);
            let mode = bar_surface_from(&raw);
            let existing_layout = raw.get("layout").map(|l| normalize_bar_layout(Some(l)));
            let existing_spacing = normalize_island_spacing(raw.get("islandSpacing"));
            let normalized = normalize_bar_clock(Some(&val));
            match write_bar_payload(file, &mode, existing_layout, Some(normalized), existing_spacing) {
                Ok(()) => (bar_state_payload(file, true, None).to_string(), 0),
                Err(e) => (bar_state_payload(file, false, Some(&e)).to_string(), 1),
            }
        }
        "reset-clock" => {
            let raw = read_bar_raw(file);
            let mode = bar_surface_from(&raw);
            let existing_layout = raw.get("layout").map(|l| normalize_bar_layout(Some(l)));
            let existing_spacing = normalize_island_spacing(raw.get("islandSpacing"));
            match write_bar_payload(file, &mode, existing_layout, None, existing_spacing) {
                Ok(()) => (bar_state_payload(file, true, None).to_string(), 0),
                Err(e) => (bar_state_payload(file, false, Some(&e)).to_string(), 1),
            }
        }
        _ => (
            json!({
                "ok": false,
                "version": VERSION,
                "error": "Uso: bar-settings [get|set <modo>|set-layout <json>|set-island-spacing <int>|reset-layout|set-clock <json>|reset-clock]",
            })
            .to_string(),
            2,
        ),
    }
}

pub fn bar_settings_cli(args: &[String]) -> (String, i32) {
    bar_settings_at(&bar_config_file(), args)
}

// -----------------------------------------------------------------------------
// Workspace settings (replaces scripts/workspace-settings.py)
// -----------------------------------------------------------------------------

const MAX_WORKSPACES: i64 = 10;
const WS_NUMBER_MODES: &[&str] = &["auto", "subscript", "plain", "icon_only"];
const WS_BAR_POSITIONS: &[&str] = &["left", "center", "right"];

fn default_ws_config() -> Value {
    json!({
        "order": (1..=MAX_WORKSPACES).collect::<Vec<i64>>(),
        "icons": {},
        "numberMode": "auto",
        "barPosition": "left",
        "workspaceCount": MAX_WORKSPACES,
        "occupiedOnly": true,
    })
}

fn json_bool(val: &Value) -> Option<bool> {
    match val {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_f64().unwrap_or(0.0) != 0.0),
        Value::String(s) => Some(!s.is_empty()),
        Value::Array(a) => Some(!a.is_empty()),
        Value::Object(o) => Some(!o.is_empty()),
        Value::Null => Some(false),
    }
}

fn json_int(val: &Value) -> Option<i64> {
    match val {
        Value::Bool(_) => None,
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn normalize_ws_order(raw: Option<&Value>) -> Vec<i64> {
    let mut seen: HashSet<i64> = HashSet::new();
    let mut order: Vec<i64> = Vec::new();
    if let Some(arr) = raw.and_then(Value::as_array) {
        for item in arr {
            if let Some(num) = json_int(item) {
                if (1..=MAX_WORKSPACES).contains(&num) && seen.insert(num) {
                    order.push(num);
                }
            }
        }
    }
    for num in 1..=MAX_WORKSPACES {
        if seen.insert(num) {
            order.push(num);
        }
    }
    order
}

fn normalize_ws_icons(raw: Option<&Value>) -> Map<String, Value> {
    let mut sorted: BTreeMap<i64, String> = BTreeMap::new();
    if let Some(obj) = raw.and_then(Value::as_object) {
        for (k, v) in obj {
            let Ok(num) = k.trim().parse::<i64>() else {
                continue;
            };
            if !(1..=MAX_WORKSPACES).contains(&num) {
                continue;
            }
            let raw_str = match v {
                Value::String(s) => s.as_str(),
                Value::Null => "",
                _ => continue,
            };
            let trimmed = raw_str.trim();
            if trimmed.is_empty() {
                continue;
            }
            let capped: String = trimmed.chars().take(24).collect();
            sorted.insert(num, capped);
        }
    }
    let mut out = Map::new();
    for (k, v) in sorted {
        out.insert(k.to_string(), Value::String(v));
    }
    out
}

fn normalize_ws_config(raw: Option<&Value>) -> Value {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return default_ws_config();
    };
    let nm = obj
        .get("numberMode")
        .and_then(Value::as_str)
        .filter(|s| WS_NUMBER_MODES.contains(s))
        .unwrap_or("auto");
    let bp = obj
        .get("barPosition")
        .and_then(Value::as_str)
        .filter(|s| WS_BAR_POSITIONS.contains(s))
        .unwrap_or("left");
    let count = obj
        .get("workspaceCount")
        .and_then(json_int)
        .map(|n| n.clamp(1, MAX_WORKSPACES))
        .unwrap_or(MAX_WORKSPACES);
    let occupied = obj
        .get("occupiedOnly")
        .and_then(json_bool)
        .unwrap_or(true);

    json!({
        "order": normalize_ws_order(obj.get("order")),
        "icons": Value::Object(normalize_ws_icons(obj.get("icons"))),
        "numberMode": nm,
        "barPosition": bp,
        "workspaceCount": count,
        "occupiedOnly": occupied,
    })
}

fn read_ws_config(file: &Path) -> Value {
    paths::migrate_file(file);
    fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .map(|v| normalize_ws_config(Some(&v)))
        .unwrap_or_else(default_ws_config)
}

fn ws_response(ok: bool, cfg: &Value, error: Option<&str>) -> Value {
    let mut map = cfg.as_object().cloned().unwrap_or_default();
    map.insert("ok".to_string(), json!(ok));
    map.insert("version".to_string(), json!(VERSION));
    if let Some(err) = error {
        map.insert("error".to_string(), json!(err));
    }
    Value::Object(map)
}

pub fn workspace_settings_at(file: &Path, args: &[String]) -> (String, i32) {
    let action = args.first().map(String::as_str).unwrap_or("get");
    match action {
        "get" => (ws_response(true, &read_ws_config(file), None).to_string(), 0),
        "set" if args.len() == 2 => {
            let parsed = serde_json::from_str::<Value>(&args[1]);
            let Ok(val) = parsed else {
                return (
                    ws_response(false, &read_ws_config(file), Some("JSON de workspaces inválido"))
                        .to_string(),
                    1,
                );
            };
            if !val.is_object() {
                return (
                    ws_response(
                        false,
                        &read_ws_config(file),
                        Some("configuracao deve ser um objeto JSON"),
                    )
                    .to_string(),
                    1,
                );
            }
            let normalized = normalize_ws_config(Some(&val));
            let mut to_save = normalized.as_object().cloned().unwrap_or_default();
            to_save.insert("version".to_string(), json!(VERSION));
            let text = serde_json::to_string_pretty(&Value::Object(to_save))
                .map(|s| format!("{s}\n"))
                .unwrap_or_else(|_| "{}\n".to_string());
            match paths::write_atomic_private(file, text.as_bytes()) {
                Ok(()) => (ws_response(true, &normalized, None).to_string(), 0),
                Err(e) => (
                    ws_response(false, &read_ws_config(file), Some(&e.to_string())).to_string(),
                    1,
                ),
            }
        }
        "reset" => {
            paths::migrate_file(file);
            if file.exists() {
                if let Err(e) = fs::remove_file(file) {
                    return (
                        ws_response(false, &read_ws_config(file), Some(&e.to_string())).to_string(),
                        1,
                    );
                }
            }
            (ws_response(true, &default_ws_config(), None).to_string(), 0)
        }
        _ => (
            ws_response(
                false,
                &default_ws_config(),
                Some("Uso: workspace-settings [get|set <json>|reset]"),
            )
            .to_string(),
            2,
        ),
    }
}

pub fn workspace_settings_cli(args: &[String]) -> (String, i32) {
    let target = paths::config_dir().join("workspaces.json");
    workspace_settings_at(&target, args)
}

// -----------------------------------------------------------------------------
// Glass settings (replaces scripts/glass-settings.py)
// -----------------------------------------------------------------------------

const GLASS_DEFAULT_ALPHA: f64 = 0.68;
const GLASS_MIN_ALPHA: f64 = 0.35;
const GLASS_MAX_ALPHA: f64 = 0.90;
const GLASS_DEFAULT_BLUR: bool = true;

#[derive(Clone, Copy, Debug)]
struct GlassSettings {
    alpha: f64,
    blur: bool,
}

impl Default for GlassSettings {
    fn default() -> Self {
        Self {
            alpha: GLASS_DEFAULT_ALPHA,
            blur: GLASS_DEFAULT_BLUR,
        }
    }
}

fn read_glass_settings(file: &Path) -> GlassSettings {
    paths::migrate_file(file);
    let Ok(raw) = fs::read_to_string(file) else {
        return GlassSettings::default();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return GlassSettings::default();
    };
    let alpha = val
        .get("alpha")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(GLASS_MIN_ALPHA, GLASS_MAX_ALPHA))
        .unwrap_or(GLASS_DEFAULT_ALPHA);
    let blur = val
        .get("blur")
        .and_then(Value::as_bool)
        .unwrap_or(GLASS_DEFAULT_BLUR);
    GlassSettings { alpha, blur }
}

fn write_glass_settings(file: &Path, cfg: GlassSettings) -> std::io::Result<()> {
    let text = json!({
        "version": VERSION,
        "alpha": cfg.alpha,
        "blur": cfg.blur,
    })
    .to_string()
        + "\n";
    paths::write_atomic_private(file, text.as_bytes())
}

fn parse_bool_flag(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

pub fn glass_settings_with(
    file: &Path,
    args: &[String],
    apply_blur: &mut dyn FnMut(bool),
) -> (String, i32) {
    let action = args.first().map(String::as_str).unwrap_or("get");
    match action {
        "get" => {
            let cfg = read_glass_settings(file);
            (
                json!({
                    "ok": true,
                    "version": VERSION,
                    "alpha": cfg.alpha,
                    "blur": cfg.blur,
                })
                .to_string(),
                0,
            )
        }
        "sync" if args.len() == 1 => {
            let cfg = read_glass_settings(file);
            apply_blur(cfg.blur);
            (
                json!({
                    "ok": true,
                    "version": VERSION,
                    "alpha": cfg.alpha,
                    "blur": cfg.blur,
                })
                .to_string(),
                0,
            )
        }
        "set" if args.len() == 2 => {
            let parsed = args[1].trim().parse::<f64>();
            let Ok(num) = parsed else {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Valor alpha inválido"})
                        .to_string(),
                    1,
                );
            };
            if !num.is_finite() {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Valor alpha inválido"})
                        .to_string(),
                    1,
                );
            }
            let clamped = num.clamp(GLASS_MIN_ALPHA, GLASS_MAX_ALPHA);
            let alpha = (clamped * 100.0).round() / 100.0;
            let mut cfg = read_glass_settings(file);
            cfg.alpha = alpha;
            match write_glass_settings(file, cfg) {
                Ok(()) => (
                    json!({
                        "ok": true,
                        "version": VERSION,
                        "alpha": cfg.alpha,
                        "blur": cfg.blur,
                    })
                    .to_string(),
                    0,
                ),
                Err(e) => (
                    json!({"ok": false, "version": VERSION, "error": e.to_string()}).to_string(),
                    1,
                ),
            }
        }
        "set-blur" if args.len() == 2 => {
            let Some(blur) = parse_bool_flag(&args[1]) else {
                return (
                    json!({"ok": false, "version": VERSION, "error": "Valor de blur inválido"})
                        .to_string(),
                    2,
                );
            };
            let mut cfg = read_glass_settings(file);
            cfg.blur = blur;
            match write_glass_settings(file, cfg) {
                Ok(()) => {
                    apply_blur(cfg.blur);
                    (
                        json!({
                            "ok": true,
                            "version": VERSION,
                            "alpha": cfg.alpha,
                            "blur": cfg.blur,
                        })
                        .to_string(),
                        0,
                    )
                }
                Err(e) => (
                    json!({"ok": false, "version": VERSION, "error": e.to_string()}).to_string(),
                    1,
                ),
            }
        }
        _ => (
            json!({"ok": false, "version": VERSION, "error": "Uso: glass-settings [get|sync|set <alpha>|set-blur <0|1>]"})
                .to_string(),
            2,
        ),
    }
}

pub fn glass_settings_at(file: &Path, args: &[String]) -> (String, i32) {
    glass_settings_with(file, args, &mut |_| {})
}

pub fn glass_settings_cli(args: &[String]) -> (String, i32) {
    let target = paths::state_dir().join("glass.json");
    glass_settings_with(&target, args, &mut CompositorClient::set_shell_layer_blur)
}

// -----------------------------------------------------------------------------
// Font settings
// -----------------------------------------------------------------------------

const FONT_DEFAULT_UI: &str = "Adwaita Sans";
const FONT_DEFAULT_MONO: &str = "JetBrainsMono Nerd Font";
const FONT_DEFAULT_SCALE: f64 = 1.0;
const FONT_MIN_SCALE: f64 = 0.85;
const FONT_MAX_SCALE: f64 = 1.30;
const FONT_MAX_NAME_LEN: usize = 128;

#[derive(Clone, Debug, PartialEq)]
struct FontSettings {
    ui_font: String,
    mono_font: String,
    scale: f64,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            ui_font: FONT_DEFAULT_UI.to_string(),
            mono_font: FONT_DEFAULT_MONO.to_string(),
            scale: FONT_DEFAULT_SCALE,
        }
    }
}

fn sanitize_font_name(raw: Option<&str>, fallback: &str) -> String {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return fallback.to_string();
    }
    trimmed.chars().take(FONT_MAX_NAME_LEN).collect()
}

fn sanitize_font_scale(raw: Option<f64>) -> f64 {
    let valid = raw.filter(|n| n.is_finite()).unwrap_or(FONT_DEFAULT_SCALE);
    let clamped = valid.clamp(FONT_MIN_SCALE, FONT_MAX_SCALE);
    (clamped * 100.0).round() / 100.0
}

fn font_settings_payload(cfg: &FontSettings) -> Value {
    json!({
        "ok": true,
        "version": VERSION,
        "uiFont": cfg.ui_font,
        "monoFont": cfg.mono_font,
        "scale": cfg.scale,
    })
}

fn read_font_settings(file: &Path) -> FontSettings {
    paths::migrate_file(file);
    let Ok(raw) = fs::read_to_string(file) else {
        return FontSettings::default();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return FontSettings::default();
    };
    FontSettings {
        ui_font: sanitize_font_name(val.get("uiFont").and_then(Value::as_str), FONT_DEFAULT_UI),
        mono_font: sanitize_font_name(
            val.get("monoFont").and_then(Value::as_str),
            FONT_DEFAULT_MONO,
        ),
        scale: sanitize_font_scale(val.get("scale").and_then(Value::as_f64)),
    }
}

fn write_font_settings(file: &Path, cfg: &FontSettings) -> std::io::Result<()> {
    let text = json!({
        "version": VERSION,
        "uiFont": cfg.ui_font,
        "monoFont": cfg.mono_font,
        "scale": cfg.scale,
    })
    .to_string()
        + "\n";
    paths::write_atomic_private(file, text.as_bytes())
}

fn parse_fc_list_output(raw: &str) -> (Vec<String>, Vec<String>) {
    let mut ui_set: BTreeMap<String, String> = BTreeMap::new();
    let mut mono_set: BTreeMap<String, String> = BTreeMap::new();
    for line in raw.lines() {
        let mut parts = line.splitn(2, '\t');
        let family = parts.next().unwrap_or("").trim();
        let spacing = parts.next().unwrap_or("").trim();
        if family.is_empty() || family.chars().any(char::is_control) {
            continue;
        }
        let lower = family.to_ascii_lowercase();
        if lower == "noto color emoji" {
            continue;
        }
        let clean = family.chars().take(FONT_MAX_NAME_LEN).collect::<String>();
        if spacing == "100" {
            mono_set.entry(lower).or_insert(clean);
        } else {
            ui_set.entry(lower).or_insert(clean);
        }
    }
    (
        ui_set.into_values().collect(),
        mono_set.into_values().collect(),
    )
}

fn list_installed_fonts() -> (String, i32) {
    match std::process::Command::new("fc-list")
        .args([":", "--format=%{family[0]}\\t%{spacing}\\n"])
        .output()
    {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let (ui_fonts, mono_fonts) = parse_fc_list_output(&stdout);
            (
                json!({
                    "ok": true,
                    "version": VERSION,
                    "uiFonts": ui_fonts,
                    "monoFonts": mono_fonts,
                })
                .to_string(),
                0,
            )
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let err = if stderr.is_empty() {
                "Falha ao listar fontes do sistema".to_string()
            } else {
                stderr
            };
            (
                json!({"ok": false, "version": VERSION, "error": err}).to_string(),
                1,
            )
        }
        Err(e) => (
            json!({"ok": false, "version": VERSION, "error": e.to_string()}).to_string(),
            1,
        ),
    }
}

pub fn font_settings_at(file: &Path, args: &[String]) -> (String, i32) {
    let action = args.first().map(String::as_str).unwrap_or("get");
    match action {
        "get" => {
            let cfg = read_font_settings(file);
            (font_settings_payload(&cfg).to_string(), 0)
        }
        "list-fonts" if args.len() == 1 => list_installed_fonts(),
        "set" if args.len() == 2 => {
            let Ok(payload) = serde_json::from_str::<Value>(&args[1]) else {
                return (
                    json!({"ok": false, "version": VERSION, "error": "JSON inválido de tipografia"})
                        .to_string(),
                    1,
                );
            };
            let Some(obj) = payload.as_object() else {
                return (
                    json!({"ok": false, "version": VERSION, "error": "JSON inválido de tipografia"})
                        .to_string(),
                    1,
                );
            };
            let mut cfg = read_font_settings(file);
            if let Some(ui_val) = obj.get("uiFont") {
                cfg.ui_font = sanitize_font_name(ui_val.as_str(), FONT_DEFAULT_UI);
            }
            if let Some(mono_val) = obj.get("monoFont") {
                cfg.mono_font = sanitize_font_name(mono_val.as_str(), FONT_DEFAULT_MONO);
            }
            if let Some(scale_val) = obj.get("scale") {
                let Some(num) = scale_val.as_f64().filter(|n| n.is_finite()) else {
                    return (
                        json!({"ok": false, "version": VERSION, "error": "Escala de fonte inválida"})
                            .to_string(),
                        1,
                    );
                };
                cfg.scale = sanitize_font_scale(Some(num));
            }
            match write_font_settings(file, &cfg) {
                Ok(()) => (font_settings_payload(&cfg).to_string(), 0),
                Err(e) => (
                    json!({"ok": false, "version": VERSION, "error": e.to_string()}).to_string(),
                    1,
                ),
            }
        }
        "reset" if args.len() == 1 => {
            let cfg = FontSettings::default();
            match write_font_settings(file, &cfg) {
                Ok(()) => (font_settings_payload(&cfg).to_string(), 0),
                Err(e) => (
                    json!({"ok": false, "version": VERSION, "error": e.to_string()}).to_string(),
                    1,
                ),
            }
        }
        _ => (
            json!({"ok": false, "version": VERSION, "error": "Uso: font-settings [get|list-fonts|set <json>|reset]"})
                .to_string(),
            2,
        ),
    }
}

pub fn font_settings_cli(args: &[String]) -> (String, i32) {
    let target = paths::state_dir().join("fonts.json");
    font_settings_at(&target, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lume_session_settings_{label}_{}_{}",
            std::process::id(),
            paths::now_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn bar_settings_roundtrip_and_clock_layout_normalization() {
        let root = temp_dir("bar");
        let file = root.join("bar.json");

        let (out_def, rc) = bar_settings_at(&file, &["get".to_string()]);
        assert_eq!(rc, 0);
        let v: Value = serde_json::from_str(&out_def).unwrap();
        assert_eq!(v["surface"], "islands");
        assert_eq!(v["islandSpacing"], 6);
        assert_eq!(v["layout"]["left"], json!([["start", "workspaces"]]));
        assert_eq!(v["clock"]["dateFormat"], "dd/MM");

        let (_, rc_bad) = bar_settings_at(&file, &["set".to_string(), "free".to_string()]);
        assert_eq!(rc_bad, 1);

        let (out_set, rc_ok) = bar_settings_at(&file, &["set".to_string(), "transparent".to_string()]);
        assert_eq!(rc_ok, 0);
        assert_eq!(serde_json::from_str::<Value>(&out_set).unwrap()["surface"], "transparent");

        // Legacy flat layout migrates preserving standalone media/status islands and order.
        let (out_mig, rc_mig) = bar_settings_at(
            &file,
            &[
                "set-layout".to_string(),
                r#"{"left":["clock","start"],"center":["media","workspaces"],"right":["audio","battery"],"hidden":["weather"]}"#.to_string(),
            ],
        );
        assert_eq!(rc_mig, 0);
        let mig_v: Value = serde_json::from_str(&out_mig).unwrap();
        assert_eq!(mig_v["layout"]["left"], json!([["clock", "start"]]));
        assert_eq!(mig_v["layout"]["center"], json!([["media"], ["workspaces"]]));
        assert_eq!(mig_v["layout"]["hidden"], json!(["weather"]));

        // Explicit nested multi-island layout + empty island + clamped spacing round-trip.
        let (out_nested, rc_nested) = bar_settings_at(
            &file,
            &[
                "set-layout".to_string(),
                r#"{"left":[["start"],["workspaces"],[]],"center":[["weather","clock"]],"right":[["network","bluetooth"],["battery","audio"]],"hidden":[]}"#.to_string(),
            ],
        );
        assert_eq!(rc_nested, 0);
        let nest_v: Value = serde_json::from_str(&out_nested).unwrap();
        assert_eq!(nest_v["layout"]["left"], json!([["start"], ["workspaces"], []]));

        let (out_sp, rc_sp) = bar_settings_at(
            &file,
            &["set-island-spacing".to_string(), "99".to_string()],
        );
        assert_eq!(rc_sp, 0);
        assert_eq!(serde_json::from_str::<Value>(&out_sp).unwrap()["islandSpacing"], 24);

        let (out_reset, rc_reset) = bar_settings_at(&file, &["reset-layout".to_string()]);
        assert_eq!(rc_reset, 0);
        let rst_l: Value = serde_json::from_str(&out_reset).unwrap();
        assert_eq!(rst_l["islandSpacing"], 6);
        assert_eq!(rst_l["layout"]["left"], json!([["start", "workspaces"]]));

        let (out_clk, rc_clk) = bar_settings_at(
            &file,
            &[
                "set-clock".to_string(),
                r#"{"format24h":false,"showSeconds":true,"dateFormat":"bad-fmt"}"#.to_string(),
            ],
        );
        assert_eq!(rc_clk, 0);
        let clk_v: Value = serde_json::from_str(&out_clk).unwrap();
        assert_eq!(clk_v["clock"]["format24h"], false);
        assert_eq!(clk_v["clock"]["showSeconds"], true);
        assert_eq!(clk_v["clock"]["dateFormat"], "dd/MM");

        let (out_rst, _) = bar_settings_at(&file, &["reset-clock".to_string()]);
        assert_eq!(
            serde_json::from_str::<Value>(&out_rst).unwrap()["clock"]["format24h"],
            true
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn workspace_and_glass_settings_clamp_and_sanitize() {
        let root = temp_dir("ws_glass");
        let ws_file = root.join("workspaces.json");
        let (ws_out, rc) = workspace_settings_at(
            &ws_file,
            &[
                "set".to_string(),
                r#"{"order":[3,1,3,99,0],"icons":{"1":" term ","11":"drop"},"numberMode":"invalid","workspaceCount":99,"occupiedOnly":false}"#.to_string(),
            ],
        );
        assert_eq!(rc, 0);
        let v: Value = serde_json::from_str(&ws_out).unwrap();
        assert_eq!(v["order"], json!([3, 1, 2, 4, 5, 6, 7, 8, 9, 10]));
        assert_eq!(v["icons"], json!({"1": "term"}));
        assert_eq!(v["numberMode"], "auto");
        assert_eq!(v["workspaceCount"], 10);
        assert_eq!(v["occupiedOnly"], false);

        let glass_file = root.join("glass.json");
        let mut blur_calls = Vec::new();
        let (g_def, gd_rc) = glass_settings_with(&glass_file, &["get".to_string()], &mut |b| blur_calls.push(b));
        assert_eq!(gd_rc, 0);
        assert_eq!(serde_json::from_str::<Value>(&g_def).unwrap()["blur"], true);
        let (g_set, g_rc) = glass_settings_at(&glass_file, &["set".to_string(), "0.99".to_string()]);
        assert_eq!(g_rc, 0);
        let g_set_v: Value = serde_json::from_str(&g_set).unwrap();
        assert_eq!(g_set_v["alpha"], 0.9);
        assert_eq!(g_set_v["blur"], true);
        let (g_blur, gb_rc) = glass_settings_with(
            &glass_file,
            &["set-blur".to_string(), "0".to_string()],
            &mut |b| blur_calls.push(b),
        );
        assert_eq!(gb_rc, 0);
        let g_blur_v: Value = serde_json::from_str(&g_blur).unwrap();
        assert_eq!(g_blur_v["blur"], false);
        assert_eq!(g_blur_v["alpha"], 0.9);
        let (g_sync, gs_rc) = glass_settings_with(
            &glass_file,
            &["sync".to_string()],
            &mut |b| blur_calls.push(b),
        );
        assert_eq!(gs_rc, 0);
        assert_eq!(serde_json::from_str::<Value>(&g_sync).unwrap()["blur"], false);
        assert_eq!(blur_calls, vec![false, false]);
        let (_, g_bad_blur_rc) = glass_settings_at(&glass_file, &["set-blur".to_string(), "nope".to_string()]);
        assert_eq!(g_bad_blur_rc, 2);
        let (g_nan, g_nan_rc) = glass_settings_at(&glass_file, &["set".to_string(), "NaN".to_string()]);
        assert_eq!(g_nan_rc, 1);
        assert_eq!(serde_json::from_str::<Value>(&g_nan).unwrap()["ok"], false);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn migrate_file_compat_creates_symlink_and_rewrites_sqlite_prefixes() {
        let root = temp_dir("xdg_mig");
        let old_dir = root.join("quickshell/notifications");
        let new_dir = root.join("lume-shell/notifications");
        fs::create_dir_all(old_dir.join("images")).unwrap();
        let db_path = old_dir.join("notifications.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE notifications (id INTEGER PRIMARY KEY, image TEXT)",
            [],
        )
        .unwrap();
        let old_img = old_dir.join("images/foo.png");
        conn.execute(
            "INSERT INTO notifications (image) VALUES (?1)",
            [old_img.to_string_lossy().as_ref()],
        )
        .unwrap();
        drop(conn);

        assert!(paths::migrate_dir_tracked(&new_dir));
        rewrite_notification_image_prefixes(&new_dir);

        let conn2 = Connection::open(new_dir.join("notifications.db")).unwrap();
        let updated: String = conn2
            .query_row("SELECT image FROM notifications LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert!(updated.contains("lume-shell/notifications/images/foo.png"), "{updated}");
        assert!(!old_dir.exists());

        // Compat symlink test
        let compat_old = root.join("st/quickshell/current_palette.json");
        fs::create_dir_all(compat_old.parent().unwrap()).unwrap();
        fs::write(&compat_old, "{}\n").unwrap();
        let compat_new = root.join("st/lume-shell/current_palette.json");
        let (did, sym) = paths::migrate_file_with_compat(&compat_new, true);
        assert!(did);
        assert!(compat_new.is_file());
        assert_eq!(sym, Some(compat_old.clone()));
        assert!(paths::is_symlink(&compat_old));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn font_settings_roundtrip_clamp_and_fc_list_parse() {
        let root = temp_dir("fonts");
        let file = root.join("fonts.json");

        let (def_out, def_rc) = font_settings_at(&file, &["get".to_string()]);
        assert_eq!(def_rc, 0);
        let def_v: Value = serde_json::from_str(&def_out).unwrap();
        assert_eq!(def_v["uiFont"], "Adwaita Sans");
        assert_eq!(def_v["monoFont"], "JetBrainsMono Nerd Font");
        assert_eq!(def_v["scale"], 1.0);

        let (set_out, set_rc) = font_settings_at(
            &file,
            &[
                "set".to_string(),
                r#"{"uiFont":" Aptos ","monoFont":"Adwaita Mono","scale":2.5}"#.to_string(),
            ],
        );
        assert_eq!(set_rc, 0);
        let set_v: Value = serde_json::from_str(&set_out).unwrap();
        assert_eq!(set_v["uiFont"], "Aptos");
        assert_eq!(set_v["monoFont"], "Adwaita Mono");
        assert_eq!(set_v["scale"], 1.3);

        let (low_out, low_rc) = font_settings_at(
            &file,
            &["set".to_string(), r#"{"scale":0.12}"#.to_string()],
        );
        assert_eq!(low_rc, 0);
        let low_v: Value = serde_json::from_str(&low_out).unwrap();
        assert_eq!(low_v["uiFont"], "Aptos");
        assert_eq!(low_v["scale"], 0.85);

        let (_, bad_rc) = font_settings_at(
            &file,
            &["set".to_string(), r#"{"scale":"nope"}"#.to_string()],
        );
        assert_eq!(bad_rc, 1);

        let (rst_out, rst_rc) = font_settings_at(&file, &["reset".to_string()]);
        assert_eq!(rst_rc, 0);
        let rst_v: Value = serde_json::from_str(&rst_out).unwrap();
        assert_eq!(rst_v["uiFont"], "Adwaita Sans");
        assert_eq!(rst_v["monoFont"], "JetBrainsMono Nerd Font");
        assert_eq!(rst_v["scale"], 1.0);

        let (ui_fonts, mono_fonts) = parse_fc_list_output(
            "Adwaita Sans\t\naptos\t\nAptos\t\nAdwaita Mono\t100\nNoto Color Emoji\t100\n",
        );
        assert_eq!(ui_fonts, vec!["Adwaita Sans", "aptos"]);
        assert_eq!(mono_fonts, vec!["Adwaita Mono"]);

        let _ = fs::remove_dir_all(root);
    }
}

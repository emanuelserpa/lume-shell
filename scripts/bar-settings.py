#!/usr/bin/env python3
"""Read and persist the bar's visual surface and module layout preferences."""

import json
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lume_paths import config_dir, migrate_file

CONFIG_DIR = config_dir()
CONFIG_FILE = CONFIG_DIR / "bar.json"
MODES = {"islands", "continuous", "omarchy", "transparent", "flat"}
DEFAULT_MODE = "islands"

ZONES = ("left", "center", "right")
MODULES = (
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
)
KNOWN_MODULES = {module_id: default_zone for module_id, default_zone in MODULES}


def default_layout():
    layout = {zone: [] for zone in ZONES}
    for module_id, zone in MODULES:
        layout[zone].append(module_id)
    return layout


def normalize_layout(raw_layout):
    if not isinstance(raw_layout, dict):
        return default_layout()
    seen = set()
    normalized = {zone: [] for zone in ZONES}
    for zone in ZONES:
        items = raw_layout.get(zone, [])
        if not isinstance(items, list):
            continue
        for item in items:
            module_id = str(item or "")
            if module_id in KNOWN_MODULES and module_id not in seen:
                seen.add(module_id)
                normalized[zone].append(module_id)
    for module_id, default_zone in MODULES:
        if module_id not in seen:
            seen.add(module_id)
            normalized[default_zone].append(module_id)
    return normalized


def _read_raw():
    migrate_file(CONFIG_FILE)
    try:
        data = json.loads(CONFIG_FILE.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (FileNotFoundError, OSError, ValueError, TypeError, AttributeError):
        return {}


def read_mode():
    mode = _read_raw().get("surface", DEFAULT_MODE)
    return mode if mode in MODES else DEFAULT_MODE


def read_layout():
    raw_layout = _read_raw().get("layout")
    return normalize_layout(raw_layout)


def _write_payload(surface, layout=None):
    migrate_file(CONFIG_FILE)
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    payload = {"version": 1, "surface": surface}
    if layout is not None and layout != default_layout():
        payload["layout"] = layout
    temporary = CONFIG_FILE.with_suffix(".json.tmp")
    temporary.write_text(json.dumps(payload) + "\n", encoding="utf-8")
    temporary.replace(CONFIG_FILE)


def write_mode(mode):
    if mode not in MODES:
        raise ValueError("modo deve ser 'islands', 'continuous', 'omarchy', 'transparent' ou 'flat'")
    raw = _read_raw()
    existing_layout = normalize_layout(raw.get("layout")) if "layout" in raw else None
    _write_payload(mode, existing_layout)


def write_layout(raw_layout):
    if not isinstance(raw_layout, dict):
        raise ValueError("layout deve ser um objeto JSON")
    normalized = normalize_layout(raw_layout)
    _write_payload(read_mode(), normalized)
    return normalized


def reset_layout():
    defaults = default_layout()
    _write_payload(read_mode(), None)
    return defaults


def main(argv):
    action = argv[1] if len(argv) > 1 else "get"
    if action == "get":
        print(json.dumps({"ok": True, "version": 1, "surface": read_mode(), "layout": read_layout()}))
        return 0
    if action == "set" and len(argv) == 3:
        try:
            write_mode(argv[2])
            print(json.dumps({"ok": True, "version": 1, "surface": argv[2], "layout": read_layout()}))
            return 0
        except (OSError, ValueError) as error:
            print(json.dumps({"ok": False, "version": 1, "error": str(error)}))
            return 1
    if action == "set-layout" and len(argv) == 3:
        try:
            layout = write_layout(json.loads(argv[2]))
            print(json.dumps({"ok": True, "version": 1, "surface": read_mode(), "layout": layout}))
            return 0
        except (OSError, ValueError, TypeError) as error:
            print(json.dumps({"ok": False, "version": 1, "error": str(error)}))
            return 1
    if action == "reset-layout":
        try:
            layout = reset_layout()
            print(json.dumps({"ok": True, "version": 1, "surface": read_mode(), "layout": layout}))
            return 0
        except OSError as error:
            print(json.dumps({"ok": False, "version": 1, "error": str(error)}))
            return 1
    print(json.dumps({
        "ok": False,
        "version": 1,
        "error": "Uso: bar-settings.py [get|set <modo>|set-layout <json>|reset-layout]",
    }))
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))

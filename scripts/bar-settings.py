#!/usr/bin/env python3
"""Read and persist the bar's visual surface, module layout, and clock preferences."""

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
BUCKETS = ("left", "center", "right", "hidden")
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
DATE_FORMATS = {"dd/MM", "ddd dd/MM", "dd MMM", "ddd, dd MMM"}


def default_layout():
    layout = {bucket: [] for bucket in BUCKETS}
    for module_id, zone in MODULES:
        layout[zone].append(module_id)
    return layout


def default_clock():
    return {
        "format24h": True,
        "showSeconds": False,
        "showDate": True,
        "dateFormat": "dd/MM",
        "showIcons": True,
    }


def normalize_layout(raw_layout):
    if not isinstance(raw_layout, dict):
        return default_layout()
    seen = set()
    normalized = {bucket: [] for bucket in BUCKETS}
    for bucket in BUCKETS:
        items = raw_layout.get(bucket, [])
        if not isinstance(items, list):
            continue
        for item in items:
            module_id = str(item or "")
            if module_id in KNOWN_MODULES and module_id not in seen:
                seen.add(module_id)
                normalized[bucket].append(module_id)
    for module_id, default_zone in MODULES:
        if module_id not in seen:
            seen.add(module_id)
            normalized[default_zone].append(module_id)
    return normalized


def normalize_clock(raw_clock):
    defaults = default_clock()
    if not isinstance(raw_clock, dict):
        return defaults
    date_format = str(raw_clock.get("dateFormat", defaults["dateFormat"]))
    if date_format not in DATE_FORMATS:
        date_format = defaults["dateFormat"]
    return {
        "format24h": bool(raw_clock.get("format24h", defaults["format24h"])),
        "showSeconds": bool(raw_clock.get("showSeconds", defaults["showSeconds"])),
        "showDate": bool(raw_clock.get("showDate", defaults["showDate"])),
        "dateFormat": date_format,
        "showIcons": bool(raw_clock.get("showIcons", defaults["showIcons"])),
    }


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
    return normalize_layout(_read_raw().get("layout"))


def read_clock():
    return normalize_clock(_read_raw().get("clock"))


def _write_payload(surface, layout=None, clock=None):
    migrate_file(CONFIG_FILE)
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    payload = {"version": 1, "surface": surface}
    if layout is not None and layout != default_layout():
        payload["layout"] = layout
    if clock is not None and clock != default_clock():
        payload["clock"] = clock
    temporary = CONFIG_FILE.with_suffix(".json.tmp")
    temporary.write_text(json.dumps(payload) + "\n", encoding="utf-8")
    temporary.replace(CONFIG_FILE)


def write_mode(mode):
    if mode not in MODES:
        raise ValueError("modo deve ser 'islands', 'continuous', 'omarchy', 'transparent' ou 'flat'")
    raw = _read_raw()
    existing_layout = normalize_layout(raw.get("layout")) if "layout" in raw else None
    existing_clock = normalize_clock(raw.get("clock")) if "clock" in raw else None
    _write_payload(mode, existing_layout, existing_clock)


def write_layout(raw_layout):
    if not isinstance(raw_layout, dict):
        raise ValueError("layout deve ser um objeto JSON")
    normalized = normalize_layout(raw_layout)
    raw = _read_raw()
    existing_clock = normalize_clock(raw.get("clock")) if "clock" in raw else None
    _write_payload(read_mode(), normalized, existing_clock)
    return normalized


def reset_layout():
    defaults = default_layout()
    raw = _read_raw()
    existing_clock = normalize_clock(raw.get("clock")) if "clock" in raw else None
    _write_payload(read_mode(), None, existing_clock)
    return defaults


def write_clock(raw_clock):
    if not isinstance(raw_clock, dict):
        raise ValueError("clock deve ser um objeto JSON")
    normalized = normalize_clock(raw_clock)
    raw = _read_raw()
    existing_layout = normalize_layout(raw.get("layout")) if "layout" in raw else None
    _write_payload(read_mode(), existing_layout, normalized)
    return normalized


def reset_clock():
    defaults = default_clock()
    raw = _read_raw()
    existing_layout = normalize_layout(raw.get("layout")) if "layout" in raw else None
    _write_payload(read_mode(), existing_layout, None)
    return defaults


def _state_payload(ok=True, error=None):
    data = {
        "ok": ok,
        "version": 1,
        "surface": read_mode(),
        "layout": read_layout(),
        "clock": read_clock(),
    }
    if error is not None:
        data["error"] = error
    return data


def main(argv):
    action = argv[1] if len(argv) > 1 else "get"
    if action == "get":
        print(json.dumps(_state_payload(True)))
        return 0
    if action == "set" and len(argv) == 3:
        try:
            write_mode(argv[2])
            print(json.dumps(_state_payload(True)))
            return 0
        except (OSError, ValueError) as error:
            print(json.dumps(_state_payload(False, str(error))))
            return 1
    if action == "set-layout" and len(argv) == 3:
        try:
            write_layout(json.loads(argv[2]))
            print(json.dumps(_state_payload(True)))
            return 0
        except (OSError, ValueError, TypeError) as error:
            print(json.dumps(_state_payload(False, str(error))))
            return 1
    if action == "reset-layout":
        try:
            reset_layout()
            print(json.dumps(_state_payload(True)))
            return 0
        except OSError as error:
            print(json.dumps(_state_payload(False, str(error))))
            return 1
    if action == "set-clock" and len(argv) == 3:
        try:
            write_clock(json.loads(argv[2]))
            print(json.dumps(_state_payload(True)))
            return 0
        except (OSError, ValueError, TypeError) as error:
            print(json.dumps(_state_payload(False, str(error))))
            return 1
    if action == "reset-clock":
        try:
            reset_clock()
            print(json.dumps(_state_payload(True)))
            return 0
        except OSError as error:
            print(json.dumps(_state_payload(False, str(error))))
            return 1
    print(json.dumps({
        "ok": False,
        "version": 1,
        "error": "Uso: bar-settings.py [get|set <modo>|set-layout <json>|reset-layout|set-clock <json>|reset-clock]",
    }))
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))

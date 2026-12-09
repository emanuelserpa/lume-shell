#!/usr/bin/env python3
"""Read and persist workspace layout and icon preferences."""

import json
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lume_paths import config_dir, migrate_file

VERSION = 1
MAX_WORKSPACES = 10
DEFAULT_ORDER = list(range(1, MAX_WORKSPACES + 1))
NUMBER_MODES = {"auto", "subscript", "plain", "icon_only"}
BAR_POSITIONS = {"left", "center", "right"}

CONFIG_DIR = config_dir()
CONFIG_FILE = CONFIG_DIR / "workspaces.json"


def default_config():
    return {
        "order": list(DEFAULT_ORDER),
        "icons": {},
        "numberMode": "auto",
        "barPosition": "left",
        "workspaceCount": MAX_WORKSPACES,
        "occupiedOnly": True,
    }


def _normalize_order(raw_order):
    seen = set()
    normalized = []
    if isinstance(raw_order, list):
        for item in raw_order:
            if isinstance(item, bool):
                continue
            try:
                num = int(item)
            except (TypeError, ValueError):
                continue
            if 1 <= num <= MAX_WORKSPACES and num not in seen:
                seen.add(num)
                normalized.append(num)
    for num in DEFAULT_ORDER:
        if num not in seen:
            normalized.append(num)
    return normalized


def _normalize_icons(raw_icons):
    if not isinstance(raw_icons, dict):
        return {}
    normalized = {}
    for key, value in raw_icons.items():
        if isinstance(key, bool):
            continue
        try:
            num = int(key)
        except (TypeError, ValueError):
            continue
        if not (1 <= num <= MAX_WORKSPACES):
            continue
        text = str(value if value is not None else "").strip()
        if not text:
            continue
        normalized[str(num)] = text[:24]
    return {str(k): normalized[str(k)] for k in sorted(int(x) for x in normalized)}


def _normalize_count(raw_count):
    if isinstance(raw_count, bool):
        return MAX_WORKSPACES
    try:
        count = int(raw_count)
    except (TypeError, ValueError):
        return MAX_WORKSPACES
    return max(1, min(MAX_WORKSPACES, count))


def normalize_config(raw):
    defaults = default_config()
    if not isinstance(raw, dict):
        return defaults
    number_mode = raw.get("numberMode", defaults["numberMode"])
    if number_mode not in NUMBER_MODES:
        number_mode = defaults["numberMode"]
    bar_position = raw.get("barPosition", defaults["barPosition"])
    if bar_position not in BAR_POSITIONS:
        bar_position = defaults["barPosition"]
    return {
        "order": _normalize_order(raw.get("order")),
        "icons": _normalize_icons(raw.get("icons")),
        "numberMode": number_mode,
        "barPosition": bar_position,
        "workspaceCount": _normalize_count(raw.get("workspaceCount", MAX_WORKSPACES)),
        "occupiedOnly": bool(raw.get("occupiedOnly", True)),
    }


def read_config():
    migrate_file(CONFIG_FILE)
    try:
        data = json.loads(CONFIG_FILE.read_text(encoding="utf-8"))
        return normalize_config(data)
    except (FileNotFoundError, OSError, ValueError, TypeError, AttributeError):
        return default_config()


def write_config(raw):
    if not isinstance(raw, dict):
        raise ValueError("configuracao deve ser um objeto JSON")
    normalized = normalize_config(raw)
    migrate_file(CONFIG_FILE)
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    temporary = CONFIG_FILE.with_suffix(".json.tmp")
    payload = {"version": VERSION, **normalized}
    temporary.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    temporary.replace(CONFIG_FILE)
    return normalized


def reset_config():
    defaults = default_config()
    migrate_file(CONFIG_FILE)
    if CONFIG_FILE.exists():
        CONFIG_FILE.unlink()
    return defaults


def _response(ok, config, error=None):
    payload = {"ok": ok, "version": VERSION, **config}
    if error is not None:
        payload["error"] = error
    return payload


def main(argv=None):
    args = argv if argv is not None else sys.argv
    action = args[1] if len(args) > 1 else "get"

    if action == "get":
        print(json.dumps(_response(True, read_config()), ensure_ascii=False))
        return 0

    if action == "set" and len(args) == 3:
        try:
            raw = json.loads(args[2])
            saved = write_config(raw)
            print(json.dumps(_response(True, saved), ensure_ascii=False))
            return 0
        except (OSError, ValueError, TypeError) as error:
            print(json.dumps(_response(False, read_config(), str(error)), ensure_ascii=False))
            return 1

    if action == "reset":
        try:
            defaults = reset_config()
            print(json.dumps(_response(True, defaults), ensure_ascii=False))
            return 0
        except OSError as error:
            print(json.dumps(_response(False, read_config(), str(error)), ensure_ascii=False))
            return 1

    print(json.dumps(
        _response(False, default_config(), "Uso: workspace-settings.py [get|set <json>|reset]"),
        ensure_ascii=False,
    ))
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))

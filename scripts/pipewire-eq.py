#!/usr/bin/env python3
"""JSON adapter for native PipeWire headphone EQ via filter-chain.service.

Internal ThinkPad speaker EQ stays managed separately as the silent default
device tuning in ~/.config/pipewire/pipewire.conf.d/. This helper only manages
headphone EQ profiles discovered from ~/.config/pipewire/eq-*.txt.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

EXCLUDED_PRESETS = {"thinkpad-speakers"}
DEFAULT_TARGET_SINK = "alsa_output.pci-0000_07_00.6.HiFi__Headphones__sink"
CONF_FILENAME = "22-eq-headphones.conf"
LAST_PRESET_FILENAME = "eq-headphones-last"
TARGET_CACHE_FILENAME = "eq-headphones-target"
SERVICE_NAME = "filter-chain.service"

KNOWN_LABELS = {
    "mega5est": "Mega5EST",
    "moondrop-aria": "Moondrop Aria",
}

FILEPATH_RE = re.compile(r'equalizer\.filepath\s*=\s*"([^"]+)"')
VALID_ID_RE = re.compile(r"^[a-z0-9][a-z0-9._-]*$")


def pipewire_dir() -> Path:
    config_home = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    return config_home / "pipewire"


def conf_file(base_dir: Path | None = None) -> Path:
    root = base_dir if base_dir is not None else pipewire_dir()
    return root / "filter-chain.conf.d" / CONF_FILENAME


def last_preset_file(base_dir: Path | None = None) -> Path:
    root = base_dir if base_dir is not None else pipewire_dir()
    return root / LAST_PRESET_FILENAME


def target_cache_file(base_dir: Path | None = None) -> Path:
    root = base_dir if base_dir is not None else pipewire_dir()
    return root / TARGET_CACHE_FILENAME


def preset_label(preset_id: str) -> str:
    if preset_id in KNOWN_LABELS:
        return KNOWN_LABELS[preset_id]
    parts = [p for p in re.split(r"[-_]+", preset_id) if p]
    return " ".join(p.capitalize() for p in parts) or preset_id


def discover_presets(base_dir: Path | None = None) -> list[dict[str, str]]:
    root = base_dir if base_dir is not None else pipewire_dir()
    if not root.is_dir():
        return []
    found: list[dict[str, str]] = []
    for path in sorted(root.glob("eq-*.txt")):
        if not path.is_file():
            continue
        stem = path.stem
        if not stem.startswith("eq-"):
            continue
        preset_id = stem[3:].strip().lower()
        if not preset_id or preset_id in EXCLUDED_PRESETS:
            continue
        if not VALID_ID_RE.match(preset_id):
            continue
        found.append({"id": preset_id, "label": preset_label(preset_id), "path": str(path)})
    return found


def active_preset_id(base_dir: Path | None = None) -> str:
    cfg = conf_file(base_dir)
    if not cfg.is_file():
        return ""
    try:
        text = cfg.read_text(encoding="utf-8")
    except OSError:
        return ""
    match = FILEPATH_RE.search(text)
    if not match:
        return ""
    stem = Path(match.group(1)).stem
    return stem[3:].strip().lower() if stem.startswith("eq-") else ""


def read_last_preset(base_dir: Path | None = None) -> str:
    path = last_preset_file(base_dir)
    if not path.is_file():
        return ""
    try:
        value = path.read_text(encoding="utf-8").strip().lower()
    except OSError:
        return ""
    return value if VALID_ID_RE.match(value) else ""


def write_last_preset(preset_id: str, base_dir: Path | None = None) -> None:
    path = last_preset_file(base_dir)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(preset_id + "\n", encoding="utf-8")
    tmp.replace(path)


def detect_headphone_sink(base_dir: Path | None = None) -> str:
    cache = target_cache_file(base_dir)
    if shutil.which("pactl"):
        try:
            proc = subprocess.run(
                ["pactl", "list", "sinks", "short"],
                capture_output=True,
                text=True,
                timeout=3,
                check=False,
            )
            if proc.returncode == 0:
                for line in proc.stdout.splitlines():
                    cols = line.split("\t")
                    if len(cols) >= 2 and "HiFi__Headphones__sink" in cols[1]:
                        sink = cols[1].strip()
                        try:
                            cache.parent.mkdir(parents=True, exist_ok=True)
                            cache.write_text(sink + "\n", encoding="utf-8")
                        except OSError:
                            pass
                        return sink
        except (OSError, subprocess.SubprocessError):
            pass
    if cache.is_file():
        try:
            cached = cache.read_text(encoding="utf-8").strip()
            if cached:
                return cached
        except OSError:
            pass
    return DEFAULT_TARGET_SINK


def pipewire_escape(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"')


def render_config(preset_path: str, label: str, target_sink: str) -> str:
    ep = pipewire_escape(preset_path)
    desc = pipewire_escape(f"EQ · {label}")
    target = pipewire_escape(target_sink)
    return (
        "# Managed by lume-shell (scripts/pipewire-eq.py).\n"
        "# Native PipeWire smart EQ for headphones via filter-chain.service.\n"
        "context.modules = [\n"
        "    { name = libpipewire-module-parametric-equalizer\n"
        "        args = {\n"
        f'            equalizer.filepath    = "{ep}"\n'
        f'            equalizer.description = "{desc}"\n'
        "            audio.channels        = 2\n"
        "            audio.position        = [ FL FR ]\n"
        "            capture.props = {\n"
        '                node.name           = "effect_input.eq_headphones"\n'
        "                media.class         = Audio/Sink\n"
        "                filter.smart        = true\n"
        '                filter.smart.name   = "eq_headphones"\n'
        f'                filter.smart.target = {{ node.name = "{target}" }}\n'
        "            }\n"
        "            playback.props = {\n"
        '                node.name           = "effect_output.eq_headphones"\n'
        "                node.passive        = true\n"
        "                node.dont-fallback  = true\n"
        "                node.linger         = true\n"
        "            }\n"
        "        }\n"
        "    }\n"
        "]\n"
    )


def run_systemctl(*args: str) -> None:
    proc = subprocess.run(
        ["systemctl", "--user", *args],
        capture_output=True,
        text=True,
        timeout=5,
        check=False,
    )
    if proc.returncode != 0:
        msg = (proc.stderr or proc.stdout).strip() or f"systemctl {' '.join(args)} falhou."
        raise RuntimeError(msg)


def service_active() -> bool:
    if not shutil.which("systemctl"):
        return False
    try:
        proc = subprocess.run(
            ["systemctl", "--user", "is-active", "--quiet", SERVICE_NAME],
            timeout=3,
            check=False,
        )
        return proc.returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def build_status(base_dir: Path | None = None) -> dict:
    presets = discover_presets(base_dir)
    ids = {p["id"]: p["label"] for p in presets}
    active = active_preset_id(base_dir)
    if active not in ids:
        active = ""
    last = read_last_preset(base_dir)
    if last not in ids:
        last = presets[0]["id"] if presets else ""
    enabled = bool(active) and service_active()
    return {
        "ok": True,
        "available": bool(shutil.which("systemctl")) and bool(presets),
        "enabled": enabled,
        "active": active,
        "active_label": ids.get(active, ""),
        "last_preset": last,
        "presets": [{"id": p["id"], "label": p["label"]} for p in presets],
        "target_sink": detect_headphone_sink(base_dir),
    }


def apply_preset(preset_id: str, base_dir: Path | None = None) -> dict:
    presets = discover_presets(base_dir)
    match = next((p for p in presets if p["id"] == preset_id.strip().lower()), None)
    if match is None:
        raise ValueError(f"Perfil de EQ não encontrado: {preset_id}")
    target = detect_headphone_sink(base_dir)
    cfg = conf_file(base_dir)
    cfg.parent.mkdir(parents=True, exist_ok=True)
    tmp = cfg.with_suffix(".tmp")
    tmp.write_text(render_config(match["path"], match["label"], target), encoding="utf-8")
    tmp.replace(cfg)
    write_last_preset(match["id"], base_dir)
    if service_active():
        run_systemctl("restart", SERVICE_NAME)
    else:
        run_systemctl("enable", "--now", SERVICE_NAME)
    return build_status(base_dir)


def disable_eq(base_dir: Path | None = None) -> dict:
    current = active_preset_id(base_dir)
    if current:
        write_last_preset(current, base_dir)
    cfg = conf_file(base_dir)
    if cfg.exists():
        cfg.unlink()
    if service_active():
        run_systemctl("stop", SERVICE_NAME)
    return build_status(base_dir)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("status")
    sub.add_parser("off")
    setter = sub.add_parser("set")
    setter.add_argument("preset")
    args = parser.parse_args(argv)
    try:
        if args.action == "status":
            result = build_status()
        elif args.action == "off":
            result = disable_eq()
        elif args.action == "set":
            result = apply_preset(args.preset)
        else:
            raise ValueError("Ação desconhecida.")
    except (OSError, RuntimeError, ValueError) as exc:
        result = {"ok": False, "available": False, "error": str(exc)}
    print(json.dumps(result, ensure_ascii=False))
    return 0 if result.get("ok") else 1


if __name__ == "__main__":
    sys.exit(main())

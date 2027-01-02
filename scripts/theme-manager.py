#!/usr/bin/env python3
"""
Theme Manager for Lume Shell.
Manages theme definitions and persistence in ~/.local/state/lume-shell/theme.json.
Output envelope adheres strictly to {"ok": bool, "error": str | None, ...}.
"""

import argparse
import colorsys
import configparser
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from command_utils import detect_current_wallpaper as _detect_current_wallpaper_impl
from lume_paths import config_home as lume_config_home, ensure_compat_symlink, legacy_siblings, migrate_file, state_dir, state_home
from theme_colors import (
    brighten_hex,
    darken_hex,
    desaturate_hex,
    generate_harmonized_semantics,
    hex_to_rgb,
    hsl_to_hex,
    linear_to_srgb,
    oklch_to_rgb,
    rgb_to_hex,
    rgb_to_oklch,
    srgb_to_linear,
)
from theme_catalog import (
    DEFAULT_THEME,
    GHOSTTY_THEME_MAP,
    LEGACY_THEMES,
    OFFICIAL_FAMILIES,
    OFFICIAL_THEMES,
    REMOVED_PROPRIETARY_THEMES,
    THEMES,
    resolve_theme_id,
    theme_origin,
)
from theme_schema import (
    ThemeValidationError,
    discover_user_themes,
    export_package_dict,
    import_theme_package,
    remove_user_theme,
    user_themes_dir,
    validate_theme_package,
)
from theme_system.chameleon import (
    compute_top_luminance,
    get_chameleon_fallback as _chameleon_fallback_impl,
    material_chameleon_variant,
    material_tonal_spot_roles as _material_tonal_spot_roles_impl,
    resolve_ansi_palette,
    wallpaper_candidates as _wallpaper_candidates,
    wallpaper_identity as _wallpaper_identity,
)
from theme_system.diagnostics import (
    adapter_destination_and_ownership as _adapter_dest_ownership_impl,
    build_diagnose_report as _build_diagnose_report_impl,
    build_integrations_list as _build_integrations_list_impl,
    detect_compositor_info as _detect_compositor_info,
    format_diagnose_human,
)
from theme_system.palettes import (
    OMARCHY_HEADER_PREFIX,
    accent_color_name as _accent_color_name,
    build_breeze_colors,
    build_qt_scheme_text as _build_qt_scheme_text,
    build_qtengine_colors,
    chameleon_derived as _chameleon_derived,
    libadwaita_recolor_css,
    omarchy_semantic_colors as _omarchy_semantic_colors,
    omarchy_theme_contents,
    readable_contrast_on as _readable_contrast_on,
    recolor_css_template as _recolor_css_template,
    recolor_svg_text as _recolor_svg_text,
    relative_luminance as _relative_luminance,
)
from theme_system.ownership import (
    UnsafeDestinationError,
    atomic_write_text,
    check_safe_destination,
    check_standalone_write_permission,
    get_ownership_record,
    has_explicit_lume_marker,
    is_lume_mousepad_xml,
    prune_managed_directory_safely,
    read_ownership_store,
    remove_managed_file_safely,
    remove_ownership_record,
    save_ownership_record,
    sha256_file,
    sha256_text,
    update_ini_section_keys_preserving,
)
from theme_system.preferences import (
    ADAPTER_CATALOG,
    ADAPTER_CATALOG_MAP,
    EXTERNAL_ADAPTER_IDS,
    authorize_adapter_operation,
    inspect_adapter_evidence,
    load_adapter_preferences_report,
    save_adapter_preferences_file,
)
from theme_system.qt_environment import (
    _qt_plugin_dirs,
    _read_ini_appearance_value,
    _read_systemd_user_qt_env,
    detect_qt_environment,
)
from theme_system.qt_adapters import (
    restore_qt_live_environment as _restore_qt_live_environment,
    sync_kdeglobals as _sync_kdeglobals_impl,
    sync_qt_environment_dropin as _sync_qt_environment_dropin,
    sync_qtct_config as _sync_qtct_config,
)

STATE_DIR = state_dir()
STATE_FILE = STATE_DIR / "theme.json"
CHAMELEON_PALETTE_FILE = STATE_DIR / "chameleon-palette.json"
WALLPAPER_COLOR_PREFS_FILE = STATE_DIR / "wallpaper-color-preferences.json"
CANONICAL_PALETTE_FILE = STATE_DIR / "current_palette.json"
ADAPTERS_FILE = STATE_DIR / "adapters.json"
ADAPTER_PREFS_FILE = STATE_DIR / "adapter-preferences.json"
_DEFAULT_STATE_DIR = STATE_DIR
_DEFAULT_ADAPTER_PREFS_FILE = ADAPTER_PREFS_FILE
CACHE_DIR = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache"))
DEFAULT_WALLPAPER_PATH = CACHE_DIR / "current_wallpaper"
HYPR_CACHE_DIR = CACHE_DIR / "hypr"
HYPR_THEME_LUA = HYPR_CACHE_DIR / "theme.lua"
HYPRLOCK_COLORS_CONF = HYPR_CACHE_DIR / "hyprlock_colors.conf"
CONFIG_DIR = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))

def is_hyprland_session() -> bool:
    return (not os.environ.get("LABWC_PID")
            and "hyprland" in os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":"))


def is_mango_session() -> bool:
    desktops = os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":")
    return "mango" in desktops or bool(os.environ.get("MANGO_INSTANCE_SIGNATURE"))


SWAY_CACHE_DIR = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "sway"
SWAY_THEME_CONF = SWAY_CACHE_DIR / "theme.conf"


def is_sway_session() -> bool:
    desktops = os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":")
    return "sway" in desktops or "swayfx" in desktops or bool(os.environ.get("SWAYSOCK"))

GHOSTTY_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "ghostty" / "config"
GHOSTTY_THEMES_DIR = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "ghostty" / "themes"
KITTY_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "kitty" / "kitty.conf"
KITTY_THEME_FILE = STATE_DIR / "kitty-theme.conf"
KITTY_RUNTIME_DIR = Path(os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}"))
FASTFETCH_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "fastfetch" / "config.jsonc"
MANGO_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "mango" / "config.conf"
OMARCHY_COLORS_PATH = state_home() / "omarchy" / "current" / "theme" / "colors.toml"
FLUXER_HEADER_PREFIX = "/* Generated by Lume Shell Theme Manager (Fluxer)"
FLUXER_THEME_FILE = STATE_DIR / "fluxer-theme.css"
GTK_THEMES_DIR = Path.home() / ".themes"
_DEFAULT_GTK_THEMES_DIR = GTK_THEMES_DIR
GTK4_MANAGED_BEGIN = "/* BEGIN Lume Shell libadwaita integration */"
GTK4_MANAGED_END = "/* END Lume Shell libadwaita integration */"
REGREET_SHARE_DIR = Path("/var/lib/lume-greeter")



_readable_on = _readable_contrast_on


def get_chameleon_fallback(variant: str = "chameleon"):
    return _chameleon_fallback_impl(variant, vendor_dir=str(SCRIPT_DIR / "vendor"))


def material_tonal_spot_roles(source_hex: str, is_dark: bool = True) -> dict:
    return _material_tonal_spot_roles_impl(source_hex, is_dark=is_dark, vendor_dir=str(SCRIPT_DIR / "vendor"))


def detect_current_wallpaper() -> str | None:
    """Detecta o wallpaper ativo via daemons Wayland/Hyprpaper ou cache local."""
    return _detect_current_wallpaper_impl(
        DEFAULT_WALLPAPER_PATH,
        state_file=STATE_DIR / "wallpaper.json",
    )


def _wallpaper_color_preference(path):
    try:
        prefs = json.loads(WALLPAPER_COLOR_PREFS_FILE.read_text(encoding="utf-8"))
        return prefs.get(_wallpaper_identity(path))
    except Exception:
        return None


def _save_wallpaper_color_preference(path, color):
    try:
        prefs = json.loads(WALLPAPER_COLOR_PREFS_FILE.read_text(encoding="utf-8"))
    except Exception:
        prefs = {}
    prefs[_wallpaper_identity(path)] = color
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    tmp = WALLPAPER_COLOR_PREFS_FILE.with_suffix(".tmp")
    tmp.write_text(json.dumps(prefs, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    tmp.replace(WALLPAPER_COLOR_PREFS_FILE)


def extract_chameleon_palette(wallpaper_path=None, target_variant="chameleon", source_color=None, persist=True):
    """
    Escolhe uma cor do wallpaper e gera três esquemas Material Tonal Spot:
    normal, claro e OLED. Salva os tokens em
    ~/.local/state/lume-shell/chameleon-palette.json.
    """
    target = str(target_variant or "chameleon").strip().lower()
    detected = wallpaper_path or detect_current_wallpaper()
    path = Path(detected) if detected else DEFAULT_WALLPAPER_PATH
    if not path.is_file():
        if CHAMELEON_PALETTE_FILE.is_file():
            try:
                cached = json.loads(CHAMELEON_PALETTE_FILE.read_text(encoding="utf-8"))
                if target in cached.get("variants", {}):
                    return cached["variants"][target]
                return cached
            except Exception:
                pass
        return get_chameleon_fallback(target)

    try:
        from PIL import Image

        img = Image.open(path).convert("RGB")
        top_lum = compute_top_luminance(img)

        # Transparência dinâmica adaptada à luminosidade de fundo
        if top_lum >= 0.65:
            bg_alpha = 0.90
        elif top_lum >= 0.45:
            bg_alpha = 0.86
        elif top_lum >= 0.25:
            bg_alpha = 0.82
        else:
            bg_alpha = 0.78

        thumb = img.resize((160, 160))
        quantized = thumb.quantize(colors=48, method=Image.Quantize.MEDIANCUT)
        palette_raw = quantized.getpalette()[:48 * 3]
        colors_freq = quantized.getcolors(160 * 160) or []

        chromatic_candidates = []
        for count, idx in colors_freq:
            r, g, b = palette_raw[idx * 3], palette_raw[idx * 3 + 1], palette_raw[idx * 3 + 2]
            L, C, h = rgb_to_oklch(r, g, b)
            # Ignora quase-brancos, pretos absolutos e tons desprovidos de croma
            if C >= 0.02 and 0.10 <= L <= 0.90:
                score = C * 3.0 + (1.0 - abs(L - 0.65) * 1.5) + math.log1p(count) * 0.15
                chromatic_candidates.append((score, L, C, h, count, (r, g, b)))

        chromatic_candidates.sort(key=lambda x: x[0], reverse=True)
        if chromatic_candidates:
            best = chromatic_candidates[0]
            dom_h = best[3]
        else:
            dom_h = 220.0  # Fallback: azul ardósia

        sem_tonal = generate_harmonized_semantics(dom_h, 1.1)
        sem_light = generate_harmonized_semantics(dom_h, 0.95, is_light=True)
        selected_color = source_color or _wallpaper_color_preference(path)
        source_hex = selected_color.lower() if selected_color else (
            "#{:02x}{:02x}{:02x}".format(*(chromatic_candidates[0][5] if chromatic_candidates else (90, 130, 170))))
        material_roles = material_tonal_spot_roles(source_hex)
        material_roles_light = material_tonal_spot_roles(source_hex, is_dark=False)
        wp_stat = path.stat()

        variants_map = {
            "chameleon": material_chameleon_variant(
                "chameleon", source_hex, material_roles, path, wp_stat.st_mtime,
                bg_alpha, sem_tonal),
            "chameleon-light": material_chameleon_variant(
                "chameleon-light", source_hex, material_roles_light, path,
                wp_stat.st_mtime, 0.94, sem_light),
            "chameleon-oled": material_chameleon_variant(
                "chameleon-oled", source_hex, material_roles, path,
                wp_stat.st_mtime, 0.96, sem_tonal),
        }

        palette_payload = {
            "wallpaper": str(path),
            "wallpaper_mtime": wp_stat.st_mtime,
            "algorithm": "material-tonal-spot-2021-v2",
            "top_luminance": top_lum,
            "dominant_hue": dom_h,
            "variants": variants_map,
            **variants_map["chameleon"],
        }

        # Also copy to DEFAULT_WALLPAPER_PATH if different so cache stays updated
        if persist and path != DEFAULT_WALLPAPER_PATH:
            try:
                import shutil
                shutil.copy2(path, DEFAULT_WALLPAPER_PATH)
            except Exception:
                pass

        if persist:
            STATE_DIR.mkdir(parents=True, exist_ok=True)
            temp_file = CHAMELEON_PALETTE_FILE.with_suffix(".tmp")
            temp_file.write_text(json.dumps(palette_payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            temp_file.replace(CHAMELEON_PALETTE_FILE)

        curr = read_current_theme_id()
        if persist and curr.startswith("chameleon"):
            active_var = variants_map.get(curr, variants_map["chameleon"])
            try:
                generate_ghostty_chameleon_theme(active_var)
                sync_ghostty_theme(curr, palette=active_var)
            except Exception:
                pass
            sync_kitty_theme(curr, palette=active_var)

        return variants_map.get(target, variants_map["chameleon"])
    except Exception:
        return get_chameleon_fallback(target)


_UNSET = object()


def get_chameleon_palette(variant_id: str = "chameleon", wallpaper_path: object = _UNSET):
    v = str(variant_id or "chameleon").strip().lower()
    active_wp = detect_current_wallpaper() if wallpaper_path is _UNSET else wallpaper_path
    if active_wp and Path(active_wp).is_file():
        wp_path = Path(active_wp)
        if CHAMELEON_PALETTE_FILE.is_file():
            try:
                cached = json.loads(CHAMELEON_PALETTE_FILE.read_text(encoding="utf-8"))
                if (cached.get("algorithm") == "material-tonal-spot-2021-v2" and
                    cached.get("wallpaper") == str(wp_path) and
                    cached.get("wallpaper_mtime") == wp_path.stat().st_mtime and
                    cached.get("sourceColor") == (_wallpaper_color_preference(wp_path) or cached.get("sourceColor"))):
                    if v in cached.get("variants", {}):
                        return cached["variants"][v]
                    return cached
            except Exception:
                pass
        return extract_chameleon_palette(wp_path, target_variant=v)
    if CHAMELEON_PALETTE_FILE.is_file():
        try:
            cached = json.loads(CHAMELEON_PALETTE_FILE.read_text(encoding="utf-8"))
            if v in cached.get("variants", {}):
                return cached["variants"][v]
            return cached
        except Exception:
            pass
    return extract_chameleon_palette(target_variant=v)


def generate_ghostty_theme_file(theme_name: str, palette: dict, themes_dir: Path | None = None) -> Path:
    """
    Gera um arquivo de tema customizado para o Ghostty (~/.config/ghostty/themes/<theme_name>).
    """
    t_dir = themes_dir if themes_dir is not None else GHOSTTY_THEMES_DIR
    theme_file = t_dir / theme_name
    t_dir.mkdir(parents=True, exist_ok=True)
    term = resolve_ansi_palette(palette)
    lines = [f"{OMARCHY_HEADER_PREFIX} — ghostty ({theme_name})."]
    lines.extend(f"palette = {index}={value}" for index, value in enumerate(term["palette"]))
    lines.extend([
        f"background = {term['background']}",
        f"foreground = {term['foreground']}",
        f"cursor-color = {term['cursor']}",
        f"cursor-text = {term['cursorText']}",
        f"selection-background = {term['selectionBackground']}",
        f"selection-foreground = {term['selectionForeground']}",
    ])
    content = "\n".join(lines) + "\n"
    ok, reason = _write_owned_text_file("ghostty", theme_file, content)
    if not ok:
        raise UnsafeDestinationError(reason or f"Arquivo Ghostty '{theme_file}' preservado.")
    return theme_file


def generate_ghostty_chameleon_theme(palette: dict | None = None, themes_dir: Path | None = None) -> Path:
    """
    Gera o arquivo de tema customizado do Ghostty (~/.config/ghostty/themes/chameleon)
    com base nas cores extraídas da paleta Chameleon.
    """
    p = palette or get_chameleon_palette(read_current_theme_id())
    return generate_ghostty_theme_file("chameleon", p, themes_dir=themes_dir)


def _reserved_registry_kwargs() -> dict[str, set[str]]:
    return {
        "reserved_official_ids": set(OFFICIAL_THEMES.keys()),
        "reserved_legacy_ids": set(LEGACY_THEMES.keys()),
        "reserved_deprecated_ids": set(REMOVED_PROPRIETARY_THEMES.keys()),
        "reserved_family_ids": {str(f["id"]).lower() for f in OFFICIAL_FAMILIES},
    }


def _runtime_themes_context() -> tuple[dict[str, dict], list[dict], list[dict]]:
    """Return merged (themes_map, user_families, user_errors) from built-ins + XDG user dir."""
    user_themes, user_families, user_errors = discover_user_themes(
        **_reserved_registry_kwargs()
    )
    merged = dict(THEMES)
    merged.update(user_themes)
    return merged, user_families, user_errors


def _resolve_runtime_theme_id(raw_id: str, all_themes: dict[str, dict] | None = None) -> tuple[str, str, str | None]:
    tid = str(raw_id or "").strip().lower()
    if all_themes and tid in all_themes and all_themes[tid].get("origin") == "user":
        return tid, "user", None
    return resolve_theme_id(tid)


def read_theme_state_details():
    """Return (raw_id, resolved_id, origin, migration_notice) without modifying theme.json."""
    raw_id = ""
    try:
        if STATE_FILE.is_file() and not STATE_FILE.is_symlink():
            data = json.loads(STATE_FILE.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                raw_id = str(data.get("theme", "")).strip().lower()
    except Exception:
        raw_id = ""
    all_themes, _, _ = _runtime_themes_context()
    resolved, origin, notice = _resolve_runtime_theme_id(raw_id, all_themes)
    return raw_id, resolved, origin, notice


def read_current_theme_id():
    _, resolved, _, _ = read_theme_state_details()
    return resolved


def build_catalog_payload(current_id: str, include_legacy: bool = False) -> dict:
    active_wp = detect_current_wallpaper()
    for cid in ["chameleon", "chameleon-light", "chameleon-oled"]:
        info = get_chameleon_palette(cid, wallpaper_path=active_wp)
        info["origin"] = "dynamic"
        info["family"] = "chameleon"
        info["variant"] = "dark" if cid == "chameleon" else cid.split("-", 1)[1]
        info["license"] = OFFICIAL_THEMES[cid]["license"]
        OFFICIAL_THEMES[cid] = info
        THEMES[cid] = info

    user_themes, user_families, user_errors = discover_user_themes(
        **_reserved_registry_kwargs()
    )

    pool = dict(OFFICIAL_THEMES)
    if include_legacy:
        pool.update(LEGACY_THEMES)
    elif current_id in LEGACY_THEMES:
        pool[current_id] = LEGACY_THEMES[current_id]
    pool.update(user_themes)

    themes_out = []
    for tid, info in pool.items():
        themes_out.append({
            "id": tid,
            "name": info["name"],
            "family": info.get("family", tid),
            "variant": info.get("variant", "dark"),
            "category": info["category"],
            "description": info.get("description", ""),
            "accent": info["accent"],
            "origin": info.get("origin", theme_origin(tid)),
            "license": info.get("license", "MIT"),
            "author": info.get("author", "Lume Shell"),
            "active": (tid == current_id),
        })
    themes_out.sort(key=lambda x: x["name"].lower())

    legacy_out = [
        {
            "id": tid,
            "name": info["name"],
            "family": info.get("family", tid),
            "variant": info.get("variant", "dark"),
            "category": info["category"],
            "description": info.get("description", ""),
            "accent": info["accent"],
            "origin": "legacy",
            "license": info.get("license", "MIT"),
            "active": (tid == current_id),
        }
        for tid, info in sorted(LEGACY_THEMES.items(), key=lambda kv: kv[1]["name"].lower())
    ]

    user_out = [
        {
            "id": tid,
            "packageId": info.get("packageId", tid),
            "name": info["name"],
            "family": info.get("family", tid),
            "variant": info.get("variant", "dark"),
            "category": info["category"],
            "description": info.get("description", ""),
            "accent": info["accent"],
            "origin": "user",
            "license": info.get("license", "MIT"),
            "author": info.get("author", "Community"),
            "active": (tid == current_id),
        }
        for tid, info in sorted(user_themes.items(), key=lambda kv: kv[1]["name"].lower())
    ]

    families_out = []
    for fam in OFFICIAL_FAMILIES:
        if fam["id"] == "chameleon":
            continue
        default_id = fam["defaultId"]
        families_out.append({
            **fam,
            "origin": "official",
            "accent": THEMES.get(default_id, {}).get("accent", "#89b4fa"),
        })
    families_out.extend(user_families)

    return {
        "themes": themes_out,
        "legacy_themes": legacy_out,
        "user_themes": user_out,
        "user_palettes": user_themes,
        "user_theme_errors": user_errors,
        "families": families_out,
    }


def write_current_theme_id(theme_id):
    all_themes, _, _ = _runtime_themes_context()
    if theme_id not in all_themes:
        raise ValueError(f"Tema desconhecido: '{theme_id}'. Disponíveis: {', '.join(all_themes.keys())}")
    data = {"theme": theme_id}
    atomic_write_text(STATE_FILE, json.dumps(data, indent=2, ensure_ascii=False) + "\n", reject_symlink=True)
    return theme_id


def palette_hash(theme_dict: dict | None) -> str:
    """Stable hash of a theme palette for adapter sync verification."""
    try:
        colors = (theme_dict or {}).get("colors", {})
        canonical = json.dumps(colors, sort_keys=True, ensure_ascii=False)
        return hashlib.sha256(canonical.encode("utf-8")).hexdigest()[:16]
    except Exception:
        return ""


def read_adapter_state() -> dict:
    try:
        if ADAPTERS_FILE.is_file():
            data = json.loads(ADAPTERS_FILE.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                return data
    except Exception:
        pass
    return {}


def make_adapter_status(
    adapter: str,
    *,
    enabled: bool = True,
    available: bool = True,
    status: str = "unverified",
    steps: dict[str, str] | None = None,
    warnings: list[str] | None = None,
    error: str | None = None,
    metadata: dict | None = None,
) -> dict:
    """Build a structured per-adapter status payload without overstating runtime sync."""
    step_map = steps or {}
    payload = {
        "adapter": str(adapter),
        "enabled": bool(enabled),
        "available": bool(available),
        "status": str(status),
        "steps": {
            "generate": str(step_map.get("generate", "skipped")),
            "configure": str(step_map.get("configure", "skipped")),
            "verify": str(step_map.get("verify", "skipped")),
            "reload": str(step_map.get("reload", "unverified")),
        },
        "warnings": list(warnings or []),
        "error": str(error) if error else None,
    }
    if metadata:
        payload["metadata"] = dict(metadata)
    return payload


def record_adapter(
    name: str,
    ok: bool,
    theme_id: str,
    theme_dict: dict | None = None,
    details: dict | None = None,
):
    """Persist per-adapter sync state: file existence alone never counts."""
    try:
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        state = read_adapter_state()
        entry: dict = {
            "ok": bool(ok),
            "theme": str(theme_id),
            "hash": palette_hash(theme_dict) if ok else "",
        }
        if isinstance(details, dict):
            for key in ("adapter", "enabled", "available", "status", "steps", "warnings", "error", "metadata"):
                if key in details:
                    entry[key] = details[key]
        else:
            entry.update(
                make_adapter_status(
                    str(name),
                    enabled=True,
                    available=bool(ok),
                    status="configured" if ok else "failed",
                    steps={
                        "generate": "success" if ok else "failed",
                        "configure": "success" if ok else "failed",
                        "verify": "success" if ok else "failed",
                        "reload": "unverified",
                    },
                )
            )
        state[str(name)] = entry
        atomic_write_text(
            ADAPTERS_FILE,
            json.dumps(state, indent=2, ensure_ascii=False) + "\n",
            reject_symlink=True,
        )
    except Exception:
        pass


def adapter_details_snapshot(theme_id: str | None = None, theme_dict: dict | None = None) -> dict[str, dict]:
    """Return structured status records for adapters and separated sub-targets."""
    state = read_adapter_state()
    expected_hash = palette_hash(theme_dict) if theme_dict else ""
    out: dict[str, dict] = {}
    tracked = (
        "kitty", "ghostty", "hyprland", "hyprlock",
        "gtk", "gtk3", "gtk4", "libadwaita",
        "btop", "mousepad", "qt", "qt5", "qt6", "qtengine",
        "labwc", "mango", "sway", "fastfetch", "omarchy", "fluxer", "regreet",
    )
    for name in tracked:
        raw = state.get(name)
        if not isinstance(raw, dict):
            continue
        item = make_adapter_status(
            name,
            enabled=raw.get("enabled", True),
            available=raw.get("available", bool(raw.get("ok", False))),
            status=raw.get("status", "configured" if raw.get("ok") else "failed"),
            steps=raw.get("steps"),
            warnings=raw.get("warnings"),
            error=raw.get("error"),
            metadata=raw.get("metadata"),
        )
        if theme_id and raw.get("theme") and raw.get("theme") != theme_id:
            item["status"] = "available_unconfigured"
        elif expected_hash and raw.get("ok") and raw.get("hash") and raw.get("hash") != expected_hash:
            item["status"] = "available_unconfigured"
        out[name] = item
    return out


def _adapter_owned_on_upgrade(adapter_id: str, prior_state: dict) -> bool:
    """Deprecated compatibility probe: upgrades NEVER infer explicit consent from prior sync or generic files."""
    _ = (adapter_id, prior_state)
    return False


def _adapter_evidence_for(adapter_id: str, prior_state: dict, cfg_home: Path) -> tuple[str, str]:
    return inspect_adapter_evidence(
        adapter_id,
        prior_state=prior_state,
        state_dir=STATE_DIR,
        cfg_home=cfg_home,
        kitty_config_path=KITTY_CONFIG_PATH,
        ghostty_config_path=GHOSTTY_CONFIG_PATH,
        hypr_theme_lua=HYPR_THEME_LUA,
        hyprlock_colors_conf=HYPRLOCK_COLORS_CONF,
        mango_config_path=MANGO_CONFIG_PATH,
        fastfetch_config_path=FASTFETCH_CONFIG_PATH,
        omarchy_colors_path=OMARCHY_COLORS_PATH,
        regreet_share_dir=REGREET_SHARE_DIR,
    )


def _resolve_adapter_prefs_file(prefs_file: Path | None = None) -> Path:
    if prefs_file is not None:
        return prefs_file
    if ADAPTER_PREFS_FILE != _DEFAULT_ADAPTER_PREFS_FILE:
        return ADAPTER_PREFS_FILE
    if STATE_DIR != _DEFAULT_STATE_DIR:
        return STATE_DIR / "adapter-preferences.json"
    return ADAPTER_PREFS_FILE


def load_adapter_preferences_state(prefs_file: Path | None = None) -> dict:
    """Return full opt-in preference state, consent classification, and validation errors."""
    target = _resolve_adapter_prefs_file(prefs_file)
    cfg_home = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    prior_state = read_adapter_state()
    leg_files = tuple(legacy_siblings(target)) if prefs_file is None and STATE_DIR == _DEFAULT_STATE_DIR else ()
    return load_adapter_preferences_report(
        target,
        legacy_prefs_files=leg_files,
        prior_state=prior_state,
        evidence_fn=lambda aid: _adapter_evidence_for(aid, prior_state, cfg_home),
    )


def load_adapter_preferences(prefs_file: Path | None = None) -> dict[str, bool]:
    """Read persisted per-adapter opt-in flags cleanly and conservatively."""
    return dict(load_adapter_preferences_state(prefs_file)["prefs"])


def save_adapter_preferences(prefs: dict[str, bool], prefs_file: Path | None = None) -> dict[str, bool]:
    """Atomically persist opt-in adapter preferences."""
    target = _resolve_adapter_prefs_file(prefs_file)
    return save_adapter_preferences_file(prefs, target)


def _adapter_destination_and_ownership(adapter_id: str, cfg_home: Path) -> tuple[str, str, bool, str, list[str], list[str]]:
    return _adapter_dest_ownership_impl(
        adapter_id,
        cfg_home,
        state_dir=STATE_DIR,
        kitty_config_path=KITTY_CONFIG_PATH,
        kitty_theme_file=KITTY_THEME_FILE,
        ghostty_config_path=GHOSTTY_CONFIG_PATH,
        hypr_cache_dir=HYPR_CACHE_DIR,
        hypr_theme_lua=HYPR_THEME_LUA,
        hyprlock_colors_conf=HYPRLOCK_COLORS_CONF,
        mango_config_path=MANGO_CONFIG_PATH,
        fastfetch_config_path=FASTFETCH_CONFIG_PATH,
        omarchy_colors_path=OMARCHY_COLORS_PATH,
        regreet_share_dir=REGREET_SHARE_DIR,
        is_lume_gtk_theme_fn=_is_lume_generated_gtk_theme,
        strip_gtk4_block_fn=_strip_gtk4_managed_block,
        gtk4_managed_begin=GTK4_MANAGED_BEGIN,
        detect_qt_env_fn=detect_qt_environment,
        is_hyprland_session_fn=is_hyprland_session,
        is_external_omarchy_fn=_is_external_omarchy_active,
    )


def inspect_integrations(
    theme_id: str,
    theme_dict: dict,
    prefs: dict[str, bool] | None = None,
    *,
    prefs_state: dict | None = None,
) -> list[dict]:
    """Build unified per-adapter status + diagnostics list cleanly (100% read-only)."""
    cfg_home = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    pstate = prefs_state if prefs_state is not None else load_adapter_preferences_state()
    enabled_map = prefs if prefs is not None else pstate["prefs"]
    return _build_integrations_list_impl(
        theme_id,
        theme_dict,
        pstate=pstate,
        enabled_map=enabled_map,
        adapter_state=read_adapter_state(),
        expected_hash=palette_hash(theme_dict),
        dest_fn=lambda aid: _adapter_destination_and_ownership(aid, cfg_home),
        in_sync_fn=adapter_in_sync,
    )


def _read_ini_key_raw(content: str, section: str, key: str) -> str | None:
    in_section = False
    target = f"[{section}]"
    for line in content.splitlines():
        s = line.strip()
        if s.startswith("[") and s.endswith("]"):
            in_section = (s == target)
            continue
        if in_section and s and not s.startswith("#") and not s.startswith(";") and "=" in line:
            k, v = line.split("=", 1)
            if k.strip() == key:
                return v.strip()
    return None


def _commit_owned_text_file(
    adapter_id: str,
    target_file: Path,
    content: str,
    original_existed: bool,
) -> None:
    atomic_write_text(target_file, content, reject_symlink=True)
    save_ownership_record(
        STATE_DIR,
        adapter_id,
        target_file,
        operation="create_file",
        original_existed=original_existed,
        content_hash=sha256_text(content),
    )


def _write_owned_text_file(
    adapter_id: str,
    target_file: Path,
    content: str,
    *,
    legacy_marker_check=None,
) -> tuple[bool, str | None]:
    kwargs = {"legacy_marker_check": legacy_marker_check} if legacy_marker_check is not None else {}
    allowed, orig_existed, reason = check_standalone_write_permission(
        STATE_DIR, adapter_id, target_file, **kwargs
    )
    if not allowed:
        return False, reason
    _commit_owned_text_file(adapter_id, target_file, content, orig_existed)
    return True, None


def _upsert_single_key_line_and_record(
    target: Path,
    adapter_id: str,
    key: str,
    line_regex: str,
    prev_capture_regex: str,
    formatted_line: str,
    new_val: str,
) -> None:
    content = target.read_text(encoding="utf-8")
    m_prev = re.search(prev_capture_regex, content, flags=re.MULTILINE)
    prev_val = m_prev.group(1).strip() if m_prev else None
    if re.search(line_regex, content, flags=re.MULTILINE):
        new_content = re.sub(line_regex, formatted_line, content, flags=re.MULTILINE, count=1)
    else:
        new_content = content.rstrip() + f"\n{formatted_line}\n"
    atomic_write_text(target, new_content, reject_symlink=True)
    save_ownership_record(
        STATE_DIR,
        adapter_id,
        target,
        operation="modify_keys",
        original_existed=True,
        original_values={key: prev_val},
        applied_values={key: new_val},
        managed_keys=[key],
    )


def _read_owned_regular_text(
    target: Path,
    conflicts: list[str],
    errors: list[str],
) -> str | None:
    if target.is_symlink():
        conflicts.append(f"Destino '{target}' é um symlink e não foi modificado.")
        return None
    if not target.exists():
        return None
    if not target.is_file():
        conflicts.append(f"Destino '{target}' não é um arquivo regular.")
        return None
    try:
        return target.read_text(encoding="utf-8")
    except OSError as exc:
        errors.append(f"Falha ao ler '{target}': {exc}")
        return None


def _restore_single_key_line(
    target: Path,
    state_dir: Path,
    adapter_id: str,
    key: str,
    line_regex: str,
    format_line_fn,
    legacy_match_fn,
    restored: list[str],
    preserved: list[str],
    conflicts: list[str],
    errors: list[str],
) -> None:
    txt = _read_owned_regular_text(target, conflicts, errors)
    if txt is None:
        return
    rec = get_ownership_record(state_dir, adapter_id, target)

    m = re.search(line_regex, txt, flags=re.MULTILINE)
    if not m:
        return
    cur_val = m.group(1).strip().strip('"')
    applied_val = str((rec or {}).get("appliedValues", {}).get(key, "")).strip().strip('"')
    matches_lume = (cur_val == applied_val) if applied_val else legacy_match_fn(cur_val)
    if not matches_lume:
        preserved.append(f"Alteração externa preservada em '{target}' ({key}={cur_val}).")
        return

    orig_values = (rec or {}).get("originalValues", {})
    if key in orig_values and orig_values[key] is not None:
        orig_val = str(orig_values[key])
        replacement = format_line_fn(orig_val)
        new_txt, cnt = re.subn(line_regex, replacement, txt, flags=re.MULTILINE, count=1)
        desc = f"{target} ({key} -> {orig_val})"
    else:
        new_txt, cnt = re.subn(
            line_regex.rstrip() + r"[ \t]*\n?",
            "",
            txt,
            flags=re.MULTILINE,
            count=1,
        )
        desc = f"{target} (removido {key})"

    if cnt:
        try:
            atomic_write_text(target, new_txt, reject_symlink=True)
            restored.append(desc)
            preserved.append(str(target))
            remove_ownership_record(state_dir, adapter_id, target)
        except OSError as exc:
            errors.append(f"Falha ao gravar '{target}': {exc}")


def restore_adapter_config(
    adapter_id: str,
    config_home: Path | None = None,
    themes_dir: Path | None = None,
) -> dict:
    """Restore ONLY verified Lume-owned config blocks/files/values without harming user edits."""
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "status": "failed", "adapter": aid, "error": f"Adaptador desconhecido: '{aid}'"}

    cfg_home = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    data_home = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    restored: list[str] = []
    preserved: list[str] = []
    warnings: list[str] = []
    conflicts: list[str] = []
    errors: list[str] = []

    def _record_file_removal(target: Path, rec_aid: str, *, legacy_fn=has_explicit_lume_marker) -> None:
        outcome, detail = remove_managed_file_safely(STATE_DIR, rec_aid, target, legacy_marker_check=legacy_fn)
        if outcome == "removed":
            restored.append(detail)
        elif outcome == "conflict":
            conflicts.append(detail)
            preserved.append(str(target))
        elif outcome == "failed":
            errors.append(detail)

    if aid in ("gtk3", "gtk4", "libadwaita"):
        gtk_res = restore_gtk_managed_config(
            config_home=cfg_home,
            themes_dir=themes_dir,
            targets={aid},
        )
        restored.extend(gtk_res.get("restored", []))
        preserved.extend(gtk_res.get("preserved", []))
        conflicts.extend(gtk_res.get("conflicts", []))
        errors.extend(gtk_res.get("errors", []))
    elif aid == "kitty":
        start = "# BEGIN Lume Shell theme integration"
        end = "# END Lume Shell theme integration"
        legacy_start = "# BEGIN Quickshell theme integration"
        legacy_end = "# END Quickshell theme integration"
        content = _read_owned_regular_text(KITTY_CONFIG_PATH, conflicts, errors)
        if content is not None:
            pattern = re.compile(
                r"\n*(?:" + re.escape(start) + r".*?" + re.escape(end)
                + r"|" + re.escape(legacy_start) + r".*?" + re.escape(legacy_end) + r")\n*",
                re.DOTALL,
            )
            cleaned = pattern.sub("\n", content).strip()
            if cleaned != content.strip():
                try:
                    atomic_write_text(
                        KITTY_CONFIG_PATH,
                        (cleaned + "\n") if cleaned else "",
                        reject_symlink=True,
                    )
                    restored.append(f"{KITTY_CONFIG_PATH} (managed block)")
                    preserved.append(str(KITTY_CONFIG_PATH))
                    remove_ownership_record(STATE_DIR, "kitty", KITTY_CONFIG_PATH)
                except OSError as exc:
                    errors.append(f"Falha ao restaurar '{KITTY_CONFIG_PATH}': {exc}")
        _record_file_removal(
            KITTY_THEME_FILE,
            "kitty",
            legacy_fn=lambda t: has_explicit_lume_marker(t) or (
                KITTY_THEME_FILE == STATE_DIR / "kitty-theme.conf" and "selection_foreground " in t and "color15 " in t
            ),
        )
    elif aid == "ghostty":
        _restore_single_key_line(
            GHOSTTY_CONFIG_PATH,
            STATE_DIR,
            "ghostty",
            "theme",
            r"^[ \t]*theme[ \t]*=[ \t]*(.+?)[ \t]*$",
            lambda v: f"theme = {v}",
            lambda v: v == "chameleon" or v.startswith("lume-original") or v.startswith("lume-user-"),
            restored,
            preserved,
            conflicts,
            errors,
        )
        # Only inspect themes recorded by ownership store OR Lume theme names with verified Lume markers/hashes.
        candidate_files: set[Path] = set()
        store = read_ownership_store(STATE_DIR)
        for rec in store["records"].values():
            if rec.get("adapter") == "ghostty":
                dest_p = Path(str(rec.get("destination", "")))
                if dest_p != GHOSTTY_CONFIG_PATH:
                    candidate_files.add(dest_p)
        for tname in ("chameleon", "lume-original", "lume-original-light", "lume-original-oled"):
            candidate_files.add(GHOSTTY_THEMES_DIR / tname)
        if GHOSTTY_THEMES_DIR.is_dir() and not GHOSTTY_THEMES_DIR.is_symlink():
            for child in sorted(GHOSTTY_THEMES_DIR.iterdir()):
                if child.name.startswith("lume-user-"):
                    candidate_files.add(child)
        for tf in sorted(candidate_files):
            _record_file_removal(tf, "ghostty")
    elif aid == "hyprland":
        _record_file_removal(HYPR_THEME_LUA, "hyprland")
    elif aid == "hyprlock":
        _record_file_removal(HYPRLOCK_COLORS_CONF, "hyprlock")
    elif aid == "labwc":
        _record_file_removal(cfg_home / "labwc" / "themerc-override", "labwc")
    elif aid == "sway":
        _record_file_removal(SWAY_THEME_CONF, "sway")
    elif aid == "btop":
        _record_file_removal(cfg_home / "btop" / "themes" / "chameleon.theme", "btop")
        _restore_single_key_line(
            cfg_home / "btop" / "btop.conf",
            STATE_DIR,
            "btop",
            "color_theme",
            r'^[ \t]*color_theme[ \t]*=[ \t]*"?([^"\n]+?)"?[ \t]*$',
            lambda v: f'color_theme = "{v}"',
            lambda v: v == "chameleon",
            restored,
            preserved,
            conflicts,
            errors,
        )
    elif aid == "mousepad":
        xml_path = _mousepad_style_path()
        mp_rec = get_ownership_record(STATE_DIR, "mousepad", xml_path)
        prev_scheme = None
        if isinstance(mp_rec, dict):
            prev_scheme = (mp_rec.get("originalValues") or {}).get("color-scheme")
        _record_file_removal(xml_path, "mousepad")
        if prev_scheme and shutil.which("gsettings"):
            cur = _gsettings_get_mousepad_scheme()
            if cur == "chameleon":
                if _gsettings_set_mousepad_scheme(str(prev_scheme)):
                    restored.append("mousepad:color-scheme")
    elif aid == "mango":
        m_rec = get_ownership_record(STATE_DIR, "mango", MANGO_CONFIG_PATH)
        content = _read_owned_regular_text(MANGO_CONFIG_PATH, conflicts, errors)
        if content is not None and m_rec and m_rec.get("originalValues"):
            try:
                applied = m_rec.get("appliedValues") or {}
                orig = m_rec.get("originalValues") or {}
                changed_any = False
                for key, old_val in orig.items():
                    if old_val is None:
                        continue
                    pat = re.compile(r"^[ \t]*" + re.escape(key) + r"[ \t]*=[ \t]*(.+?)[ \t]*$", re.MULTILINE)
                    m = pat.search(content)
                    if m and m.group(1).strip().lower() == str(applied.get(key, "")).strip().lower():
                        content = pat.sub(f"{key}={old_val}", content, count=1)
                        changed_any = True
                if changed_any:
                    atomic_write_text(MANGO_CONFIG_PATH, content, reject_symlink=True)
                    restored.append(f"{MANGO_CONFIG_PATH} (decoradores)")
                    preserved.append(str(MANGO_CONFIG_PATH))
                    remove_ownership_record(STATE_DIR, "mango", MANGO_CONFIG_PATH)
            except OSError as exc:
                errors.append(f"Falha ao restaurar '{MANGO_CONFIG_PATH}': {exc}")
    elif aid == "fastfetch":
        ff_rec = get_ownership_record(STATE_DIR, "fastfetch", FASTFETCH_CONFIG_PATH)
        txt = _read_owned_regular_text(FASTFETCH_CONFIG_PATH, conflicts, errors)
        if txt is not None and ff_rec and ff_rec.get("originalValues"):
            try:
                orig = ff_rec.get("originalValues") or {}
                if all(isinstance(orig.get(k), str) for k in ("logo.1", "logo.2", "display.keys", "display.title")):
                    l_s, l_e = _jsonc_object_span(txt, "logo")
                    lc_s, lc_e = _jsonc_object_span(txt, "color", l_s, l_e)
                    txt = _set_jsonc_object_values(txt, lc_s, lc_e, {"1": orig["logo.1"], "2": orig["logo.2"]})
                    d_s, d_e = _jsonc_object_span(txt, "display")
                    dc_s, dc_e = _jsonc_object_span(txt, "color", d_s, d_e)
                    txt = _set_jsonc_object_values(txt, dc_s, dc_e, {"keys": orig["display.keys"], "title": orig["display.title"]})
                    atomic_write_text(FASTFETCH_CONFIG_PATH, txt, reject_symlink=True)
                    restored.append(f"{FASTFETCH_CONFIG_PATH} (cores restauradas)")
                    preserved.append(str(FASTFETCH_CONFIG_PATH))
                    remove_ownership_record(STATE_DIR, "fastfetch", FASTFETCH_CONFIG_PATH)
            except (OSError, ValueError) as exc:
                errors.append(f"Falha ao restaurar '{FASTFETCH_CONFIG_PATH}': {exc}")
    elif aid == "qt":
        for ver in ("qt6ct", "qt5ct"):
            ch = cfg_home / ver / "colors" / "Chameleon.colors"
            _record_file_removal(ch, "qt")
            conf = cfg_home / ver / f"{ver}.conf"
            rec_conf = get_ownership_record(STATE_DIR, "qt", conf)
            if rec_conf and rec_conf.get("operation") == "create_file":
                _record_file_removal(conf, "qt")
                continue
            txt = _read_owned_regular_text(conf, conflicts, errors)
            if txt is not None:
                try:
                    orig = (rec_conf or {}).get("originalValues", {})
                    applied_csp = str((rec_conf or {}).get("appliedValues", {}).get("color_scheme_path", ""))
                    m_csp = re.search(r"^[ \t]*color_scheme_path=(.+)$", txt, flags=re.MULTILINE)
                    cur_csp = m_csp.group(1).strip() if m_csp else ""
                    if cur_csp and ((applied_csp and cur_csp == applied_csp) or (not applied_csp and cur_csp.endswith(f"{ver}/colors/Chameleon.colors"))):
                        if "color_scheme_path" in orig and orig["color_scheme_path"] is not None:
                            cleaned = re.sub(r"^[ \t]*color_scheme_path=.*$", f"color_scheme_path={orig['color_scheme_path']}", txt, flags=re.MULTILINE, count=1)
                        else:
                            cleaned = re.sub(r"^[ \t]*color_scheme_path=.*\n?", "", txt, flags=re.MULTILINE, count=1)
                        if "custom_palette" in orig:
                            if orig["custom_palette"] is not None:
                                cleaned = re.sub(r"^[ \t]*custom_palette=.*$", f"custom_palette={orig['custom_palette']}", cleaned, flags=re.MULTILINE, count=1)
                            else:
                                cleaned = re.sub(r"^[ \t]*custom_palette=.*\n?", "", cleaned, flags=re.MULTILINE, count=1)
                        atomic_write_text(conf, cleaned, reject_symlink=True)
                        restored.append(f"{conf} (color_scheme_path)")
                        remove_ownership_record(STATE_DIR, "qt", conf)
                except OSError as exc:
                    errors.append(f"Falha ao restaurar '{conf}': {exc}")

        _record_file_removal(cfg_home / "qtengine" / "lume.colors", "qt")
        _record_file_removal(data_home / "color-schemes" / "Lume.colors", "qt")
        dropin_path = cfg_home / "environment.d" / "90-lume-shell-qt.conf"
        dropin_rec = get_ownership_record(STATE_DIR, "qt", dropin_path)
        if dropin_rec:
            prev_pt = str((dropin_rec.get("appliedValues") or {}).get("QT_QPA_PLATFORMTHEME", "")).strip()
            real_cfg = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
            no_live = os.environ.get("LUMESHELL_NO_LIVE_ENV") == "1"
            if prev_pt and not no_live and cfg_home.resolve() == real_cfg.resolve():
                env_ok, env_err = _restore_qt_live_environment(prev_pt)
                if not env_ok and env_err:
                    errors.append(env_err)
                    dropin_rec = None
        if dropin_rec is not None:
            _record_file_removal(dropin_path, "qt")

        qte_conf = cfg_home / "qtengine" / "config.json"
        qte_rec = get_ownership_record(STATE_DIR, "qt", qte_conf)
        if qte_rec and qte_rec.get("operation") == "create_file":
            _record_file_removal(qte_conf, "qt")
        else:
            qte_txt = _read_owned_regular_text(qte_conf, conflicts, errors)
            if qte_txt is not None and qte_rec:
                try:
                    raw = json.loads(qte_txt)
                    theme_cfg = raw.get("theme") if isinstance(raw, dict) else None
                    applied = qte_rec.get("appliedValues") or {}
                    orig = qte_rec.get("originalValues") or {}
                    if isinstance(theme_cfg, dict) and str(theme_cfg.get("colorScheme", "")) == str(applied.get("colorScheme", "")):
                        for k in ("colorScheme", "style", "quickStyle", "iconTheme"):
                            if k in orig:
                                if orig[k] is None:
                                    theme_cfg.pop(k, None)
                                else:
                                    theme_cfg[k] = orig[k]
                        atomic_write_text(qte_conf, json.dumps(raw, indent=2) + "\n", reject_symlink=True)
                        restored.append(f"{qte_conf} (theme)")
                        remove_ownership_record(STATE_DIR, "qt", qte_conf)
                except (OSError, json.JSONDecodeError) as exc:
                    errors.append(f"Falha ao restaurar '{qte_conf}': {exc}")

        kde_path = cfg_home / "kdeglobals"
        kde_rec = get_ownership_record(STATE_DIR, "qt", kde_path)
        kde_txt = _read_owned_regular_text(kde_path, conflicts, errors)
        if kde_txt is not None and kde_rec:
            try:
                orig = kde_rec.get("originalValues") or {}
                if _read_ini_key_raw(kde_txt, "General", "ColorScheme") == "Lume":
                    updated_kde = update_ini_section_keys_preserving(
                        kde_txt,
                        "General",
                        {"ColorScheme": orig.get("General.ColorScheme")},
                    )
                    if "Icons.Theme" in orig:
                        updated_kde = update_ini_section_keys_preserving(
                            updated_kde,
                            "Icons",
                            {"Theme": orig.get("Icons.Theme")},
                        )
                    atomic_write_text(kde_path, updated_kde, reject_symlink=True)
                    restored.append(f"{kde_path} (ColorScheme)")
                    remove_ownership_record(STATE_DIR, "qt", kde_path)
            except OSError as exc:
                errors.append(f"Falha ao restaurar '{kde_path}': {exc}")

        _restore_single_key_line(
            cfg_home / "Kvantum" / "kvantum.kvconfig",
            STATE_DIR,
            "qt",
            "theme",
            r"^[ \t]*theme[ \t]*=[ \t]*(.+?)[ \t]*$",
            lambda v: f"theme={v}",
            lambda v: False,
            restored,
            preserved,
            conflicts,
            errors,
        )
        kv_ch = cfg_home / "Kvantum" / "chameleon"
        outcome, kv_removed, kv_preserved, kv_conflicts = prune_managed_directory_safely(
            STATE_DIR,
            "qt",
            kv_ch,
            legacy_marker_files=("chameleon.kvconfig",),
        )
        restored.extend(kv_removed)
        preserved.extend(kv_preserved)
        if outcome == "failed":
            errors.extend(kv_conflicts)
        else:
            conflicts.extend(kv_conflicts)
        preserved.append("Estilos Qt escolhidos pelo usuário (style=/widgetStyle=) preservados.")
    elif aid == "omarchy":
        for path in (OMARCHY_COLORS_PATH, OMARCHY_COLORS_PATH.with_name("qtengine.colors")):
            _record_file_removal(path, "omarchy", legacy_fn=lambda t: OMARCHY_HEADER_PREFIX in t)
    elif aid == "fluxer":
        _record_file_removal(FLUXER_THEME_FILE, "fluxer", legacy_fn=lambda t: FLUXER_HEADER_PREFIX in t)
    else:
        warnings.append(f"'{aid}' não possui restauração automática segura; edite manualmente se desejar.")
        return {
            "ok": False,
            "status": "unsupported",
            "adapter": aid,
            "restored": restored,
            "preserved": preserved,
            "conflicts": conflicts,
            "warnings": warnings,
            "error": warnings[0],
        }

    warnings.extend(conflicts)
    warnings.extend(errors)
    if errors:
        status = "failed"
        ok = False
        error_msg = "; ".join(errors)
    elif conflicts:
        status = "partial" if restored else "conflict"
        ok = False
        error_msg = "; ".join(conflicts)
    elif restored:
        status = "restored"
        ok = True
        error_msg = None
    else:
        status = "noop"
        ok = True
        error_msg = None

    return {
        "ok": ok,
        "status": status,
        "adapter": aid,
        "restored": restored,
        "preserved": preserved,
        "conflicts": conflicts,
        "warnings": warnings,
        "error": error_msg,
    }


def _read_text_safe(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except Exception:
        return ""


def _matching_json_brace(text: str, opening: int) -> int:
    """Find a matching JSON/JSONC brace while ignoring strings and comments."""
    depth = 0
    in_string = False
    escaped = False
    line_comment = False
    block_comment = False
    i = opening
    while i < len(text):
        char = text[i]
        nxt = text[i + 1] if i + 1 < len(text) else ""
        if line_comment:
            if char == "\n":
                line_comment = False
        elif block_comment:
            if char == "*" and nxt == "/":
                block_comment = False
                i += 1
        elif in_string:
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == '"':
                in_string = False
        elif char == "/" and nxt == "/":
            line_comment = True
            i += 1
        elif char == "/" and nxt == "*":
            block_comment = True
            i += 1
        elif char == '"':
            in_string = True
        elif char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise ValueError("Unbalanced JSONC object")


def _jsonc_object_span(text: str, name: str, start: int = 0, end: int | None = None) -> tuple[int, int]:
    limit = len(text) if end is None else end
    match = re.search(r'"' + re.escape(name) + r'"\s*:\s*\{', text[start:limit])
    if not match:
        raise ValueError(f"JSONC object not found: {name}")
    opening = start + match.end() - 1
    return opening, _matching_json_brace(text, opening)


def _set_jsonc_object_values(text: str, object_start: int, object_end: int, values: dict[str, str]) -> str:
    body = text[object_start + 1:object_end]
    for key, value in values.items():
        pattern = re.compile(r'("' + re.escape(key) + r'"\s*:\s*)"(?:\\.|[^"\\])*"')
        body, count = pattern.subn(lambda m: m.group(1) + json.dumps(value), body, count=1)
        if count != 1:
            raise ValueError(f"JSONC color entry not found: {key}")
    return text[:object_start + 1] + body + text[object_end:]


def _extract_jsonc_object_values(text: str, object_start: int, object_end: int, keys: tuple[str, ...]) -> dict[str, str]:
    body = text[object_start + 1:object_end]
    found: dict[str, str] = {}
    for key in keys:
        pattern = re.compile(r'"' + re.escape(key) + r'"\s*:\s*"((?:\\.|[^"\\])*)"')
        m = pattern.search(body)
        if m:
            try:
                found[key] = json.loads('"' + m.group(1) + '"')
            except Exception:
                found[key] = m.group(1)
    return found


def sync_fastfetch_theme(theme_id: str, theme_dict: dict, config_path: Path | None = None) -> bool:
    """Keep Fastfetch logo and labels aligned with the active desktop palette."""
    path = config_path or FASTFETCH_CONFIG_PATH
    colors = (theme_dict or {}).get("colors", {})
    functional = (theme_dict or {}).get("functionalAccents", {})
    accent = str(colors.get("accent", "")).lower()
    cyan = str(colors.get("cyan", accent)).lower()
    pink = str(colors.get("pink", accent)).lower()
    logo_primary = accent
    logo_secondary = str(functional.get("media") or cyan).lower() if functional else cyan
    keys_color = str(functional.get("clock") or accent).lower() if functional else accent
    title_color = str(functional.get("notifications") or pink).lower() if functional else pink
    if not accent or not re.fullmatch(r"#[0-9a-f]{6}", accent):
        record_adapter("fastfetch", False, theme_id, theme_dict, details=make_adapter_status("fastfetch", available=path.is_file(), status="failed", error="Cor accent inválida para Fastfetch."))
        return False
    safe, sym_err = check_safe_destination(path, allow_missing=False)
    if not safe:
        status = "conflict" if path.is_symlink() else "available_unconfigured"
        record_adapter("fastfetch", False, theme_id, details=make_adapter_status("fastfetch", available=False, status=status, error=sym_err))
        return False
    try:
        text = path.read_text(encoding="utf-8")
        logo_start, logo_end = _jsonc_object_span(text, "logo")
        logo_color_start, logo_color_end = _jsonc_object_span(text, "color", logo_start, logo_end)
        orig_logo = _extract_jsonc_object_values(text, logo_color_start, logo_color_end, ("1", "2"))
        text = _set_jsonc_object_values(
            text,
            logo_color_start,
            logo_color_end,
            {"1": logo_primary, "2": logo_secondary},
        )
        display_start, display_end = _jsonc_object_span(text, "display")
        display_color_start, display_color_end = _jsonc_object_span(text, "color", display_start, display_end)
        orig_disp = _extract_jsonc_object_values(text, display_color_start, display_color_end, ("keys", "title"))
        text = _set_jsonc_object_values(
            text,
            display_color_start,
            display_color_end,
            {"keys": keys_color, "title": title_color},
        )
        atomic_write_text(path, text, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            "fastfetch",
            path,
            operation="modify_keys",
            original_existed=True,
            original_values={
                "logo.1": orig_logo.get("1"),
                "logo.2": orig_logo.get("2"),
                "display.keys": orig_disp.get("keys"),
                "display.title": orig_disp.get("title"),
            },
            applied_values={
                "logo.1": logo_primary,
                "logo.2": logo_secondary,
                "display.keys": keys_color,
                "display.title": title_color,
            },
            managed_keys=["logo.color.1", "logo.color.2", "display.color.keys", "display.color.title"],
        )
        record_adapter("fastfetch", True, theme_id, theme_dict, details=make_adapter_status(
            "fastfetch", available=True, status="configured",
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": "unverified"},
        ))
        return True
    except (OSError, ValueError) as exc:
        record_adapter("fastfetch", False, theme_id, details=make_adapter_status("fastfetch", available=path.is_file(), status="failed", error=f"Falha ao atualizar Fastfetch: {exc}"))
        return False


def verify_adapter(
    name: str,
    theme_id: str,
    theme_dict: dict | None = None,
    config_home: Path | None = None,
    themes_dir: Path | None = None,
) -> bool:
    """Releitura barata dos arquivos de destino. Existência do arquivo
    nunca basta: o conteúdo precisa corresponder à paleta aplicada."""
    tid = str(theme_id or "").strip().lower()
    colors = (theme_dict or {}).get("colors", {})
    accent = str(colors.get("accent", "")).lower()
    home = Path.home()
    cfg_home = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", home / ".config"))
    cache_home = Path(os.environ.get("XDG_CACHE_HOME", home / ".cache"))
    resolved_themes_dir = _resolve_gtk_themes_dir(themes_dir)
    try:
        if name == "ghostty":
            mapped = GHOSTTY_THEME_MAP.get(tid, "")
            if not mapped and (theme_dict or {}).get("origin") == "user":
                mapped = f"lume-user-{tid}"
            if not mapped:
                return False
            content = _read_text_safe(GHOSTTY_CONFIG_PATH)
            return f"theme = {mapped}" in content
        if name == "kitty":
            expected = kitty_theme_contents(theme_dict or {})
            config = _read_text_safe(KITTY_CONFIG_PATH)
            return (bool(expected.strip())
                    and KITTY_THEME_FILE.is_file()
                    and _read_text_safe(KITTY_THEME_FILE) == expected
                    and _kitty_theme_include(KITTY_THEME_FILE) in config
                    and "allow_remote_control socket-only" in config)
        if name == "hyprland":
            if not accent:
                return False
            content = _read_text_safe(HYPR_THEME_LUA)
            surface = colors.get("surface", "")
            foreground = colors.get("foreground", "")
            active_text = colors.get("onPrimary") or _readable_on(accent)
            expected = (
                to_hyprland_hex_rgba(accent, "ee"),
                to_hyprland_hex_rgba(surface, "e8"),
                to_hyprland_hex_rgba(active_text, "ff"),
                to_hyprland_hex_rgba(foreground, "ff"),
            )
            return all(value.lower() in content.lower() for value in expected)
        if name == "hyprlock":
            if not accent:
                return False
            content = _read_text_safe(HYPRLOCK_COLORS_CONF)
            return to_hyprlang_rgba(colors.get("accent", ""), 0.60) in content
        if name == "labwc":
            if not accent:
                return False
            content = _read_text_safe(cfg_home / "labwc" / "themerc-override").lower()
            bg = str(colors.get("backgroundOpaque", "")).lower()
            return accent in content and (not bg or bg in content)
        if name == "sway":
            if not accent:
                return False
            sway_theme = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "sway" / "theme.conf"
            content = _read_text_safe(sway_theme).lower()
            bg = str(colors.get("backgroundOpaque", "")).lower()
            return "client.focused" in content and accent in content and (not bg or bg in content)
        if name == "mango":
            content = _read_text_safe(cfg_home / "mango" / "config.conf")
            expected = {
                "group_bar_decorate_fg_color": to_theme_hex_rgba(
                    colors.get("foreground", ""), 0xFF),
                "group_bar_decorate_bg_color": to_theme_hex_rgba(colors.get("surface", ""), 0xE8),
                "group_bar_decorate_focus_fg_color": to_theme_hex_rgba(
                    colors.get("onPrimary") or _readable_on(accent), 0xFF),
                "group_bar_decorate_focus_bg_color": to_theme_hex_rgba(accent, 0xEE),
                "group_bar_decorate_border_color": to_theme_hex_rgba(accent, 0xEE),
            }
            return bool(content) and all(
                re.search(r"^\s*" + re.escape(key) + r"\s*=\s*" + re.escape(value) + r"\s*$",
                          content, re.MULTILINE | re.IGNORECASE)
                for key, value in expected.items()
            )
        if name == "fastfetch":
            content = _read_text_safe(FASTFETCH_CONFIG_PATH)
            functional = (theme_dict or {}).get("functionalAccents", {})
            logo_sec = str((functional or {}).get("media") or colors.get("cyan", accent)).lower()
            keys_col = str((functional or {}).get("clock") or accent).lower()
            title_col = str((functional or {}).get("notifications") or colors.get("pink", accent)).lower()
            expected = {
                '"1": "' + accent + '"',
                '"2": "' + logo_sec + '"',
                '"keys": "' + keys_col + '"',
                '"title": "' + title_col + '"',
            }
            return bool(content) and all(value in content.lower() for value in expected)
        if name == "omarchy":
            expected = omarchy_theme_contents(theme_dict or {}, tid)
            qtengine_expected = build_qtengine_colors(theme_dict or {}, tid)
            qtengine_file = OMARCHY_COLORS_PATH.with_name("qtengine.colors")
            return (bool(expected.strip())
                    and OMARCHY_COLORS_PATH.is_file()
                    and _read_text_safe(OMARCHY_COLORS_PATH) == expected
                    and qtengine_file.is_file()
                    and _read_text_safe(qtengine_file) == qtengine_expected)
        if name == "fluxer":
            expected = fluxer_theme_contents(theme_dict or {}, tid)
            return (bool(expected.strip())
                    and FLUXER_THEME_FILE.is_file()
                    and _read_text_safe(FLUXER_THEME_FILE) == expected)
        if name in ("gtk", "gtk3", "gtk4", "libadwaita"):
            theme_name = "chameleon" if tid.startswith("chameleon") else f"lume-shell-{tid}"

            def _verify_gtk_version(sub: str) -> bool:
                ini = _read_text_safe(cfg_home / sub / "settings.ini")
                if f"gtk-theme-name = {theme_name}" not in ini \
                        and f"gtk-theme-name={theme_name}" not in ini:
                    return theme_name == "Adwaita" and "gtk-theme-name" in ini
                if theme_name == "Adwaita" or not accent:
                    return True
                for base in (resolved_themes_dir, home / ".themes", *gtk_theme_dirs()):
                    candidate = base / theme_name / sub / "gtk.css"
                    if candidate.is_file() and accent in _read_text_safe(candidate).lower():
                        return True
                return False

            def _verify_libadwaita() -> bool:
                managed = _read_text_safe(cfg_home / "gtk-4.0" / "lume-libadwaita.css").lower()
                entry = _read_text_safe(cfg_home / "gtk-4.0" / "gtk.css")
                if not managed or '@import url("lume-libadwaita.css")' not in entry:
                    return False
                return (not accent) or (accent in managed)

            if name == "gtk3":
                return _verify_gtk_version("gtk-3.0")
            if name == "gtk4":
                return _verify_gtk_version("gtk-4.0")
            if name == "libadwaita":
                return _verify_libadwaita()
            gtk3_ok = _verify_gtk_version("gtk-3.0")
            has_gtk4_ini = (cfg_home / "gtk-4.0" / "settings.ini").is_file()
            has_adw_managed = (cfg_home / "gtk-4.0" / "lume-libadwaita.css").is_file()
            if has_gtk4_ini and not _verify_gtk_version("gtk-4.0"):
                return False
            if has_adw_managed and not _verify_libadwaita():
                return False
            return gtk3_ok
        if name == "regreet":
            css = _read_text_safe(REGREET_SHARE_DIR / "regreet.css").lower()
            return ((REGREET_SHARE_DIR / "background.jpg").is_file()
                    and bool(accent) and accent in css)
        if name == "btop":
            conf = _read_text_safe(cfg_home / "btop" / "btop.conf")
            if 'color_theme = "chameleon"' not in conf:
                return False
            if not accent:
                return True
            theme_file = _read_text_safe(cfg_home / "btop" / "themes" / "chameleon.theme")
            return f'hi_fg="{accent}"'.lower() in theme_file.lower()
        if name == "mousepad":
            xml_path = _mousepad_style_path()
            xml_txt = _read_text_safe(xml_path)
            if not xml_txt or not has_explicit_lume_marker(xml_txt):
                return False
            if accent and f'value="{accent}"'.lower() not in xml_txt.lower():
                return False
            if shutil.which("gsettings"):
                cur = _gsettings_get_mousepad_scheme()
                if cur is not None and cur != "chameleon":
                    return False
            return True
        if name in ("qt", "qt5", "qt6", "qtengine"):
            def _verify_qtct(ver: str) -> bool:
                qt_conf_path = cfg_home / ver / f"{ver}.conf"
                if not qt_conf_path.is_file():
                    return False
                qt_conf = _read_text_safe(qt_conf_path)
                scheme_m = re.search(r"^color_scheme_path=(.+)$", qt_conf, flags=re.MULTILINE)
                scheme_path = Path(scheme_m.group(1).strip()) if scheme_m else (cfg_home / ver / "colors" / "Chameleon.colors")
                if not scheme_path.is_file():
                    scheme_path = cfg_home / ver / "colors" / "Chameleon.colors"
                colors_file = _read_text_safe(scheme_path)
                if not accent:
                    return bool(colors_file)
                r, g, b = hex_to_rgb(accent)
                return f"BackgroundNormal={r}, {g}, {b}" in colors_file

            def _verify_qtengine() -> bool:
                qtengine_conf = cfg_home / "qtengine" / "config.json"
                if not qtengine_conf.is_file():
                    return False
                try:
                    data = json.loads(_read_text_safe(qtengine_conf) or "{}")
                    theme_cfg = data.get("theme", {}) if isinstance(data, dict) else {}
                    scheme_raw = str(theme_cfg.get("colorScheme", "")).strip()
                    if not scheme_raw:
                        return False
                    scheme_path = Path(str(home) + scheme_raw[1:] if scheme_raw.startswith("~/") else scheme_raw)
                    if not scheme_path.is_file() or not accent:
                        return False
                    r, g, b = hex_to_rgb(accent)
                    return f"BackgroundNormal={r}, {g}, {b}" in _read_text_safe(scheme_path)
                except Exception:
                    return False

            if name == "qt5":
                return _verify_qtct("qt5ct")
            if name == "qt6":
                return _verify_qtct("qt6ct")
            if name == "qtengine":
                return _verify_qtengine()
            qtengine_conf = cfg_home / "qtengine" / "config.json"
            if qtengine_conf.is_file():
                if not _verify_qtengine():
                    return False
                kdeglobals_path = cfg_home / "kdeglobals"
                if kdeglobals_path.is_file() and accent:
                    r, g, b = hex_to_rgb(accent)
                    return f"BackgroundNormal={r}, {g}, {b}" in _read_text_safe(kdeglobals_path)
                return True
            kdeglobals_path = cfg_home / "kdeglobals"
            if (cfg_home / "qt6ct" / "qt6ct.conf").is_file() and _verify_qtct("qt6ct"):
                return True
            if (cfg_home / "qt5ct" / "qt5ct.conf").is_file() and _verify_qtct("qt5ct"):
                return True
            if kdeglobals_path.is_file() and accent:
                r, g, b = hex_to_rgb(accent)
                kde_text = _read_text_safe(kdeglobals_path)
                return ("ColorScheme=Lume" in kde_text
                        and f"BackgroundNormal={r}, {g}, {b}" in kde_text)
            return False
    except Exception:
        return False
    return False


def adapter_in_sync(name: str, theme_id: str, theme_dict: dict | None = None) -> bool:
    entry = read_adapter_state().get(str(name), {})
    if not entry.get("ok"):
        return False
    if entry.get("theme") != str(theme_id):
        return False
    expected = palette_hash(theme_dict)
    if not expected or entry.get("hash") != expected:
        return False
    return verify_adapter(name, theme_id, theme_dict)


def get_cached_variants() -> dict | None:
    if CHAMELEON_PALETTE_FILE.is_file():
        try:
            cached = json.loads(CHAMELEON_PALETTE_FILE.read_text(encoding="utf-8"))
            return cached.get("variants")
        except Exception:
            pass
    return None


def cmd_get(theme_id=None):
    all_themes, _, _ = _runtime_themes_context()
    raw_id, current, origin, migration_notice = read_theme_state_details()
    if theme_id:
        requested = str(theme_id).strip().lower()
        target_id, target_origin, req_notice = _resolve_runtime_theme_id(requested, all_themes)
        if req_notice and requested not in all_themes:
            return {"ok": False, "error": f"Tema '{requested}' não encontrado", "current": current}
    else:
        target_id, target_origin, req_notice = current, origin, migration_notice

    if target_id.startswith("chameleon"):
        THEMES[target_id] = get_chameleon_palette(target_id)
        all_themes[target_id] = THEMES[target_id]
    if target_id not in all_themes:
        return {"ok": False, "error": f"Tema '{target_id}' não encontrado", "current": current}
    theme_info = all_themes[target_id]
    catalog = build_catalog_payload(current, include_legacy=False)
    resolved_from = raw_id if (not theme_id and raw_id and raw_id != current) else None
    merged_variants = dict(get_cached_variants() or {})
    merged_variants.update(catalog["user_palettes"])
    return {
        "ok": True,
        "error": None,
        "current": current,
        "origin": target_origin,
        "resolved_from": resolved_from,
        "migration_notice": req_notice,
        "theme": theme_info,
        "variants": merged_variants,
        "user_themes": catalog["user_themes"],
        "user_theme_errors": catalog["user_theme_errors"],
        "catalog": {
            "themes": catalog["themes"],
            "families": catalog["families"],
        },
        "adapters": {
            "lume-shell": True,
            "kitty": adapter_in_sync("kitty", target_id, theme_info),
            "ghostty": adapter_in_sync("ghostty", target_id, theme_info),
            "hyprland": adapter_in_sync("hyprland", target_id, theme_info),
            "hyprlock": adapter_in_sync("hyprlock", target_id, theme_info),
            "gtk": adapter_in_sync("gtk", target_id, theme_info),
            "btop": adapter_in_sync("btop", target_id, theme_info),
            "mousepad": adapter_in_sync("mousepad", target_id, theme_info),
            "qt": adapter_in_sync("qt", target_id, theme_info),
            "labwc": adapter_in_sync("labwc", target_id, theme_info),
            "mango": adapter_in_sync("mango", target_id, theme_info),
            "fastfetch": adapter_in_sync("fastfetch", target_id, theme_info),
            "omarchy": adapter_in_sync("omarchy", target_id, theme_info),
            "fluxer": adapter_in_sync("fluxer", target_id, theme_info),
            "regreet": adapter_in_sync("regreet", target_id, theme_info),
        },
        "adapter_results": adapter_details_snapshot(target_id, theme_info),
        "integrations": inspect_integrations(target_id, theme_info),
    }


def cmd_sync_hyprlock():
    """Synchronize Hyprlock variables strictly when explicitly opted in."""
    prefs = load_adapter_preferences()
    allowed, deny_reason = authorize_adapter_operation("hyprlock", prefs=prefs, action="command")
    current, theme_info = _active_theme_for_control()
    if not allowed:
        return {
            "ok": False,
            "skipped": True,
            "error": deny_reason,
            "current": current,
            "adapter": "hyprlock",
        }
    if not theme_info:
        return {"ok": False, "error": "Não foi possível carregar o tema atual"}
    ok = sync_hyprlock_theme(palette=theme_info)
    snap = adapter_details_snapshot(current, theme_info).get("hyprlock", {})
    return {
        "ok": ok,
        "error": None if ok else (snap.get("error") or "Falha ao gerar as cores do Hyprlock"),
        "current": current,
        "adapter": "hyprlock",
        "adapter_results": {"hyprlock": snap} if snap else {},
    }


def cmd_sync_regreet(authorize: bool = False):
    """Refresh the shared ReGreet assets when opted in or explicitly authorized during setup."""
    prefs = load_adapter_preferences()
    allowed, deny_reason = authorize_adapter_operation(
        "regreet", prefs=prefs, action="sync-regreet", explicit_authorize=authorize
    )
    current, theme_info = _active_theme_for_control()
    if not allowed:
        return {
            "ok": False,
            "skipped": True,
            "error": deny_reason,
            "current": current,
            "adapter": "regreet",
        }
    if not theme_info:
        return {"ok": False, "error": "Não foi possível carregar o tema atual"}
    ok = sync_regreet_theme(current, theme_info, detect_current_wallpaper())
    snap = adapter_details_snapshot(current, theme_info).get("regreet", {})
    return {
        "ok": ok,
        "error": None if ok else (snap.get("error") or "Falha ao atualizar os arquivos compartilhados do ReGreet"),
        "current": current,
        "adapter": "regreet",
        "adapter_results": {"regreet": snap} if snap else {},
    }


def cmd_list(include_legacy: bool = False):
    raw_id, current, origin, migration_notice = read_theme_state_details()
    catalog = build_catalog_payload(current, include_legacy=include_legacy)
    return {
        "ok": True,
        "error": None,
        "current": current,
        "origin": origin,
        "resolved_from": raw_id if (raw_id and raw_id != current) else None,
        "migration_notice": migration_notice,
        "themes": catalog["themes"],
        "legacy_themes": catalog["legacy_themes"],
        "user_themes": catalog["user_themes"],
        "user_theme_errors": catalog["user_theme_errors"],
        "families": catalog["families"],
    }


def kitty_theme_contents(palette: dict) -> str:
    """Render the active semantic palette in kitty's native config format."""
    term = resolve_ansi_palette(palette)
    lines = [
        f"foreground {term['foreground']}",
        f"background {term['background']}",
        f"selection_foreground {term['selectionForeground']}",
        f"selection_background {term['selectionBackground']}",
        f"cursor {term['cursor']}",
        f"cursor_text_color {term['cursorText']}",
    ]
    if term.get("activeTabBackground"):
        lines.append(f"active_tab_background {term['activeTabBackground']}")
    if term.get("activeTabForeground"):
        lines.append(f"active_tab_foreground {term['activeTabForeground']}")
    if term.get("inactiveTabBackground"):
        lines.append(f"inactive_tab_background {term['inactiveTabBackground']}")
    if term.get("inactiveTabForeground"):
        lines.append(f"inactive_tab_foreground {term['inactiveTabForeground']}")
    if term.get("border"):
        lines.append(f"active_border_color {term['cursor']}")
        lines.append(f"inactive_border_color {term['border']}")
    lines.extend(f"color{index} {value}" for index, value in enumerate(term["palette"]))
    return "\n".join(lines) + "\n"


def _kitty_theme_include(theme_file: Path) -> str:
    include = "${HOME}/.local/state/lume-shell/kitty-theme.conf"
    default_state_file = Path.home() / ".local/state/lume-shell/kitty-theme.conf"
    if theme_file != default_state_file:
        include = str(theme_file)
    return include


def _kitty_managed_config(config_path: Path, theme_file: Path) -> str:
    """Keep kitty's theme include and private runtime socket configured once."""
    content = _read_text_safe(config_path)
    start = "# BEGIN Lume Shell theme integration"
    end = "# END Lume Shell theme integration"
    legacy_start = "# BEGIN Quickshell theme integration"
    legacy_end = "# END Quickshell theme integration"
    include = _kitty_theme_include(theme_file)
    block = "\n".join((
        start,
        "allow_remote_control socket-only",
        "listen_on unix:${XDG_RUNTIME_DIR}/lume-shell-kitty-{kitty_pid}",
        f"include {include}",
        end,
    ))
    pattern = re.compile(
        r"(?:"
        + re.escape(start) + r".*?" + re.escape(end)
        + r"|"
        + re.escape(legacy_start) + r".*?" + re.escape(legacy_end)
        + r")",
        re.DOTALL,
    )
    if pattern.search(content):
        updated = pattern.sub(block, content, count=1)
    else:
        updated = content.rstrip() + "\n\n" + block + "\n"
    return updated


def reload_kitty_config() -> bool:
    """Ask each Kitty process owned by this user to reload its config."""
    try:
        result = subprocess.run(
            ["pgrep", "-u", str(os.getuid()), "-x", "kitty"],
            capture_output=True, text=True, timeout=2,
        )
    except (OSError, subprocess.SubprocessError):
        return False
    if result.returncode != 0:
        return False

    reloaded = False
    for value in result.stdout.split():
        try:
            os.kill(int(value), signal.SIGUSR1)
            reloaded = True
        except (ProcessLookupError, PermissionError, ValueError):
            continue
    return reloaded


def sync_kitty_theme(theme_id: str, config_path: Path | None = None,
                     theme_file: Path | None = None, palette: dict | None = None) -> bool:
    """Write kitty's startup theme and update all reachable kitty windows."""
    config = config_path if config_path is not None else KITTY_CONFIG_PATH
    target = theme_file if theme_file is not None else KITTY_THEME_FILE
    active_palette = palette or THEMES.get(theme_id)
    if not config.is_file() or not active_palette:
        record_adapter("kitty", False, theme_id, details=make_adapter_status(
            "kitty", available=config.is_file(), status="available_unconfigured" if not config.is_file() else "failed",
            error="kitty.conf não encontrado ou paleta ausente.",
        ))
        return False
    safe_cfg, cfg_err = check_safe_destination(config, allow_missing=False)
    if not safe_cfg:
        record_adapter("kitty", False, theme_id, details=make_adapter_status("kitty", available=False, status="conflict", error=cfg_err))
        return False
    allowed, orig_existed, perm_err = check_standalone_write_permission(
        STATE_DIR,
        "kitty",
        target,
        legacy_marker_check=lambda t: has_explicit_lume_marker(t) or (
            target == STATE_DIR / "kitty-theme.conf" and "selection_foreground " in t and "color15 " in t
        ),
    )
    if not allowed:
        record_adapter("kitty", False, theme_id, details=make_adapter_status("kitty", available=True, status="conflict", error=perm_err))
        return False

    try:
        content = kitty_theme_contents(active_palette)
        atomic_write_text(target, content, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            "kitty",
            target,
            operation="create_file",
            original_existed=orig_existed,
            content_hash=sha256_text(content),
        )

        new_config = _kitty_managed_config(config, target)
        if new_config != config.read_text(encoding="utf-8"):
            atomic_write_text(config, new_config, reject_symlink=True)
            save_ownership_record(
                STATE_DIR,
                "kitty",
                config,
                operation="managed_block",
                original_existed=True,
                managed_block={
                    "begin": "# BEGIN Lume Shell theme integration",
                    "end": "# END Lume Shell theme integration",
                },
            )

        sockets = sorted({
            *KITTY_RUNTIME_DIR.glob("lume-shell-kitty-*"),
            *KITTY_RUNTIME_DIR.glob("quickshell-kitty-*"),
        })
        updated_live_windows = False
        warnings: list[str] = []
        if sockets:
            executable = shutil.which("kitten") or shutil.which("kitty")
            if executable:
                results = [subprocess.run(
                    [executable, "@", "--to", f"unix:{socket}", "set-colors",
                     "--all", "--configured", str(target)],
                    capture_output=True, text=True, timeout=3,
                ) for socket in sockets]
                updated_live_windows = bool(results) and all(result.returncode == 0 for result in results)
                if updated_live_windows and re.search(r"^\s*dynamic_background_opacity\s+(?:yes|true|1)\s*$", new_config, re.MULTILINE):
                    m_op = re.search(r"^\s*background_opacity\s+([0-9]+(?:\.[0-9]+)?)\s*$", new_config, re.MULTILINE)
                    user_opacity = float(m_op.group(1)) if m_op else 1.0
                    is_light = str(active_palette.get("category", "")).lower() == "light"
                    target_opacity = "0.94" if (is_light and user_opacity < 0.94) else "default"
                    for socket in sockets:
                        subprocess.run(
                            [executable, "@", "--to", f"unix:{socket}", "set-background-opacity",
                             "--all", target_opacity],
                            capture_output=True, text=True, timeout=3,
                        )

        # The SIGUSR1 fallback also works in already-open Kitty processes that
        # predate the remote-control socket setting.
        sig_ok = False
        if not updated_live_windows:
            sig_ok = reload_kitty_config()
            if sockets and not sig_ok:
                warnings.append("Sockets Kitty detectados mas recarga ao vivo não confirmada.")

        reload_step = "reload_requested" if (updated_live_windows or sig_ok) else "unverified"
        record_adapter("kitty", True, theme_id, active_palette, details=make_adapter_status(
            "kitty",
            available=True,
            status="reload_requested" if (updated_live_windows or sig_ok) else "configured",
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": reload_step},
            warnings=warnings,
        ))
        return True
    except (OSError, subprocess.SubprocessError, ValueError) as exc:
        record_adapter("kitty", False, theme_id, details=make_adapter_status(
            "kitty", available=True, status="failed", error=f"Falha ao sincronizar Kitty: {exc}",
        ))
        return False


def get_ghostty_ptys() -> list[str]:
    """
    Encontra todos os pseudo-terminais (/dev/pts/*) pertencentes a instâncias do Ghostty.
    """
    ptys = set()
    import subprocess
    try:
        res = subprocess.run(["pgrep", "-u", str(os.getuid()), "ghostty"], capture_output=True, text=True, timeout=1)
        if res.returncode == 0:
            for gpid in res.stdout.strip().split():
                c_res = subprocess.run(["pgrep", "-P", gpid], capture_output=True, text=True, timeout=1)
                if c_res.returncode == 0:
                    for cpid in c_res.stdout.strip().split():
                        for fd in [0, 1, 2]:
                            p = Path(f"/proc/{cpid}/fd/{fd}")
                            try:
                                target = os.readlink(p)
                                if target.startswith("/dev/pts/") and target != "/dev/ptmx":
                                    ptys.add(target)
                            except Exception:
                                pass
    except Exception:
        pass
    return sorted(list(ptys))


def broadcast_osc_palette(palette: dict | None = None) -> int:
    """
    Transmite sequências de controle OSC (OSC 10, 11, 12, 4) para todos os terminais
    Ghostty ativos para atualização visual imediata de superfícies abertas.
    """
    if not palette or "colors" not in palette:
        return 0

    term = resolve_ansi_palette(palette)
    bg = term["background"]
    fg = term["foreground"]
    cursor = term["cursor"]
    ansi = term["palette"]

    seqs = [f"\033]10;{fg}\007", f"\033]11;{bg}\007", f"\033]12;{cursor}\007"]
    for i, col in enumerate(ansi):
        seqs.append(f"\033]4;{i};{col}\007")
    payload = "".join(seqs)

    count = 0
    for pty in get_ghostty_ptys():
        try:
            with open(pty, "w", encoding="utf-8") as f:
                f.write(payload)
                f.flush()
            count += 1
        except Exception:
            pass
    return count


def reload_ghostty() -> bool:
    """
    Envia sinal SIGUSR2 para todos os processos Ghostty do usuário atual
    para forçar o recarregamento imediato da configuração e do tema.
    """
    import shutil
    import subprocess

    if shutil.which("pkill"):
        try:
            res = subprocess.run(
                ["pkill", "-SIGUSR2", "-u", str(os.getuid()), "ghostty"],
                capture_output=True,
                text=True,
                timeout=2,
            )
            return res.returncode == 0
        except Exception:
            pass
    return False


def sync_ghostty_theme(theme_id: str, config_path: Path | None = None, themes_dir: Path | None = None, palette: dict | None = None) -> bool:
    """
    Sincroniza o tema selecionado com a configuração do Ghostty (~/.config/ghostty/config).
    O Ghostty recebe o sinal SIGUSR2 e recarrega as cores instantaneamente sem fechar os terminais.
    """
    path = config_path if config_path is not None else GHOSTTY_CONFIG_PATH
    if not path.is_file():
        record_adapter("ghostty", False, theme_id, details=make_adapter_status(
            "ghostty", available=False, status="available_unconfigured", error="ghostty/config não encontrado.",
        ))
        return False
    safe_cfg, cfg_err = check_safe_destination(path, allow_missing=False)
    if not safe_cfg:
        record_adapter("ghostty", False, theme_id, details=make_adapter_status("ghostty", available=False, status="conflict", error=cfg_err))
        return False

    all_themes, _, _ = _runtime_themes_context()
    active_palette = palette or all_themes.get(theme_id) or (get_chameleon_palette(theme_id) if theme_id.startswith("chameleon") else None)
    ghostty_theme = GHOSTTY_THEME_MAP.get(theme_id)
    if not ghostty_theme and active_palette and active_palette.get("origin") == "user":
        ghostty_theme = f"lume-user-{theme_id}"
    if not ghostty_theme:
        record_adapter("ghostty", False, theme_id, details=make_adapter_status(
            "ghostty", available=True, status="unsupported", error=f"Tema '{theme_id}' não possui mapeamento Ghostty.",
        ))
        return False

    if theme_id.startswith("chameleon"):
        try:
            generate_ghostty_chameleon_theme(palette=palette, themes_dir=themes_dir)
        except UnsafeDestinationError as exc:
            record_adapter("ghostty", False, theme_id, details=make_adapter_status("ghostty", available=True, status="conflict", error=str(exc)))
            return False
        except OSError as exc:
            record_adapter("ghostty", False, theme_id, details=make_adapter_status("ghostty", available=True, status="failed", error=str(exc)))
            return False
    elif (theme_id.startswith("lume-original") or (active_palette and active_palette.get("origin") == "user")) and active_palette:
        try:
            generate_ghostty_theme_file(ghostty_theme, active_palette, themes_dir=themes_dir)
        except UnsafeDestinationError as exc:
            record_adapter("ghostty", False, theme_id, details=make_adapter_status("ghostty", available=True, status="conflict", error=str(exc)))
            return False
        except OSError as exc:
            record_adapter("ghostty", False, theme_id, details=make_adapter_status("ghostty", available=True, status="failed", error=str(exc)))
            return False

    try:
        _upsert_single_key_line_and_record(
            path,
            "ghostty",
            "theme",
            r"^\s*theme\s*=.*$",
            r"^\s*theme\s*=\s*(.+?)\s*$",
            f"theme = {ghostty_theme}",
            ghostty_theme,
        )

        if active_palette:
            broadcast_osc_palette(active_palette)
        sig_ok = reload_ghostty()
        record_adapter("ghostty", True, theme_id, active_palette, details=make_adapter_status(
            "ghostty",
            available=True,
            status="reload_requested" if sig_ok else "configured",
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": "reload_requested" if sig_ok else "unverified"},
        ))
        return True
    except Exception as exc:
        record_adapter("ghostty", False, theme_id, details=make_adapter_status("ghostty", available=True, status="failed", error=f"Falha ao sincronizar Ghostty: {exc}"))
        return False


def hex_to_rgb_tuple(hex_str: str) -> tuple[int, int, int]:
    h = str(hex_str or "#000000").lstrip("#")
    if len(h) == 3:
        h = "".join(c * 2 for c in h)
    elif len(h) < 6:
        h = h.ljust(6, "0")
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def to_hyprlang_rgba(hex_str: str, alpha: float = 1.0) -> str:
    r, g, b = hex_to_rgb_tuple(hex_str)
    return f"rgba({r}, {g}, {b}, {alpha:.2f})"


def to_hyprlang_rgb(hex_str: str) -> str:
    r, g, b = hex_to_rgb_tuple(hex_str)
    return f"rgb({r}, {g}, {b})"


def to_hyprland_hex_rgba(hex_str: str, alpha_hex: str = "ee") -> str:
    h = str(hex_str or "#89b4fa").lstrip("#")
    if len(h) == 3:
        h = "".join(c * 2 for c in h)
    elif len(h) < 6:
        h = h.ljust(6, "0")
    return f"rgba({h[:6]}{alpha_hex})"


def export_canonical_palette(theme_data: dict) -> Path:
    """
    Salva a paleta canônica central em ~/.local/state/lume-shell/current_palette.json.
    Mantém symlink de compatibilidade em ~/.local/state/quickshell/current_palette.json.
    """
    try:
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        out = {
            "id": theme_data.get("id", ""),
            "name": theme_data.get("name", ""),
            "wallpaper": str(detect_current_wallpaper() or ""),
            "colors": theme_data.get("colors", {}),
        }
        if theme_data.get("functionalAccents"):
            out["functionalAccents"] = theme_data["functionalAccents"]
        if theme_data.get("ansi"):
            out["ansi"] = theme_data["ansi"]
        temp = CANONICAL_PALETTE_FILE.with_suffix(".tmp")
        temp.write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        temp.replace(CANONICAL_PALETTE_FILE)
        for legacy in legacy_siblings(CANONICAL_PALETTE_FILE):
            ensure_compat_symlink(legacy, CANONICAL_PALETTE_FILE)
            break
    except Exception:
        pass
    return CANONICAL_PALETTE_FILE


def sync_hyprland_theme(palette: dict | None = None, cache_dir: Path | None = None) -> bool:
    """
    Gera ~/.cache/hypr/theme.lua e aplica as cores de borda no Hyprland ao vivo via hyprctl eval.
    """
    tid = str((palette or {}).get("id", ""))
    if not palette or "colors" not in palette:
        record_adapter("hyprland", False, tid, details=make_adapter_status("hyprland", status="failed", error="Paleta inválida para Hyprland."))
        return False
    try:
        target_dir = cache_dir if cache_dir is not None else HYPR_CACHE_DIR
        target_file = target_dir / "theme.lua"
        colors = palette["colors"]
        accent = colors.get("accent", "#89b4fa")
        surface = colors.get("surface", "#313244")
        foreground = colors.get("foreground", "#cdd6f4")
        active_text = colors.get("onPrimary") or _readable_on(accent)

        active_border = to_hyprland_hex_rgba(accent, "ee")
        inactive_border = to_hyprland_hex_rgba(surface, "88")
        group_border_active = to_hyprland_hex_rgba(accent, "ee")
        group_border_inactive = to_hyprland_hex_rgba(surface, "88")
        groupbar_active = to_hyprland_hex_rgba(accent, "ee")
        groupbar_inactive = to_hyprland_hex_rgba(surface, "e8")
        groupbar_text_active = to_hyprland_hex_rgba(active_text, "ff")
        groupbar_text_inactive = to_hyprland_hex_rgba(foreground, "ff")

        lua_content = (
            "-- Generated by Lume Shell Theme Manager\n"
            "return {\n"
            f'    id = "{palette.get("id", "")}",\n'
            f'    active_border = "{active_border}",\n'
            f'    inactive_border = "{inactive_border}",\n'
            f'    group_border_active = "{group_border_active}",\n'
            f'    group_border_inactive = "{group_border_inactive}",\n'
            f'    groupbar_active = "{groupbar_active}",\n'
            f'    groupbar_inactive = "{groupbar_inactive}",\n'
            f'    groupbar_text_active = "{groupbar_text_active}",\n'
            f'    groupbar_text_inactive = "{groupbar_text_inactive}",\n'
            "}\n"
        )

        allowed, perm_err = _write_owned_text_file("hyprland", target_file, lua_content)
        if not allowed:
            record_adapter("hyprland", False, tid, details=make_adapter_status("hyprland", available=True, status="conflict", error=perm_err))
            return False

        warnings: list[str] = []
        reload_step = "unverified"
        if is_hyprland_session() and shutil.which("hyprctl"):
            eval_cmd = (
                f'hl.config({{ general = {{ col = {{ '
                f'active_border = {{ colors = {{ "{active_border}" }}, angle = 45 }}, '
                f'inactive_border = "{inactive_border}" '
                f'}} }}, group = {{ col = {{ '
                f'border_active = {{ colors = {{ "{group_border_active}" }}, angle = 45 }}, '
                f'border_inactive = "{group_border_inactive}", '
                f'border_locked_active = {{ colors = {{ "{group_border_active}" }}, angle = 45 }}, '
                f'border_locked_inactive = "{group_border_inactive}" '
                f'}}, groupbar = {{ col = {{ '
                f'active = "{groupbar_active}", '
                f'inactive = "{groupbar_inactive}", '
                f'locked_active = "{groupbar_active}", '
                f'locked_inactive = "{groupbar_inactive}" '
                f'}}, text_color = "{groupbar_text_active}", '
                f'text_color_inactive = "{groupbar_text_inactive}" '
                f'}} }} }})'
            )
            try:
                res = subprocess.run(
                    ["hyprctl", "eval", eval_cmd],
                    capture_output=True,
                    text=True,
                    timeout=1,
                )
                if res.returncode == 0:
                    reload_step = "reload_requested"
                else:
                    warnings.append("hyprctl eval retornou erro ao atualizar sessão ao vivo.")
            except Exception as exc:
                warnings.append(f"Falha ao executar hyprctl eval: {exc}")

        status = "reload_requested" if reload_step == "reload_requested" else ("partial" if warnings else "configured")
        record_adapter("hyprland", True, tid, palette, details=make_adapter_status(
            "hyprland", available=True, status=status,
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": reload_step},
            warnings=warnings,
        ))
        return True
    except Exception as exc:
        record_adapter("hyprland", False, tid, details=make_adapter_status(
            "hyprland", available=True, status="failed", error=f"Falha ao sincronizar Hyprland: {exc}",
        ))
        return False


def to_theme_hex_rgba(color: str, alpha: int) -> str:
    if not re.fullmatch(r"#[0-9a-fA-F]{6}", str(color)):
        return ""
    return f"0x{color[1:]}{alpha:02X}".upper()


def sync_mango_theme(palette: dict | None = None, config_path: Path | None = None) -> bool:
    """Keep Mango's compact group tabs aligned with the active theme palette."""
    tid = str((palette or {}).get("id", ""))
    colors = (palette or {}).get("colors", {})
    accent = str(colors.get("accent", "")).lower()
    surface = str(colors.get("surface", "")).lower()
    foreground = str(colors.get("foreground", "")).lower()
    active_text = str(colors.get("onPrimary") or _readable_on(accent)).lower()
    path = config_path if config_path is not None else MANGO_CONFIG_PATH
    if not all(re.fullmatch(r"#[0-9a-f]{6}", c) for c in (accent, surface, foreground, active_text)):
        record_adapter("mango", False, tid, palette, details=make_adapter_status("mango", available=path.is_file(), status="failed", error="Paleta inválida para MangoWC."))
        return False
    safe, sym_err = check_safe_destination(path, allow_missing=False)
    if not safe:
        record_adapter("mango", False, tid, details=make_adapter_status(
            "mango", available=False, status="conflict" if path.is_symlink() else "available_unconfigured", error=sym_err,
        ))
        return False

    values = {
        "group_bar_decorate_fg_color": to_theme_hex_rgba(foreground, 0xFF),
        "group_bar_decorate_bg_color": to_theme_hex_rgba(surface, 0xE8),
        "group_bar_decorate_focus_fg_color": to_theme_hex_rgba(active_text, 0xFF),
        "group_bar_decorate_focus_bg_color": to_theme_hex_rgba(accent, 0xEE),
        "group_bar_decorate_border_color": to_theme_hex_rgba(accent, 0xEE),
    }
    try:
        content = path.read_text(encoding="utf-8")
        orig_values: dict[str, str] = {}
        for key, value in values.items():
            pattern = re.compile(r"^[ \t]*" + re.escape(key) + r"[ \t]*=[ \t]*(.+?)[ \t]*$", re.MULTILINE)
            m = pattern.search(content)
            if not m:
                raise ValueError(f"Mango setting not found: {key}")
            orig_values[key] = m.group(1).strip()
            content, count = pattern.subn(f"{key}={value}", content, count=1)
            if count != 1:
                raise ValueError(f"Mango setting not found: {key}")
        atomic_write_text(path, content, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            "mango",
            path,
            operation="modify_keys",
            original_existed=True,
            original_values=orig_values,
            applied_values=values,
            managed_keys=list(values.keys()),
        )
        warnings: list[str] = []
        reload_step = "unverified"
        if is_mango_session() and shutil.which("mmsg"):
            try:
                res = subprocess.run(
                    ["mmsg", "dispatch", "reload_config"],
                    capture_output=True, text=True, timeout=3,
                )
                if res.returncode == 0:
                    reload_step = "reload_requested"
                else:
                    warnings.append("mmsg dispatch reload_config falhou.")
            except Exception as exc:
                warnings.append(f"Falha ao executar mmsg: {exc}")
        record_adapter("mango", True, tid, palette, details=make_adapter_status(
            "mango", available=True, status="reload_requested" if reload_step == "reload_requested" else ("partial" if warnings else "configured"),
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": reload_step},
            warnings=warnings,
        ))
        return True
    except (OSError, ValueError) as exc:
        record_adapter("mango", False, tid, palette, details=make_adapter_status("mango", available=path.is_file(), status="failed", error=f"Falha ao atualizar MangoWC: {exc}"))
        return False


def sync_hyprlock_theme(palette: dict | None = None, cache_dir: Path | None = None) -> bool:
    """
    Gera ~/.cache/hypr/hyprlock_colors.conf com variáveis de cor para o hyprlock.
    """
    tid = str((palette or {}).get("id", ""))
    if not palette or "colors" not in palette:
        record_adapter("hyprlock", False, tid, details=make_adapter_status("hyprlock", status="failed", error="Paleta inválida para Hyprlock."))
        return False
    try:
        target_dir = cache_dir if cache_dir is not None else HYPRLOCK_COLORS_CONF.parent
        target_file = target_dir / "hyprlock_colors.conf"
        colors = palette["colors"]
        accent = colors.get("accent", "#89b4fa")
        surface = colors.get("surface", "#313244")
        foreground = colors.get("foreground", "#cdd6f4")
        lock_surface = colors.get("backgroundOpaque", surface)
        is_light = palette.get("category") == "light"
        lock_border = colors.get("grey", "#8c8fa1") if is_light else "#ffffff"
        green = colors.get("green", "#a6e3a1")
        red = colors.get("red", "#f38ba8")

        conf_content = (
            "# Generated by Lume Shell Theme Manager\n"
            f"$accent = {to_hyprlang_rgba(accent, 0.60)}\n"
            f"$surface = {to_hyprlang_rgba(surface, 0.90)}\n"
            f"$lockSurface = {to_hyprlang_rgba(lock_surface, 0.68)}\n"
            f"$lockBorder = {to_hyprlang_rgba(lock_border, 0.22 if is_light else 0.12)}\n"
            f"$font = {to_hyprlang_rgb(foreground)}\n"
            f"$fontAlpha = {to_hyprlang_rgba(foreground, 0.80)}\n"
            f"$check = {to_hyprlang_rgba(green, 1.00)}\n"
            f"$fail = {to_hyprlang_rgba(red, 1.00)}\n"
        )

        allowed, perm_err = _write_owned_text_file("hyprlock", target_file, conf_content)
        if not allowed:
            record_adapter("hyprlock", False, tid, details=make_adapter_status("hyprlock", available=True, status="conflict", error=perm_err))
            return False
        record_adapter("hyprlock", True, tid, palette, details=make_adapter_status(
            "hyprlock", available=True, status="configured",
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": "unverified"},
        ))
        return True
    except Exception as exc:
        record_adapter("hyprlock", False, tid, details=make_adapter_status("hyprlock", available=True, status="failed", error=f"Falha ao sincronizar Hyprlock: {exc}"))
        return False


def reconfigure_labwc() -> bool:
    """Recarrega o labwc ao vivo; só faz sentido dentro da sessão labwc."""
    if not os.environ.get("LABWC_PID"):
        return False
    if not shutil.which("labwc"):
        return False
    try:
        res = subprocess.run(
            ["labwc", "--reconfigure"],
            capture_output=True, text=True, timeout=5,
        )
        return res.returncode == 0
    except Exception:
        return False


def reload_sway() -> bool:
    if not is_sway_session() or not shutil.which("swaymsg"):
        return False
    try:
        res = subprocess.run(
            ["swaymsg", "reload"],
            capture_output=True, text=True, timeout=3,
        )
        return res.returncode == 0
    except Exception:
        return False


def sync_sway_theme(palette: dict | None = None, cache_dir: Path | None = None) -> bool:
    """
    Gera ~/.cache/sway/theme.conf a partir da paleta e recarrega o Sway/SwayFX
    ao vivo quando estiver em uma sessão Sway (SWAYSOCK / XDG_CURRENT_DESKTOP).
    """
    tid = str((palette or {}).get("id", ""))
    if not palette or "colors" not in palette:
        record_adapter("sway", False, tid, details=make_adapter_status("sway", status="failed", error="Paleta inválida para Sway."))
        return False
    try:
        target_dir = (
            Path(cache_dir)
            if cache_dir is not None
            else Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "sway"
        )
        target_file = target_dir / "theme.conf"
        colors = palette["colors"]
        accent = colors.get("accent", "#89b4fa")
        bg = colors.get("backgroundOpaque", "#1e1e2e")
        surface = colors.get("surface", bg)
        surface_hover = colors.get("surfaceHover", surface)
        foreground = colors.get("foreground", "#cdd6f4")
        grey = colors.get("grey", "#585b70")
        red = colors.get("red", "#f38ba8")
        on_accent = colors.get("onPrimary") or _readable_contrast_on(accent)
        on_red = _readable_contrast_on(red)
        inactive_bg = surface_hover
        inactive_border = colors.get("outlineVariant") or colors.get("borderSubtle") or bg
        inactive_text = foreground if foreground else grey

        theme_content = (
            f"# Generated by Lume Shell Theme Manager — tema {tid}.\n"
            "# Regenerado em `set` / `update-wallpaper`. Inclua este arquivo no\n"
            "# ~/.config/sway/config (ex.: `include ~/.cache/sway/theme*.conf`).\n"
            "# class                 border      background  text          indicator   child_border\n"
            f"client.focused          {accent} {accent} {on_accent} {accent} {accent}\n"
            f"client.focused_inactive {inactive_border} {inactive_bg} {inactive_text} {inactive_border} {inactive_border}\n"
            f"client.unfocused        {inactive_border} {inactive_bg} {inactive_text} {inactive_border} {inactive_border}\n"
            f"client.urgent           {red} {red} {on_red} {red} {red}\n"
        )

        allowed, perm_err = _write_owned_text_file("sway", target_file, theme_content)
        if not allowed:
            record_adapter("sway", False, tid, details=make_adapter_status("sway", available=True, status="conflict", error=perm_err))
            return False

        warnings: list[str] = []
        reload_step = "unverified"
        if is_sway_session():
            if reload_sway():
                reload_step = "reload_requested"
            else:
                warnings.append("swaymsg reload falhou; verifique a sessão ativa.")
        record_adapter("sway", True, tid, palette, details=make_adapter_status(
            "sway",
            available=True,
            status="reload_requested" if reload_step == "reload_requested" else ("partial" if warnings else "configured"),
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": reload_step},
            warnings=warnings,
        ))
        return True
    except Exception as exc:
        record_adapter("sway", False, tid, details=make_adapter_status(
            "sway", available=True, status="failed", error=f"Falha ao sincronizar Sway: {exc}",
        ))
        return False


def sync_labwc_theme(palette: dict | None = None, config_home: Path | None = None) -> bool:
    """
    Gera ~/.config/labwc/themerc-override a partir da paleta e recarrega
    o labwc ao vivo quando estiver na sessão labwc (LABWC_PID).
    """
    tid = str((palette or {}).get("id", ""))
    if not palette or "colors" not in palette:
        record_adapter("labwc", False, tid, details=make_adapter_status("labwc", status="failed", error="Paleta inválida para labwc."))
        return False
    try:
        base = Path(config_home) if config_home is not None else lume_config_home()
        target_file = base / "labwc" / "themerc-override"
        colors = palette["colors"]
        accent = colors.get("accent", "#89b4fa")
        bg = colors.get("backgroundOpaque", "#1e1e2e")
        surface = colors.get("surface", bg)
        surface_hover = colors.get("surfaceHover", "#45475a")
        surface_selected = colors.get("surfaceSelected", surface_hover)
        foreground = colors.get("foreground", "#cdd6f4")
        grey = colors.get("grey", "#585b70")
        is_light = str(palette.get("category", "")).lower() == "light"
        inactive_title_bg = surface if is_light else darken_hex(bg)
        menu_title_fg = _readable_contrast_on(accent)

        override_content = (
            f"# Generated by Lume Shell Theme Manager — tema {tid}.\n"
            "# Regenerado em `set` / `update-wallpaper`. Edições manuais aqui\n"
            "# são substituídas na próxima sincronização de tema.\n"
            "border.width: 2\n"
            f"window.active.border.color: {accent}\n"
            f"window.inactive.border.color: {surface_hover}\n"
            f"window.active.title.bg.color: {bg}\n"
            f"window.inactive.title.bg.color: {inactive_title_bg}\n"
            f"window.active.label.text.color: {foreground}\n"
            f"window.inactive.label.text.color: {grey}\n"
            f"window.active.button.unpressed.image.color: {foreground}\n"
            f"window.inactive.button.unpressed.image.color: {grey}\n"
            f"window.active.button.hover.image.color: {accent}\n"
            f"window.button.hover.bg.color: {surface_hover}\n"
            "window.button.hover.bg.corner-radius: 6\n"
            f"menu.border.color: {surface_hover}\n"
            f"menu.items.bg.color: {bg}\n"
            f"menu.items.text.color: {foreground}\n"
            f"menu.items.active.bg.color: {surface_selected}\n"
            f"menu.items.active.text.color: {foreground}\n"
            f"menu.separator.color: {grey}\n"
            f"menu.title.bg.color: {accent}\n"
            f"menu.title.text.color: {menu_title_fg}\n"
            f"osd.bg.color: {bg}\n"
            f"osd.border.color: {surface_hover}\n"
            f"osd.label.text.color: {foreground}\n"
            f"osd.window-switcher.style-classic.item.active.border.color: {accent}\n"
            f"osd.window-switcher.style-classic.item.active.bg.color: {surface_selected}\n"
            f"snapping.overlay.region.bg.color: {accent}26\n"
            f"snapping.overlay.region.border.color: {accent}\n"
            f"snapping.overlay.edge.bg.color: {accent}26\n"
            f"snapping.overlay.edge.border.color: {accent}\n"
        )

        allowed, perm_err = _write_owned_text_file("labwc", target_file, override_content)
        if not allowed:
            record_adapter("labwc", False, tid, details=make_adapter_status("labwc", available=True, status="conflict", error=perm_err))
            return False
        warnings: list[str] = []
        reload_step = "unverified"
        if os.environ.get("LABWC_PID"):
            if reconfigure_labwc():
                reload_step = "reload_requested"
            else:
                warnings.append("labwc --reconfigure falhou; verifique a sessão ativa.")
        record_adapter("labwc", True, tid, palette, details=make_adapter_status(
            "labwc",
            available=True,
            status="reload_requested" if reload_step == "reload_requested" else ("partial" if warnings else "configured"),
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": reload_step},
            warnings=warnings,
        ))
        return True
    except Exception as exc:
        record_adapter("labwc", False, tid, details=make_adapter_status(
            "labwc", available=True, status="failed", error=f"Falha ao sincronizar labwc: {exc}",
        ))
        return False


def gtk_theme_dirs() -> list[Path]:
    home = Path.home()
    seen = []
    for base in (
        home / ".themes",
        Path(os.environ.get("XDG_DATA_HOME", home / ".local/share")) / "themes",
        Path("/usr/share/themes"),
    ):
        if base.is_dir() and base not in seen:
            seen.append(base)
    return seen


def gtk_theme_installed(name: str) -> bool:
    """Adwaita é embutido; demais temas exigem gtk-3.0 ou gtk-4.0 no disco."""
    if name == "Adwaita":
        return True
    for base in gtk_theme_dirs():
        d = base / name
        if (d / "gtk-3.0" / "gtk.css").is_file() or (d / "gtk-4.0" / "gtk.css").is_file():
            return True
    return False


def _is_lume_generated_gtk_theme(name: str) -> bool:
    clean = str(name or "").strip().lower()
    return clean in ("chameleon", "lume-shell") or clean.startswith("lume-shell-")


def _resolve_gtk_themes_dir(themes_dir: Path | None = None) -> Path:
    if themes_dir is not None:
        return Path(themes_dir)
    if GTK_THEMES_DIR != _DEFAULT_GTK_THEMES_DIR:
        return GTK_THEMES_DIR
    home = Path.home()
    legacy = home / ".themes"
    xdg_data_home = os.environ.get("XDG_DATA_HOME")
    xdg_data = Path(xdg_data_home) if xdg_data_home else home / ".local" / "share"
    xdg_themes = xdg_data / "themes"
    # Some installations keep the legacy ~/.themes name as a symlink to the
    # XDG theme directory. Write through the canonical XDG path so our
    # symlink-safety checks still protect unexpected destinations.
    if legacy.is_symlink():
        try:
            if legacy.resolve() == xdg_themes.resolve():
                return xdg_themes
        except OSError:
            pass
    if legacy.exists():
        return legacy
    if xdg_data_home:
        return xdg_themes
    return legacy


def _gtk_theme_css_exists(theme_name: str, sub: str, themes_dir: Path | None = None) -> bool:
    for base in [_resolve_gtk_themes_dir(themes_dir), *gtk_theme_dirs()]:
        if (base / theme_name / sub / "gtk.css").is_file():
            return True
    return False


def pick_gtk_theme(category: str) -> str:
    """Deterministic safe fallback GTK theme (never picks personal developer themes)."""
    _ = category
    return "Adwaita"


def _breeze_icon_variant_for_mode(current_icon: str | None, dark: bool) -> str | None:
    """Return paired Breeze icon variant only when current icon theme is already Breeze."""
    clean = str(current_icon or "").strip().strip("'\"").lower()
    if clean not in ("breeze", "breeze-dark"):
        return None
    target = "breeze-dark" if dark else "breeze"
    home = Path.home()
    xdg_data = Path(os.environ.get("XDG_DATA_HOME", home / ".local" / "share"))
    icon_dirs = (
        home / ".icons",
        xdg_data / "icons",
        Path("/usr/share/icons"),
    )
    if any((base / target / "index.theme").is_file() or (base / target).is_dir() for base in icon_dirs):
        return target
    return None


def _write_gtk_version_settings_ini(version: str, gtk_theme: str, dark: bool,
                                    config_home: Path | None = None) -> bool:
    base = config_home if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    ini = base / version / "settings.ini"
    aid = "gtk3" if version == "gtk-3.0" else "gtk4"
    safe, _ = check_safe_destination(ini, allow_missing=True)
    if not safe:
        return False
    try:
        orig_existed = ini.is_file()
        existing = ini.read_text(encoding="utf-8") if orig_existed else ""
        if existing.strip():
            # Reject syntactically broken INI files honestly instead of appending over corruption.
            parser = configparser.ConfigParser()
            parser.read_string(existing)
        prev_rec = get_ownership_record(STATE_DIR, aid, ini)
        prev_orig = (prev_rec or {}).get("originalValues") or {}
        prev_applied = (prev_rec or {}).get("appliedValues") or {}
        prev_theme = _read_ini_key_raw(existing, "Settings", "gtk-theme-name")
        prev_dark = _read_ini_key_raw(existing, "Settings", "gtk-application-prefer-dark-theme")
        prev_icon = _read_ini_key_raw(existing, "Settings", "gtk-icon-theme-name")
        dark_val = "1" if dark else "0"
        updates = {
            "gtk-theme-name": gtk_theme,
            "gtk-application-prefer-dark-theme": dark_val,
        }
        orig_values = {
            "gtk-theme-name": prev_theme,
            "gtk-application-prefer-dark-theme": prev_dark,
        }
        applied_values = dict(updates)
        managed_keys = ["gtk-theme-name", "gtk-application-prefer-dark-theme"]

        next_icon = _breeze_icon_variant_for_mode(prev_icon, dark)
        if next_icon is not None:
            updates["gtk-icon-theme-name"] = next_icon
            if (
                "gtk-icon-theme-name" in prev_orig
                and prev_icon is not None
                and prev_icon.strip() == str(prev_applied.get("gtk-icon-theme-name", "")).strip()
            ):
                orig_values["gtk-icon-theme-name"] = prev_orig["gtk-icon-theme-name"]
            else:
                orig_values["gtk-icon-theme-name"] = prev_icon
            applied_values["gtk-icon-theme-name"] = next_icon
            managed_keys.append("gtk-icon-theme-name")

        updated = update_ini_section_keys_preserving(
            existing,
            "Settings",
            updates,
        )
        atomic_write_text(ini, updated, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            aid,
            ini,
            operation="modify_keys",
            original_existed=orig_existed,
            original_values=orig_values,
            applied_values=applied_values,
            managed_keys=managed_keys,
        )
        return True
    except Exception:
        return False


def _write_gtk_settings_ini(gtk_theme: str, dark: bool, config_home: Path | None = None) -> bool:
    ok3 = _write_gtk_version_settings_ini("gtk-3.0", gtk_theme, dark, config_home=config_home)
    ok4 = _write_gtk_version_settings_ini("gtk-4.0", gtk_theme, dark, config_home=config_home)
    return ok3 or ok4


def _chameleon_gtk_css(c: dict) -> str:
    """Render the GTK fallback stylesheet from the active semantic palette."""
    surface = c.get("surface", "#313244")
    values = {
        "BG": c.get("backgroundOpaque", "#1e1e2e"),
        "SURF": surface,
        "HOVER": c.get("surfaceHover", "#45475a"),
        "FG": c.get("foreground", "#cdd6f4"),
        "DIM": c.get("offWhite", "#bac2de"),
        "GREY": c.get("grey", "#585b70"),
        "ACC": c.get("accent", "#89b4fa"),
        "RED": c.get("red", "#f38ba8"),
        "GREEN": c.get("green", "#a6e3a1"),
        "YELLOW": c.get("yellow", "#f9e2af"),
        "MANTLE": darken_hex(surface),
    }
    stylesheet = (SCRIPT_DIR / "templates" / "gtk-chameleon.css").read_text(encoding="utf-8")
    for name, value in values.items():
        stylesheet = stylesheet.replace(f"__QS_{name}__", value)
    return stylesheet


def _find_gtk_template(explicit_template: Path | None = None) -> Path | None:
    """Return an explicitly supplied non-generated GTK template, never arbitrary host themes."""
    if explicit_template is not None:
        candidate = Path(explicit_template)
        if (
            candidate.is_dir()
            and not _is_lume_generated_gtk_theme(candidate.name)
            and (candidate / "gtk-3.0" / "gtk.css").is_file()
            and (candidate / "gtk-4.0" / "gtk.css").is_file()
        ):
            return candidate
    return None


def generate_gtk_chameleon_theme(palette: dict | None = None,
                                 themes_dir: Path | None = None,
                                 name: str = "chameleon",
                                 template_dir: Path | None = None) -> Path:
    """Generate a GTK 3+4 theme deterministically without destroying unrelated user assets."""
    p = palette or get_chameleon_palette(read_current_theme_id())
    c = p.get("colors", {})
    t_dir = _resolve_gtk_themes_dir(themes_dir)
    theme_dir = t_dir / name
    safe, sym_err = check_safe_destination(theme_dir, allow_missing=True)
    if not safe:
        raise UnsafeDestinationError(sym_err or f"Destino GTK '{theme_dir}' inseguro.")

    prev_rec = get_ownership_record(STATE_DIR, "gtk", theme_dir)
    orig_existed = theme_dir.exists()
    if orig_existed and prev_rec is None:
        idx_txt = _read_text_safe(theme_dir / "index.theme")
        if not has_explicit_lume_marker(idx_txt):
            raise UnsafeDestinationError(
                f"Diretório de tema GTK existente '{theme_dir}' não pertence ao Lume e foi preservado."
            )

    template = _find_gtk_template(template_dir)
    if template is not None and (
        _is_lume_generated_gtk_theme(template.name)
        or (template.resolve() == theme_dir.resolve() if theme_dir.exists() else False)
    ):
        template = None

    managed_files: dict[str, str] = {}
    prev_files: dict[str, str] = dict((prev_rec or {}).get("managedFiles") or {})

    for version in ("gtk-3.0", "gtk-4.0"):
        vdir = theme_dir / version
        vdir.mkdir(parents=True, exist_ok=True)
        desired_svgs: set[str] = set()
        if template is not None:
            src = template / version / "gtk.css"
            try:
                css = _recolor_css_template(
                    src.read_text(encoding="utf-8"), _chameleon_derived(c))
            except OSError:
                css = _chameleon_gtk_css(c)
            asrc = template / version / "assets"
            adst = vdir / "assets"
            if asrc.is_dir():
                adst.mkdir(parents=True, exist_ok=True)
                for svg in sorted(asrc.glob("*.svg")):
                    desired_svgs.add(svg.name)
                    dst_svg = adst / svg.name
                    if dst_svg.is_symlink():
                        continue
                    rel_svg = f"{version}/assets/{svg.name}"
                    if dst_svg.exists():
                        prev_h = prev_files.get(rel_svg)
                        if prev_h and sha256_file(dst_svg) != prev_h:
                            continue
                    svg_txt = _recolor_svg_text(
                        svg.read_text(encoding="utf-8"),
                        _chameleon_derived(c),
                    )
                    atomic_write_text(dst_svg, svg_txt, reject_symlink=True)
                    managed_files[rel_svg] = sha256_text(svg_txt)
                # Remove only stale SVGs previously generated by Lume if unmodified.
                for old_rel, old_hash in prev_files.items():
                    prefix = f"{version}/assets/"
                    if old_rel.startswith(prefix):
                        old_name = old_rel[len(prefix):]
                        if old_name not in desired_svgs:
                            old_p = theme_dir / old_rel
                            if old_p.is_file() and not old_p.is_symlink() and sha256_file(old_p) == old_hash:
                                old_p.unlink()
        else:
            css = _chameleon_gtk_css(c)

        for css_filename in ("gtk.css", "gtk-dark.css"):
            dst_css = vdir / css_filename
            atomic_write_text(dst_css, css, reject_symlink=True)
            managed_files[f"{version}/{css_filename}"] = sha256_text(css)

    index = (
        "[Desktop Entry]\n"
        "Type=X-GNOME-Metatheme\n"
        f"Name={name}\n"
        "Comment=Generated by Lume Shell Theme Manager\n"
        "Encoding=UTF-8\n"
        "\n"
        "[X-GNOME-Metatheme]\n"
        f"GtkTheme={name}\n"
    )
    atomic_write_text(theme_dir / "index.theme", index, reject_symlink=True)
    managed_files["index.theme"] = sha256_text(index)
    save_ownership_record(
        STATE_DIR,
        "gtk",
        theme_dir,
        operation="manage_dir",
        original_existed=False if prev_rec is None else bool(prev_rec.get("originalExisted", False)),
        managed_files=managed_files,
    )
    return theme_dir


def _strip_gtk4_managed_block(content: str) -> str:
    pattern = re.compile(
        re.escape(GTK4_MANAGED_BEGIN) + r".*?" + re.escape(GTK4_MANAGED_END) + r"\n?",
        re.DOTALL,
    )
    cleaned = pattern.sub("", content)
    return cleaned.strip()


def _write_libadwaita_css(theme_dict: dict | None,
                          config_home: Path | None = None) -> bool:
    """Write managed gtk-4.0/lume-libadwaita.css and import it cleanly in gtk.css."""
    base = config_home if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    gtk4_dir = base / "gtk-4.0"
    managed_css = gtk4_dir / "lume-libadwaita.css"
    entry_css = gtk4_dir / "gtk.css"
    managed_block = "\n".join((
        GTK4_MANAGED_BEGIN,
        '@import url("lume-libadwaita.css");',
        GTK4_MANAGED_END,
    ))
    allowed, orig_managed_existed, _ = check_standalone_write_permission(
        STATE_DIR, "libadwaita", managed_css
    )
    if not allowed:
        return False
    safe_entry, _ = check_safe_destination(entry_css, allow_missing=True)
    if not safe_entry:
        return False
    try:
        css_content = libadwaita_recolor_css(theme_dict)
        atomic_write_text(managed_css, css_content, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            "libadwaita",
            managed_css,
            operation="create_file",
            original_existed=orig_managed_existed,
            content_hash=sha256_text(css_content),
        )

        orig_entry_existed = entry_css.is_file()
        existing = _read_text_safe(entry_css)
        if existing and "Generated by Quickshell Theme Manager: libadwaita recoloring." in existing:
            existing = re.sub(
                r"/\* Generated by Quickshell Theme Manager: libadwaita recoloring\. \*/(?:\s*@define-color\s+\S+\s+[^;]+;\s*)*",
                "",
                existing,
                count=1,
            )

        remainder = _strip_gtk4_managed_block(existing)
        new_entry = (remainder + "\n\n" + managed_block + "\n") if remainder else (managed_block + "\n")
        if new_entry != existing:
            atomic_write_text(entry_css, new_entry, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            "libadwaita",
            entry_css,
            operation="managed_block",
            original_existed=orig_entry_existed,
            managed_block={"begin": GTK4_MANAGED_BEGIN, "end": GTK4_MANAGED_END},
        )
        return True
    except Exception:
        return False


def restore_gtk_managed_config(
    config_home: Path | None = None,
    themes_dir: Path | None = None,
    targets: set[str] | None = None,
) -> dict:
    """Safely remove ONLY verified Lume-owned GTK4 blocks/files and restore Lume-owned INI entries."""
    base = config_home if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    selected = set(targets) if targets is not None else {"gtk3", "gtk4", "libadwaita"}
    removed_managed_css = False
    cleaned_gtk4_entry = False
    restored_ini: list[str] = []
    restored: list[str] = []
    preserved: list[str] = []
    conflicts: list[str] = []
    errors: list[str] = []

    if "libadwaita" in selected:
        managed_css = base / "gtk-4.0" / "lume-libadwaita.css"
        entry_css = base / "gtk-4.0" / "gtk.css"
        outcome, detail = remove_managed_file_safely(STATE_DIR, "libadwaita", managed_css)
        if outcome == "removed":
            removed_managed_css = True
            restored.append(detail)
        elif outcome == "conflict":
            conflicts.append(detail)
            preserved.append(str(managed_css))
        elif outcome == "failed":
            errors.append(detail)

        if entry_css.is_symlink():
            conflicts.append(f"'{entry_css}' é um symlink inesperado.")
        elif entry_css.is_file():
            entry_rec = get_ownership_record(STATE_DIR, "libadwaita", entry_css)
            try:
                existing = entry_css.read_text(encoding="utf-8")
                stripped = _strip_gtk4_managed_block(existing)
                if stripped != existing.strip():
                    if stripped:
                        atomic_write_text(entry_css, stripped + "\n", reject_symlink=True)
                        preserved.append(str(entry_css))
                    elif entry_rec is None or not entry_rec.get("originalExisted", False):
                        entry_css.unlink()
                    else:
                        atomic_write_text(entry_css, "", reject_symlink=True)
                    cleaned_gtk4_entry = True
                    restored.append(f"{entry_css} (managed block)")
                    remove_ownership_record(STATE_DIR, "libadwaita", entry_css)
            except OSError as exc:
                errors.append(f"Falha ao restaurar '{entry_css}': {exc}")

    gtk_themes_to_check: set[str] = set()
    for sub, aid in (("gtk-3.0", "gtk3"), ("gtk-4.0", "gtk4")):
        if aid not in selected:
            continue
        ini = base / sub / "settings.ini"
        if ini.is_symlink():
            conflicts.append(f"'{ini}' é um symlink inesperado.")
            continue
        if ini.is_file():
            rec = get_ownership_record(STATE_DIR, aid, ini)
            try:
                content = ini.read_text(encoding="utf-8")
                cur_theme = (_read_ini_key_raw(content, "Settings", "gtk-theme-name") or "").strip()
                applied = (rec or {}).get("appliedValues") or {}
                applied_theme = str(applied.get("gtk-theme-name", "")).strip()
                matches_lume = (
                    (bool(applied_theme) and cur_theme == applied_theme)
                    or (not applied_theme and _is_lume_generated_gtk_theme(cur_theme))
                )
                if cur_theme and _is_lume_generated_gtk_theme(cur_theme):
                    gtk_themes_to_check.add(cur_theme)
                if applied_theme and _is_lume_generated_gtk_theme(applied_theme):
                    gtk_themes_to_check.add(applied_theme)
                if matches_lume:
                    orig = (rec or {}).get("originalValues") or {}
                    restore_map = {
                        "gtk-theme-name": orig.get("gtk-theme-name"),
                        "gtk-application-prefer-dark-theme": orig.get("gtk-application-prefer-dark-theme"),
                    }
                    if "gtk-icon-theme-name" in applied:
                        cur_icon = (_read_ini_key_raw(content, "Settings", "gtk-icon-theme-name") or "").strip()
                        if cur_icon == str(applied.get("gtk-icon-theme-name", "")).strip():
                            restore_map["gtk-icon-theme-name"] = orig.get("gtk-icon-theme-name")
                    updated = update_ini_section_keys_preserving(
                        content,
                        "Settings",
                        restore_map,
                    )
                    atomic_write_text(ini, updated, reject_symlink=True)
                    restored_ini.append(sub)
                    restored.append(str(ini))
                    preserved.append("Preferências de fonte, ícones e demais seções preservadas.")
                    remove_ownership_record(STATE_DIR, aid, ini)
                elif cur_theme:
                    preserved.append(f"Tema GTK atual em '{ini}' ({cur_theme}) não pertence ao Lume; preservado.")
            except OSError as exc:
                errors.append(f"Falha ao restaurar '{ini}': {exc}")

    # Prune verified generated GTK theme files cleanly ONLY for restored theme directories.
    if selected & {"gtk3", "gtk4"}:
        t_root = _resolve_gtk_themes_dir(themes_dir)
        store = read_ownership_store(STATE_DIR)
        candidate_dirs: set[Path] = set()
        for rec in store["records"].values():
            if rec.get("adapter") == "gtk":
                candidate_dirs.add(Path(str(rec.get("destination", ""))))
        for tname in gtk_themes_to_check:
            candidate_dirs.add(t_root / tname)
        for tdir in sorted(candidate_dirs):
            if not tdir.exists() and not tdir.is_symlink():
                continue
            outcome, r_files, p_files, c_msgs = prune_managed_directory_safely(
                STATE_DIR, "gtk", tdir, legacy_marker_files=("index.theme",)
            )
            restored.extend(r_files)
            preserved.extend(p_files)
            if outcome == "failed":
                errors.extend(c_msgs)
            elif outcome in ("conflict", "partial"):
                conflicts.extend(c_msgs)

    ok = (len(errors) == 0) and (len(conflicts) == 0)
    return {
        "ok": ok,
        "removed_libadwaita_css": removed_managed_css,
        "cleaned_gtk4_import": cleaned_gtk4_entry,
        "restored_ini": restored_ini,
        "restored": restored,
        "preserved": preserved,
        "conflicts": conflicts,
        "errors": errors,
    }


def sync_regreet_theme(theme_id: str, theme_dict: dict | None = None,
                       wallpaper_path: str | Path | None = None,
                       shared_dir: Path | None = None) -> bool:
    """Refresh the pre-login ReGreet wallpaper and colors when configured.

    The shared directory is provisioned by the host setup as user-owned and
    group-readable by `greeter`; it deliberately does not expose the home dir.
    """
    info = theme_dict or THEMES.get(str(theme_id or ""), {})
    colors = info.get("colors", {})
    target = shared_dir if shared_dir is not None else REGREET_SHARE_DIR
    if not target.is_dir() or not os.access(target, os.W_OK | os.X_OK):
        record_adapter("regreet", False, theme_id, info)
        return False

    def safe_color(name: str, fallback: str) -> str:
        value = str(colors.get(name, fallback)).lower()
        return value if re.fullmatch(r"#[0-9a-f]{6}", value) else fallback

    def rgb_csv(value: str) -> str:
        return ", ".join(str(channel) for channel in hex_to_rgb(value))

    background = safe_color("backgroundOpaque", "#191114")
    accent = safe_color("accent", "#feb0d3")
    template = SCRIPT_DIR / "templates" / "regreet-chameleon.css"
    css = template.read_text(encoding="utf-8")
    replacements = {
        "FG": safe_color("foreground", "#eedfe3"),
        "BG": background,
        "BG_RGB": rgb_csv(background),
        "ACC": accent,
        "ACC_RGB": rgb_csv(accent),
        "ON_ACC": safe_color("onPrimary", _readable_on(accent)),
        "HOVER": safe_color("surfaceHover", "#30282b"),
        "SURFACE": safe_color("surface", background),
        "BORDER": safe_color("borderSubtle", "#504348"),
        "RED": safe_color("red", "#f16364"),
    }
    for name, value in replacements.items():
        css = css.replace(f"__QS_{name}__", value)

    css_path = target / "regreet.css"
    try:
        if not css_path.is_file() or css_path.read_text(encoding="utf-8") != css:
            temp = target / ".regreet.css.tmp"
            temp.write_text(css, encoding="utf-8")
            os.chmod(temp, 0o640)
            temp.replace(css_path)
            os.chmod(css_path, 0o640)

        source = Path(wallpaper_path or info.get("wallpaper") or detect_current_wallpaper() or "")
        image_path = target / "background.jpg"
        metadata_path = target / "background-source.json"
        if source.is_file():
            source_stat = source.stat()
            signature = {"path": str(source.resolve()), "size": source_stat.st_size,
                         "mtime_ns": source_stat.st_mtime_ns}
            try:
                previous = json.loads(metadata_path.read_text(encoding="utf-8"))
            except Exception:
                previous = None
            if previous != signature or not image_path.is_file():
                from PIL import Image, ImageOps

                with Image.open(source) as opened:
                    image = ImageOps.exif_transpose(opened).convert("RGB")
                    image.thumbnail((2560, 1600), Image.Resampling.LANCZOS)
                    temp_image = target / ".background.jpg.tmp"
                    image.save(temp_image, format="JPEG", quality=88, optimize=True)
                os.chmod(temp_image, 0o640)
                temp_image.replace(image_path)
                os.chmod(image_path, 0o640)
                temp_meta = target / ".background-source.json.tmp"
                temp_meta.write_text(json.dumps(signature, sort_keys=True) + "\n",
                                     encoding="utf-8")
                os.chmod(temp_meta, 0o640)
                temp_meta.replace(metadata_path)
                os.chmod(metadata_path, 0o640)

        ok = css_path.is_file() and image_path.is_file()
    except Exception:
        ok = False
    record_adapter("regreet", ok, theme_id, info if ok else None)
    return ok


def generate_btop_chameleon_theme(palette: dict | None = None,
                                  config_home: Path | None = None) -> Path | None:
    """Generate a btop .theme from the active palette (flat key=value)."""
    p = palette or get_chameleon_palette(read_current_theme_id())
    c = p.get("colors", {})
    bg = c.get("backgroundOpaque", "#1e1e2e")
    fg = c.get("foreground", "#cdd6f4")
    surf = c.get("surface", "#313244")
    hover = c.get("surfaceHover", "#45475a")
    grey = c.get("grey", "#585b70")
    acc = c.get("accent", "#89b4fa")
    red = c.get("red", "#f38ba8")
    green = c.get("green", "#a6e3a1")
    yellow = c.get("yellow", "#f9e2af")
    blue = c.get("blue", "#89b4fa")
    pink = c.get("pink", "#f5c2e7")
    base = Path(config_home) if config_home is not None else lume_config_home()
    tdir = base / "btop" / "themes"
    theme_file = tdir / "chameleon.theme"
    try:
        lines = [
            "# Generated by Lume Shell Theme Manager: chameleon palette.",
            f'theme_bg="{bg}"',
            f'theme_fg="{fg}"',
            f'title="{fg}"',
            f'hi_fg="{acc}"',
            f'selected_bg="{hover}"',
            f'selected_fg="{acc}"',
            f'inactive_fg="{grey}"',
            f'graph_text="{yellow}"',
            f'meter_bg="{hover}"',
            f'proc_misc="{yellow}"',
            f'cpu_box="{pink}"',
            f'mem_box="{green}"',
            f'net_box="{red}"',
            f'proc_box="{blue}"',
            f'div_line="{surf}"',
        ]
        for box in ("temp", "cpu", "free", "cached", "available",
                    "used", "download", "upload"):
            lines += [f'{box}_start="{green}"', f'{box}_mid="{yellow}"',
                      f'{box}_end="{red}"']
        content = "\n".join(lines) + "\n"
        ok, _ = _write_owned_text_file("btop", theme_file, content)
        return theme_file if ok else None
    except Exception:
        return None


def _set_btop_theme(theme_name: str, config_home: Path | None = None) -> bool:
    base = Path(config_home) if config_home is not None else lume_config_home()
    conf = base / "btop" / "btop.conf"
    safe, _ = check_safe_destination(conf, allow_missing=False)
    if not safe:
        return False
    try:
        if not conf.is_file():
            return False
        _upsert_single_key_line_and_record(
            conf,
            "btop",
            "color_theme",
            r'^\s*color_theme\s*=.*$',
            r'^\s*color_theme\s*=\s*"?([^"\n]+)"?',
            f'color_theme = "{theme_name}"',
            theme_name,
        )
        return True
    except Exception:
        return False


def generate_qt_chameleon_theme(palette: dict | None = None, config_home: Path | None = None) -> None:
    """Generate independent qt5ct/qt6ct color schemes without changing the selected style."""
    p = palette or get_chameleon_palette(read_current_theme_id())
    tid = str(p.get("id", "")).strip().lower()
    base = Path(config_home) if config_home is not None else Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    scheme_text = _build_qt_scheme_text(p, tid)
    for ver in ("qt6ct", "qt5ct"):
        conf_path = base / ver / f"{ver}.conf"
        if conf_path.is_file():
            _sync_qtct_config(conf_path, base / ver / "colors" / "Chameleon.colors", scheme_text, state_dir=STATE_DIR)


def sync_qt_theme(theme_id: str, theme_dict: dict | None = None,
                  config_home: Path | None = None,
                  data_home: Path | None = None,
                  apply_live: bool | None = None) -> bool:
    """Synchronize configured qt5ct/qt6ct, qtengine, and KDE color settings."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    active = info if info.get("colors") else None
    base = Path(config_home) if config_home is not None else Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    data = Path(data_home) if data_home is not None else Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    env_info = detect_qt_environment(config_home=base)
    qtengine_conf = base / "qtengine" / "config.json"
    kdeglobals_path = base / "kdeglobals"
    qt6_conf, qt5_conf = base / "qt6ct" / "qt6ct.conf", base / "qt5ct" / "qt5ct.conf"
    recommended_pt = env_info.get("recommended_platformtheme", "")
    bootstrapped_qtengine = False
    bootstrapped_qt6 = False
    no_existing_targets = (
        not qtengine_conf.is_file()
        and not kdeglobals_path.is_file()
        and not qt6_conf.is_file()
        and not qt5_conf.is_file()
    )
    if no_existing_targets and active and recommended_pt == "qtengine":
        safe_qte, _ = check_safe_destination(qtengine_conf, allow_missing=True)
        allowed_qte, _, _ = check_standalone_write_permission(STATE_DIR, "qt", qtengine_conf)
        if safe_qte and allowed_qte:
            is_light = str(active.get("category", "")).lower() == "light"
            skeleton = {
                "theme": {
                    "colorScheme": str(base / "qtengine" / "lume.colors"),
                    "iconTheme": "breeze" if is_light else "breeze-dark",
                    "style": "Fusion",
                    "quickStyle": "Fusion",
                }
            }
            try:
                atomic_write_text(qtengine_conf, json.dumps(skeleton, indent=2) + "\n", reject_symlink=True)
                bootstrapped_qtengine = True
            except OSError:
                bootstrapped_qtengine = False
    elif no_existing_targets and active and recommended_pt == "qt6ct":
        safe_qt6, _ = check_safe_destination(qt6_conf, allow_missing=True)
        allowed_qt6, _, _ = check_standalone_write_permission(STATE_DIR, "qt", qt6_conf)
        if safe_qt6 and allowed_qt6:
            is_light = str(active.get("category", "")).lower() == "light"
            icon_theme = "breeze" if is_light else "breeze-dark"
            skeleton_ini = f"[Appearance]\nicon_theme={icon_theme}\nstyle=Fusion\n"
            try:
                atomic_write_text(qt6_conf, skeleton_ini, reject_symlink=True)
                bootstrapped_qt6 = True
            except OSError:
                bootstrapped_qt6 = False
    has_targets = (
        qtengine_conf.is_file()
        or kdeglobals_path.is_file()
        or qt6_conf.is_file()
        or qt5_conf.is_file()
    )
    qtengine_ok = bool(qtengine_conf.is_file() and active and _sync_qtengine_config(
        tid, active, base, qtengine_conf, created_by_lume=bootstrapped_qtengine
    ))
    if bootstrapped_qtengine and not qtengine_ok:
        try:
            qtengine_conf.unlink(missing_ok=True)
        except OSError:
            pass
    kde_ok = bool(has_targets and active and _sync_kdeglobals_impl(tid, active, kdeglobals_path, state_dir=STATE_DIR))
    warnings: list[str] = []
    if not has_targets:
        details = make_adapter_status("qt", available=False, status="available_unconfigured",
            steps={"generate": "skipped", "configure": "skipped", "verify": "skipped", "reload": "unverified"},
            warnings=["Nenhum backend qt5ct, qt6ct, qtengine ou kdeglobals encontrado."], metadata={"environment": env_info})
        record_adapter("qt", False, tid, details=details)
        return False
    if active:
        generate_qt_chameleon_theme(active, base)
        scheme = _build_qt_scheme_text(active, tid)
        color_scheme = data / "color-schemes" / "Lume.colors"
        try:
            allowed, error = _write_owned_text_file("qt", color_scheme, scheme)
            if not allowed and error:
                warnings.append(error)
        except OSError as exc:
            warnings.append(f"Falha ao escrever '{color_scheme}': {exc}")
    qt6_present, qt5_present = qt6_conf.is_file(), qt5_conf.is_file()
    qt6_ok = verify_adapter("qt6", tid, active, config_home=base) if qt6_present and active else False
    qt5_ok = verify_adapter("qt5", tid, active, config_home=base) if qt5_present and active else False
    if bootstrapped_qt6:
        if qt6_ok:
            save_ownership_record(
                STATE_DIR, "qt", qt6_conf, operation="create_file",
                original_existed=False, content_hash=sha256_text(_read_text_safe(qt6_conf)),
            )
        else:
            try:
                qt6_conf.unlink(missing_ok=True)
            except OSError:
                pass
    if env_info["missing_plugins"]:
        warnings.append("Plugins Qt ausentes: " + ", ".join(env_info["missing_plugins"]))
    active_pt = env_info["shell_env"].get("QT_QPA_PLATFORMTHEME") or env_info["systemd_env"].get("QT_QPA_PLATFORMTHEME", "")
    dropin_backend = ""
    if recommended_pt == "qtengine" and qtengine_ok:
        dropin_backend = "qtengine"
    elif recommended_pt == "qt6ct" and qt6_ok:
        dropin_backend = "qt6ct"
    if dropin_backend:
        real_cfg = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
        no_live = os.environ.get("LUMESHELL_NO_LIVE_ENV") == "1"
        effective_live = (not no_live and base.resolve() == real_cfg.resolve()) if apply_live is None else bool(apply_live)
        dropin_ok, dropin_err = _sync_qt_environment_dropin(
            base,
            dropin_backend,
            state_dir=STATE_DIR,
            current_platformtheme=active_pt,
            apply_live=effective_live,
        )
        if not dropin_ok and dropin_err:
            warnings.append(dropin_err)
    elif not active_pt:
        warnings.append("QT_QPA_PLATFORMTHEME não está definido; apps Qt podem ignorar o tema até configurar qtengine ou qt6ct.")
    warnings.append("Aplicativos Qt já abertos podem exigir reinício para adotar o esquema atualizado.")
    configured = []
    for name, present, ok in (("qt6", qt6_present, qt6_ok), ("qt5", qt5_present, qt5_ok), ("qtengine", qtengine_conf.is_file(), qtengine_ok)):
        if present:
            configured.append(ok)
        status = "failed" if present and not ok else ("restart_required" if ok else "available_unconfigured")
        sub = make_adapter_status(name, available=present, status=status,
            steps={"generate": "success" if ok else ("skipped" if not present else "failed"),
                   "configure": "success" if ok else ("skipped" if not present else "failed"),
                   "verify": "success" if ok else ("skipped" if not present else "failed"),
                   "reload": "restart_required" if ok else "unverified"}, warnings=warnings)
        record_adapter(name, ok, tid, active if ok else None, details=sub)
    ok = bool(kde_ok or any(configured))
    status = "partial" if configured and not all(configured) else ("restart_required" if ok else "failed")
    details = make_adapter_status("qt", available=True, status=status,
        steps={"generate": "success" if ok else "failed", "configure": "success" if ok else "failed",
               "verify": "success" if verify_adapter("qt", tid, active, config_home=base) else "failed",
               "reload": "restart_required" if ok else "unverified"}, warnings=warnings,
        error=None if ok else "Falha ao sincronizar backends Qt configurados.",
        metadata={"environment": env_info, "targets": {"qt6": "restart_required" if qt6_ok else ("available_unconfigured" if not qt6_present else "failed"),
                  "qt5": "restart_required" if qt5_ok else ("available_unconfigured" if not qt5_present else "failed"),
                  "qtengine": "restart_required" if qtengine_ok else ("available_unconfigured" if not qtengine_conf.is_file() else "failed")}})
    record_adapter("qt", ok, tid, active if ok else None, details=details)
    return ok


def _sync_qtengine_config(tid: str, palette: dict, config_home: Path, qtengine_conf: Path,
                          *, created_by_lume: bool = False) -> bool:
    scheme_text = build_qtengine_colors(palette, tid)
    if not scheme_text:
        return False
    is_light = str(palette.get("category", "")).lower() == "light"
    target_scheme = config_home / "qtengine" / "lume.colors"
    safe_conf, _ = check_safe_destination(qtengine_conf, allow_missing=False)
    if not safe_conf:
        return False
    try:
        allowed, _ = _write_owned_text_file("qt", target_scheme, scheme_text)
        if not allowed:
            return False

        raw = json.loads(_read_text_safe(qtengine_conf) or "{}")
        if not isinstance(raw, dict):
            raw = {}
        theme_cfg = raw.get("theme")
        if not isinstance(theme_cfg, dict):
            theme_cfg = {}
            raw["theme"] = theme_cfg
        orig_values = {
            k: theme_cfg.get(k) for k in ("colorScheme", "style", "quickStyle", "iconTheme")
        }
        theme_cfg["colorScheme"] = str(target_scheme)
        theme_cfg.setdefault("style", "Fusion")
        theme_cfg.setdefault("quickStyle", "Fusion")
        theme_cfg["iconTheme"] = "breeze" if is_light else "breeze-dark"

        existing_rec = get_ownership_record(STATE_DIR, "qt", qtengine_conf)
        is_lume_created = created_by_lume or bool(
            existing_rec and existing_rec.get("operation") == "create_file"
        )
        rendered = json.dumps(raw, indent=2) + "\n"
        atomic_write_text(qtengine_conf, rendered, reject_symlink=True)
        save_ownership_record(
            STATE_DIR,
            "qt",
            qtengine_conf,
            operation="create_file" if is_lume_created else "modify_keys",
            original_existed=not is_lume_created,
            original_values=None if is_lume_created else orig_values,
            applied_values={"colorScheme": str(target_scheme)},
            managed_keys=["theme.colorScheme", "theme.iconTheme"],
            content_hash=sha256_text(rendered) if is_lume_created else None,
        )
        return True
    except Exception:
        return False


def sync_btop_theme(theme_id: str, theme_dict: dict | None = None,
                    config_home: Path | None = None) -> bool:
    """Fase 3: gera chameleon.theme e seleciona no btop.conf."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    active = info if info.get("colors") else None
    base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    btheme = base / "btop" / "themes" / "chameleon.theme"
    allowed, _, reason = check_standalone_write_permission(STATE_DIR, "btop", btheme)
    if not allowed:
        record_adapter("btop", False, tid, details=make_adapter_status(
            "btop", available=True, status="conflict", error=reason,
        ))
        return False
    theme_file = generate_btop_chameleon_theme(palette=active, config_home=config_home)
    if theme_file is None:
        record_adapter("btop", False, tid, details=make_adapter_status(
            "btop", available=True, status="failed", error="Falha ao gerar chameleon.theme do btop.",
        ))
        return False
    ok = _set_btop_theme("chameleon", config_home=config_home)
    bconf = base / "btop" / "btop.conf"
    record_adapter("btop", ok, tid, active if ok else None, details=make_adapter_status(
        "btop",
        available=bconf.is_file(),
        status="restart_required" if ok else ("available_unconfigured" if not bconf.is_file() else "failed"),
        steps={"generate": "success", "configure": "success" if ok else "failed", "verify": "success" if ok else "failed", "reload": "restart_required" if ok else "unverified"},
        error=None if ok else "btop.conf ausente ou falhou ao atualizar color_theme.",
    ))
    return ok


MOUSEPAD_SCHEMA = "org.xfce.mousepad.preferences.view"
MOUSEPAD_SCHEME_KEY = "color-scheme"


def _mousepad_style_path(data_home: Path | None = None) -> Path:
    base = Path(data_home) if data_home is not None else Path(
        os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share"))
    return base / "gtksourceview-4" / "styles" / "chameleon.xml"


def _gsettings_get_mousepad_scheme() -> str | None:
    if not shutil.which("gsettings"):
        return None
    try:
        res = subprocess.run(
            ["gsettings", "get", MOUSEPAD_SCHEMA, MOUSEPAD_SCHEME_KEY],
            capture_output=True, text=True, timeout=3,
        )
        if res.returncode != 0:
            return None
        return res.stdout.strip().strip("'\"")
    except Exception:
        return None


def _gsettings_set_mousepad_scheme(scheme: str) -> bool:
    if not shutil.which("gsettings"):
        return False
    try:
        res = subprocess.run(
            ["gsettings", "set", MOUSEPAD_SCHEMA, MOUSEPAD_SCHEME_KEY, scheme],
            capture_output=True, text=True, timeout=3,
        )
        return res.returncode == 0
    except Exception:
        return False


def _build_gtksourceview_xml(palette: dict | None = None) -> str:
    p = palette or get_chameleon_palette(read_current_theme_id())
    c = p.get("colors", {})
    bg = c.get("backgroundOpaque", "#1e1e2e")
    surf = c.get("surface", bg)
    mantle = c.get("surfaceContainerLowest", darken_hex(surf))
    hover = c.get("surfaceHover", "#313244")
    variant = c.get("surfaceVariant", hover)
    selected = c.get("surfaceSelected", c.get("accent", "#89b4fa"))
    fg = c.get("foreground", "#cdd6f4")
    dim = c.get("offWhite", fg)
    grey = c.get("grey", "#7f849c")
    acc = c.get("accent", "#89b4fa")
    red = c.get("red", "#f38ba8")
    orange = c.get("orange", "#fab387")
    yellow = c.get("yellow", "#f9e2af")
    green = c.get("green", "#a6e3a1")
    cyan = c.get("cyan", "#94e2d5")
    blue = c.get("blue", "#89b4fa")
    pink = c.get("pink", "#f5c2e7")
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!-- Generated by Lume Shell Theme Manager: chameleon palette. -->\n'
        '<style-scheme id="chameleon" name="Chameleon" version="1.0">\n'
        '  <author>Lume Shell</author>\n'
        '  <description>Matched to the active Lume Shell palette</description>\n\n'
        f'  <color name="bg"       value="{bg}"/>\n'
        f'  <color name="mantle"   value="{mantle}"/>\n'
        f'  <color name="surface"  value="{surf}"/>\n'
        f'  <color name="hover"    value="{hover}"/>\n'
        f'  <color name="variant"  value="{variant}"/>\n'
        f'  <color name="selected" value="{selected}"/>\n'
        f'  <color name="fg"       value="{fg}"/>\n'
        f'  <color name="dim"      value="{dim}"/>\n'
        f'  <color name="grey"     value="{grey}"/>\n'
        f'  <color name="accent"   value="{acc}"/>\n'
        f'  <color name="red"      value="{red}"/>\n'
        f'  <color name="orange"   value="{orange}"/>\n'
        f'  <color name="yellow"   value="{yellow}"/>\n'
        f'  <color name="green"    value="{green}"/>\n'
        f'  <color name="cyan"     value="{cyan}"/>\n'
        f'  <color name="blue"     value="{blue}"/>\n'
        f'  <color name="pink"     value="{pink}"/>\n\n'
        '  <style name="text"                foreground="fg" background="bg"/>\n'
        '  <style name="selection"           foreground="fg" background="selected"/>\n'
        '  <style name="cursor"              foreground="accent"/>\n'
        '  <style name="secondary-cursor"    foreground="grey"/>\n'
        '  <style name="current-line"        background="hover"/>\n'
        '  <style name="line-numbers"        foreground="grey" background="mantle"/>\n'
        '  <style name="current-line-number" foreground="accent" background="mantle" bold="true"/>\n'
        '  <style name="draw-spaces"         foreground="variant"/>\n'
        '  <style name="background-pattern"  background="surface"/>\n'
        '  <style name="bracket-match"       foreground="accent" background="variant" bold="true"/>\n'
        '  <style name="bracket-mismatch"    foreground="bg" background="red" bold="true"/>\n'
        '  <style name="right-margin"        foreground="variant" background="variant"/>\n'
        '  <style name="search-match"        foreground="bg" background="yellow" bold="true"/>\n'
        '  <style name="def:comment"             foreground="grey" italic="true"/>\n'
        '  <style name="def:shebang"             foreground="grey" bold="true"/>\n'
        '  <style name="def:doc-comment-element" foreground="dim" italic="true"/>\n'
        '  <style name="def:constant"            foreground="orange"/>\n'
        '  <style name="def:special-char"        foreground="pink"/>\n'
        '  <style name="def:identifier"          foreground="cyan"/>\n'
        '  <style name="def:statement"           foreground="pink" bold="true"/>\n'
        '  <style name="def:type"                foreground="yellow" bold="true"/>\n'
        '  <style name="def:emphasis"              foreground="fg" italic="true"/>\n'
        '  <style name="def:strong-emphasis"       foreground="accent" bold="true"/>\n'
        '  <style name="def:inline-code"           foreground="cyan" background="surface"/>\n'
        '  <style name="def:insertion"             underline="single"/>\n'
        '  <style name="def:deletion"              strikethrough="true"/>\n'
        '  <style name="def:link-text"             foreground="blue"/>\n'
        '  <style name="def:link-symbol"           foreground="grey"/>\n'
        '  <style name="def:link-destination"      foreground="cyan" italic="true" underline="single"/>\n'
        '  <style name="def:heading"               foreground="accent" bold="true"/>\n'
        '  <style name="def:thematic-break"        foreground="variant" bold="true"/>\n'
        '  <style name="def:preformatted-section"  foreground="green"/>\n'
        '  <style name="def:list-marker"           foreground="accent" bold="true"/>\n'
        '  <style name="def:preprocessor"    foreground="pink"/>\n'
        '  <style name="def:error"           foreground="bg" background="red" bold="true"/>\n'
        '  <style name="def:warning"         foreground="bg" background="yellow"/>\n'
        '  <style name="def:note"            foreground="bg" background="accent" bold="true"/>\n'
        '  <style name="def:net-address"     foreground="blue" underline="single"/>\n'
        '  <style name="diff:added-line"     foreground="green"/>\n'
        '  <style name="diff:removed-line"   foreground="red"/>\n'
        '  <style name="diff:changed-line"   foreground="yellow"/>\n'
        '  <style name="diff:diff-file"      foreground="accent" bold="true"/>\n'
        '</style-scheme>\n'
    )


def generate_mousepad_chameleon_theme(palette: dict | None = None,
                                      data_home: Path | None = None) -> Path | None:
    """Generate gtksourceview-4/styles/chameleon.xml from the active palette."""
    xml_path = _mousepad_style_path(data_home)
    try:
        content = _build_gtksourceview_xml(palette)
        ok, _ = _write_owned_text_file(
            "mousepad", xml_path, content, legacy_marker_check=is_lume_mousepad_xml
        )
        return xml_path if ok else None
    except Exception:
        return None


def sync_mousepad_theme(theme_id: str,
                        theme_dict: dict | None = None,
                        data_home: Path | None = None) -> bool:
    """Gera chameleon.xml para GtkSourceView 4 e aplica color-scheme no Mousepad."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    active = info if info.get("colors") else None
    xml_path = _mousepad_style_path(data_home)
    allowed, _, reason = check_standalone_write_permission(
        STATE_DIR, "mousepad", xml_path, legacy_marker_check=is_lume_mousepad_xml
    )
    if not allowed:
        record_adapter("mousepad", False, tid, details=make_adapter_status(
            "mousepad", available=True, status="conflict", error=reason,
        ))
        return False

    prev_scheme = _gsettings_get_mousepad_scheme()
    existing_rec = get_ownership_record(STATE_DIR, "mousepad", xml_path)
    saved_orig_scheme = None
    if isinstance(existing_rec, dict):
        saved_orig_scheme = (existing_rec.get("originalValues") or {}).get("color-scheme")
    if saved_orig_scheme is None and prev_scheme and prev_scheme != "chameleon":
        saved_orig_scheme = prev_scheme

    out_xml = generate_mousepad_chameleon_theme(palette=active, data_home=data_home)
    if out_xml is None:
        record_adapter("mousepad", False, tid, details=make_adapter_status(
            "mousepad", available=True, status="failed", error="Falha ao gerar chameleon.xml do GtkSourceView 4.",
        ))
        return False

    if saved_orig_scheme is not None:
        rec = get_ownership_record(STATE_DIR, "mousepad", xml_path) or {}
        save_ownership_record(
            STATE_DIR,
            "mousepad",
            xml_path,
            operation=rec.get("operation", "standalone_create"),
            original_existed=bool(rec.get("originalExisted", False)),
            original_values={"color-scheme": saved_orig_scheme},
            applied_values={"color-scheme": "chameleon"},
            content_hash=rec.get("contentHash"),
        )

    has_gsettings = bool(shutil.which("gsettings"))
    ok_gsettings = _gsettings_set_mousepad_scheme("chameleon") if has_gsettings else False
    ok = ok_gsettings if prev_scheme is not None else True
    record_adapter("mousepad", ok, tid, active if ok else None, details=make_adapter_status(
        "mousepad",
        available=bool(shutil.which("mousepad")) and has_gsettings,
        status="restart_required" if ok else "failed",
        steps={
            "generate": "success",
            "configure": "success" if ok_gsettings else ("skipped" if prev_scheme is None else "failed"),
            "verify": "success" if ok else "failed",
            "reload": "restart_required" if ok else "unverified",
        },
        error=None if ok else "Falha ao definir color-scheme no GSettings do Mousepad.",
    ))
    return ok


def _inspect_gsettings_interface() -> dict:
    """Check GSettings availability, org.gnome.desktop.interface schema, and optional keys."""
    if not shutil.which("gsettings"):
        return {
            "binary": False,
            "schema": False,
            "keys": set(),
            "mock_empty": False,
        }
    try:
        res = subprocess.run(
            ["gsettings", "list-keys", "org.gnome.desktop.interface"],
            capture_output=True, text=True, timeout=3,
        )
        if res.returncode != 0:
            return {"binary": True, "schema": False, "keys": set(), "mock_empty": False}
        keys = {line.strip() for line in (res.stdout or "").splitlines() if line.strip()}
        return {
            "binary": True,
            "schema": True,
            "keys": keys,
            "mock_empty": len(keys) == 0,
        }
    except Exception:
        return {"binary": True, "schema": False, "keys": set(), "mock_empty": False}


def _get_gsetting_key(key: str) -> str | None:
    try:
        res = subprocess.run(
            ["gsettings", "get", "org.gnome.desktop.interface", key],
            capture_output=True, text=True, timeout=5,
        )
        if res.returncode == 0:
            return res.stdout.strip()
    except Exception:
        pass
    return None


def _set_gsetting_key(key: str, value: str) -> bool:
    try:
        res = subprocess.run(
            ["gsettings", "set", "org.gnome.desktop.interface", key, value],
            capture_output=True, text=True, timeout=5,
        )
        return res.returncode == 0
    except Exception:
        return False


def sync_gtk_theme(theme_id: str, theme_dict: dict | None = None,
                   config_home: Path | None = None,
                   themes_dir: Path | None = None,
                   template_dir: Path | None = None,
                   enabled_targets: set[str] | None = None) -> bool:
    """Synchronize GTK 3, GTK 4, and libadwaita independently with honest status reporting."""
    targets = enabled_targets if enabled_targets is not None else {"gtk3", "gtk4", "libadwaita"}
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    dark = str(info.get("category", "dark")).lower() != "light"
    scheme = "prefer-dark" if dark else "prefer-light"
    gtk_theme = "chameleon" if tid.startswith("chameleon") else f"lume-shell-{tid}"

    active = info if info.get("colors") else None
    theme_dir_ok = False
    theme_err: str | None = None
    theme_conflict = False
    if "gtk3" in targets or "gtk4" in targets:
        try:
            generate_gtk_chameleon_theme(
                palette=active,
                themes_dir=themes_dir,
                name=gtk_theme,
                template_dir=template_dir,
            )
            theme_dir_ok = True
        except UnsafeDestinationError as exc:
            theme_conflict = True
            theme_err = str(exc)
        except Exception as exc:
            theme_err = str(exc)
            gtk_theme = pick_gtk_theme("dark" if dark else "light")

    ini3_ok = _write_gtk_version_settings_ini("gtk-3.0", gtk_theme, dark, config_home=config_home) if ("gtk3" in targets and not theme_conflict) else False
    ini4_ok = _write_gtk_version_settings_ini("gtk-4.0", gtk_theme, dark, config_home=config_home) if ("gtk4" in targets and not theme_conflict) else False
    cfg_base_check = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    adw_err: str | None = None
    adw_conflict = False
    if "libadwaita" in targets:
        allowed_adw, _, adw_reason = check_standalone_write_permission(
            STATE_DIR, "libadwaita", cfg_base_check / "gtk-4.0" / "lume-libadwaita.css"
        )
        if not allowed_adw:
            adw_conflict = True
            adw_err = adw_reason
            adw_ok = False
        else:
            adw_ok = _write_libadwaita_css(info, config_home=config_home)
    else:
        adw_ok = False

    gs = _inspect_gsettings_interface() if targets else {"binary": False, "schema": False, "keys": set(), "mock_empty": False}
    warnings: list[str] = []
    scheme_ok = False
    gtk_theme_gs_ok = False
    accent_gs_ok: bool | None = None

    if not targets:
        pass
    elif not gs["binary"]:
        warnings.append("gsettings não encontrado no PATH; apenas settings.ini/CSS aplicados.")
    elif not gs["schema"]:
        warnings.append("Schema GSettings org.gnome.desktop.interface ausente.")
    else:
        available_keys = gs["keys"]
        assume_all = gs["mock_empty"]
        if ("gtk4" in targets or "libadwaita" in targets):
            if assume_all or "color-scheme" in available_keys:
                scheme_ok = _set_gsetting_key("color-scheme", f"'{scheme}'")
                if not scheme_ok:
                    warnings.append("Falha ao aplicar org.gnome.desktop.interface color-scheme.")
            else:
                warnings.append("Chave color-scheme indisponível no schema org.gnome.desktop.interface.")

        if ("gtk3" in targets or "gtk4" in targets):
            if assume_all or "gtk-theme" in available_keys:
                current_gs_theme = (_get_gsetting_key("gtk-theme") or "").strip().strip("'\"")
                if current_gs_theme == gtk_theme and gtk_theme != "Adwaita":
                    # Bounce through Adwaita so running GTK 3 processes (like xdg-desktop-portal-gtk)
                    # reload updated CSS when switching chameleon <-> chameleon-light or wallpaper.
                    _set_gsetting_key("gtk-theme", "Adwaita")
                gtk_theme_gs_ok = _set_gsetting_key("gtk-theme", gtk_theme)
                if not gtk_theme_gs_ok:
                    warnings.append("Falha ao aplicar org.gnome.desktop.interface gtk-theme.")
            else:
                warnings.append("Chave gtk-theme indisponível no schema org.gnome.desktop.interface.")
            if not assume_all and "icon-theme" in available_keys:
                next_gs_icon = _breeze_icon_variant_for_mode(_get_gsetting_key("icon-theme"), dark)
                if next_gs_icon is not None:
                    _set_gsetting_key("icon-theme", f"'{next_gs_icon}'")

        if "libadwaita" in targets:
            if assume_all or "accent-color" in available_keys:
                accent_name = _accent_color_name(str(info.get("colors", {}).get("accent", "#89b4fa")))
                accent_gs_ok = _set_gsetting_key("accent-color", accent_name)
                if not accent_gs_ok:
                    warnings.append("Falha ao aplicar org.gnome.desktop.interface accent-color.")
            else:
                accent_gs_ok = None
                warnings.append("Chave opcional accent-color ausente no schema (GTK/GNOME legado).")

    cfg_base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    accent = str(info.get("colors", {}).get("accent", "")).lower()

    css3_ok = ("gtk3" in targets) and theme_dir_ok and _gtk_theme_css_exists(gtk_theme, "gtk-3.0", themes_dir=themes_dir)
    css4_ok = ("gtk4" in targets) and theme_dir_ok and _gtk_theme_css_exists(gtk_theme, "gtk-4.0", themes_dir=themes_dir)
    adw_verified = (
        ("libadwaita" in targets)
        and adw_ok
        and (not accent or accent in _read_text_safe(cfg_base / "gtk-4.0" / "lume-libadwaita.css").lower())
        and '@import url("lume-libadwaita.css")' in _read_text_safe(cfg_base / "gtk-4.0" / "gtk.css")
    )

    if "gtk3" in targets:
        gtk3_ok = css3_ok and ini3_ok
        gtk3_partial = gtk3_ok and (not gs["binary"] or not gs["schema"] or not gtk_theme_gs_ok)
        gtk3_details = make_adapter_status(
            "gtk3",
            enabled=True,
            available=True,
            status="conflict" if theme_conflict else ("partial" if gtk3_partial else ("configured" if gtk3_ok else "failed")),
            steps={
                "generate": "success" if css3_ok else "failed",
                "configure": "success" if ini3_ok else "failed",
                "verify": "success" if verify_adapter("gtk3", tid, info, config_home=config_home, themes_dir=themes_dir) else "failed",
                "reload": "reload_requested" if gtk_theme_gs_ok else "unverified",
            },
            warnings=[w for w in warnings if "gtk-theme" in w or "gsettings" in w or "Schema" in w],
            error=theme_err if (theme_conflict or not gtk3_ok) else None,
            metadata={"theme": gtk_theme},
        )
    else:
        gtk3_ok = False
        gtk3_details = make_adapter_status("gtk3", enabled=False, available=True, status="disabled")
    record_adapter("gtk3", gtk3_ok, tid, info if gtk3_ok else None, details=gtk3_details)

    if "gtk4" in targets:
        gtk4_ok = css4_ok and ini4_ok
        gtk4_partial = gtk4_ok and (not gs["binary"] or not gs["schema"] or not scheme_ok)
        gtk4_details = make_adapter_status(
            "gtk4",
            enabled=True,
            available=True,
            status="conflict" if theme_conflict else ("partial" if gtk4_partial else ("configured" if gtk4_ok else "failed")),
            steps={
                "generate": "success" if css4_ok else "failed",
                "configure": "success" if ini4_ok else "failed",
                "verify": "success" if verify_adapter("gtk4", tid, info, config_home=config_home, themes_dir=themes_dir) else "failed",
                "reload": "reload_requested" if scheme_ok else "unverified",
            },
            warnings=[w for w in warnings if "color-scheme" in w or "gsettings" in w or "Schema" in w],
            error=theme_err if (theme_conflict or not gtk4_ok) else None,
            metadata={"theme": gtk_theme},
        )
    else:
        gtk4_ok = False
        gtk4_details = make_adapter_status("gtk4", enabled=False, available=True, status="disabled")
    record_adapter("gtk4", gtk4_ok, tid, info if gtk4_ok else None, details=gtk4_details)

    if "libadwaita" in targets:
        adw_status = "conflict" if adw_conflict else "failed"
        if adw_verified:
            adw_status = "partial" if (not scheme_ok or accent_gs_ok is not True) else "configured"
        adw_details = make_adapter_status(
            "libadwaita",
            enabled=True,
            available=True,
            status=adw_status,
            steps={
                "generate": "success" if adw_ok else "failed",
                "configure": "success" if (adw_ok and scheme_ok) else ("partial" if adw_ok else "failed"),
                "verify": "success" if adw_verified else "failed",
                "reload": "unverified",
            },
            warnings=list(warnings),
            error=adw_err if adw_conflict else (None if adw_verified else "Falha ao configurar overrides de libadwaita."),
        )
    else:
        adw_verified = False
        adw_details = make_adapter_status("libadwaita", enabled=False, available=True, status="disabled")
    record_adapter("libadwaita", adw_verified, tid, info if adw_verified else None, details=adw_details)

    enabled_checks = [
        ok_flag for tname, ok_flag in (("gtk3", gtk3_ok), ("gtk4", gtk4_ok), ("libadwaita", adw_verified))
        if tname in targets
    ]
    gtk_ok = bool(enabled_checks) and all(enabled_checks)
    any_gtk_ok = any(enabled_checks)
    has_gsettings_gap = not gs["binary"] or not gs["schema"] or (("gtk4" in targets or "libadwaita" in targets) and not scheme_ok) or (("gtk3" in targets or "gtk4" in targets) and not gtk_theme_gs_ok) or ("libadwaita" in targets and accent_gs_ok is not True)
    if not targets:
        summary_status = "disabled"
    elif not any_gtk_ok:
        summary_status = "failed"
    elif (not gtk_ok) or has_gsettings_gap:
        summary_status = "partial"
    else:
        summary_status = "configured"
    summary_details = make_adapter_status(
        "gtk",
        enabled=bool(targets),
        available=True,
        status=summary_status,
        steps={
            "generate": "success" if any_gtk_ok else ("skipped" if not targets else "failed"),
            "configure": "success" if gtk_ok else ("skipped" if not targets else "failed"),
            "verify": "success" if gtk_ok else ("skipped" if not targets else "failed"),
            "reload": "skipped" if not targets else "unverified",
        },
        warnings=warnings,
        error=theme_err if (targets and not gtk_ok) else None,
        metadata={
            "theme": gtk_theme,
            "targets": {
                "gtk3": gtk3_details["status"],
                "gtk4": gtk4_details["status"],
                "libadwaita": adw_details["status"],
            },
        },
    )
    record_adapter("gtk", gtk_ok, tid, info if gtk_ok else None, details=summary_details)
    return gtk_ok


def _is_external_omarchy_active(target: Path, explicit_path: Path | None) -> bool:
    if target.is_file() and OMARCHY_HEADER_PREFIX not in _read_text_safe(target):
        return True
    if explicit_path is None and OMARCHY_COLORS_PATH == state_home() / "omarchy" / "current" / "theme" / "colors.toml":
        if os.environ.get("OMARCHY_PATH", "").strip():
            return True
        if (Path.home() / ".local" / "share" / "omarchy").exists():
            return True
    return False


_OMARCHY_HEX_RE = re.compile(r"^#[0-9a-fA-F]{6}$")
_OMARCHY_PLACEHOLDER_RE = re.compile(r"\{\{\s*([^}]+?)\s*\}\}")
_OMARCHY_MIX_RE = re.compile(r"^mix\s+(\S+)\s+(\S+)\s+([0-9]+(?:\.[0-9]+)?)%$")


def _omarchy_mix_hex(hex_a: str, hex_b: str, pct: float) -> str:
    w = max(0.0, min(1.0, pct / 100.0))
    r1, g1, b1 = hex_to_rgb(hex_a)
    r2, g2, b2 = hex_to_rgb(hex_b)
    return rgb_to_hex(
        r1 * (1.0 - w) + r2 * w,
        g1 * (1.0 - w) + g2 * w,
        b1 * (1.0 - w) + b2 * w,
    )


def _render_omarchy_template(template_text: str, values: dict[str, str]) -> str:
    def _resolve_color(token: str) -> str | None:
        raw = values.get(token, token)
        return raw if isinstance(raw, str) and _OMARCHY_HEX_RE.match(raw) else None

    def _replace(match: re.Match[str]) -> str:
        expr = match.group(1).strip()
        mix_match = _OMARCHY_MIX_RE.match(expr)
        if mix_match:
            c1 = _resolve_color(mix_match.group(1))
            c2 = _resolve_color(mix_match.group(2))
            if c1 and c2:
                return _omarchy_mix_hex(c1, c2, float(mix_match.group(3)))
            return match.group(0)
        if expr in values:
            return values[expr]
        if expr.endswith("_strip") and expr[:-6] in values:
            return values[expr[:-6]].lstrip("#")
        return match.group(0)

    return _OMARCHY_PLACEHOLDER_RE.sub(_replace, template_text)


def _render_omarchy_templates(colors_content: str, theme_dir: Path, config_home: Path) -> tuple[int, list[str]]:
    templates_dir = config_home / "omarchy" / "themed"
    if not templates_dir.is_dir() or templates_dir.is_symlink():
        return 0, []

    import tempfile
    import tomllib

    parsed = tomllib.loads(colors_content)
    values = {k: v for k, v in parsed.items() if isinstance(v, str)}
    rendered = 0
    warnings: list[str] = []

    for entry in sorted(templates_dir.iterdir(), key=lambda p: p.name):
        if not entry.name.endswith(".tpl") or entry.is_symlink() or not entry.is_file():
            continue
        out_name = entry.name[:-4]
        if not out_name or out_name in (".", "..") or "/" in out_name or "\\" in out_name:
            warnings.append(f"Template Omarchy ignorado (nome inválido): {entry.name}")
            continue
        out_path = theme_dir / out_name
        if out_path.is_symlink():
            warnings.append(f"Destino de template Omarchy é symlink e foi preservado: {out_name}")
            continue
        try:
            rendered_text = _render_omarchy_template(entry.read_text(encoding="utf-8"), values)
            theme_dir.mkdir(parents=True, exist_ok=True)
            fd, tmp_name = tempfile.mkstemp(prefix=f".{out_name}.", dir=str(theme_dir))
            tmp_path = Path(tmp_name)
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as handle:
                    handle.write(rendered_text)
                os.chmod(tmp_path, 0o644)
                tmp_path.replace(out_path)
            except Exception:
                tmp_path.unlink(missing_ok=True)
                raise
            rendered += 1
        except Exception as exc:
            warnings.append(f"Falha ao renderizar template Omarchy '{entry.name}': {exc}")

    return rendered, warnings


def _run_omarchy_hooks(config_home: Path, theme_dir: Path, theme_id: str) -> tuple[int, list[str]]:
    hooks_dir = config_home / "omarchy" / "hooks" / "theme-set.d"
    if not hooks_dir.is_dir() or hooks_dir.is_symlink():
        return 0, []

    executed = 0
    warnings: list[str] = []
    hook_env = dict(os.environ)
    hook_env["OMARCHY_THEME_DIR"] = str(theme_dir)

    for entry in sorted(hooks_dir.iterdir(), key=lambda p: p.name):
        if entry.is_symlink() or not entry.is_file() or not os.access(entry, os.X_OK):
            continue
        try:
            proc = subprocess.run(
                [str(entry), theme_id],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
                text=True,
                timeout=5,
                check=False,
                env=hook_env,
            )
            executed += 1
            if proc.returncode != 0:
                detail = (proc.stderr or "").strip().splitlines()
                msg = detail[-1] if detail else f"código {proc.returncode}"
                warnings.append(f"Hook Omarchy '{entry.name}' falhou: {msg}")
        except subprocess.TimeoutExpired:
            warnings.append(f"Hook Omarchy '{entry.name}' expirou após 5s.")
        except Exception as exc:
            warnings.append(f"Falha ao executar hook Omarchy '{entry.name}': {exc}")

    return executed, warnings


def sync_omarchy_theme(theme_id: str, theme_dict: dict | None = None,
                       colors_path: Path | None = None) -> bool:
    """Export active Lume colors to Omarchy's runtime colors.toml and qtengine.colors."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    content = omarchy_theme_contents(info, tid)
    qtengine_content = build_qtengine_colors(info, tid)
    if not content or not qtengine_content:
        record_adapter("omarchy", False, tid, details=make_adapter_status("omarchy", status="failed", error="Paleta inválida para Omarchy."))
        return False

    target = colors_path if colors_path is not None else OMARCHY_COLORS_PATH
    qtengine_target = target.with_name("qtengine.colors")
    if _is_external_omarchy_active(target, colors_path) or _is_external_omarchy_active(qtengine_target, colors_path):
        record_adapter("omarchy", False, tid, details=make_adapter_status(
            "omarchy", available=False, status="conflict",
            error="Omarchy externo detectado; arquivos preservados sem sobrescrever.",
        ))
        return False
    allowed1, orig1, err1 = check_standalone_write_permission(
        STATE_DIR, "omarchy", target, legacy_marker_check=lambda t: OMARCHY_HEADER_PREFIX in t
    )
    allowed2, orig2, err2 = check_standalone_write_permission(
        STATE_DIR, "omarchy", qtengine_target, legacy_marker_check=lambda t: OMARCHY_HEADER_PREFIX in t
    )
    if not allowed1 or not allowed2:
        record_adapter("omarchy", False, tid, details=make_adapter_status(
            "omarchy", available=True, status="conflict", error=err1 or err2,
        ))
        return False

    try:
        _commit_owned_text_file("omarchy", target, content, orig1)
        _commit_owned_text_file("omarchy", qtengine_target, qtengine_content, orig2)
        cfg_home = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
        omarchy_cfg = cfg_home / "omarchy"
        if colors_path is None and not omarchy_cfg.is_symlink():
            (omarchy_cfg / "themed").mkdir(parents=True, exist_ok=True)
            (omarchy_cfg / "hooks" / "theme-set.d").mkdir(parents=True, exist_ok=True)
        rendered, tpl_warnings = _render_omarchy_templates(content, target.parent, cfg_home)
        hooks_run, hook_warnings = _run_omarchy_hooks(cfg_home, target.parent, tid)
        warnings = [*tpl_warnings, *hook_warnings]
        reload_step = "success" if hooks_run > 0 and not hook_warnings else "unverified"
        metadata = {"templates_rendered": rendered, "hooks_run": hooks_run} if (rendered or hooks_run) else None
        record_adapter("omarchy", True, tid, info, details=make_adapter_status(
            "omarchy", available=True, status="configured",
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": reload_step},
            warnings=warnings,
            metadata=metadata,
        ))
        return True
    except Exception as exc:
        record_adapter("omarchy", False, tid, details=make_adapter_status(
            "omarchy", available=True, status="failed", error=f"Falha ao sincronizar Omarchy: {exc}",
        ))
        return False


def fluxer_theme_contents(palette: dict, theme_id: str = "") -> str:
    """Render the active semantic palette as Fluxer Custom CSS Overrides."""
    if not isinstance(palette, dict) or not isinstance(palette.get("colors"), dict):
        return ""
    colors = palette["colors"]
    tid = str(theme_id or palette.get("id", "")).strip()
    category = str(palette.get("category", "dark")).lower()
    if category == "light":
        theme_class = "html.theme-light"
    elif category == "oled" or tid.endswith("-oled"):
        theme_class = "html.theme-coal"
    else:
        theme_class = "html.theme-dark"

    bg_opaque = colors.get("backgroundOpaque") or colors.get("background") or "#1e1f22"
    bg_primary = colors.get("background") or bg_opaque
    surface = colors.get("surface") or "#2b2d31"
    surface_elevated = colors.get("surfaceElevated") or "#323339"
    surface_hover = colors.get("surfaceHover") or surface_elevated
    foreground = colors.get("foreground") or "#cdd6f4"
    off_white = colors.get("offWhite") or foreground
    muted = colors.get("textMuted") or colors.get("grey") or "#8c8fa1"
    accent = colors.get("accent") or colors.get("primary") or "#89b4fa"
    green = colors.get("green") or "#a6e3a1"
    yellow = colors.get("yellow") or "#f9e2af"
    red = colors.get("red") or "#f38ba8"

    return (
        f"{FLUXER_HEADER_PREFIX} */\n"
        f"/* Theme: {tid or 'active'} ({theme_class}) */\n"
        "/* Paste in Fluxer: Settings > Look & Feel > Theme > Custom Theme Tokens > Custom CSS Overrides */\n\n"
        f":root,\n{theme_class} {{\n"
        f"  --background-primary: {bg_primary};\n"
        f"  --background-secondary: {surface};\n"
        f"  --background-secondary-lighter: {surface_elevated};\n"
        f"  --background-tertiary: {bg_opaque};\n"
        f"  --background-floating: {surface_elevated};\n"
        f"  --background-accent: {accent};\n"
        f"  --background-modifier-hover: {surface_hover};\n"
        f"  --header-primary: {foreground};\n"
        f"  --header-secondary: {off_white};\n"
        f"  --text-normal: {foreground};\n"
        f"  --text-muted: {muted};\n"
        f"  --interactive-normal: {off_white};\n"
        f"  --interactive-hover: {foreground};\n"
        f"  --interactive-active: {accent};\n"
        f"  --channel-icon: {muted};\n"
        f"  --brand-experiment: {accent};\n"
        f"  --status-positive: {green};\n"
        f"  --status-warning: {yellow};\n"
        f"  --status-danger: {red};\n"
        f"  --scrollbar-thin-thumb: {surface_hover};\n"
        f"  --scrollbar-auto-thumb: {surface_hover};\n"
        "}\n"
    )


def sync_fluxer_theme(theme_id: str, palette: dict | None = None, output_path: Path | None = None) -> bool:
    """Write ~/.local/state/lume-shell/fluxer-theme.css for Fluxer Custom CSS Overrides."""
    tid = str(theme_id or (palette or {}).get("id", ""))
    if not palette or not isinstance(palette.get("colors"), dict):
        record_adapter("fluxer", False, tid, details=make_adapter_status(
            "fluxer", status="failed", error="Paleta inválida para Fluxer."
        ))
        return False
    target = output_path if output_path is not None else FLUXER_THEME_FILE
    try:
        content = fluxer_theme_contents(palette, tid)
        allowed, perm_err = _write_owned_text_file("fluxer", target, content)
        if not allowed:
            record_adapter("fluxer", False, tid, details=make_adapter_status(
                "fluxer", available=True, status="conflict", error=perm_err
            ))
            return False
        record_adapter("fluxer", True, tid, palette, details=make_adapter_status(
            "fluxer",
            available=True,
            status="configured",
            steps={"generate": "success", "configure": "success", "verify": "success", "reload": "unverified"},
            warnings=["Cole o conteúdo de fluxer-theme.css em Settings > Look & Feel > Theme > Custom Theme Tokens > Custom CSS Overrides."],
        ))
        return True
    except Exception as exc:
        record_adapter("fluxer", False, tid, details=make_adapter_status(
            "fluxer", available=True, status="failed", error=f"Falha ao gerar tema Fluxer: {exc}"
        ))
        return False


def apply_all_adapters(
    theme_id: str,
    theme_dict: dict,
    ghostty_config: Path | None = None,
    ghostty_themes_dir: Path | None = None,
    kitty_config: Path | None = None,
    kitty_theme_file: Path | None = None,
    hypr_cache_dir: Path | None = None,
    gtk_config_home: Path | None = None,
    gtk_themes_dir: Path | None = None,
    btop_config_home: Path | None = None,
    qt_config_home: Path | None = None,
    labwc_config_home: Path | None = None,
    mango_config_path: Path | None = None,
    omarchy_colors_path: Path | None = None,
    enabled_adapters: dict[str, bool] | None = None,
) -> dict[str, bool]:
    """Apply active palette strictly to opted-in external adapters."""
    export_canonical_palette(theme_dict)
    eff_prefs = enabled_adapters if enabled_adapters is not None else load_adapter_preferences()

    def sync_ghostty() -> bool:
        return sync_ghostty_theme(
            theme_id,
            config_path=ghostty_config,
            themes_dir=ghostty_themes_dir,
            palette=theme_dict,
        )

    def sync_kitty() -> bool:
        return sync_kitty_theme(
            theme_id,
            config_path=kitty_config,
            theme_file=kitty_theme_file,
            palette=theme_dict,
        )

    gtk_targets = {name for name in ("gtk3", "gtk4", "libadwaita") if eff_prefs.get(name, False)}

    adapters = {
        "kitty": sync_kitty,
        "ghostty": sync_ghostty,
        "hyprland": lambda: sync_hyprland_theme(palette=theme_dict, cache_dir=hypr_cache_dir),
        "hyprlock": lambda: sync_hyprlock_theme(palette=theme_dict),
        "gtk": lambda: sync_gtk_theme(
            theme_id, theme_dict, config_home=gtk_config_home, themes_dir=gtk_themes_dir,
            enabled_targets=gtk_targets,
        ),
        "btop": lambda: sync_btop_theme(
            theme_id, theme_dict, config_home=btop_config_home),
        "mousepad": lambda: sync_mousepad_theme(theme_id, theme_dict),
        "qt": lambda: sync_qt_theme(
            theme_id, theme_dict, config_home=qt_config_home),
        "labwc": lambda: sync_labwc_theme(
            palette=theme_dict, config_home=labwc_config_home),
        "sway": lambda: sync_sway_theme(palette=theme_dict),
        "mango": lambda: sync_mango_theme(palette=theme_dict, config_path=mango_config_path),
        "fastfetch": lambda: sync_fastfetch_theme(theme_id, theme_dict),
        "omarchy": lambda: sync_omarchy_theme(
            theme_id, theme_dict, colors_path=omarchy_colors_path),
        "fluxer": lambda: sync_fluxer_theme(theme_id, theme_dict),
        "regreet": lambda: sync_regreet_theme(theme_id, theme_dict),
    }

    results: dict[str, bool] = {}
    for name, sync in adapters.items():
        if name == "gtk":
            is_enabled = bool(gtk_targets)
        else:
            is_enabled, _ = authorize_adapter_operation(name, prefs=eff_prefs, action="sync")
        if not is_enabled:
            if name == "gtk":
                for sub in ("gtk3", "gtk4", "libadwaita", "gtk"):
                    record_adapter(sub, False, theme_id, None, details=make_adapter_status(sub, enabled=False, available=True, status="disabled"))
            else:
                record_adapter(name, False, theme_id, None, details=make_adapter_status(name, enabled=False, available=True, status="disabled"))
            results[name] = False
            continue
        results[name] = _run_adapter(sync)
    return {"lume-shell": True, **results}


def _run_adapter(sync) -> bool:
    try:
        return bool(sync())
    except Exception:
        return False


def cmd_set(theme_id):
    tid = str(theme_id or "").strip().lower()
    all_themes, _, _ = _runtime_themes_context()
    if tid in REMOVED_PROPRIETARY_THEMES and tid not in all_themes:
        fallback = REMOVED_PROPRIETARY_THEMES[tid]
        return {
            "ok": False,
            "error": f"O tema proprietário '{tid}' não é redistribuído pelo Lume Shell. Escolha '{fallback}' ou outro tema oficial.",
            "current": read_current_theme_id(),
            "suggested": fallback,
        }
    if tid not in all_themes:
        return {
            "ok": False,
            "error": f"Tema '{tid}' não encontrado. Disponíveis: {', '.join(all_themes.keys())}",
            "current": read_current_theme_id(),
        }
    if tid.startswith("chameleon"):
        THEMES[tid] = extract_chameleon_palette(target_variant=tid)
        all_themes[tid] = THEMES[tid]
    new_id = write_current_theme_id(tid)
    theme_dict = all_themes[new_id]
    prefs = load_adapter_preferences()
    adapters = apply_all_adapters(new_id, theme_dict, enabled_adapters=prefs)
    catalog = build_catalog_payload(new_id, include_legacy=False)
    merged_variants = dict(get_cached_variants() or {})
    merged_variants.update(catalog["user_palettes"])
    return {
        "ok": True,
        "error": None,
        "current": new_id,
        "origin": theme_dict.get("origin", theme_origin(new_id)),
        "theme": theme_dict,
        "variants": merged_variants,
        "user_themes": catalog["user_themes"],
        "user_theme_errors": catalog["user_theme_errors"],
        "catalog": {
            "themes": catalog["themes"],
            "families": catalog["families"],
        },
        "kitty_synced": adapters.get("kitty", False),
        "ghostty_synced": adapters.get("ghostty", False),
        "adapters": adapters,
        "adapter_results": adapter_details_snapshot(new_id, theme_dict),
        "integrations": inspect_integrations(new_id, theme_dict, prefs=prefs),
    }


def cmd_validate_theme(file_path: str) -> dict:
    from theme_schema import _read_bounded_theme_json
    path = Path(file_path)
    try:
        raw = _read_bounded_theme_json(path, root_dir=None)
        pkg = validate_theme_package(raw, **_reserved_registry_kwargs())
        return {"ok": True, "error": None, "package": export_package_dict(pkg)}
    except (ThemeValidationError, OSError) as exc:
        return {"ok": False, "error": str(exc)}


def cmd_import_theme(file_path: str, overwrite: bool = False) -> dict:
    try:
        current_before = read_current_theme_id()
        installed = import_theme_package(
            file_path,
            **_reserved_registry_kwargs(),
            overwrite=overwrite,
        )
        removed_variants = set(installed.get("removed_variant_ids") or [])
        all_themes, _, _ = _runtime_themes_context()
        fallback_applied = False
        if current_before in removed_variants and current_before not in all_themes:
            write_current_theme_id(DEFAULT_THEME)
            current = DEFAULT_THEME
            fallback_applied = True
        else:
            current = read_current_theme_id()

        prefs = load_adapter_preferences()
        if current in set(installed.get("variant_ids") or []) or fallback_applied:
            active_dict = all_themes.get(current, all_themes.get(DEFAULT_THEME, {}))
            if current.startswith("chameleon"):
                active_dict = get_chameleon_palette(current)
            apply_all_adapters(current, active_dict, enabled_adapters=prefs)

        catalog = build_catalog_payload(current, include_legacy=False)
        merged_variants = dict(get_cached_variants() or {})
        merged_variants.update(catalog["user_palettes"])
        return {
            "ok": True,
            "error": None,
            "current": current,
            "origin": all_themes.get(current, {}).get("origin", theme_origin(current)),
            "theme": all_themes.get(current),
            "imported": installed["package"],
            "path": installed["path"],
            "fallbackApplied": fallback_applied,
            "variants": merged_variants,
            "user_themes": catalog["user_themes"],
            "user_theme_errors": catalog["user_theme_errors"],
            "catalog": {
                "themes": catalog["themes"],
                "families": catalog["families"],
            },
            "adapter_results": adapter_details_snapshot(current, all_themes.get(current)),
            "integrations": inspect_integrations(current, all_themes.get(current, {}), prefs=prefs),
        }
    except (ThemeValidationError, OSError) as exc:
        return {"ok": False, "error": str(exc)}


def cmd_remove_theme(identifier: str) -> dict:
    clean = str(identifier or "").strip().lower()
    if clean in OFFICIAL_THEMES or clean in LEGACY_THEMES or clean in REMOVED_PROPRIETARY_THEMES:
        return {"ok": False, "error": f"Tema embutido '{clean}' não pode ser removido."}
    try:
        current_before = read_current_theme_id()
        res = remove_user_theme(clean)
        removed_variants = set(res.get("removed_variant_ids") or [])
        for rvid in removed_variants:
            remove_managed_file_safely(STATE_DIR, "ghostty", GHOSTTY_THEMES_DIR / f"lume-user-{rvid}")

        all_themes, _, _ = _runtime_themes_context()
        fallback_applied = False
        if current_before in removed_variants or current_before not in all_themes:
            write_current_theme_id(DEFAULT_THEME)
            current = DEFAULT_THEME
            fallback_applied = True
        else:
            current = read_current_theme_id()

        prefs = load_adapter_preferences()
        active_dict = all_themes.get(current, all_themes.get(DEFAULT_THEME, {}))
        if current.startswith("chameleon"):
            active_dict = get_chameleon_palette(current)
        if fallback_applied:
            adapters = apply_all_adapters(current, active_dict, enabled_adapters=prefs)
        else:
            adapters = {aid: False for aid in EXTERNAL_ADAPTER_IDS}
            adapters["lume-shell"] = True

        catalog = build_catalog_payload(current, include_legacy=False)
        merged_variants = dict(get_cached_variants() or {})
        merged_variants.update(catalog["user_palettes"])
        return {
            "ok": True,
            "error": None,
            "current": current,
            "origin": all_themes.get(current, {}).get("origin", theme_origin(current)),
            "theme": active_dict,
            "removed": res["removed"],
            "removedVariantIds": sorted(removed_variants),
            "fallbackApplied": fallback_applied,
            "adapters": adapters,
            "adapter_results": adapter_details_snapshot(current, active_dict),
            "integrations": inspect_integrations(current, active_dict, prefs=prefs),
            "variants": merged_variants,
            "user_themes": catalog["user_themes"],
            "user_theme_errors": catalog["user_theme_errors"],
            "catalog": {
                "themes": catalog["themes"],
                "families": catalog["families"],
            },
        }
    except (ThemeValidationError, OSError) as exc:
        return {"ok": False, "error": str(exc)}


def cmd_export_theme(theme_id: str, output_path: str | None = None) -> dict:
    all_themes, _, _ = _runtime_themes_context()
    tid = str(theme_id or "").strip().lower()
    if tid.startswith("chameleon"):
        all_themes[tid] = get_chameleon_palette(tid)
    if tid not in all_themes:
        return {"ok": False, "error": f"Tema '{tid}' não encontrado para exportação."}
    try:
        pkg = export_package_dict(all_themes[tid])
        validate_theme_package(pkg)
        if output_path:
            out = Path(output_path)
            atomic_write_text(out, json.dumps(pkg, indent=2, ensure_ascii=False) + "\n", reject_symlink=True)
        return {"ok": True, "error": None, "package": pkg, "output": output_path}
    except (ThemeValidationError, OSError) as exc:
        return {"ok": False, "error": str(exc)}


def _sync_single_adapter(
    adapter_id: str,
    theme_id: str,
    theme_dict: dict,
    *,
    prefs: dict[str, bool] | None = None,
    authorize: bool = False,
) -> bool:
    aid = str(adapter_id or "").strip().lower()
    eff_prefs = prefs if prefs is not None else load_adapter_preferences()
    allowed, _ = authorize_adapter_operation(aid, prefs=eff_prefs, action="sync", explicit_authorize=authorize)
    if not allowed:
        return False
    if aid in ("gtk3", "gtk4", "libadwaita"):
        return sync_gtk_theme(theme_id, theme_dict, enabled_targets={aid})
    if aid == "qt":
        return sync_qt_theme(theme_id, theme_dict)
    if aid == "kitty":
        return sync_kitty_theme(theme_id, palette=theme_dict)
    if aid == "ghostty":
        return sync_ghostty_theme(theme_id, palette=theme_dict)
    if aid == "hyprland":
        return sync_hyprland_theme(palette=theme_dict)
    if aid == "hyprlock":
        return sync_hyprlock_theme(palette=theme_dict)
    if aid == "mango":
        return sync_mango_theme(palette=theme_dict)
    if aid == "labwc":
        return sync_labwc_theme(palette=theme_dict)
    if aid == "sway":
        return sync_sway_theme(palette=theme_dict)
    if aid == "regreet":
        return sync_regreet_theme(theme_id, theme_dict)
    if aid == "btop":
        return sync_btop_theme(theme_id, theme_dict)
    if aid == "mousepad":
        return sync_mousepad_theme(theme_id, theme_dict)
    if aid == "fastfetch":
        return sync_fastfetch_theme(theme_id, theme_dict)
    if aid == "omarchy":
        return sync_omarchy_theme(theme_id, theme_dict)
    if aid == "fluxer":
        return sync_fluxer_theme(theme_id, theme_dict)
    return False


def _active_theme_for_control() -> tuple[str, dict]:
    all_themes, _, _ = _runtime_themes_context()
    current = read_current_theme_id()
    if current.startswith("chameleon"):
        all_themes[current] = get_chameleon_palette(current)
    return current, all_themes.get(current, all_themes.get(DEFAULT_THEME, {}))


def cmd_set_adapter(adapter_id: str, enabled: bool) -> dict:
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "error": f"Adaptador desconhecido: '{aid}'"}
    prefs = load_adapter_preferences()
    prefs[aid] = bool(enabled)
    try:
        saved = save_adapter_preferences(prefs)
    except OSError as exc:
        return {
            "ok": False,
            "preferenceSaved": False,
            "syncAttempted": False,
            "adapter": aid,
            "error": f"Falha ao salvar preferências: {exc}",
        }
    current, theme_dict = _active_theme_for_control()
    if enabled:
        export_canonical_palette(theme_dict)
        synced = _sync_single_adapter(aid, current, theme_dict, prefs=saved)
        snaps = adapter_details_snapshot(current, theme_dict)
        snap = snaps.get(aid, {})
        snap_status = str(snap.get("status", "failed" if not synced else "configured"))
        op_ok = bool(synced) and snap_status not in ("failed", "conflict", "dependency_missing", "unsupported")
        err_msg = None if op_ok else (snap.get("error") or f"Preferência salva, porém a sincronização de '{aid}' falhou ({snap_status}).")
        return {
            "ok": op_ok,
            "error": err_msg,
            "preferenceSaved": True,
            "syncAttempted": True,
            "synced": bool(synced),
            "adapter": aid,
            "enabled": True,
            "status": snap_status,
            "current": current,
            "integrations": inspect_integrations(current, theme_dict, prefs=saved),
            "adapter_results": snaps,
        }

    record_adapter(
        aid,
        False,
        current,
        None,
        details=make_adapter_status(aid, enabled=False, available=True, status="disabled"),
    )
    return {
        "ok": True,
        "error": None,
        "preferenceSaved": True,
        "syncAttempted": False,
        "synced": False,
        "adapter": aid,
        "enabled": False,
        "status": "disabled",
        "current": current,
        "integrations": inspect_integrations(current, theme_dict, prefs=saved),
        "adapter_results": adapter_details_snapshot(current, theme_dict),
    }


def cmd_retry_adapter(adapter_id: str) -> dict:
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "error": f"Adaptador desconhecido: '{aid}'"}
    prefs = load_adapter_preferences()
    allowed, deny_reason = authorize_adapter_operation(aid, prefs=prefs, action="retry")
    current, theme_dict = _active_theme_for_control()
    if not allowed:
        return {
            "ok": False,
            "error": deny_reason,
            "adapter": aid,
            "synced": False,
            "current": current,
            "integrations": inspect_integrations(current, theme_dict, prefs=prefs),
            "adapter_results": adapter_details_snapshot(current, theme_dict),
        }
    export_canonical_palette(theme_dict)
    synced = _sync_single_adapter(aid, current, theme_dict, prefs=prefs)
    snaps = adapter_details_snapshot(current, theme_dict)
    snap = snaps.get(aid, {})
    snap_status = str(snap.get("status", "failed" if not synced else "configured"))
    op_ok = bool(synced) and snap_status not in ("failed", "conflict", "dependency_missing", "unsupported")
    err_msg = None if op_ok else (snap.get("error") or f"Falha ao reaplicar '{aid}' ({snap_status}).")
    return {
        "ok": op_ok,
        "error": err_msg,
        "adapter": aid,
        "synced": bool(synced),
        "status": snap_status,
        "current": current,
        "integrations": inspect_integrations(current, theme_dict, prefs=prefs),
        "adapter_results": snaps,
    }


def cmd_restore_adapter(adapter_id: str) -> dict:
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "error": f"Adaptador desconhecido: '{aid}'"}
    res = restore_adapter_config(aid)
    r_status = str(res.get("status", "restored" if res.get("ok") else "failed"))
    prefs = load_adapter_preferences()
    if r_status in ("restored", "noop", "partial"):
        prefs[aid] = False
        saved = save_adapter_preferences(prefs)
        new_enabled = False
    else:
        saved = prefs
        new_enabled = bool(saved.get(aid, False))
    current, theme_dict = _active_theme_for_control()
    rec_status = "disabled" if not new_enabled else ("conflict" if r_status == "conflict" else "failed")
    record_adapter(
        aid,
        False,
        current,
        None,
        details=make_adapter_status(
            aid,
            enabled=new_enabled,
            available=True,
            status=rec_status,
            warnings=res.get("warnings", []),
            error=res.get("error"),
        ),
    )
    return {
        "ok": bool(res.get("ok", False)),
        "error": res.get("error"),
        "adapter": aid,
        "status": r_status,
        "restore": res,
        "current": current,
        "integrations": inspect_integrations(current, theme_dict, prefs=saved),
        "adapter_results": adapter_details_snapshot(current, theme_dict),
    }


def cmd_diagnose() -> dict:
    """Strictly read-only diagnostic report: creates no files/dirs/locks and restarts nothing."""
    all_themes, _, user_errors = _runtime_themes_context()
    raw_id, current, origin, migration_notice = read_theme_state_details()
    return _build_diagnose_report_impl(
        all_themes=all_themes,
        user_errors=user_errors,
        raw_id=raw_id,
        current=current,
        origin=origin,
        migration_notice=migration_notice,
        chameleon_palette_file=CHAMELEON_PALETTE_FILE,
        canonical_palette_file=CANONICAL_PALETTE_FILE,
        get_chameleon_fallback_fn=get_chameleon_fallback,
        inspect_gsettings_fn=_inspect_gsettings_interface,
        detect_qt_env_fn=detect_qt_environment,
        load_prefs_state_fn=load_adapter_preferences_state,
        inspect_integrations_fn=inspect_integrations,
    )


def cmd_next():
    current = read_current_theme_id()
    keys = sorted(list(OFFICIAL_THEMES.keys()), key=lambda k: OFFICIAL_THEMES[k]["name"].lower())
    try:
        idx = keys.index(current)
        next_id = keys[(idx + 1) % len(keys)]
    except ValueError:
        next_id = keys[0]
    return cmd_set(next_id)


def cmd_update_wallpaper(wallpaper_path=None):
    current = read_current_theme_id()
    target_var = current if current.startswith("chameleon") else "chameleon"
    prefs = load_adapter_preferences()
    # Sem mudança real de wallpaper e com cache válido: não reextrai
    # (evita loop com o watcher de ~/.cache/current_wallpaper).
    active_wp = wallpaper_path or detect_current_wallpaper()
    if active_wp and Path(active_wp).is_file() and CHAMELEON_PALETTE_FILE.is_file():
        try:
            cached = json.loads(CHAMELEON_PALETTE_FILE.read_text(encoding="utf-8"))
            if cached.get("algorithm") == "material-tonal-spot-2021-v2" and \
                    cached.get("wallpaper") == str(Path(active_wp)) and \
                    cached.get("wallpaper_mtime") == Path(active_wp).stat().st_mtime and \
                    cached.get("sourceColor") == (_wallpaper_color_preference(Path(active_wp)) or cached.get("sourceColor")):
                for cid in ["chameleon", "chameleon-light", "chameleon-oled"]:
                    THEMES[cid] = get_chameleon_palette(cid)
                theme_info = THEMES.get(current, THEMES.get(DEFAULT_THEME))
                mango_ok = adapter_in_sync("mango", current, theme_info)
                if not mango_ok and prefs.get("mango", False):
                    mango_ok = sync_mango_theme(theme_info)
                ff_ok = adapter_in_sync("fastfetch", current, theme_info)
                if not ff_ok and prefs.get("fastfetch", False):
                    ff_ok = sync_fastfetch_theme(current, theme_info)
                om_ok = adapter_in_sync("omarchy", current, theme_info)
                if not om_ok and prefs.get("omarchy", False):
                    om_ok = sync_omarchy_theme(current, theme_info)
                regreet_synced = sync_regreet_theme(current, theme_info, active_wp) if prefs.get("regreet", False) else adapter_in_sync("regreet", current, theme_info)
                return {
                    "ok": True,
                    "error": None,
                    "current": current,
                    "theme": cached.get("variants", {}).get(target_var, cached),
                    "variants": get_cached_variants(),
                    "kitty_synced": adapter_in_sync("kitty", current, theme_info),
                    "ghostty_synced": False,
                    "adapters": {
                        "lume-shell": True,
                        "kitty": adapter_in_sync("kitty", current, theme_info),
                        "ghostty": adapter_in_sync("ghostty", current, theme_info),
                        "hyprland": adapter_in_sync("hyprland", current, theme_info),
                        "hyprlock": adapter_in_sync("hyprlock", current, theme_info),
                        "gtk": adapter_in_sync("gtk", current, theme_info),
                        "btop": adapter_in_sync("btop", current, theme_info),
                        "mousepad": adapter_in_sync("mousepad", current, theme_info),
                        "qt": adapter_in_sync("qt", current, theme_info),
                        "labwc": adapter_in_sync("labwc", current, theme_info),
                        "mango": mango_ok,
                        "fastfetch": ff_ok,
                        "omarchy": om_ok,
                        "fluxer": adapter_in_sync("fluxer", current, theme_info),
                        "regreet": regreet_synced,
                    },
                    "adapter_results": adapter_details_snapshot(current, theme_info),
                    "integrations": inspect_integrations(current, theme_info, prefs=prefs),
                }
        except Exception:
            pass
    palette = extract_chameleon_palette(wallpaper_path, target_variant=target_var)
    for cid in ["chameleon", "chameleon-light", "chameleon-oled"]:
        THEMES[cid] = get_chameleon_palette(cid)

    if current.startswith("chameleon"):
        write_current_theme_id(current)
        active_pal = THEMES.get(current, palette)
        adapters = apply_all_adapters(current, active_pal, enabled_adapters=prefs)
        active_info = active_pal
    else:
        active_theme = THEMES.get(current, THEMES.get(DEFAULT_THEME))
        export_canonical_palette(active_theme)
        # Tema estático: paleta não mudou, só relata estado verificado.
        regreet_ok = sync_regreet_theme(current, active_theme, active_wp) if prefs.get("regreet", False) else adapter_in_sync("regreet", current, active_theme)
        adapters = {
            "lume-shell": True,
            "kitty": adapter_in_sync("kitty", current, active_theme),
            "ghostty": adapter_in_sync("ghostty", current, active_theme),
            "hyprland": adapter_in_sync("hyprland", current, active_theme),
            "hyprlock": adapter_in_sync("hyprlock", current, active_theme),
            "gtk": adapter_in_sync("gtk", current, active_theme),
            "btop": adapter_in_sync("btop", current, active_theme),
            "mousepad": adapter_in_sync("mousepad", current, active_theme),
            "qt": adapter_in_sync("qt", current, active_theme),
            "labwc": adapter_in_sync("labwc", current, active_theme),
            "mango": adapter_in_sync("mango", current, active_theme),
            "fastfetch": adapter_in_sync("fastfetch", current, active_theme),
            "omarchy": adapter_in_sync("omarchy", current, active_theme),
            "fluxer": adapter_in_sync("fluxer", current, active_theme),
            "regreet": regreet_ok,
        }
        active_info = active_theme

    return {
        "ok": True,
        "error": None,
        "current": current,
        "theme": palette,
        "variants": get_cached_variants(),
        "kitty_synced": adapters.get("kitty", False),
        "ghostty_synced": adapters.get("ghostty", False),
        "adapters": adapters,
        "adapter_results": adapter_details_snapshot(current, active_info),
        "integrations": inspect_integrations(current, active_info, prefs=prefs),
    }


def cmd_wallpaper_colors(wallpaper_path=None):
    path = Path(wallpaper_path or detect_current_wallpaper() or "")
    if not path.is_file():
        return {"ok": False, "error": "Wallpaper ativo não encontrado"}
    colors, _ = _wallpaper_candidates(path)
    automatic = colors[0] if colors else "#5a82aa"
    return {"ok": True, "data": {"wallpaper": str(path), "colors": colors,
                                    "automatic": automatic,
                                    "selected": _wallpaper_color_preference(path)}}


def cmd_preview_wallpaper_color(wallpaper_path, color, variant):
    if variant not in ("chameleon", "chameleon-light", "chameleon-oled"):
        return {"ok": False, "error": "Variante inválida"}
    path = Path(wallpaper_path)
    if not path.is_file():
        return {"ok": False, "error": "Wallpaper não encontrado"}
    if color == "auto":
        colors, _ = _wallpaper_candidates(path)
        color = colors[0] if colors else "#5a82aa"
    if not re.fullmatch(r"#[0-9a-fA-F]{6}", str(color or "")):
        return {"ok": False, "error": "Cor inválida"}
    palette = extract_chameleon_palette(path, variant, color, persist=False)
    return {"ok": True, "data": {"theme": palette}}


def cmd_set_wallpaper_color(wallpaper_path, color, variant):
    path = Path(wallpaper_path)
    active = detect_current_wallpaper()
    if not path.is_file() or not active or os.path.realpath(path) != os.path.realpath(active):
        return {"ok": False, "error": "O wallpaper ativo mudou; atualize a galeria e tente novamente"}
    if variant not in ("chameleon", "chameleon-light", "chameleon-oled"):
        return {"ok": False, "error": "Variante inválida"}
    if color != "auto":
        if not re.fullmatch(r"#[0-9a-fA-F]{6}", str(color or "")):
            return {"ok": False, "error": "Cor inválida"}
        colors, _ = _wallpaper_candidates(path)
        if color.lower() not in colors:
            return {"ok": False, "error": "A cor não pertence às opções deste wallpaper"}
    _save_wallpaper_color_preference(path, None if color == "auto" else color.lower())
    return cmd_set(variant)


def _migrate_theme_state_files() -> None:
    for target, compat in (
        (STATE_FILE, False),
        (CHAMELEON_PALETTE_FILE, False),
        (WALLPAPER_COLOR_PREFS_FILE, False),
        (CANONICAL_PALETTE_FILE, True),
        (ADAPTERS_FILE, False),
        (ADAPTER_PREFS_FILE, False),
        (KITTY_THEME_FILE, True),
        (STATE_DIR / "theme-manager.lock", False),
    ):
        migrate_file(target, compat_symlink=compat)


def main():
    parser = argparse.ArgumentParser(description="Gerenciador de Temas do Lume Shell")
    parser.add_argument(
        "action",
        nargs="?",
        default="get",
        choices=[
            "get", "list", "set", "next", "update-wallpaper",
            "wallpaper-colors", "preview-wallpaper-color", "set-wallpaper-color",
            "sync-hyprlock", "sync-regreet",
            "diagnose", "set-adapter", "retry-adapter", "restore-adapter",
            "validate-theme", "import-theme", "remove-theme", "export-theme",
        ],
        help="Ação a executar",
    )
    parser.add_argument("theme", nargs="?", default=None, help="ID do tema, caminho do arquivo/wallpaper ou adaptador")
    parser.add_argument("color", nargs="?", default=None, help="Cor, saída ou estado on/off")
    parser.add_argument("variant", nargs="?", default=None)
    parser.add_argument("--all", "--include-legacy", dest="include_legacy", action="store_true")
    parser.add_argument("--human", action="store_true", help="Saída legível para diagnose")
    parser.add_argument("--overwrite", action="store_true", help="Sobrescrever tema de usuário existente ao importar")
    parser.add_argument("--authorize", action="store_true", help="Autorização explícita pontual para aprovisionamento ReGreet")
    args = parser.parse_args()

    try:
        if args.action == "diagnose":
            res = cmd_diagnose()
            if args.human:
                print(format_diagnose_human(res))
                return 0
            res.setdefault("version", 1)
            print(json.dumps(res, ensure_ascii=False, indent=2))
            return 0 if res.get("ok") else 1

        if args.action == "validate-theme":
            res = cmd_validate_theme(args.theme or "")
            res.setdefault("version", 1)
            print(json.dumps(res, ensure_ascii=False, indent=2))
            return 0 if res.get("ok") else 1

        # Include reads: palette discovery can also update caches/adapters.
        _migrate_theme_state_files()
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        with (STATE_DIR / "theme-manager.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            if args.action == "list":
                res = cmd_list(include_legacy=args.include_legacy)
            elif args.action == "set":
                if not args.theme:
                    res = {"ok": False, "error": "ID do tema obrigatório para a ação 'set'"}
                else:
                    res = cmd_set(args.theme)
            elif args.action == "next":
                res = cmd_next()
            elif args.action == "update-wallpaper":
                res = cmd_update_wallpaper(args.theme)
            elif args.action == "wallpaper-colors":
                res = cmd_wallpaper_colors(args.theme)
            elif args.action == "preview-wallpaper-color":
                res = cmd_preview_wallpaper_color(args.theme, args.color, args.variant)
            elif args.action == "set-wallpaper-color":
                res = cmd_set_wallpaper_color(args.theme, args.color, args.variant)
            elif args.action == "sync-hyprlock":
                res = cmd_sync_hyprlock()
            elif args.action == "sync-regreet":
                res = cmd_sync_regreet(authorize=args.authorize)
            elif args.action == "set-adapter":
                if not args.theme or args.color is None:
                    res = {"ok": False, "error": "Uso: set-adapter <adapter> <on|off>"}
                else:
                    val = str(args.color).strip().lower()
                    if val in ("on", "true", "1", "enable", "enabled"):
                        res = cmd_set_adapter(args.theme, True)
                    elif val in ("off", "false", "0", "disable", "disabled"):
                        res = cmd_set_adapter(args.theme, False)
                    else:
                        res = {"ok": False, "error": f"Valor inválido para set-adapter: '{args.color}'"}
            elif args.action == "retry-adapter":
                if not args.theme:
                    res = {"ok": False, "error": "Uso: retry-adapter <adapter>"}
                else:
                    res = cmd_retry_adapter(args.theme)
            elif args.action == "restore-adapter":
                if not args.theme:
                    res = {"ok": False, "error": "Uso: restore-adapter <adapter>"}
                else:
                    res = cmd_restore_adapter(args.theme)
            elif args.action == "import-theme":
                if not args.theme:
                    res = {"ok": False, "error": "Uso: import-theme <arquivo.json> [--overwrite]"}
                else:
                    res = cmd_import_theme(args.theme, overwrite=args.overwrite)
            elif args.action == "remove-theme":
                if not args.theme:
                    res = {"ok": False, "error": "Uso: remove-theme <id>"}
                else:
                    res = cmd_remove_theme(args.theme)
            elif args.action == "export-theme":
                if not args.theme:
                    res = {"ok": False, "error": "Uso: export-theme <id> [destino.json]"}
                else:
                    res = cmd_export_theme(args.theme, args.color)
            else:
                res = cmd_get(args.theme)
    except Exception as e:
        res = {"ok": False, "error": str(e)}

    if isinstance(res, dict):
        res.setdefault("version", 1)
    print(json.dumps(res, ensure_ascii=False, indent=2))
    return 0 if res.get("ok") else 1


if __name__ == "__main__":
    sys.exit(main())

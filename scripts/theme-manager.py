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

from lume_paths import ensure_compat_symlink, legacy_siblings, migrate_file, state_dir, state_home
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

STATE_DIR = state_dir()
STATE_FILE = STATE_DIR / "theme.json"
CHAMELEON_PALETTE_FILE = STATE_DIR / "chameleon-palette.json"
WALLPAPER_COLOR_PREFS_FILE = STATE_DIR / "wallpaper-color-preferences.json"
CANONICAL_PALETTE_FILE = STATE_DIR / "current_palette.json"
ADAPTERS_FILE = STATE_DIR / "adapters.json"
ADAPTER_PREFS_FILE = STATE_DIR / "adapter-preferences.json"
_DEFAULT_STATE_DIR = STATE_DIR
_DEFAULT_ADAPTER_PREFS_FILE = ADAPTER_PREFS_FILE
ADAPTER_CATALOG = (
    {"id": "gtk3", "name": "GTK 3", "category": "toolkits", "description": "Tema gerado e Preferências GTK 3", "restartRequired": True, "supportsRestore": True},
    {"id": "gtk4", "name": "GTK 4", "category": "toolkits", "description": "Tema GTK 4 e color-scheme GSettings", "restartRequired": True, "supportsRestore": True},
    {"id": "libadwaita", "name": "Libadwaita", "category": "toolkits", "description": "Bloco CSS gerenciado e accent GSettings", "restartRequired": True, "supportsRestore": True},
    {"id": "qt", "name": "Qt 5 / Qt 6", "category": "toolkits", "description": "qt5ct, qt6ct, qtengine, Kvantum e KDE color-schemes", "restartRequired": True, "supportsRestore": True},
    {"id": "kitty", "name": "Kitty", "category": "terminals", "description": "Paleta ANSI 16 cores e remote-control restrito por socket", "restartRequired": False, "supportsRestore": True},
    {"id": "ghostty", "name": "Ghostty", "category": "terminals", "description": "Tema de terminal e broadcast OSC ao vivo", "restartRequired": False, "supportsRestore": True},
    {"id": "hyprland", "name": "Hyprland", "category": "compositors", "description": "Bordas, grupos e realce em tempo real via theme.lua", "restartRequired": False, "supportsRestore": True},
    {"id": "hyprlock", "name": "Hyprlock", "category": "compositors", "description": "Variáveis de cor para tela de bloqueio", "restartRequired": False, "supportsRestore": True},
    {"id": "mango", "name": "MangoWC", "category": "compositors", "description": "Decoradores de abas/grupos em config.conf", "restartRequired": False, "supportsRestore": False},
    {"id": "labwc", "name": "labwc", "category": "compositors", "description": "themerc-override e recarga segura de decorações", "restartRequired": False, "supportsRestore": True},
    {"id": "regreet", "name": "ReGreet", "category": "system", "description": "Wallpaper e CSS compartilhados do greeter (sem reiniciar)", "restartRequired": False, "supportsRestore": False},
    {"id": "btop", "name": "Btop", "category": "terminals", "description": "Gerador de chameleon.theme e seleção no btop.conf", "restartRequired": True, "supportsRestore": True},
    {"id": "fastfetch", "name": "Fastfetch", "category": "terminals", "description": "Cores de logo, títulos e chaves no config.jsonc", "restartRequired": False, "supportsRestore": False},
    {"id": "omarchy", "name": "Omarchy", "category": "system", "description": "colors.toml e qtengine.colors quando gerenciados pelo Lume", "restartRequired": False, "supportsRestore": True},
)
EXTERNAL_ADAPTER_IDS = tuple(item["id"] for item in ADAPTER_CATALOG)
ADAPTER_CATALOG_MAP = {item["id"]: item for item in ADAPTER_CATALOG}
CACHE_DIR = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache"))
DEFAULT_WALLPAPER_PATH = CACHE_DIR / "current_wallpaper"
HYPR_CACHE_DIR = CACHE_DIR / "hypr"
HYPR_THEME_LUA = HYPR_CACHE_DIR / "theme.lua"
HYPRLOCK_COLORS_CONF = HYPR_CACHE_DIR / "hyprlock_colors.conf"
CONFIG_DIR = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
KVANTUM_DIR = CONFIG_DIR / "Kvantum"

def is_hyprland_session() -> bool:
    return (not os.environ.get("LABWC_PID")
            and "hyprland" in os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":"))


def is_mango_session() -> bool:
    desktops = os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":")
    return "mango" in desktops or bool(os.environ.get("MANGO_INSTANCE_SIGNATURE"))

GHOSTTY_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "ghostty" / "config"
GHOSTTY_THEMES_DIR = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "ghostty" / "themes"
KITTY_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "kitty" / "kitty.conf"
KITTY_THEME_FILE = STATE_DIR / "kitty-theme.conf"
KITTY_RUNTIME_DIR = Path(os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}"))
FASTFETCH_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "fastfetch" / "config.jsonc"
MANGO_CONFIG_PATH = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "mango" / "config.conf"
OMARCHY_COLORS_PATH = state_home() / "omarchy" / "current" / "theme" / "colors.toml"
OMARCHY_HEADER_PREFIX = "# Generated by Lume Shell Theme Manager"
GTK_THEMES_DIR = Path.home() / ".themes"
_DEFAULT_GTK_THEMES_DIR = GTK_THEMES_DIR
GTK4_MANAGED_BEGIN = "/* BEGIN Lume Shell libadwaita integration */"
GTK4_MANAGED_END = "/* END Lume Shell libadwaita integration */"
REGREET_SHARE_DIR = Path("/var/lib/lume-greeter")



def get_chameleon_fallback(variant: str = "chameleon"):
    target = variant if variant in ("chameleon", "chameleon-light", "chameleon-oled") else "chameleon"
    source = "#6750a4"
    light = target == "chameleon-light"
    roles = material_tonal_spot_roles(source, is_dark=not light)
    semantics = generate_harmonized_semantics(280.0, 0.9 if light else 1.1)
    return material_chameleon_variant(target, source, roles, "", 0, 0.85, semantics)


def detect_current_wallpaper() -> str | None:
    """
    Detecta o wallpaper ativo no sistema.
    1. Consulta o daemon awww se estiver rodando
    2. Consulta o daemon swww se estiver rodando
    3. Consulta hyprpaper se estiver rodando
    4. Usa ~/.cache/current_wallpaper
    """
    import shutil
    import subprocess

    runtime_dir = os.environ.get("XDG_RUNTIME_DIR", "")
    wayland_display = os.environ.get("WAYLAND_DISPLAY", "")
    wayland_socket_live = bool(
        runtime_dir and wayland_display and (Path(runtime_dir) / wayland_display).exists()
    )

    # 1. awww query
    if wayland_socket_live and shutil.which("awww"):
        try:
            res = subprocess.run(["awww", "query"], capture_output=True, text=True, timeout=1)
            if res.returncode == 0:
                m = re.search(r"currently displaying:\s*image:\s*(.+)$", res.stdout.strip(), re.MULTILINE)
                if m:
                    p = Path(m.group(1).strip())
                    if p.is_file():
                        return str(p)
        except Exception:
            pass

    # 2. swww query
    if wayland_socket_live and shutil.which("swww"):
        try:
            res = subprocess.run(["swww", "query"], capture_output=True, text=True, timeout=1)
            if res.returncode == 0:
                m = re.search(r"image:\s*(.+)$", res.stdout.strip(), re.MULTILINE)
                if m:
                    p = Path(m.group(1).strip())
                    if p.is_file():
                        return str(p)
        except Exception:
            pass

    # 3. hyprpaper
    if is_hyprland_session() and shutil.which("hyprctl"):
        try:
            res = subprocess.run(["hyprctl", "hyprpaper", "listactive"], capture_output=True, text=True, timeout=1)
            if res.returncode == 0:
                m = re.search(r"=\s*(.+)$", res.stdout.strip(), re.MULTILINE)
                if m:
                    p = Path(m.group(1).strip())
                    if p.is_file():
                        return str(p)
        except Exception:
            pass

    # 4. ~/.cache/current_wallpaper
    if DEFAULT_WALLPAPER_PATH.is_file():
        return str(DEFAULT_WALLPAPER_PATH)

    return None


def compute_top_luminance(im) -> float:
    """
    Calcula a luminância perceptual média da faixa superior (15%) do wallpaper,
    onde a barra do Quickshell se posiciona.
    """
    try:
        top_strip = im.crop((0, 0, im.width, max(1, int(im.height * 0.15))))
        thumb = top_strip.resize((60, 60))
        colors = thumb.getcolors(3600) or []
        if not colors:
            return 0.5
        total_lum = sum((0.2126 * r + 0.7152 * g + 0.0722 * b) * count for count, (r, g, b) in colors)
        total_count = sum(count for count, _ in colors)
        return total_lum / (total_count * 255.0)
    except Exception:
        return 0.5


def material_tonal_spot_roles(source_hex: str, is_dark: bool = True) -> dict:
    """Material Color Utilities Tonal Spot, 2021 specification."""
    vendor_dir = str(Path(__file__).with_name("vendor"))
    if vendor_dir not in sys.path:
        sys.path.insert(0, vendor_dir)
    from materialyoucolor.hct import Hct
    from materialyoucolor.scheme.scheme_tonal_spot import SchemeTonalSpot
    from materialyoucolor.dynamiccolor.material_dynamic_colors import MaterialDynamicColors

    scheme = SchemeTonalSpot(Hct.from_int(int("ff" + source_hex[1:], 16)), is_dark, 0.0, spec_version="2021")
    colors = MaterialDynamicColors(spec="2021")
    roles = (
        "background", "surface", "surfaceContainerLowest", "surfaceContainerLow",
        "surfaceContainer", "surfaceContainerHigh", "surfaceContainerHighest",
        "surfaceVariant", "onSurface", "onSurfaceVariant", "outline", "outlineVariant",
        "primary", "onPrimary", "primaryContainer", "onPrimaryContainer",
        "secondary", "secondaryContainer", "onSecondaryContainer", "tertiary",
        "error", "errorContainer", "onErrorContainer",
    )
    return {role: getattr(colors, role).get_hex(scheme)[:7].lower() for role in roles}


def material_chameleon_variant(variant_id, source_hex, roles, wallpaper, wallpaper_mtime,
                               alpha, semantics):
    is_light = variant_id == "chameleon-light"
    is_oled = variant_id == "chameleon-oled"
    names = {"chameleon": "Chameleon", "chameleon-light": "Chameleon Light",
             "chameleon-oled": "Chameleon OLED"}
    colors = {
        "backgroundAlpha": 0.96 if is_oled else (0.94 if is_light else alpha),
        "backgroundOpaque": "#000000" if is_oled else roles["background"],
        "surface": "#000000" if is_oled else roles["surface"],
        "surfaceContainerLowest": "#000000" if is_oled else roles["surfaceContainerLowest"],
        "surfaceContainerLow": "#000000" if is_oled else roles["surfaceContainerLow"],
        "surfaceContainer": roles["surfaceContainer"],
        "surfaceElevated": roles["surfaceContainer"],
        "surfaceHover": roles["surfaceContainerHigh"],
        "surfaceContainerHigh": roles["surfaceContainerHigh"],
        "surfaceContainerHighest": roles["surfaceContainerHighest"],
        "surfaceSelected": roles["primaryContainer"],
        "surfaceVariant": roles["surfaceVariant"],
        "border": roles["outline"],
        "borderSubtle": roles["outlineVariant"],
        "outline": roles["outline"],
        "outlineVariant": roles["outlineVariant"],
        "foreground": roles["onSurface"],
        "offWhite": roles["onSurfaceVariant"],
        "grey": roles["outline"],
        "textMuted": roles["onSurfaceVariant"],
        "textDisabled": roles["outline"],
        "accent": roles["primary"],
        "accentMuted": roles["primaryContainer"],
        "primary": roles["primary"],
        "onPrimary": roles["onPrimary"],
        "primaryContainer": roles["primaryContainer"],
        "onPrimaryContainer": roles["onPrimaryContainer"],
        "secondary": roles["secondary"],
        "secondaryContainer": roles["secondaryContainer"],
        "onSecondaryContainer": roles["onSecondaryContainer"],
        "tertiary": roles["tertiary"],
        "error": roles["error"],
        "errorContainer": roles["errorContainer"],
        "onErrorContainer": roles["onErrorContainer"],
        "onSurface": roles["onSurface"],
        "onSurfaceVariant": roles["onSurfaceVariant"],
        **semantics,
    }
    return {
        "id": variant_id, "name": names[variant_id],
        "category": "light" if is_light else "dark",
        "description": "Material Tonal Spot do papel de parede" + (" com fundo preto" if is_oled else ""),
        "wallpaper": str(wallpaper), "wallpaper_mtime": wallpaper_mtime,
        "sourceColor": source_hex, "accent": roles["primary"], "colors": colors,
    }


def _wallpaper_candidates(path):
    from PIL import Image
    img = Image.open(path).convert("RGB")
    thumb = img.resize((160, 160))
    quantized = thumb.quantize(colors=48, method=Image.Quantize.MEDIANCUT)
    palette_raw = quantized.getpalette()[:48 * 3]
    colors_freq = quantized.getcolors(160 * 160) or []
    ranked = []
    for count, idx in colors_freq:
        rgb = tuple(palette_raw[idx * 3:idx * 3 + 3])
        L, C, h = rgb_to_oklch(*rgb)
        if C >= 0.02 and 0.10 <= L <= 0.90:
            score = C * 3.0 + (1.0 - abs(L - 0.65) * 1.5) + math.log1p(count) * 0.15
            ranked.append((score, L, C, h, count, rgb))
    ranked.sort(key=lambda item: item[0], reverse=True)
    selected = []
    for item in ranked:
        L, C, h = item[1:4]
        rgb = item[5]
        # A perceptual separation threshold prevents near-duplicate swatches.
        if all(math.sqrt((L - other[0]) ** 2 + (C - other[1]) ** 2 +
                         (min(abs(h - other[2]), 360 - abs(h - other[2])) / 180 * 0.25) ** 2) >= 0.12
               for other in selected):
            selected.append((L, C, h, rgb))
            if len(selected) == 5:
                break
    return ["#{:02x}{:02x}{:02x}".format(*item[3]) for item in selected], img


def _wallpaper_identity(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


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
        sem_light = generate_harmonized_semantics(dom_h, 0.9)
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


def resolve_ansi_palette(palette: dict | None) -> dict:
    """Resolve 16-color ANSI and terminal chrome colors from explicit or semantic tokens."""
    info = palette or {}
    c = info.get("colors", {})
    ansi_cfg = info.get("ansi", {})
    bg = c.get("backgroundOpaque", "#1e1e2e")
    fg = c.get("foreground", "#cdd6f4")
    accent = c.get("accent", "#89b4fa")
    surface = c.get("surface", bg)
    surface_hover = c.get("surfaceHover", "#45475a")
    surface_selected = c.get("surfaceSelected", surface_hover)
    grey = c.get("grey", "#585b70")
    off_white = c.get("offWhite", fg)

    red = c.get("red", "#f38ba8")
    green = c.get("green", "#a6e3a1")
    yellow = c.get("yellow", "#f9e2af")
    blue = c.get("blue", "#89b4fa")
    pink = c.get("pink", "#f5c2e7")
    cyan = c.get("cyan", "#94e2d5")

    explicit = ansi_cfg.get("palette") if isinstance(ansi_cfg, dict) else None
    if isinstance(explicit, list) and len(explicit) == 16:
        slots = [str(item) for item in explicit]
    else:
        slots = [
            surface, red, green, yellow, blue, pink, cyan, off_white,
            grey,
            brighten_hex(red, 0.08),
            brighten_hex(green, 0.08),
            brighten_hex(yellow, 0.08),
            brighten_hex(blue, 0.08),
            brighten_hex(pink, 0.08),
            brighten_hex(cyan, 0.08),
            fg,
        ]

    resolved = {
        "palette": slots,
        "background": bg,
        "foreground": fg,
        "cursor": str((ansi_cfg or {}).get("cursor") or accent),
        "cursorText": str((ansi_cfg or {}).get("cursorText") or bg),
        "selectionBackground": str((ansi_cfg or {}).get("selectionBackground") or surface_selected),
        "selectionForeground": str((ansi_cfg or {}).get("selectionForeground") or fg),
    }
    for key in (
        "border",
        "activeTabBackground",
        "activeTabForeground",
        "inactiveTabBackground",
        "inactiveTabForeground",
    ):
        val = (ansi_cfg or {}).get(key) if isinstance(ansi_cfg, dict) else None
        if val:
            resolved[key] = str(val)
    return resolved


def generate_ghostty_theme_file(theme_name: str, palette: dict, themes_dir: Path | None = None) -> Path:
    """
    Gera um arquivo de tema customizado para o Ghostty (~/.config/ghostty/themes/<theme_name>).
    """
    t_dir = themes_dir if themes_dir is not None else GHOSTTY_THEMES_DIR
    t_dir.mkdir(parents=True, exist_ok=True)
    theme_file = t_dir / theme_name

    term = resolve_ansi_palette(palette)
    lines = [f"palette = {index}={value}" for index, value in enumerate(term["palette"])]
    lines.extend([
        f"background = {term['background']}",
        f"foreground = {term['foreground']}",
        f"cursor-color = {term['cursor']}",
        f"cursor-text = {term['cursorText']}",
        f"selection-background = {term['selectionBackground']}",
        f"selection-foreground = {term['selectionForeground']}",
    ])
    content = "\n".join(lines) + "\n"
    temp_file = theme_file.with_suffix(".tmp")
    temp_file.write_text(content, encoding="utf-8")
    temp_file.replace(theme_file)
    return theme_file


def generate_ghostty_chameleon_theme(palette: dict | None = None, themes_dir: Path | None = None) -> Path:
    """
    Gera o arquivo de tema customizado do Ghostty (~/.config/ghostty/themes/chameleon)
    com base nas cores extraídas da paleta Chameleon.
    """
    p = palette or get_chameleon_palette(read_current_theme_id())
    return generate_ghostty_theme_file("chameleon", p, themes_dir=themes_dir)


def _runtime_themes_context() -> tuple[dict[str, dict], list[dict], list[dict]]:
    """Return merged (themes_map, user_families, user_errors) from built-ins + XDG user dir."""
    user_themes, user_families, user_errors = discover_user_themes(
        reserved_official_ids=set(OFFICIAL_THEMES.keys())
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
        if STATE_FILE.is_file():
            data = json.loads(STATE_FILE.read_text(encoding="utf-8"))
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
        reserved_official_ids=set(OFFICIAL_THEMES.keys())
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
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    temp_file = STATE_FILE.with_suffix(".tmp")
    data = {"theme": theme_id}
    temp_file.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    temp_file.replace(STATE_FILE)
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
        temp_file = ADAPTERS_FILE.with_suffix(".tmp")
        temp_file.write_text(json.dumps(state, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        temp_file.replace(ADAPTERS_FILE)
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
        "btop", "qt", "qt5", "qt6", "qtengine", "kvantum",
        "labwc", "mango", "fastfetch", "omarchy", "regreet",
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
    """Establish consent ONLY from prior Lume sync history or managed markers (never mere app presence)."""
    if adapter_id in ("gtk3", "gtk4", "libadwaita"):
        if isinstance(prior_state.get(adapter_id), dict) and prior_state[adapter_id].get("ok"):
            return True
        if isinstance(prior_state.get("gtk"), dict) and prior_state["gtk"].get("ok"):
            return True
    elif isinstance(prior_state.get(adapter_id), dict) and prior_state[adapter_id].get("ok"):
        return True

    cfg_home = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    if adapter_id == "kitty":
        kitty_txt = _read_text_safe(KITTY_CONFIG_PATH)
        return ("# BEGIN Lume Shell theme integration" in kitty_txt
                or "# BEGIN Quickshell theme integration" in kitty_txt)
    if adapter_id == "ghostty":
        ghostty_txt = _read_text_safe(GHOSTTY_CONFIG_PATH)
        return any(
            marker in ghostty_txt
            for marker in ("theme = chameleon", "theme = lume-original")
        )
    if adapter_id == "hyprland":
        return "Generated by" in _read_text_safe(HYPR_THEME_LUA)
    if adapter_id == "hyprlock":
        return bool(_read_text_safe(HYPRLOCK_COLORS_CONF).strip())
    if adapter_id == "labwc":
        txt = _read_text_safe(cfg_home / "labwc" / "themerc-override")
        return "Lume" in txt or "Quickshell" in txt
    if adapter_id == "gtk3":
        ini3 = _read_text_safe(cfg_home / "gtk-3.0" / "settings.ini")
        return "chameleon" in ini3 or "lume-shell-" in ini3
    if adapter_id == "gtk4":
        ini4 = _read_text_safe(cfg_home / "gtk-4.0" / "settings.ini")
        return "chameleon" in ini4 or "lume-shell-" in ini4
    if adapter_id == "libadwaita":
        adw_file = cfg_home / "gtk-4.0" / "lume-libadwaita.css"
        gtk4_css = _read_text_safe(cfg_home / "gtk-4.0" / "gtk.css")
        return adw_file.is_file() or "Quickshell Theme Manager: libadwaita" in gtk4_css
    if adapter_id == "qt":
        kde = _read_text_safe(cfg_home / "kdeglobals")
        qt6 = _read_text_safe(cfg_home / "qt6ct" / "qt6ct.conf")
        qt5 = _read_text_safe(cfg_home / "qt5ct" / "qt5ct.conf")
        kv = _read_text_safe(cfg_home / "Kvantum" / "kvantum.kvconfig")
        qte = _read_text_safe(cfg_home / "qtengine" / "config.json")
        return (
            "ColorScheme=Lume" in kde
            or "Chameleon.colors" in qt6
            or "Chameleon.colors" in qt5
            or "theme=chameleon" in kv
            or "lume.colors" in qte
        )
    if adapter_id == "btop":
        return 'color_theme = "chameleon"' in _read_text_safe(cfg_home / "btop" / "btop.conf")
    if adapter_id == "omarchy":
        return OMARCHY_HEADER_PREFIX in _read_text_safe(OMARCHY_COLORS_PATH)
    return False


def _resolve_adapter_prefs_file(prefs_file: Path | None = None) -> Path:
    if prefs_file is not None:
        return prefs_file
    if ADAPTER_PREFS_FILE != _DEFAULT_ADAPTER_PREFS_FILE:
        return ADAPTER_PREFS_FILE
    if STATE_DIR != _DEFAULT_STATE_DIR:
        return STATE_DIR / "adapter-preferences.json"
    return ADAPTER_PREFS_FILE


def load_adapter_preferences(prefs_file: Path | None = None) -> dict[str, bool]:
    """Read persisted per-adapter opt-in flags (defaulting ALL to False on fresh installs)."""
    target = _resolve_adapter_prefs_file(prefs_file)
    defaults = {aid: False for aid in EXTERNAL_ADAPTER_IDS}
    if target.is_file():
        try:
            raw = json.loads(target.read_text(encoding="utf-8"))
            if isinstance(raw, dict):
                raw_adapters = raw.get("adapters", raw)
                if isinstance(raw_adapters, dict):
                    for aid in EXTERNAL_ADAPTER_IDS:
                        if aid in raw_adapters:
                            defaults[aid] = bool(raw_adapters[aid])
                    if "gtk" in raw_adapters and not any(k in raw_adapters for k in ("gtk3", "gtk4", "libadwaita")):
                        val = bool(raw_adapters["gtk"])
                        defaults["gtk3"] = defaults["gtk4"] = defaults["libadwaita"] = val
                return defaults
        except Exception:
            pass
    prior_state = read_adapter_state()
    for aid in EXTERNAL_ADAPTER_IDS:
        defaults[aid] = _adapter_owned_on_upgrade(aid, prior_state)
    return defaults


def save_adapter_preferences(prefs: dict[str, bool], prefs_file: Path | None = None) -> dict[str, bool]:
    """Atomically persist opt-in adapter preferences."""
    target = _resolve_adapter_prefs_file(prefs_file)
    normalized = {aid: bool(prefs.get(aid, False)) for aid in EXTERNAL_ADAPTER_IDS}
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_suffix(".tmp")
    payload = {"version": 1, "adapters": normalized}
    tmp.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    tmp.replace(target)
    return normalized


def _detect_compositor_info() -> dict:
    desktop = os.environ.get("XDG_CURRENT_DESKTOP", "")
    desktop_parts = [p.strip().lower() for p in desktop.split(":") if p.strip()]
    session_type = os.environ.get("XDG_SESSION_TYPE", "")
    detected = "unknown"
    if os.environ.get("LABWC_PID") or "labwc" in desktop_parts:
        detected = "labwc"
    elif os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") or "hyprland" in desktop_parts:
        detected = "hyprland"
    elif os.environ.get("MANGO_INSTANCE_SIGNATURE") or "mango" in desktop_parts or "mangowc" in desktop_parts:
        detected = "mango"
    elif desktop_parts:
        detected = desktop_parts[0]
    return {
        "detected": detected,
        "sessionType": session_type or "unknown",
        "xdgCurrentDesktop": desktop or None,
    }


def _adapter_destination_and_ownership(adapter_id: str, cfg_home: Path) -> tuple[str, str, bool, str, list[str], list[str]]:
    """Return (destination, ownership, available, detected_summary, missing_deps, conflicts) read-only."""
    missing: list[str] = []
    conflicts: list[str] = []
    if adapter_id == "gtk3":
        ini = cfg_home / "gtk-3.0" / "settings.ini"
        txt = _read_text_safe(ini)
        m = re.search(r"^\s*gtk-theme-name\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        own = "lume-managed" if _is_lume_generated_gtk_theme(val) else ("user" if val else "none")
        avail = (cfg_home / "gtk-3.0").is_dir() or shutil.which("gtk-launch") is not None or (Path.home() / ".themes").is_dir()
        return str(ini), own, bool(avail), val or "unconfigured", missing, conflicts
    if adapter_id == "gtk4":
        ini = cfg_home / "gtk-4.0" / "settings.ini"
        txt = _read_text_safe(ini)
        m = re.search(r"^\s*gtk-theme-name\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        own = "lume-managed" if _is_lume_generated_gtk_theme(val) else ("user" if val else "none")
        return str(ini), own, bool((cfg_home / "gtk-4.0").is_dir() or ini.is_file() or shutil.which("gsettings")), val or "unconfigured", missing, conflicts
    if adapter_id == "libadwaita":
        adw_css = cfg_home / "gtk-4.0" / "lume-libadwaita.css"
        entry = cfg_home / "gtk-4.0" / "gtk.css"
        entry_txt = _read_text_safe(entry)
        has_block = GTK4_MANAGED_BEGIN in entry_txt
        has_user = bool(_strip_gtk4_managed_block(entry_txt))
        own = "mixed" if (has_block and has_user) else ("lume-managed" if (adw_css.is_file() or has_block) else ("user" if entry.is_file() else "none"))
        if not shutil.which("gsettings"):
            missing.append("gsettings")
        return str(adw_css), own, bool(shutil.which("gsettings") or (cfg_home / "gtk-4.0").is_dir()), ("managed @import active" if has_block else "unconfigured"), missing, conflicts
    if adapter_id == "qt":
        env = detect_qt_environment(config_home=cfg_home)
        missing.extend(env.get("missing_plugins", []))
        backends = env.get("backends", [])
        kde_txt = _read_text_safe(cfg_home / "kdeglobals")
        own = "mixed" if ("ColorScheme=Lume" in kde_txt and "[KFileDialog" in kde_txt) else ("lume-managed" if "ColorScheme=Lume" in kde_txt or "qt6ct" in backends or "qt5ct" in backends or "qtengine" in backends else "none")
        return str(cfg_home / "qt6ct" / "qt6ct.conf"), own, bool(backends or shutil.which("qt6ct") or shutil.which("qt5ct")), ", ".join(backends) or "unconfigured", missing, conflicts
    if adapter_id == "kitty":
        txt = _read_text_safe(KITTY_CONFIG_PATH)
        has_block = "# BEGIN Lume Shell theme integration" in txt or "# BEGIN Quickshell theme integration" in txt
        own = "mixed" if (has_block and KITTY_CONFIG_PATH.is_file()) else ("user" if KITTY_CONFIG_PATH.is_file() else "none")
        if not shutil.which("kitty"):
            missing.append("kitty")
        return str(KITTY_CONFIG_PATH), own, KITTY_CONFIG_PATH.is_file(), ("Lume include present" if has_block else ("config exists without Lume include" if KITTY_CONFIG_PATH.is_file() else "missing config")), missing, conflicts
    if adapter_id == "ghostty":
        txt = _read_text_safe(GHOSTTY_CONFIG_PATH)
        m = re.search(r"^\s*theme\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        own = "mixed" if (val and GHOSTTY_CONFIG_PATH.is_file()) else "none"
        if not shutil.which("ghostty"):
            missing.append("ghostty")
        return str(GHOSTTY_CONFIG_PATH), own, GHOSTTY_CONFIG_PATH.is_file(), val or "unconfigured", missing, conflicts
    if adapter_id == "hyprland":
        txt = _read_text_safe(HYPR_THEME_LUA)
        own = "lume-managed" if txt else "none"
        avail = is_hyprland_session() or HYPR_CACHE_DIR.is_dir() or shutil.which("Hyprland") is not None
        return str(HYPR_THEME_LUA), own, bool(avail), ("theme.lua present" if txt else "missing"), missing, conflicts
    if adapter_id == "hyprlock":
        txt = _read_text_safe(HYPRLOCK_COLORS_CONF)
        own = "lume-managed" if txt else "none"
        avail = shutil.which("hyprlock") is not None or HYPRLOCK_COLORS_CONF.is_file() or HYPR_CACHE_DIR.is_dir()
        return str(HYPRLOCK_COLORS_CONF), own, bool(avail), ("hyprlock_colors.conf present" if txt else "missing"), missing, conflicts
    if adapter_id == "mango":
        txt = _read_text_safe(MANGO_CONFIG_PATH)
        own = "mixed" if "group_bar_decorate_focus_bg_color" in txt else ("user" if MANGO_CONFIG_PATH.is_file() else "none")
        return str(MANGO_CONFIG_PATH), own, MANGO_CONFIG_PATH.is_file(), ("decorate keys present" if "group_bar_decorate_focus_bg_color" in txt else "unconfigured"), missing, conflicts
    if adapter_id == "labwc":
        p = cfg_home / "labwc" / "themerc-override"
        txt = _read_text_safe(p)
        own = "lume-managed" if txt else "none"
        avail = (cfg_home / "labwc").is_dir() or shutil.which("labwc") is not None
        return str(p), own, bool(avail), ("themerc-override present" if txt else "missing"), missing, conflicts
    if adapter_id == "regreet":
        writable = REGREET_SHARE_DIR.is_dir() and os.access(REGREET_SHARE_DIR, os.W_OK | os.X_OK)
        has_css = (REGREET_SHARE_DIR / "regreet.css").is_file()
        own = "lume-managed" if has_css else "none"
        if REGREET_SHARE_DIR.is_dir() and not writable:
            conflicts.append("Diretório ReGreet sem permissão de escrita para o usuário atual.")
        return str(REGREET_SHARE_DIR), own, bool(writable), ("provisioned & writable" if writable else "not provisioned / read-only"), missing, conflicts
    if adapter_id == "btop":
        bconf = cfg_home / "btop" / "btop.conf"
        txt = _read_text_safe(bconf)
        m = re.search(r'^\s*color_theme\s*=\s*"?([^"\n]+)"?', txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        own = "mixed" if val == "chameleon" else ("user" if bconf.is_file() else "none")
        if not shutil.which("btop"):
            missing.append("btop")
        return str(bconf), own, bconf.is_file(), val or "unconfigured", missing, conflicts
    if adapter_id == "fastfetch":
        txt = _read_text_safe(FASTFETCH_CONFIG_PATH)
        own = "mixed" if FASTFETCH_CONFIG_PATH.is_file() else "none"
        if not shutil.which("fastfetch"):
            missing.append("fastfetch")
        return str(FASTFETCH_CONFIG_PATH), own, FASTFETCH_CONFIG_PATH.is_file(), ("config.jsonc present" if txt else "missing config"), missing, conflicts
    if adapter_id == "omarchy":
        txt = _read_text_safe(OMARCHY_COLORS_PATH)
        ext = _is_external_omarchy_active(OMARCHY_COLORS_PATH, None)
        own = "user" if ext else ("lume-managed" if txt else "none")
        if ext:
            conflicts.append("Arquivo colors.toml gerenciado por Omarchy externo; Lume preserva sem sobrescrever.")
        avail = (not ext) and OMARCHY_COLORS_PATH.parent.parent.parent.is_dir()
        return str(OMARCHY_COLORS_PATH), own, bool(avail), ("external Omarchy" if ext else ("lume-managed" if txt else "unconfigured")), missing, conflicts
    return "", "none", False, "unknown", missing, conflicts


def inspect_integrations(theme_id: str, theme_dict: dict, prefs: dict[str, bool] | None = None) -> list[dict]:
    """Build unified per-adapter status + diagnostics list cleanly (100% read-only)."""
    cfg_home = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    enabled_map = prefs if prefs is not None else load_adapter_preferences()
    state = read_adapter_state()
    expected_hash = palette_hash(theme_dict)
    items: list[dict] = []

    for meta in ADAPTER_CATALOG:
        aid = meta["id"]
        dest, ownership, available, detected, missing, conflicts = _adapter_destination_and_ownership(
            aid, cfg_home
        )
        enabled = bool(enabled_map.get(aid, False))
        raw = state.get(aid, {}) if isinstance(state.get(aid), dict) else {}
        in_sync = adapter_in_sync(aid, theme_id, theme_dict) if enabled else False
        recorded_status = str(raw.get("status", "")).strip()

        if not enabled:
            status = "disabled"
        elif conflicts:
            status = "conflict"
        elif recorded_status in ("failed", "partial", "dependency_missing", "restart_required", "configured", "reload_requested", "unverified") and raw.get("theme") == theme_id and (not expected_hash or raw.get("hash") == expected_hash):
            status = recorded_status
        elif missing and not available:
            status = "dependency_missing"
        elif not available:
            status = "available_unconfigured" if raw.get("theme") else "unsupported"
        elif in_sync:
            status = "restart_required" if meta["restartRequired"] else "configured"
        elif raw.get("ok") is False and raw.get("theme") == theme_id:
            status = "failed"
        else:
            status = "available_unconfigured"

        warnings = list(raw.get("warnings") or [])
        if missing and not warnings:
            warnings.append("Dependências ausentes: " + ", ".join(missing))
        if conflicts:
            warnings.extend(conflicts)

        actions: list[str] = []
        if enabled and status in ("available_unconfigured", "partial", "failed"):
            actions.append("Execute Retry / Reaplicar para sincronizar o destino.")
        if conflicts:
            actions.append("Verifique o conflito antes de habilitar a escrita automática.")
        if enabled and meta["restartRequired"] and status in ("configured", "restart_required"):
            actions.append("Reabra aplicativos afetados para aplicar as novas cores em execução.")

        items.append({
            "id": aid,
            "name": meta["name"],
            "category": meta["category"],
            "description": meta["description"],
            "enabled": enabled,
            "available": bool(available),
            "inSync": bool(in_sync),
            "status": status,
            "steps": raw.get("steps") or {
                "generate": "skipped" if not enabled else ("success" if in_sync else "pending"),
                "configure": "skipped" if not enabled else ("success" if in_sync else "pending"),
                "verify": "skipped" if not enabled else ("success" if in_sync else "unverified"),
                "reload": "skipped" if not enabled else ("restart_required" if meta["restartRequired"] else "unverified"),
            },
            "warnings": warnings,
            "error": raw.get("error"),
            "destination": dest,
            "ownership": ownership,
            "expectedTheme": theme_id,
            "detectedState": detected,
            "missingDependencies": missing,
            "conflicts": conflicts,
            "restartRequired": bool(meta["restartRequired"]),
            "supportsRestore": bool(meta["supportsRestore"]),
            "recommendedActions": actions,
        })
    return items


def restore_adapter_config(
    adapter_id: str,
    config_home: Path | None = None,
) -> dict:
    """Restore ONLY Lume-owned configuration blocks/entries for one adapter without erasing user files."""
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "adapter": aid, "error": f"Adaptador desconhecido: '{aid}'"}

    cfg_home = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    data_home = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    restored: list[str] = []
    preserved: list[str] = []
    warnings: list[str] = []

    if aid in ("gtk3", "gtk4", "libadwaita"):
        sub_version = "gtk-3.0" if aid == "gtk3" else ("gtk-4.0" if aid == "gtk4" else None)
        if aid == "libadwaita":
            managed_css = cfg_home / "gtk-4.0" / "lume-libadwaita.css"
            entry_css = cfg_home / "gtk-4.0" / "gtk.css"
            if managed_css.is_file():
                managed_css.unlink()
                restored.append(str(managed_css))
            if entry_css.is_file():
                existing = _read_text_safe(entry_css)
                stripped = _strip_gtk4_managed_block(existing)
                if stripped != existing.strip():
                    if stripped:
                        tmp = entry_css.with_suffix(".css.tmp")
                        tmp.write_text(stripped + "\n", encoding="utf-8")
                        tmp.replace(entry_css)
                        preserved.append(str(entry_css))
                    else:
                        entry_css.unlink()
                    restored.append(f"{entry_css} (managed block)")
        if sub_version:
            ini = cfg_home / sub_version / "settings.ini"
            if ini.is_file():
                cfg = configparser.ConfigParser()
                cfg.read(ini, encoding="utf-8")
                if cfg.has_section("Settings"):
                    cur_theme = cfg.get("Settings", "gtk-theme-name", fallback="").strip()
                    if _is_lume_generated_gtk_theme(cur_theme):
                        cfg.remove_option("Settings", "gtk-theme-name")
                        cfg.remove_option("Settings", "gtk-application-prefer-dark-theme")
                        tmp = ini.with_suffix(".tmp")
                        with tmp.open("w", encoding="utf-8") as f:
                            cfg.write(f)
                        tmp.replace(ini)
                        restored.append(str(ini))
                        preserved.append("Preferências de fonte, ícones e demais seções preservadas.")
    elif aid == "kitty":
        start = "# BEGIN Lume Shell theme integration"
        end = "# END Lume Shell theme integration"
        legacy_start = "# BEGIN Quickshell theme integration"
        legacy_end = "# END Quickshell theme integration"
        if KITTY_CONFIG_PATH.is_file():
            content = _read_text_safe(KITTY_CONFIG_PATH)
            pattern = re.compile(
                r"\n*(?:" + re.escape(start) + r".*?" + re.escape(end)
                + r"|" + re.escape(legacy_start) + r".*?" + re.escape(legacy_end) + r")\n*",
                re.DOTALL,
            )
            cleaned = pattern.sub("\n", content).strip()
            if cleaned != content.strip():
                tmp = KITTY_CONFIG_PATH.with_suffix(".tmp")
                tmp.write_text((cleaned + "\n") if cleaned else "", encoding="utf-8")
                tmp.replace(KITTY_CONFIG_PATH)
                restored.append(f"{KITTY_CONFIG_PATH} (managed block)")
                preserved.append(str(KITTY_CONFIG_PATH))
        if KITTY_THEME_FILE.is_file():
            KITTY_THEME_FILE.unlink()
            restored.append(str(KITTY_THEME_FILE))
    elif aid == "ghostty":
        if GHOSTTY_CONFIG_PATH.is_file():
            txt = _read_text_safe(GHOSTTY_CONFIG_PATH)
            cleaned, cnt = re.subn(
                r"^\s*theme\s*=\s*(?:chameleon|lume-original(?:-(?:light|oled))?)\s*\n?",
                "",
                txt,
                flags=re.MULTILINE,
            )
            if cnt:
                tmp = GHOSTTY_CONFIG_PATH.with_suffix(".tmp")
                tmp.write_text(cleaned, encoding="utf-8")
                tmp.replace(GHOSTTY_CONFIG_PATH)
                restored.append(f"{GHOSTTY_CONFIG_PATH} (theme line)")
                preserved.append(str(GHOSTTY_CONFIG_PATH))
            else:
                preserved.append("Tema atual no Ghostty não é gerenciado pelo Lume; mantido intacto.")
        for tname in ("chameleon", "lume-original", "lume-original-light", "lume-original-oled"):
            tf = GHOSTTY_THEMES_DIR / tname
            if tf.is_file():
                tf.unlink()
                restored.append(str(tf))
    elif aid == "hyprland":
        if HYPR_THEME_LUA.is_file() and "Generated by" in _read_text_safe(HYPR_THEME_LUA):
            HYPR_THEME_LUA.unlink()
            restored.append(str(HYPR_THEME_LUA))
    elif aid == "hyprlock":
        if HYPRLOCK_COLORS_CONF.is_file():
            HYPRLOCK_COLORS_CONF.unlink()
            restored.append(str(HYPRLOCK_COLORS_CONF))
    elif aid == "labwc":
        p = cfg_home / "labwc" / "themerc-override"
        txt = _read_text_safe(p)
        if p.is_file() and ("Generated by" in txt or "Lume" in txt or "Quickshell" in txt):
            p.unlink()
            restored.append(str(p))
        elif p.is_file():
            warnings.append("themerc-override foi modificado externamente e não foi removido.")
    elif aid == "btop":
        chameleon_theme = cfg_home / "btop" / "themes" / "chameleon.theme"
        if chameleon_theme.is_file():
            chameleon_theme.unlink()
            restored.append(str(chameleon_theme))
        bconf = cfg_home / "btop" / "btop.conf"
        if bconf.is_file():
            txt = _read_text_safe(bconf)
            cleaned, cnt = re.subn(r'^\s*color_theme\s*=\s*"chameleon"\s*\n?', "", txt, flags=re.MULTILINE)
            if cnt:
                tmp = bconf.with_suffix(".tmp")
                tmp.write_text(cleaned, encoding="utf-8")
                tmp.replace(bconf)
                restored.append(f"{bconf} (color_theme=chameleon)")
                preserved.append(str(bconf))
    elif aid == "qt":
        for ver in ("qt6ct", "qt5ct"):
            ch = cfg_home / ver / "colors" / "Chameleon.colors"
            if ch.is_file():
                ch.unlink()
                restored.append(str(ch))
            conf = cfg_home / ver / f"{ver}.conf"
            if conf.is_file():
                txt = _read_text_safe(conf)
                cleaned = re.sub(rf"^color_scheme_path=.*{ver}/colors/Chameleon\.colors\s*\n?", "", txt, flags=re.MULTILINE)
                if cleaned != txt:
                    tmp = conf.with_suffix(".tmp")
                    tmp.write_text(cleaned, encoding="utf-8")
                    tmp.replace(conf)
                    restored.append(f"{conf} (color_scheme_path)")
        qte_scheme = cfg_home / "qtengine" / "lume.colors"
        if qte_scheme.is_file():
            qte_scheme.unlink()
            restored.append(str(qte_scheme))
        cs_lume = data_home / "color-schemes" / "Lume.colors"
        if cs_lume.is_file():
            cs_lume.unlink()
            restored.append(str(cs_lume))
        kv_conf = cfg_home / "Kvantum" / "kvantum.kvconfig"
        if kv_conf.is_file():
            txt = _read_text_safe(kv_conf)
            cleaned, cnt = re.subn(r"^theme=chameleon\s*\n?", "", txt, flags=re.MULTILINE)
            if cnt:
                tmp = kv_conf.with_suffix(".tmp")
                tmp.write_text(cleaned, encoding="utf-8")
                tmp.replace(kv_conf)
                restored.append(f"{kv_conf} (theme=chameleon)")
        kv_ch = cfg_home / "Kvantum" / "chameleon"
        if kv_ch.is_dir():
            shutil.rmtree(kv_ch, ignore_errors=True)
            restored.append(str(kv_ch))
        preserved.append("Estilos Qt escolhidos pelo usuário (style=/widgetStyle=) preservados.")
    elif aid == "omarchy":
        for path in (OMARCHY_COLORS_PATH, OMARCHY_COLORS_PATH.with_name("qtengine.colors")):
            if path.is_file() and OMARCHY_HEADER_PREFIX in _read_text_safe(path):
                path.unlink()
                restored.append(str(path))
            elif path.is_file():
                warnings.append(f"{path} não possui assinatura do Lume; preservado intacto.")
    else:
        warnings.append(f"'{aid}' não possui restauração automática segura; edite manualmente se desejar.")

    return {
        "ok": True,
        "adapter": aid,
        "restored": restored,
        "preserved": preserved,
        "warnings": warnings,
        "error": None,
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
        record_adapter("fastfetch", False, theme_id, theme_dict)
        return False
    try:
        text = path.read_text(encoding="utf-8")
        logo_start, logo_end = _jsonc_object_span(text, "logo")
        logo_color_start, logo_color_end = _jsonc_object_span(text, "color", logo_start, logo_end)
        text = _set_jsonc_object_values(
            text,
            logo_color_start,
            logo_color_end,
            {"1": logo_primary, "2": logo_secondary},
        )
        display_start, display_end = _jsonc_object_span(text, "display")
        display_color_start, display_color_end = _jsonc_object_span(text, "color", display_start, display_end)
        text = _set_jsonc_object_values(
            text,
            display_color_start,
            display_color_end,
            {"keys": keys_color, "title": title_color},
        )
        temp = path.with_suffix(path.suffix + ".tmp")
        temp.write_text(text, encoding="utf-8")
        temp.replace(path)
        ok = True
    except (OSError, ValueError):
        ok = False
    record_adapter("fastfetch", ok, theme_id, theme_dict)
    return ok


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
        if name in ("qt", "qt5", "qt6", "qtengine", "kvantum"):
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

            def _verify_kvantum() -> bool:
                kv_dir = cfg_home / "Kvantum"
                kv_conf = kv_dir / "kvantum.kvconfig"
                if not kv_conf.is_file():
                    return False
                kv = _read_text_safe(kv_conf)
                if "theme=chameleon" not in kv:
                    return False
                if not accent:
                    return True
                kvcss = _read_text_safe(kv_dir / "chameleon" / "chameleon.kvconfig")
                return accent in kvcss.lower()

            if name == "qt5":
                return _verify_qtct("qt5ct")
            if name == "qt6":
                return _verify_qtct("qt6ct")
            if name == "qtengine":
                return _verify_qtengine()
            if name == "kvantum":
                return _verify_kvantum()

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
            if _verify_kvantum():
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
            "qt": adapter_in_sync("qt", target_id, theme_info),
            "labwc": adapter_in_sync("labwc", target_id, theme_info),
            "mango": adapter_in_sync("mango", target_id, theme_info),
            "fastfetch": adapter_in_sync("fastfetch", target_id, theme_info),
            "omarchy": adapter_in_sync("omarchy", target_id, theme_info),
            "regreet": adapter_in_sync("regreet", target_id, theme_info),
        },
        "adapter_results": adapter_details_snapshot(target_id, theme_info),
        "integrations": inspect_integrations(target_id, theme_info),
    }


def cmd_sync_hyprlock():
    """Gera a paleta do lock no cache convencional, inclusive no primeiro login."""
    current = read_current_theme_id()
    if current.startswith("chameleon"):
        THEMES[current] = get_chameleon_palette(current)
    theme_info = THEMES.get(current, THEMES.get(DEFAULT_THEME))
    if not theme_info:
        return {"ok": False, "error": "Não foi possível carregar o tema atual"}
    ok = sync_hyprlock_theme(palette=theme_info)
    return {
        "ok": ok,
        "error": None if ok else "Falha ao gerar as cores do Hyprlock",
        "current": current,
        "adapter": "hyprlock",
    }


def cmd_sync_regreet():
    """Refresh the shared ReGreet assets without touching the other adapters."""
    current = read_current_theme_id()
    if current.startswith("chameleon"):
        THEMES[current] = get_chameleon_palette(current)
    theme_info = THEMES.get(current, THEMES.get(DEFAULT_THEME))
    if not theme_info:
        return {"ok": False, "error": "Não foi possível carregar o tema atual"}
    ok = sync_regreet_theme(current, theme_info, detect_current_wallpaper())
    return {
        "ok": ok,
        "error": None if ok else "Falha ao atualizar os arquivos compartilhados do ReGreet",
        "current": current,
        "adapter": "regreet",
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
        record_adapter("kitty", False, theme_id)
        return False

    try:
        target.parent.mkdir(parents=True, exist_ok=True)
        content = kitty_theme_contents(active_palette)
        temp_file = target.with_suffix(target.suffix + ".tmp")
        temp_file.write_text(content, encoding="utf-8")
        temp_file.replace(target)

        new_config = _kitty_managed_config(config, target)
        if new_config != config.read_text(encoding="utf-8"):
            temp_config = config.with_suffix(config.suffix + ".tmp")
            temp_config.write_text(new_config, encoding="utf-8")
            temp_config.replace(config)

        sockets = sorted({
            *KITTY_RUNTIME_DIR.glob("lume-shell-kitty-*"),
            *KITTY_RUNTIME_DIR.glob("quickshell-kitty-*"),
        })
        updated_live_windows = False
        if sockets:
            executable = shutil.which("kitten") or shutil.which("kitty")
            if executable:
                results = [subprocess.run(
                    [executable, "@", "--to", f"unix:{socket}", "set-colors",
                     "--all", "--configured", str(target)],
                    capture_output=True, text=True, timeout=3,
                ) for socket in sockets]
                updated_live_windows = all(result.returncode == 0 for result in results)

        # The SIGUSR1 fallback also works in already-open Kitty processes that
        # predate the remote-control socket setting.
        if not updated_live_windows:
            reload_kitty_config()

        record_adapter("kitty", True, theme_id, active_palette)
        return True
    except (OSError, subprocess.SubprocessError, ValueError):
        record_adapter("kitty", False, theme_id)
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
        record_adapter("ghostty", False, theme_id)
        return False

    all_themes, _, _ = _runtime_themes_context()
    active_palette = palette or all_themes.get(theme_id) or (get_chameleon_palette(theme_id) if theme_id.startswith("chameleon") else None)
    ghostty_theme = GHOSTTY_THEME_MAP.get(theme_id)
    if not ghostty_theme and active_palette and active_palette.get("origin") == "user":
        ghostty_theme = f"lume-user-{theme_id}"
    if not ghostty_theme:
        record_adapter("ghostty", False, theme_id)
        return False

    if theme_id.startswith("chameleon"):
        try:
            generate_ghostty_chameleon_theme(palette=palette, themes_dir=themes_dir)
        except Exception:
            pass
    elif (theme_id.startswith("lume-original") or (active_palette and active_palette.get("origin") == "user")) and active_palette:
        try:
            generate_ghostty_theme_file(ghostty_theme, active_palette, themes_dir=themes_dir)
        except Exception:
            pass

    try:
        content = path.read_text(encoding="utf-8")
        if re.search(r"^\s*theme\s*=.*$", content, flags=re.MULTILINE):
            new_content = re.sub(r"^\s*theme\s*=.*$", f"theme = {ghostty_theme}", content, flags=re.MULTILINE, count=1)
        else:
            new_content = content.rstrip() + f"\ntheme = {ghostty_theme}\n"

        temp_file = path.with_suffix(".tmp")
        temp_file.write_text(new_content, encoding="utf-8")
        temp_file.replace(path)

        if active_palette:
            broadcast_osc_palette(active_palette)
        reload_ghostty()
        record_adapter("ghostty", True, theme_id, active_palette)
        return True
    except Exception:
        record_adapter("ghostty", False, theme_id)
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
    if not palette or "colors" not in palette:
        return False
    try:
        target_dir = cache_dir if cache_dir is not None else HYPR_CACHE_DIR
        target_dir.mkdir(parents=True, exist_ok=True)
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
            "-- Generated by Quickshell Theme Manager\n"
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

        tmp = target_file.with_suffix(".tmp")
        tmp.write_text(lua_content, encoding="utf-8")
        tmp.replace(target_file)

        # Se hyprctl estiver presente, atualiza o compositor ao vivo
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
                f'}} }} }} }})'
            )
            try:
                subprocess.run(
                    ["hyprctl", "eval", eval_cmd],
                    capture_output=True,
                    text=True,
                    timeout=1,
                )
            except Exception:
                pass
        record_adapter("hyprland", True, str((palette or {}).get("id", "")), palette)
        return True
    except Exception:
        record_adapter("hyprland", False, str((palette or {}).get("id", "")))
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
        record_adapter("mango", False, tid, palette)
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
        for key, value in values.items():
            pattern = re.compile(r"^[ \t]*" + re.escape(key) + r"[ \t]*=.*$", re.MULTILINE)
            content, count = pattern.subn(f"{key}={value}", content, count=1)
            if count != 1:
                raise ValueError(f"Mango setting not found: {key}")
        temp = path.with_suffix(path.suffix + ".tmp")
        temp.write_text(content, encoding="utf-8")
        temp.replace(path)
        if is_mango_session() and shutil.which("mmsg"):
            try:
                subprocess.run(
                    ["mmsg", "dispatch", "reload_config"],
                    capture_output=True, text=True, timeout=3,
                )
            except Exception:
                pass
        record_adapter("mango", True, tid, palette)
        return True
    except (OSError, ValueError):
        record_adapter("mango", False, tid, palette)
        return False


def sync_hyprlock_theme(palette: dict | None = None, cache_dir: Path | None = None) -> bool:
    """
    Gera ~/.cache/hypr/hyprlock_colors.conf com variáveis de cor para o hyprlock.
    """
    if not palette or "colors" not in palette:
        return False
    try:
        target_dir = cache_dir if cache_dir is not None else HYPRLOCK_COLORS_CONF.parent
        target_dir.mkdir(parents=True, exist_ok=True)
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
            "# Generated by Quickshell Theme Manager\n"
            f"$accent = {to_hyprlang_rgba(accent, 0.60)}\n"
            f"$surface = {to_hyprlang_rgba(surface, 0.90)}\n"
            f"$lockSurface = {to_hyprlang_rgba(lock_surface, 0.68)}\n"
            f"$lockBorder = {to_hyprlang_rgba(lock_border, 0.22 if is_light else 0.12)}\n"
            f"$font = {to_hyprlang_rgb(foreground)}\n"
            f"$fontAlpha = {to_hyprlang_rgba(foreground, 0.80)}\n"
            f"$check = {to_hyprlang_rgba(green, 1.00)}\n"
            f"$fail = {to_hyprlang_rgba(red, 1.00)}\n"
        )

        tmp = target_file.with_suffix(".tmp")
        tmp.write_text(conf_content, encoding="utf-8")
        tmp.replace(target_file)
        record_adapter("hyprlock", True, str((palette or {}).get("id", "")), palette)
        return True
    except Exception:
        record_adapter("hyprlock", False, str((palette or {}).get("id", "")))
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


def sync_labwc_theme(palette: dict | None = None, config_home: Path | None = None) -> bool:
    """
    Gera ~/.config/labwc/themerc-override a partir da paleta e recarrega
    o labwc ao vivo quando estiver na sessão labwc (LABWC_PID).
    """
    tid = str((palette or {}).get("id", ""))
    if not palette or "colors" not in palette:
        record_adapter("labwc", False, tid)
        return False
    try:
        base = config_home if config_home is not None else Path(
            os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
        target_dir = base / "labwc"
        target_dir.mkdir(parents=True, exist_ok=True)
        target_file = target_dir / "themerc-override"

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

        tmp = target_file.with_suffix(".tmp")
        tmp.write_text(override_content, encoding="utf-8")
        tmp.replace(target_file)
        # Melhor esforço: falha no reload ao vivo não invalida a escrita.
        try:
            reconfigure_labwc()
        except Exception:
            pass
        record_adapter("labwc", True, tid, palette)
        return True
    except Exception:
        record_adapter("labwc", False, tid)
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
    if legacy.exists():
        return legacy
    xdg_data = os.environ.get("XDG_DATA_HOME")
    if xdg_data:
        return Path(xdg_data) / "themes"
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


def _write_gtk_version_settings_ini(version: str, gtk_theme: str, dark: bool,
                                    config_home: Path | None = None) -> bool:
    base = config_home if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    ini = base / version / "settings.ini"
    try:
        ini.parent.mkdir(parents=True, exist_ok=True)
        cfg = configparser.ConfigParser()
        if ini.is_file():
            cfg.read(ini, encoding="utf-8")
        if not cfg.has_section("Settings"):
            cfg.add_section("Settings")
        cfg.set("Settings", "gtk-theme-name", gtk_theme)
        cfg.set("Settings", "gtk-application-prefer-dark-theme", "1" if dark else "0")
        tmp = ini.with_suffix(".tmp")
        with tmp.open("w", encoding="utf-8") as f:
            cfg.write(f)
        tmp.replace(ini)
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


def _chameleon_derived(c: dict) -> dict:
    bg = c.get("backgroundOpaque", "#1e1e2e")
    surf = c.get("surface", "#313244")
    hover = c.get("surfaceHover", "#45475a")
    fg = c.get("foreground", "#cdd6f4")
    dim = c.get("offWhite", "#bac2de")
    grey = c.get("grey", "#585b70")
    acc = c.get("accent", "#89b4fa")
    red = c.get("red", "#f38ba8")
    green = c.get("green", "#a6e3a1")
    yellow = c.get("yellow", "#f9e2af")
    blue = c.get("blue", "#89b4fa")
    pink = c.get("pink", "#f5c2e7")
    cyan = c.get("cyan", "#94e2d5")
    orange = c.get("orange", "#fab387")
    return {
        "bg": bg, "mantle": darken_hex(bg, 0.035), "crust": darken_hex(bg, 0.07),
        "surface": surf, "surface_hover": hover,
        "surface_bright": brighten_hex(hover, 0.06),
        "fg": fg, "dim": dim, "grey": grey,
        "grey_light": brighten_hex(grey, 0.12),
        "acc": acc, "red": red, "green": green, "yellow": yellow,
        "blue": blue, "pink": pink, "cyan": cyan, "orange": orange,
        "red_dark": darken_hex(red, 0.08), "green_dark": darken_hex(green, 0.08),
        "yellow_dark": darken_hex(yellow, 0.08),
        "blue_light": brighten_hex(blue, 0.08),
    }


def _chameleon_for_template_hex(hx: str, d: dict) -> str | None:
    """Map a Catppuccin Mocha hex to the chameleon equivalent by role,
    falling back to nearest-hue semantic for one-off shades."""
    h = hx.lower()
    explicit = {
        "#1e1e2e": d["bg"], "#181825": d["mantle"], "#11111b": d["crust"],
        "#14141f": d["mantle"], "#0b0b12": d["crust"], "#0a0a0f": d["crust"],
        "#060609": "#000000",
        "#313244": d["surface"], "#393947": d["surface_hover"],
        "#45475a": d["surface_hover"], "#585b70": d["surface_bright"],
        "#282938": d["surface"], "#242434": d["surface"],
        "#292936": d["surface"], "#333342": d["surface_hover"],
        "#34343f": d["surface_hover"], "#35353d": d["surface_hover"],
        "#3d3e4c": d["surface_hover"], "#3e3e5f": d["surface_hover"],
        "#444556": d["surface_hover"], "#4d4d54": d["surface_hover"],
        "#5d5d6a": d["grey"],
        "#cdd6f4": d["fg"], "#eff1f5": d["fg"],
        "#bac2de": d["dim"], "#a6adc8": d["dim"], "#b0b2b9": d["grey"],
        "#9399b2": d["grey_light"], "#7f849c": d["grey"],
        "#6c7086": d["grey"], "#8c7189": d["grey"],
        "#9f9792": d["grey"], "#7b736e": d["grey"], "#605955": d["grey"],
        "#574f4a": d["grey"], "#474341": d["grey"], "#463e39": d["grey"],
        "#403c3a": d["grey"], "#393634": d["grey"], "#342c27": d["grey"],
        "#33302f": d["grey"], "#2b2928": d["grey"],
        "#f5c2e7": d["acc"], "#cba6f7": d["acc"],
        "#f38ba8": d["red"], "#ed547e": d["red_dark"],
        "#fab387": d["orange"], "#f9e2af": d["yellow"],
        "#f5cd76": d["yellow_dark"], "#a6e3a1": d["green"],
        "#79d572": d["green_dark"], "#94e2d5": d["cyan"],
        "#89dceb": d["cyan"], "#89b4fa": d["blue"],
        "#74c7ec": d["blue"], "#b4befe": d["blue_light"],
    }
    if h in explicit:
        return explicit[h]
    try:
        r, g, b = hex_to_rgb(h)
        hh, _, ss = colorsys.rgb_to_hsv(r / 255.0, g / 255.0, b / 255.0)
        if ss < 0.15:
            return None
        deg = hh * 360.0
        if deg < 15 or deg >= 345:
            return d["red"]
        if deg < 45:
            return d["orange"]
        if deg < 70:
            return d["yellow"]
        if deg < 160:
            return d["green"]
        if deg < 195:
            return d["cyan"]
        if deg < 250:
            return d["blue"]
        return d["pink"]
    except Exception:
        return None


def _recolor_css_template(css: str, d: dict) -> str:
    def sub_hex(m):
        mapped = _chameleon_for_template_hex(m.group(0), d)
        return mapped if mapped else m.group(0)

    css = re.sub(r"#[0-9a-fA-F]{6}\b", sub_hex, css)

    rgb_map = {
        (239, 241, 245): hex_to_rgb(d["fg"]),
        (17, 17, 27): hex_to_rgb(d["crust"]),
        (30, 30, 46): hex_to_rgb(d["bg"]),
        (49, 50, 68): hex_to_rgb(d["surface"]),
        (11, 11, 18): hex_to_rgb(d["crust"]),
        (245, 194, 231): hex_to_rgb(d["acc"]),
        (243, 139, 168): hex_to_rgb(d["red"]),
    }

    def sub_rgba(m):
        key = (int(m.group(1)), int(m.group(2)), int(m.group(3)))
        alpha = m.group(4).strip()
        if key in rgb_map:
            r, g, b = rgb_map[key]
            return f"rgba({r}, {g}, {b}, {alpha})"
        return m.group(0)

    return re.sub(r"rgba\((\d+),\s*(\d+),\s*(\d+),([^)]*)\)", sub_rgba, css)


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


def _recolor_svg_text(text: str, d: dict) -> str:
    def sub(m):
        mapped = _chameleon_for_template_hex(m.group(0), d)
        return mapped if mapped else m.group(0)

    return re.sub(r"#[0-9a-fA-F]{6}\b", sub, text)


def generate_gtk_chameleon_theme(palette: dict | None = None,
                                 themes_dir: Path | None = None,
                                 name: str = "chameleon",
                                 template_dir: Path | None = None) -> Path:
    """Generate a GTK 3+4 theme deterministically from Lume's template or an explicit input."""
    p = palette or get_chameleon_palette(read_current_theme_id())
    c = p.get("colors", {})
    t_dir = _resolve_gtk_themes_dir(themes_dir)
    theme_dir = t_dir / name
    template = _find_gtk_template(template_dir)
    if template is not None and (
        _is_lume_generated_gtk_theme(template.name)
        or (template.resolve() == theme_dir.resolve() if theme_dir.exists() else False)
    ):
        template = None

    for version in ("gtk-3.0", "gtk-4.0"):
        vdir = theme_dir / version
        vdir.mkdir(parents=True, exist_ok=True)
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
                if adst.is_dir():
                    shutil.rmtree(adst, ignore_errors=True)
                try:
                    adst.mkdir(parents=True, exist_ok=True)
                    for svg in sorted(asrc.glob("*.svg")):
                        try:
                            adst.joinpath(svg.name).write_text(
                                _recolor_svg_text(
                                    svg.read_text(encoding="utf-8"),
                                    _chameleon_derived(c)),
                                encoding="utf-8")
                        except OSError:
                            pass
                except OSError:
                    pass
        else:
            css = _chameleon_gtk_css(c)
        for css_filename in ("gtk.css", "gtk-dark.css"):
            tmp = vdir / (css_filename + ".tmp")
            tmp.write_text(css, encoding="utf-8")
            tmp.replace(vdir / css_filename)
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
    tmp = theme_dir / "index.theme.tmp"
    tmp.write_text(index, encoding="utf-8")
    tmp.replace(theme_dir / "index.theme")
    return theme_dir


def _relative_luminance(hex_str: str) -> float:
    r, g, b = hex_to_rgb(hex_str)
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0


def _accent_color_name(hex_str: str) -> str:
    """Closest org.gnome.desktop.interface accent-color for a hex accent."""
    try:
        r, g, b = hex_to_rgb(hex_str)
        h, _, s = colorsys.rgb_to_hsv(r / 255.0, g / 255.0, b / 255.0)
        if s < 0.18:
            return "slate"
        deg = h * 360.0
        if deg < 15 or deg >= 340:
            return "red"
        if deg < 45:
            return "orange"
        if deg < 70:
            return "yellow"
        if deg < 160:
            return "green"
        if deg < 190:
            return "teal"
        if deg < 250:
            return "blue"
        if deg < 290:
            return "purple"
        return "pink"
    except Exception:
        return "blue"


def _readable_contrast_on(hex_str: str) -> str:
    return "#1e1e2e" if _relative_luminance(hex_str) > 0.55 else "#ffffff"


def libadwaita_recolor_css(theme_dict: dict | None) -> str:
    """Dedicated libadwaita CSS palette file contents without clobbering user gtk.css."""
    c = (theme_dict or {}).get("colors", {})
    bg = c.get("backgroundOpaque", "#1e1e2e")
    fg = c.get("foreground", "#cdd6f4")
    surf = c.get("surface", "#313244")
    hover = c.get("surfaceHover", "#45475a")
    mantle = darken_hex(bg, 0.035)
    # Large flat libadwaita areas desaturated toward neutral (bar-like);
    # accent and semantic colors keep full saturation.
    surf_n = desaturate_hex(surf)
    hover_n = desaturate_hex(hover)
    mantle_n = desaturate_hex(mantle)
    dim = c.get("offWhite", "#bac2de")
    acc = c.get("accent", "#89b4fa")
    red = c.get("red", "#f38ba8")
    green = c.get("green", "#a6e3a1")
    yellow = c.get("yellow", "#f9e2af")
    acc_fg = _readable_contrast_on(acc)
    err_fg = _readable_contrast_on(red)
    suc_fg = _readable_contrast_on(green)
    wrn_fg = _readable_contrast_on(yellow)
    return f"""/* Generated by Lume Shell Theme Manager: libadwaita recoloring. */
@define-color window_bg_color {bg};
@define-color window_fg_color {fg};
@define-color view_bg_color {surf_n};
@define-color view_fg_color {fg};
@define-color headerbar_bg_color {mantle_n};
@define-color headerbar_fg_color {fg};
@define-color headerbar_border_color {hover_n};
@define-color headerbar_backdrop_color {bg};
@define-color card_bg_color {surf_n};
@define-color card_fg_color {fg};
@define-color dialog_bg_color {surf_n};
@define-color dialog_fg_color {fg};
@define-color popover_bg_color {surf_n};
@define-color popover_fg_color {fg};
@define-color thumbnail_bg_color {hover_n};
@define-color thumbnail_fg_color {dim};
@define-color accent_bg_color {acc};
@define-color accent_fg_color {acc_fg};
@define-color accent_color {acc};
@define-color destructive_bg_color {red};
@define-color destructive_fg_color {err_fg};
@define-color destructive_color {red};
@define-color success_bg_color {green};
@define-color success_fg_color {suc_fg};
@define-color success_color {green};
@define-color warning_bg_color {yellow};
@define-color warning_fg_color {wrn_fg};
@define-color warning_color {yellow};
@define-color error_bg_color {red};
@define-color error_fg_color {err_fg};
@define-color error_color {red};
"""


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
    try:
        gtk4_dir.mkdir(parents=True, exist_ok=True)
        tmp_managed = managed_css.with_suffix(".css.tmp")
        tmp_managed.write_text(libadwaita_recolor_css(theme_dict), encoding="utf-8")
        tmp_managed.replace(managed_css)

        existing = _read_text_safe(entry_css)
        if existing and "Generated by Quickshell Theme Manager: libadwaita recoloring." in existing:
            # Migrate old wholesale Quickshell libadwaita file into the clean managed block
            # while keeping any trailing user overrides if added.
            existing = re.sub(
                r"/\* Generated by Quickshell Theme Manager: libadwaita recoloring\. \*/(?:\s*@define-color\s+\S+\s+[^;]+;\s*)*",
                "",
                existing,
                count=1,
            )

        remainder = _strip_gtk4_managed_block(existing)
        new_entry = (remainder + "\n\n" + managed_block + "\n") if remainder else (managed_block + "\n")
        if new_entry != existing:
            tmp_entry = entry_css.with_suffix(".css.tmp")
            tmp_entry.write_text(new_entry, encoding="utf-8")
            tmp_entry.replace(entry_css)
        return True
    except Exception:
        return False


def restore_gtk_managed_config(config_home: Path | None = None) -> dict:
    """Safely remove Lume-owned GTK4 import blocks and Lume-owned INI entries only."""
    base = config_home if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    removed_managed_css = False
    cleaned_gtk4_entry = False
    restored_ini: list[str] = []

    managed_css = base / "gtk-4.0" / "lume-libadwaita.css"
    entry_css = base / "gtk-4.0" / "gtk.css"
    try:
        if managed_css.is_file():
            managed_css.unlink()
            removed_managed_css = True
        if entry_css.is_file():
            existing = _read_text_safe(entry_css)
            stripped = _strip_gtk4_managed_block(existing)
            if stripped != existing.strip():
                if stripped:
                    tmp = entry_css.with_suffix(".css.tmp")
                    tmp.write_text(stripped + "\n", encoding="utf-8")
                    tmp.replace(entry_css)
                else:
                    entry_css.unlink()
                cleaned_gtk4_entry = True
    except Exception:
        pass

    for version in ("gtk-3.0", "gtk-4.0"):
        ini = base / version / "settings.ini"
        if not ini.is_file():
            continue
        try:
            cfg = configparser.ConfigParser()
            cfg.read(ini, encoding="utf-8")
            if cfg.has_section("Settings"):
                cur_theme = cfg.get("Settings", "gtk-theme-name", fallback="").strip()
                if _is_lume_generated_gtk_theme(cur_theme):
                    cfg.remove_option("Settings", "gtk-theme-name")
                    cfg.remove_option("Settings", "gtk-application-prefer-dark-theme")
                    tmp = ini.with_suffix(".tmp")
                    with tmp.open("w", encoding="utf-8") as f:
                        cfg.write(f)
                    tmp.replace(ini)
                    restored_ini.append(version)
        except Exception:
            pass

    return {
        "ok": True,
        "removed_libadwaita_css": removed_managed_css,
        "cleaned_gtk4_import": cleaned_gtk4_entry,
        "restored_ini": restored_ini,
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
    base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    tdir = base / "btop" / "themes"
    try:
        tdir.mkdir(parents=True, exist_ok=True)
        grad = ("green", green, "yellow", yellow, "red", red)
        lines = [
            "# Generated by Quickshell Theme Manager: chameleon palette.",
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
        theme_file = tdir / "chameleon.theme"
        tmp = theme_file.with_suffix(".tmp")
        tmp.write_text("\n".join(lines) + "\n", encoding="utf-8")
        tmp.replace(theme_file)
        return theme_file
    except Exception:
        return None


def _set_btop_theme(theme_name: str, config_home: Path | None = None) -> bool:
    base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    conf = base / "btop" / "btop.conf"
    try:
        if not conf.is_file():
            return False
        text = conf.read_text(encoding="utf-8")
        if re.search(r'^\s*color_theme\s*=', text, flags=re.MULTILINE):
            text = re.sub(r'^\s*color_theme\s*=.*$',
                          f'color_theme = "{theme_name}"',
                          text, flags=re.MULTILINE, count=1)
        else:
            text = text.rstrip() + f'\ncolor_theme = "{theme_name}"\n'
        tmp = conf.with_suffix(".tmp")
        tmp.write_text(text, encoding="utf-8")
        tmp.replace(conf)
        return True
    except Exception:
        return False


def _is_lume_generated_kvantum_theme(name: str) -> bool:
    clean = str(name or "").strip().lower()
    return clean in ("chameleon", "lume-shell") or clean.startswith("lume-shell-")


def _qt_plugin_dirs() -> tuple[list[Path], list[Path]]:
    """Return existing system Qt6 and Qt5 plugin root directories."""
    qt6_dirs = [p for p in (Path("/usr/lib/qt6/plugins"), Path("/usr/lib64/qt6/plugins")) if p.is_dir()]
    qt5_dirs = [p for p in (Path("/usr/lib/qt/plugins"), Path("/usr/lib/qt5/plugins"), Path("/usr/lib64/qt5/plugins")) if p.is_dir()]
    return qt6_dirs, qt5_dirs


def _read_systemd_user_qt_env() -> dict[str, str]:
    env_vars = {}
    if not shutil.which("systemctl"):
        return env_vars
    try:
        res = subprocess.run(
            ["systemctl", "--user", "show-environment"],
            capture_output=True, text=True, timeout=1,
        )
        if res.returncode == 0:
            for line in res.stdout.splitlines():
                if "=" in line:
                    k, v = line.split("=", 1)
                    if k in ("QT_QPA_PLATFORMTHEME", "QT_STYLE_OVERRIDE", "XDG_CURRENT_DESKTOP"):
                        env_vars[k] = v
    except Exception:
        pass
    return env_vars


def _read_ini_appearance_value(conf_path: Path, key: str) -> str:
    text = _read_text_safe(conf_path)
    m = re.search(rf"^\s*{re.escape(key)}\s*=\s*(.+?)\s*$", text, flags=re.MULTILINE)
    return m.group(1).strip() if m else ""


def detect_qt_environment(config_home: Path | None = None) -> dict:
    """Inspect active Qt5/Qt6 backends, process/systemd env vars, and plugin availability."""
    base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    shell_env = {
        k: os.environ.get(k, "")
        for k in ("QT_QPA_PLATFORMTHEME", "QT_STYLE_OVERRIDE", "XDG_CURRENT_DESKTOP")
        if os.environ.get(k)
    }
    systemd_env = _read_systemd_user_qt_env()
    qt6_conf = base / "qt6ct" / "qt6ct.conf"
    qt5_conf = base / "qt5ct" / "qt5ct.conf"
    qtengine_conf = base / "qtengine" / "config.json"
    kv_conf = base / "Kvantum" / "kvantum.kvconfig"
    kde_conf = base / "kdeglobals"

    backends: list[str] = []
    if qtengine_conf.is_file():
        backends.append("qtengine")
    if qt6_conf.is_file():
        backends.append("qt6ct")
    if qt5_conf.is_file():
        backends.append("qt5ct")
    if kv_conf.is_file() or (base / "Kvantum").is_dir():
        backends.append("kvantum")
    if kde_conf.is_file():
        backends.append("kdeglobals")

    qt6_dirs, qt5_dirs = _qt_plugin_dirs()
    missing_plugins: list[str] = []
    platform_theme = shell_env.get("QT_QPA_PLATFORMTHEME") or systemd_env.get("QT_QPA_PLATFORMTHEME", "")
    if platform_theme:
        lower_pt = platform_theme.lower()
        if "qt6ct" in lower_pt and qt6_dirs:
            if not any((d / "platformthemes" / "libqt6ct.so").is_file() for d in qt6_dirs):
                missing_plugins.append("qt6ct-platformtheme")
        if "qt5ct" in lower_pt and qt5_dirs:
            if not any((d / "platformthemes" / "libqt5ct.so").is_file() for d in qt5_dirs):
                missing_plugins.append("qt5ct-platformtheme")

    for ver_name, conf_file, roots in (("qt6ct", qt6_conf, qt6_dirs), ("qt5ct", qt5_conf, qt5_dirs)):
        style = _read_ini_appearance_value(conf_file, "style").lower()
        if style == "kvantum" and roots:
            if not any((d / "styles" / "libkvantum.so").is_file() for d in roots):
                missing_plugins.append(f"{ver_name}:kvantum")
        elif style == "breeze" and roots:
            has_breeze = any((d / "styles" / name).is_file() for d in roots for name in ("breeze6.so", "breeze5.so", "breeze.so"))
            if not has_breeze:
                missing_plugins.append(f"{ver_name}:breeze")

    return {
        "shell_env": shell_env,
        "systemd_env": systemd_env,
        "backends": backends,
        "qt6_style": _read_ini_appearance_value(qt6_conf, "style"),
        "qt5_style": _read_ini_appearance_value(qt5_conf, "style"),
        "missing_plugins": missing_plugins,
    }


def _find_kvantum_template(
    kvantum_dir: Path | None = None,
    explicit_template: Path | None = None,
) -> Path | None:
    """Find an immutable external Kvantum template, excluding Lume-generated themes."""
    if explicit_template is not None:
        cand = Path(explicit_template)
        if cand.is_dir() and not _is_lume_generated_kvantum_theme(cand.name) and next(cand.glob("*.kvconfig"), None):
            return cand
        return None
    base = kvantum_dir if kvantum_dir is not None else KVANTUM_DIR
    if not base.is_dir():
        return None
    try:
        for p in sorted(base.iterdir()):
            if (
                p.is_dir()
                and not _is_lume_generated_kvantum_theme(p.name)
                and next(p.glob("*.kvconfig"), None)
            ):
                return p
    except OSError:
        return None
    return None


def _recolor_kvconfig_text(text: str, d: dict) -> str:
    def sub8(m):
        mapped = _chameleon_for_template_hex("#" + m.group(1), d)
        return (mapped + m.group(2)) if mapped else m.group(0)

    text = re.sub(r"#([0-9a-fA-F]{6})([0-9a-fA-F]{2})\b", sub8, text)

    def sub6(m):
        mapped = _chameleon_for_template_hex(m.group(0), d)
        return mapped if mapped else m.group(0)

    return re.sub(r"#[0-9a-fA-F]{6}\b", sub6, text)


def _triplet(hex_str: str) -> str:
    r, g, b = hex_to_rgb(hex_str)
    return f"{r}, {g}, {b}"


def _readable_on(hex_str: str) -> str:
    return "#1e1e2e" if _relative_luminance(hex_str) > 0.55 else "#ffffff"


def build_breeze_colors(theme_dict: dict | None) -> str:
    """qt6ct color scheme built from Breeze role structure with
    chameleon hues (replaces template recoloring)."""
    c = (theme_dict or {}).get("colors", {})
    bg = c.get("backgroundOpaque", "#1e1e2e")
    surf = c.get("surface", "#313244")
    hover = c.get("surfaceHover", "#45475a")
    mantle = darken_hex(bg, 0.035)
    fg = c.get("foreground", "#cdd6f4")
    dim = c.get("offWhite", "#bac2de")
    grey = c.get("grey", "#585b70")
    acc = c.get("accent", "#89b4fa")
    red = c.get("red", "#f38ba8")
    green = c.get("green", "#a6e3a1")
    yellow = c.get("yellow", "#f9e2af")
    blue = c.get("blue", "#89b4fa")
    pink = c.get("pink", "#f5c2e7")
    acc_fg = _readable_on(acc)

    # Mesma lição do libadwaita: grandes áreas planas dessaturadas.
    surf_n = desaturate_hex(surf)
    hover_n = desaturate_hex(hover)
    mantle_n = desaturate_hex(mantle)

    def section(bg_, alt, fg_, dim_, link, neg, neu, pos, dec_f, dec_h):
        return {
            "BackgroundAlternate": _triplet(alt),
            "BackgroundNormal": _triplet(bg_),
            "DecorationFocus": _triplet(dec_f),
            "DecorationHover": _triplet(dec_h),
            "ForegroundActive": _triplet(fg_),
            "ForegroundInactive": _triplet(dim_),
            "ForegroundLink": _triplet(link),
            "ForegroundNegative": _triplet(neg),
            "ForegroundNeutral": _triplet(neu),
            "ForegroundNormal": _triplet(fg_),
            "ForegroundPositive": _triplet(pos),
            "ForegroundVisited": _triplet(pink),
        }

    sections = {
        "Colors:Window": section(bg, surf, fg, dim, blue, red, yellow, green, acc, hover),
        "Colors:View": section(surf_n, hover_n, fg, dim, blue, red, yellow, green, acc, hover),
        "Colors:Button": section(surf_n, hover_n, fg, dim, blue, red, yellow, green, acc, hover),
        "Colors:Selection": section(acc, acc, acc_fg, acc_fg, acc_fg, acc_fg,
                                    acc_fg, acc_fg, acc, hover),
        "Colors:Tooltip": section(hover_n, hover_n, fg, dim, blue, red, yellow, green, acc, hover),
        "Colors:Complementary": section(hover_n, surf_n, fg, dim, blue, red, yellow, green, acc, hover),
        "Colors:Header": section(mantle_n, mantle_n, fg, dim, blue, red, yellow, green, acc, hover),
    }
    out = ["# Generated by Quickshell Theme Manager: breeze roles, chameleon hues.", ""]
    for name, keys in sections.items():
        out.append(f"[{name}]")
        for k, v in keys.items():
            out.append(f"{k}={v}")
        out.append("")
    return "\n".join(out)


def _recolor_rgb_triplets(text: str, d: dict) -> str:
    def sub(m):
        hx = "#{:02x}{:02x}{:02x}".format(
            int(m.group(1)), int(m.group(2)), int(m.group(3)))
        mapped = _chameleon_for_template_hex(hx, d)
        if not mapped:
            return m.group(0)
        r, g, b = hex_to_rgb(mapped)
        return f"{r}, {g}, {b}"

    return re.sub(r"(\d{1,3}), (\d{1,3}), (\d{1,3})", sub, text)


def _flatten_kvantum_tabs(css: str) -> str:
    """Flat tab style (text + indicator) instead of the inherited
    raised button frame, closer to the bar pill language."""

    def section(name: str, body: str) -> str:
        lines = [l for l in body.splitlines() if not l.startswith("frame=")]
        return f"[{name}]\n" + "\n".join(lines) + "\nframe=false\n"

    def sub_tab(m):
        return section("Tab", m.group(1))

    return re.sub(r"\[Tab\]\n((?:[^\[]*\n)*?)(?=\[|\Z)", sub_tab, css, count=1)


def _build_qt_scheme_text(palette: dict, tid: str = "") -> str:
    """Build a complete Qt/KDE color scheme deterministically without personal system files."""
    base_colors = build_breeze_colors(palette)
    qtengine_full = build_qtengine_colors(palette, tid)
    if qtengine_full:
        extras = []
        keep = False
        for line in qtengine_full.splitlines(keepends=True):
            if line.startswith("[ColorEffects:") or line.startswith("[General]") or line.startswith("[KDE]"):
                keep = True
            elif line.startswith("["):
                keep = False
            if keep:
                extras.append(line)
        if extras:
            return base_colors + "\n" + "".join(extras)
    return base_colors


def _sync_qtct_conf(conf_path: Path, colors_file: Path, scheme_text: str) -> bool:
    """Write qt5ct/qt6ct palette file and select it without overwriting the user's style=."""
    if not conf_path.is_file():
        return False
    try:
        colors_dir = colors_file.parent
        colors_dir.mkdir(parents=True, exist_ok=True)
        tmp = colors_file.with_suffix(".tmp")
        tmp.write_text(scheme_text, encoding="utf-8")
        tmp.replace(colors_file)

        text = conf_path.read_text(encoding="utf-8")
        if re.search(r"^color_scheme_path=", text, flags=re.MULTILINE):
            text = re.sub(
                r"^color_scheme_path=.*$",
                f"color_scheme_path={colors_file}",
                text, flags=re.MULTILINE, count=1,
            )
        else:
            text = text.rstrip() + f"\ncolor_scheme_path={colors_file}\n"
        if re.search(r"^custom_palette=", text, flags=re.MULTILINE):
            text = re.sub(r"^custom_palette=.*$", "custom_palette=true", text, flags=re.MULTILINE, count=1)
        else:
            text = text.rstrip() + "\ncustom_palette=true\n"
        tmp_conf = conf_path.with_suffix(".tmp")
        tmp_conf.write_text(text, encoding="utf-8")
        tmp_conf.replace(conf_path)
        return True
    except OSError:
        return False


def generate_qt_chameleon_theme(palette: dict | None = None,
                                config_home: Path | None = None,
                                kvantum_dir: Path | None = None,
                                template_dir: Path | None = None) -> Path | None:
    """Generate Kvantum chameleon theme + independent Qt5/Qt6 color schemes without forcing styles."""
    p = palette or get_chameleon_palette(read_current_theme_id())
    c = p.get("colors", {})
    d = _chameleon_derived(c)
    tid = str(p.get("id", "")).strip().lower()
    base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    kv_base = kvantum_dir if kvantum_dir is not None else base / "Kvantum"
    template = _find_kvantum_template(kvantum_dir if kvantum_dir is not None else None, explicit_template=template_dir)
    src_cfg = next(template.glob("*.kvconfig"), None) if template else None
    out_dir = None
    if src_cfg is not None:
        try:
            out_dir = kv_base / "chameleon"
            out_dir.mkdir(parents=True, exist_ok=True)
            css = _recolor_kvconfig_text(src_cfg.read_text(encoding="utf-8"), d)
            css = _flatten_kvantum_tabs(css)
            tmp = out_dir / "chameleon.kvconfig.tmp"
            tmp.write_text(css, encoding="utf-8")
            tmp.replace(out_dir / "chameleon.kvconfig")
            for svg in template.glob("*.svg"):
                dst = out_dir / svg.name
                if not dst.is_file():
                    try:
                        shutil.copy2(svg, dst)
                    except OSError:
                        pass
        except OSError:
            out_dir = None

    scheme_text = _build_qt_scheme_text(p, tid)
    for ver in ("qt6ct", "qt5ct"):
        conf_path = base / ver / f"{ver}.conf"
        if conf_path.is_file():
            _sync_qtct_conf(conf_path, base / ver / "colors" / "Chameleon.colors", scheme_text)
    return out_dir


def _set_kvantum_theme(theme_name: str, kvantum_dir: Path | None = None) -> bool:
    base = kvantum_dir if kvantum_dir is not None else KVANTUM_DIR
    conf = base / "kvantum.kvconfig"
    try:
        if not conf.is_file():
            return False
        text = conf.read_text(encoding="utf-8")
        if re.search(r"^theme=", text, flags=re.MULTILINE):
            text = re.sub(r"^theme=.*$", f"theme={theme_name}",
                          text, flags=re.MULTILINE, count=1)
        else:
            text = text.rstrip() + f"\ntheme={theme_name}\n"
        tmp = conf.with_suffix(".tmp")
        tmp.write_text(text, encoding="utf-8")
        tmp.replace(conf)
        return True
    except Exception:
        return False


def sync_qt_theme(theme_id: str, theme_dict: dict | None = None,
                  config_home: Path | None = None,
                  kvantum_dir: Path | None = None,
                  data_home: Path | None = None) -> bool:
    """Synchronize Qt5, Qt6, qtengine, Kvantum, and kdeglobals independently without forcing engines."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    active = info if info.get("colors") else None
    _base = Path(config_home) if config_home is not None else Path(
        os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
    _data = Path(data_home) if data_home is not None else Path(
        os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))

    env_info = detect_qt_environment(config_home=_base)
    qtengine_conf = _base / "qtengine" / "config.json"
    kdeglobals_path = _base / "kdeglobals"
    kv_base = kvantum_dir if kvantum_dir is not None else (_base / "Kvantum")
    qt6_conf = _base / "qt6ct" / "qt6ct.conf"
    qt5_conf = _base / "qt5ct" / "qt5ct.conf"
    kv_template = _find_kvantum_template(kv_base)

    qtengine_ok = False
    if qtengine_conf.is_file() and active:
        qtengine_ok = _sync_qtengine_config(tid, active, _base, qtengine_conf)

    has_qt_target = (
        qtengine_ok
        or kdeglobals_path.is_file()
        or kv_template is not None
        or (kv_base / "kvantum.kvconfig").is_file()
        or qt6_conf.is_file()
        or qt5_conf.is_file()
    )
    kde_ok = False
    if has_qt_target and active:
        kde_ok = _sync_kdeglobals(tid, active, kdeglobals_path)
        scheme_text = _build_qt_scheme_text(active, tid)
        try:
            cs_dir = _data / "color-schemes"
            cs_dir.mkdir(parents=True, exist_ok=True)
            cs_file = cs_dir / "Lume.colors"
            tmp_cs = cs_file.with_suffix(".tmp")
            tmp_cs.write_text(scheme_text, encoding="utf-8")
            tmp_cs.replace(cs_file)
        except OSError:
            pass

    if not qtengine_ok and not kde_ok and kv_template is None \
            and not (kv_base / "kvantum.kvconfig").is_file() \
            and not qt6_conf.is_file() and not qt5_conf.is_file():
        empty_details = make_adapter_status(
            "qt",
            available=False,
            status="available_unconfigured",
            steps={"generate": "skipped", "configure": "skipped", "verify": "skipped", "reload": "unverified"},
            warnings=["Nenhum backend Qt (qt6ct, qt5ct, qtengine, Kvantum ou kdeglobals) encontrado."],
            metadata={"environment": env_info},
        )
        record_adapter("qt", False, tid, details=empty_details)
        return False

    out = generate_qt_chameleon_theme(palette=active, config_home=_base, kvantum_dir=kv_base)

    qt6_present = qt6_conf.is_file()
    qt5_present = qt5_conf.is_file()
    qt6_ok = verify_adapter("qt6", tid, active, config_home=_base) if qt6_present else False
    qt5_ok = verify_adapter("qt5", tid, active, config_home=_base) if qt5_present else False

    kv_present = (kv_base / "kvantum.kvconfig").is_file()
    kv_ok = False
    if out is not None:
        kv_ok = _set_kvantum_theme("chameleon", kvantum_dir=kv_base)

    warnings: list[str] = []
    if env_info["missing_plugins"]:
        warnings.append("Plugins de estilo Qt ausentes: " + ", ".join(env_info["missing_plugins"]))
    warnings.append("Aplicativos Qt já abertos podem exigir reinício para adotar o esquema atualizado.")

    for sub_name, present, sub_ok in (
        ("qt6", qt6_present, qt6_ok),
        ("qt5", qt5_present, qt5_ok),
        ("qtengine", qtengine_conf.is_file(), qtengine_ok),
        ("kvantum", kv_present, kv_ok),
    ):
        sub_warnings = [w for w in warnings if (sub_name in w or "Qt" in w)]
        sub_status = "available_unconfigured" if not present else (
            "failed" if not sub_ok else ("dependency_missing" if any(sub_name in m for m in env_info["missing_plugins"]) else "restart_required")
        )
        sub_details = make_adapter_status(
            sub_name,
            available=present,
            status=sub_status,
            steps={
                "generate": "success" if sub_ok else ("skipped" if not present else "failed"),
                "configure": "success" if sub_ok else ("skipped" if not present else "failed"),
                "verify": "success" if (present and verify_adapter(sub_name, tid, active, config_home=_base)) else ("skipped" if not present else "failed"),
                "reload": "restart_required" if sub_ok else "unverified",
            },
            warnings=sub_warnings,
        )
        record_adapter(sub_name, sub_ok, tid, active if sub_ok else None, details=sub_details)

    configured_checks = [
        flag for present, flag in (
            (qtengine_conf.is_file(), qtengine_ok),
            (qt6_present, qt6_ok),
            (qt5_present, qt5_ok),
            (kv_present and out is not None, kv_ok),
        ) if present
    ]
    ok = bool(kde_ok or any(configured_checks))
    if configured_checks and not all(configured_checks):
        summary_status = "partial"
    elif ok:
        summary_status = "dependency_missing" if env_info["missing_plugins"] else "restart_required"
    else:
        summary_status = "failed"

    qt_details = make_adapter_status(
        "qt",
        available=True,
        status=summary_status,
        steps={
            "generate": "success" if ok else "failed",
            "configure": "success" if ok else "failed",
            "verify": "success" if verify_adapter("qt", tid, active, config_home=_base) else "failed",
            "reload": "restart_required" if ok else "unverified",
        },
        warnings=warnings,
        error=None if ok else "Falha ao sincronizar backends Qt configurados.",
        metadata={
            "environment": env_info,
            "targets": {
                "qt6": "restart_required" if qt6_ok else ("available_unconfigured" if not qt6_present else "failed"),
                "qt5": "restart_required" if qt5_ok else ("available_unconfigured" if not qt5_present else "failed"),
                "qtengine": "restart_required" if qtengine_ok else ("available_unconfigured" if not qtengine_conf.is_file() else "failed"),
                "kvantum": "restart_required" if kv_ok else ("available_unconfigured" if not kv_present else "failed"),
            },
        },
    )
    record_adapter("qt", ok, tid, active if ok else None, details=qt_details)
    return ok


def _merge_kdeglobals(existing_text: str, updates: list[tuple[str, dict[str, str]]],
                      replace_sections: set[str]) -> str:
    """Update managed sections in kdeglobals while preserving unrelated user sections."""
    updates_map = dict(updates)
    parsed: list[tuple[str | None, list[str]]] = []
    current_sec: str | None = None
    current_lines: list[str] = []

    for line in existing_text.splitlines(keepends=True):
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            if current_sec is not None or current_lines:
                parsed.append((current_sec, current_lines))
            current_sec = stripped[1:-1]
            current_lines = []
        else:
            current_lines.append(line)
    if current_sec is not None or current_lines:
        parsed.append((current_sec, current_lines))

    seen: set[str] = set()
    out: list[str] = []
    for sec, lines in parsed:
        if sec is None:
            out.extend(lines)
            continue
        if sec not in updates_map:
            out.append(f"[{sec}]\n")
            out.extend(lines)
            if lines and not lines[-1].endswith("\n"):
                out.append("\n")
            continue
        seen.add(sec)
        entries = updates_map[sec]
        if sec in replace_sections:
            out.append(f"[{sec}]\n")
            for k, v in entries.items():
                out.append(f"{k}={v}\n")
            out.append("\n")
            continue
        kept: list[str] = []
        for raw_line in lines:
            s = raw_line.strip()
            if "=" in s and not s.startswith("#") and not s.startswith(";"):
                key = s.split("=", 1)[0].strip()
                if key in entries:
                    continue
            if s or kept:
                kept.append(raw_line)
        while kept and not kept[-1].strip():
            kept.pop()
        out.append(f"[{sec}]\n")
        out.extend(kept)
        for k, v in entries.items():
            out.append(f"{k}={v}\n")
        out.append("\n")

    for sec, entries in updates:
        if sec in seen:
            continue
        if out and not out[-1].endswith("\n\n") and out[-1].endswith("\n"):
            if len(out) > 0 and out[-1] != "\n":
                out.append("\n")
        out.append(f"[{sec}]\n")
        for k, v in entries.items():
            out.append(f"{k}={v}\n")
        out.append("\n")

    return "".join(out).rstrip() + "\n"


def _sync_kdeglobals(tid: str, palette: dict, kdeglobals_path: Path) -> bool:
    blocks = _kde_scheme_blocks(palette, tid)
    if not blocks:
        return False
    is_light = str(palette.get("category", "")).lower() == "light"
    icon_theme = "breeze" if is_light else "breeze-dark"
    updates: list[tuple[str, dict[str, str]]] = [
        ("Icons", {"Theme": icon_theme}),
        ("General", {"ColorScheme": "Lume"}),
        ("KDE", {"contrast": "0"}),
        *blocks,
    ]
    replace_sections = {sec for sec, _ in blocks}
    try:
        kdeglobals_path.parent.mkdir(parents=True, exist_ok=True)
        existing = _read_text_safe(kdeglobals_path)
        rendered = _merge_kdeglobals(existing, updates, replace_sections)
        tmp = kdeglobals_path.with_name(kdeglobals_path.name + ".tmp")
        tmp.write_text(rendered, encoding="utf-8")
        tmp.replace(kdeglobals_path)
        return True
    except Exception:
        return False


def _sync_qtengine_config(tid: str, palette: dict, config_home: Path, qtengine_conf: Path) -> bool:
    scheme_text = build_qtengine_colors(palette, tid)
    if not scheme_text:
        return False
    is_light = str(palette.get("category", "")).lower() == "light"
    target_scheme = config_home / "qtengine" / "lume.colors"
    try:
        target_scheme.parent.mkdir(parents=True, exist_ok=True)
        tmp_scheme = target_scheme.with_name(target_scheme.name + ".tmp")
        tmp_scheme.write_text(scheme_text, encoding="utf-8")
        tmp_scheme.replace(target_scheme)

        raw = json.loads(_read_text_safe(qtengine_conf) or "{}")
        if not isinstance(raw, dict):
            raw = {}
        theme_cfg = raw.get("theme")
        if not isinstance(theme_cfg, dict):
            theme_cfg = {}
            raw["theme"] = theme_cfg
        theme_cfg["colorScheme"] = str(target_scheme)
        theme_cfg.setdefault("style", "Fusion")
        theme_cfg.setdefault("quickStyle", "Fusion")
        theme_cfg["iconTheme"] = "breeze" if is_light else "breeze-dark"

        tmp_conf = qtengine_conf.with_name(qtengine_conf.name + ".tmp")
        tmp_conf.write_text(json.dumps(raw, indent=2) + "\n", encoding="utf-8")
        tmp_conf.replace(qtengine_conf)
        return True
    except Exception:
        return False


def sync_btop_theme(theme_id: str, theme_dict: dict | None = None,
                    config_home: Path | None = None) -> bool:
    """Fase 3: gera chameleon.theme e seleciona no btop.conf."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    active = info if info.get("colors") else None
    theme_file = generate_btop_chameleon_theme(palette=active,
                                               config_home=config_home)
    if theme_file is None:
        record_adapter("btop", False, tid)
        return False
    ok = _set_btop_theme("chameleon", config_home=config_home)
    record_adapter("btop", ok, tid, active if ok else None)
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
    if "gtk3" in targets or "gtk4" in targets:
        try:
            generate_gtk_chameleon_theme(
                palette=active,
                themes_dir=themes_dir,
                name=gtk_theme,
                template_dir=template_dir,
            )
            theme_dir_ok = True
        except Exception as exc:
            theme_err = str(exc)
            gtk_theme = pick_gtk_theme("dark" if dark else "light")

    ini3_ok = _write_gtk_version_settings_ini("gtk-3.0", gtk_theme, dark, config_home=config_home) if "gtk3" in targets else False
    ini4_ok = _write_gtk_version_settings_ini("gtk-4.0", gtk_theme, dark, config_home=config_home) if "gtk4" in targets else False
    adw_ok = _write_libadwaita_css(info, config_home=config_home) if "libadwaita" in targets else False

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
                gtk_theme_gs_ok = _set_gsetting_key("gtk-theme", gtk_theme)
                if not gtk_theme_gs_ok:
                    warnings.append("Falha ao aplicar org.gnome.desktop.interface gtk-theme.")
            else:
                warnings.append("Chave gtk-theme indisponível no schema org.gnome.desktop.interface.")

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
            status="partial" if gtk3_partial else ("configured" if gtk3_ok else "failed"),
            steps={
                "generate": "success" if css3_ok else "failed",
                "configure": "success" if ini3_ok else "failed",
                "verify": "success" if verify_adapter("gtk3", tid, info, config_home=config_home, themes_dir=themes_dir) else "failed",
                "reload": "reload_requested" if gtk_theme_gs_ok else "unverified",
            },
            warnings=[w for w in warnings if "gtk-theme" in w or "gsettings" in w or "Schema" in w],
            error=theme_err if not gtk3_ok else None,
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
            status="partial" if gtk4_partial else ("configured" if gtk4_ok else "failed"),
            steps={
                "generate": "success" if css4_ok else "failed",
                "configure": "success" if ini4_ok else "failed",
                "verify": "success" if verify_adapter("gtk4", tid, info, config_home=config_home, themes_dir=themes_dir) else "failed",
                "reload": "reload_requested" if scheme_ok else "unverified",
            },
            warnings=[w for w in warnings if "color-scheme" in w or "gsettings" in w or "Schema" in w],
            error=theme_err if not gtk4_ok else None,
            metadata={"theme": gtk_theme},
        )
    else:
        gtk4_ok = False
        gtk4_details = make_adapter_status("gtk4", enabled=False, available=True, status="disabled")
    record_adapter("gtk4", gtk4_ok, tid, info if gtk4_ok else None, details=gtk4_details)

    if "libadwaita" in targets:
        adw_status = "failed"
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
            error=None if adw_verified else "Falha ao configurar overrides de libadwaita.",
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


def _mix_hex(hex_a: str, hex_b: str, weight_b: float) -> str:
    r1, g1, b1 = hex_to_rgb(hex_a)
    r2, g2, b2 = hex_to_rgb(hex_b)
    w = max(0.0, min(1.0, float(weight_b)))
    return rgb_to_hex(
        r1 * (1.0 - w) + r2 * w,
        g1 * (1.0 - w) + g2 * w,
        b1 * (1.0 - w) + b2 * w,
    )


def _omarchy_semantic_colors(palette: dict, theme_id: str = "") -> dict | None:
    colors = (palette or {}).get("colors")
    if not isinstance(colors, dict) or not colors:
        return None

    tid = str(theme_id or palette.get("id", "")).strip().lower()
    is_light = str(palette.get("category", "")).lower() == "light"
    mode = "light" if is_light else "dark"

    background = str(colors.get("backgroundOpaque") or colors.get("background")
                     or ("#eff1f5" if is_light else "#1e1e2e"))
    foreground = str(colors.get("foreground") or ("#4c4f69" if is_light else "#cdd6f4"))
    accent = str(colors.get("accent") or "#89b4fa")
    selection = str(colors.get("surfaceSelected") or colors.get("surfaceHover")
                    or colors.get("surface") or ("#dce0e8" if is_light else "#45475a"))
    muted = str(colors.get("textMuted") or colors.get("grey") or "#6c7086")

    if is_light:
        dark_background = str(colors.get("surfaceContainerLow") or darken_hex(background, 0.04))
        darker_background = str(colors.get("surfaceContainer") or darken_hex(background, 0.08))
        lighter_background = str(colors.get("surfaceContainerLowest") or brighten_hex(background, 0.04))
        dark_foreground = str(colors.get("grey") or brighten_hex(foreground, 0.25))
        light_foreground = str(colors.get("offWhite") or darken_hex(foreground, 0.08))
        bright_foreground = darken_hex(foreground, 0.14)
    else:
        dark_background = str(colors.get("surfaceContainerLow") or darken_hex(background, 0.16))
        darker_background = str(colors.get("surfaceContainerLowest") or darken_hex(background, 0.30))
        lighter_background = str(colors.get("surfaceHover") or colors.get("surface")
                                 or brighten_hex(background, 0.08))
        dark_foreground = str(colors.get("grey") or darken_hex(foreground, 0.35))
        light_foreground = str(colors.get("offWhite") or foreground)
        bright_foreground = brighten_hex(foreground, 0.12)

    red = str(colors.get("red") or "#f38ba8")
    yellow = str(colors.get("yellow") or "#f9e2af")
    orange = str(colors.get("orange") or "#fab387")
    green = str(colors.get("green") or "#a6e3a1")
    cyan = str(colors.get("cyan") or "#94e2d5")
    blue = str(colors.get("blue") or accent)
    magenta = str(colors.get("pink") or colors.get("magenta") or "#f5c2e7")
    brown = str(colors.get("brown") or darken_hex(orange, 0.42))
    selection_fg = str(colors.get("onPrimary") or _readable_on(accent))

    return {
        "tid": tid,
        "mode": mode,
        "accent": accent,
        "selection": selection,
        "selection_fg": selection_fg,
        "muted": muted,
        "splash_accent": green,
        "splash_foreground": bright_foreground,
        "background": background,
        "dark_background": dark_background,
        "darker_background": darker_background,
        "lighter_background": lighter_background,
        "foreground": foreground,
        "dark_foreground": dark_foreground,
        "light_foreground": light_foreground,
        "bright_foreground": bright_foreground,
        "red": red,
        "yellow": yellow,
        "orange": orange,
        "green": green,
        "cyan": cyan,
        "blue": blue,
        "magenta": magenta,
        "brown": brown,
        "bright_red": brighten_hex(red, 0.08),
        "bright_yellow": brighten_hex(yellow, 0.08),
        "bright_green": brighten_hex(green, 0.08),
        "bright_cyan": brighten_hex(cyan, 0.08),
        "bright_blue": brighten_hex(blue, 0.08),
        "bright_magenta": brighten_hex(magenta, 0.08),
    }


def omarchy_theme_contents(palette: dict, theme_id: str = "") -> str:
    """Render the active palette in Omarchy's runtime colors.toml format."""
    sem = _omarchy_semantic_colors(palette, theme_id)
    if not sem:
        return ""
    tid = sem["tid"]
    keys = (
        "mode", "accent", "selection", "muted", "splash_accent", "splash_foreground",
        "background", "dark_background", "darker_background", "lighter_background",
        "foreground", "dark_foreground", "light_foreground", "bright_foreground",
        "red", "yellow", "orange", "green", "cyan", "blue", "magenta", "brown",
        "bright_red", "bright_yellow", "bright_green", "bright_cyan",
        "bright_blue", "bright_magenta",
    )
    header = f"{OMARCHY_HEADER_PREFIX} — tema {tid}." if tid else f"{OMARCHY_HEADER_PREFIX}."
    lines = [header, *[f'{key} = "{sem[key]}"' for key in keys]]
    return "\n".join(lines) + "\n"


def _kde_scheme_blocks(palette: dict, theme_id: str = "") -> list[tuple[str, dict[str, str]]] | None:
    """Return ordered KDE KColorScheme sections (including Inactive subgroups)."""
    sem = _omarchy_semantic_colors(palette, theme_id)
    if not sem:
        return None

    bg = sem["background"]
    dbg = sem["dark_background"]
    fg = sem["foreground"]
    acc = sem["accent"]
    sel_fg = sem["selection_fg"]
    blue = sem["blue"]
    magenta = sem["magenta"]
    red = sem["red"]
    yellow = sem["yellow"]
    green = sem["green"]

    def group(bg_hex: str, alt_mix: float) -> dict[str, str]:
        alt = _mix_hex(bg_hex, fg, alt_mix)
        inactive_fg = _mix_hex(fg, bg_hex, 0.34)
        return {
            "BackgroundNormal": _triplet(bg_hex),
            "BackgroundAlternate": _triplet(alt),
            "ForegroundNormal": _triplet(fg),
            "ForegroundInactive": _triplet(inactive_fg),
            "ForegroundActive": _triplet(acc),
            "ForegroundLink": _triplet(blue),
            "ForegroundVisited": _triplet(magenta),
            "ForegroundNegative": _triplet(red),
            "ForegroundNeutral": _triplet(yellow),
            "ForegroundPositive": _triplet(green),
            "DecorationFocus": _triplet(acc),
            "DecorationHover": _triplet(acc),
        }

    sel_alt = _mix_hex(acc, bg, 0.30)
    sel_inact = _mix_hex(sel_fg, acc, 0.30)
    selection_group = {
        "BackgroundNormal": _triplet(acc),
        "BackgroundAlternate": _triplet(sel_alt),
        "ForegroundNormal": _triplet(sel_fg),
        "ForegroundInactive": _triplet(sel_inact),
        "ForegroundActive": _triplet(sel_fg),
        "ForegroundLink": _triplet(sel_fg),
        "ForegroundVisited": _triplet(sel_fg),
        "ForegroundNegative": _triplet(sel_fg),
        "ForegroundNeutral": _triplet(sel_fg),
        "ForegroundPositive": _triplet(sel_fg),
        "DecorationFocus": _triplet(acc),
        "DecorationHover": _triplet(acc),
    }

    blocks: list[tuple[str, dict[str, str]]] = [
        ("ColorEffects:Disabled", {
            "Enable": "true",
            "IntensityEffect": "0",
            "ColorEffect": "0",
            "ContrastEffect": "1",
            "ContrastAmount": "0.55",
        }),
        ("ColorEffects:Inactive", {
            "Enable": "false",
            "ChangeSelectionColor": "false",
        }),
    ]
    groups = [
        ("Colors:Window", group(dbg, 0.05)),
        ("Colors:View", group(bg, 0.04)),
        ("Colors:Button", group(bg, 0.06)),
        ("Colors:Selection", selection_group),
        ("Colors:Tooltip", group(bg, 0.05)),
        ("Colors:Header", group(dbg, 0.05)),
        ("Colors:Complementary", group(dbg, 0.05)),
    ]
    for name, entries in groups:
        blocks.append((name, dict(entries)))
        blocks.append((f"{name}][Inactive", dict(entries)))
    return blocks


def build_qtengine_colors(palette: dict, theme_id: str = "") -> str:
    """Render an explicit KColorScheme for qtengine with Inactive subgroups."""
    blocks = _kde_scheme_blocks(palette, theme_id)
    if not blocks:
        return ""
    tid = str(theme_id or palette.get("id", "")).strip().lower()
    header = f"{OMARCHY_HEADER_PREFIX} — tema {tid}." if tid else f"{OMARCHY_HEADER_PREFIX}."
    out = [
        header,
        "",
        "[General]",
        "ColorScheme=Lume",
        "Name=Lume",
        "",
        "[KDE]",
        "contrast=0",
        "",
    ]
    for section, entries in blocks:
        out.append(f"[{section}]")
        for key, value in entries.items():
            out.append(f"{key}={value}")
        out.append("")
    return "\n".join(out)


def _is_external_omarchy_active(target: Path, explicit_path: Path | None) -> bool:
    if target.is_file() and OMARCHY_HEADER_PREFIX not in _read_text_safe(target):
        return True
    if explicit_path is None and OMARCHY_COLORS_PATH == state_home() / "omarchy" / "current" / "theme" / "colors.toml":
        if os.environ.get("OMARCHY_PATH", "").strip():
            return True
        if (Path.home() / ".local" / "share" / "omarchy").exists():
            return True
    return False


def sync_omarchy_theme(theme_id: str, theme_dict: dict | None = None,
                       colors_path: Path | None = None) -> bool:
    """Export active Lume colors to Omarchy's runtime colors.toml and qtengine.colors."""
    tid = str(theme_id or "").strip().lower()
    info = theme_dict or THEMES.get(tid, {})
    content = omarchy_theme_contents(info, tid)
    qtengine_content = build_qtengine_colors(info, tid)
    if not content or not qtengine_content:
        record_adapter("omarchy", False, tid)
        return False

    target = colors_path if colors_path is not None else OMARCHY_COLORS_PATH
    qtengine_target = target.with_name("qtengine.colors")
    if _is_external_omarchy_active(target, colors_path) or _is_external_omarchy_active(qtengine_target, colors_path):
        record_adapter("omarchy", False, tid)
        return False

    try:
        target.parent.mkdir(parents=True, exist_ok=True)
        tmp = target.with_name(target.name + ".tmp")
        tmp.write_text(content, encoding="utf-8")
        tmp.replace(target)
        tmp_qt = qtengine_target.with_name(qtengine_target.name + ".tmp")
        tmp_qt.write_text(qtengine_content, encoding="utf-8")
        tmp_qt.replace(qtengine_target)
        record_adapter("omarchy", True, tid, info)
        return True
    except Exception:
        record_adapter("omarchy", False, tid)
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
    qt_kvantum_dir: Path | None = None,
    labwc_config_home: Path | None = None,
    mango_config_path: Path | None = None,
    omarchy_colors_path: Path | None = None,
    enabled_adapters: dict[str, bool] | None = None,
) -> dict[str, bool]:
    """Apply active palette only to opted-in adapters (or all when called directly with enabled_adapters=None)."""
    export_canonical_palette(theme_dict)

    def sync_ghostty() -> bool:
        if theme_id.startswith("chameleon"):
            generate_ghostty_chameleon_theme(palette=theme_dict, themes_dir=ghostty_themes_dir)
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

    gtk_targets = (
        {name for name in ("gtk3", "gtk4", "libadwaita") if enabled_adapters.get(name, False)}
        if enabled_adapters is not None
        else None
    )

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
        "qt": lambda: sync_qt_theme(
            theme_id, theme_dict, config_home=qt_config_home,
            kvantum_dir=qt_kvantum_dir),
        "labwc": lambda: sync_labwc_theme(
            palette=theme_dict, config_home=labwc_config_home),
        "mango": lambda: sync_mango_theme(palette=theme_dict, config_path=mango_config_path),
        "fastfetch": lambda: sync_fastfetch_theme(theme_id, theme_dict),
        "omarchy": lambda: sync_omarchy_theme(
            theme_id, theme_dict, colors_path=omarchy_colors_path),
        "regreet": lambda: sync_regreet_theme(theme_id, theme_dict),
    }

    results: dict[str, bool] = {}
    for name, sync in adapters.items():
        if enabled_adapters is not None:
            if name == "gtk":
                is_enabled = bool(gtk_targets)
            else:
                is_enabled = bool(enabled_adapters.get(name, False))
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
    path = Path(file_path)
    try:
        if path.is_symlink():
            raise ThemeValidationError("Symlinks não são permitidos em pacotes de tema.")
        if not path.is_file():
            raise ThemeValidationError(f"Arquivo não encontrado: {file_path}")
        if path.stat().st_size > 256 * 1024:
            raise ThemeValidationError("Arquivo excede o limite de 256 KiB.")
        raw = json.loads(path.read_text(encoding="utf-8"))
        pkg = validate_theme_package(raw, reserved_official_ids=set(OFFICIAL_THEMES.keys()))
        return {"ok": True, "error": None, "package": export_package_dict(pkg)}
    except (ThemeValidationError, OSError, json.JSONDecodeError) as exc:
        return {"ok": False, "error": str(exc)}


def cmd_import_theme(file_path: str, overwrite: bool = False) -> dict:
    try:
        installed = import_theme_package(
            file_path,
            reserved_official_ids=set(OFFICIAL_THEMES.keys()),
            overwrite=overwrite,
        )
        current = read_current_theme_id()
        catalog = build_catalog_payload(current, include_legacy=False)
        merged_variants = dict(get_cached_variants() or {})
        merged_variants.update(catalog["user_palettes"])
        return {
            "ok": True,
            "error": None,
            "current": current,
            "imported": installed["package"],
            "path": installed["path"],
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


def cmd_remove_theme(identifier: str) -> dict:
    clean = str(identifier or "").strip().lower()
    if clean in OFFICIAL_THEMES or clean in LEGACY_THEMES:
        return {"ok": False, "error": f"Tema embutido '{clean}' não pode ser removido."}
    try:
        res = remove_user_theme(clean)
        current = read_current_theme_id()
        catalog = build_catalog_payload(current, include_legacy=False)
        merged_variants = dict(get_cached_variants() or {})
        merged_variants.update(catalog["user_palettes"])
        all_themes, _, _ = _runtime_themes_context()
        return {
            "ok": True,
            "error": None,
            "current": current,
            "origin": all_themes.get(current, {}).get("origin", theme_origin(current)),
            "theme": all_themes.get(current),
            "removed": res["removed"],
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
            out.parent.mkdir(parents=True, exist_ok=True)
            tmp = out.with_suffix(out.suffix + ".tmp")
            tmp.write_text(json.dumps(pkg, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            tmp.replace(out)
        return {"ok": True, "error": None, "package": pkg, "output": output_path}
    except (ThemeValidationError, OSError) as exc:
        return {"ok": False, "error": str(exc)}


def _sync_single_adapter(adapter_id: str, theme_id: str, theme_dict: dict) -> bool:
    aid = str(adapter_id or "").strip().lower()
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
    if aid == "regreet":
        return sync_regreet_theme(theme_id, theme_dict)
    if aid == "btop":
        return sync_btop_theme(theme_id, theme_dict)
    if aid == "fastfetch":
        return sync_fastfetch_theme(theme_id, theme_dict)
    if aid == "omarchy":
        return sync_omarchy_theme(theme_id, theme_dict)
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
    saved = save_adapter_preferences(prefs)
    current, theme_dict = _active_theme_for_control()
    if enabled:
        export_canonical_palette(theme_dict)
        _sync_single_adapter(aid, current, theme_dict)
    else:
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
        "adapter": aid,
        "enabled": bool(enabled),
        "current": current,
        "integrations": inspect_integrations(current, theme_dict, prefs=saved),
        "adapter_results": adapter_details_snapshot(current, theme_dict),
    }


def cmd_retry_adapter(adapter_id: str) -> dict:
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "error": f"Adaptador desconhecido: '{aid}'"}
    prefs = load_adapter_preferences()
    if not prefs.get(aid, False):
        prefs[aid] = True
        prefs = save_adapter_preferences(prefs)
    current, theme_dict = _active_theme_for_control()
    export_canonical_palette(theme_dict)
    synced = _sync_single_adapter(aid, current, theme_dict)
    return {
        "ok": True,
        "error": None,
        "adapter": aid,
        "synced": bool(synced),
        "current": current,
        "integrations": inspect_integrations(current, theme_dict, prefs=prefs),
        "adapter_results": adapter_details_snapshot(current, theme_dict),
    }


def cmd_restore_adapter(adapter_id: str) -> dict:
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return {"ok": False, "error": f"Adaptador desconhecido: '{aid}'"}
    res = restore_adapter_config(aid)
    prefs = load_adapter_preferences()
    prefs[aid] = False
    saved = save_adapter_preferences(prefs)
    current, theme_dict = _active_theme_for_control()
    record_adapter(
        aid,
        False,
        current,
        None,
        details=make_adapter_status(
            aid,
            enabled=False,
            available=True,
            status="disabled",
            warnings=res.get("warnings", []),
        ),
    )
    return {
        "ok": bool(res.get("ok", True)),
        "error": res.get("error"),
        "adapter": aid,
        "restore": res,
        "current": current,
        "integrations": inspect_integrations(current, theme_dict, prefs=saved),
        "adapter_results": adapter_details_snapshot(current, theme_dict),
    }


def cmd_diagnose() -> dict:
    """Strictly read-only diagnostic report: creates no files/dirs/locks and restarts nothing."""
    all_themes, _, user_errors = _runtime_themes_context()
    raw_id, current, origin, migration_notice = read_theme_state_details()
    resolved_from = raw_id if (raw_id and raw_id != current) else None

    theme_dict = all_themes.get(current, {})
    if current.startswith("chameleon"):
        if CHAMELEON_PALETTE_FILE.is_file():
            try:
                cached = json.loads(CHAMELEON_PALETTE_FILE.read_text(encoding="utf-8"))
                variants = cached.get("variants", {})
                if isinstance(variants, dict) and current in variants:
                    theme_dict = variants[current]
                elif isinstance(cached.get("colors"), dict) and current == "chameleon":
                    theme_dict = cached
            except Exception:
                theme_dict = get_chameleon_fallback(current)
        else:
            theme_dict = get_chameleon_fallback(current)

    canonical_valid = False
    canonical_id = ""
    canonical_color_count = 0
    if CANONICAL_PALETTE_FILE.is_file():
        try:
            cp = json.loads(CANONICAL_PALETTE_FILE.read_text(encoding="utf-8"))
            if isinstance(cp, dict) and isinstance(cp.get("colors"), dict):
                canonical_valid = True
                canonical_id = str(cp.get("id", ""))
                canonical_color_count = len(cp["colors"])
        except Exception:
            pass

    cfg_home = os.environ.get("XDG_CONFIG_HOME", str(Path.home() / ".config"))
    data_home = os.environ.get("XDG_DATA_HOME", str(Path.home() / ".local/share"))
    cache_home = os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))
    state_home_eff = os.environ.get("XDG_STATE_HOME", str(Path.home() / ".local/state"))
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")

    gs = _inspect_gsettings_interface()
    qt_env = detect_qt_environment(config_home=Path(cfg_home))
    prefs = load_adapter_preferences()
    integrations = inspect_integrations(current, theme_dict, prefs=prefs)

    return {
        "ok": True,
        "schemaVersion": 1,
        "readOnly": True,
        "activeTheme": current,
        "activeVariant": theme_dict.get("variant", "dark"),
        "themeOrigin": origin,
        "resolvedFrom": resolved_from,
        "migrationNotice": migration_notice,
        "canonicalPalette": {
            "path": str(CANONICAL_PALETTE_FILE),
            "exists": CANONICAL_PALETTE_FILE.is_file(),
            "valid": canonical_valid,
            "id": canonical_id or None,
            "colorCount": canonical_color_count,
        },
        "userThemesDir": str(user_themes_dir()),
        "userThemeErrors": user_errors,
        "xdg": {
            "HOME": str(Path.home()),
            "XDG_CONFIG_HOME": cfg_home,
            "XDG_STATE_HOME": state_home_eff,
            "XDG_DATA_HOME": data_home,
            "XDG_CACHE_HOME": cache_home,
            "XDG_RUNTIME_DIR": runtime_dir,
        },
        "compositor": _detect_compositor_info(),
        "stylingEngines": {
            "qt": qt_env,
            "gsettings": {
                "binary": gs["binary"],
                "schema": gs["schema"],
                "keys": sorted(gs["keys"]),
            },
        },
        "integrations": integrations,
    }


def format_diagnose_human(report: dict) -> str:
    lines = [
        "Lume Shell — Diagnóstico de Temas (Somente Leitura)",
        f"Tema ativo   : {report['activeTheme']} ({report['activeVariant']}) [origem: {report['themeOrigin']}]",
        f"Compositor   : {report['compositor']['detected']} ({report['compositor']['sessionType']})",
        f"Paleta JSON  : {report['canonicalPalette']['path']} ({'válida' if report['canonicalPalette']['valid'] else 'ausente'})",
        f"Qt backends  : {', '.join(report['stylingEngines']['qt'].get('backends', [])) or 'nenhum'}",
        f"GSettings    : schema={'ok' if report['stylingEngines']['gsettings']['schema'] else 'ausente'}",
        "",
        "Integrações:",
    ]
    for item in report.get("integrations", []):
        en = "on " if item["enabled"] else "off"
        lines.append(
            f"  - {item['id']:11s} [{en}] status={item['status']:22s} orig={item['ownership']:12s} dest={item['destination']}"
        )
        for warn in item.get("warnings", []):
            lines.append(f"      ! {warn}")
    return "\n".join(lines)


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
                regreet_synced = sync_regreet_theme(current, theme_info, active_wp)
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
                        "qt": adapter_in_sync("qt", current, theme_info),
                        "labwc": adapter_in_sync("labwc", current, theme_info),
                        "mango": (
                            adapter_in_sync("mango", current, theme_info)
                            or sync_mango_theme(theme_info)
                        ),
                        "fastfetch": (
                            adapter_in_sync("fastfetch", current, theme_info)
                            or sync_fastfetch_theme(current, theme_info)
                        ),
                        "omarchy": (
                            adapter_in_sync("omarchy", current, theme_info)
                            or sync_omarchy_theme(current, theme_info)
                        ),
                        "regreet": regreet_synced,
                    },
                }
        except Exception:
            pass
    palette = extract_chameleon_palette(wallpaper_path, target_variant=target_var)
    for cid in ["chameleon", "chameleon-light", "chameleon-oled"]:
        THEMES[cid] = get_chameleon_palette(cid)

    prefs = load_adapter_preferences()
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
            "qt": adapter_in_sync("qt", current, active_theme),
            "labwc": adapter_in_sync("labwc", current, active_theme),
            "mango": adapter_in_sync("mango", current, active_theme),
            "fastfetch": adapter_in_sync("fastfetch", current, active_theme),
            "omarchy": adapter_in_sync("omarchy", current, active_theme),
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
                res = cmd_sync_regreet()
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

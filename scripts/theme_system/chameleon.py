"""Pure Chameleon Material You math, wallpaper color extraction, and ANSI resolution."""

from __future__ import annotations

import hashlib
import math
from pathlib import Path
import sys

from theme_colors import (
    brighten_hex,
    darken_hex,
    generate_harmonized_semantics,
    rgb_to_oklch,
)


def compute_top_luminance(im) -> float:
    """Average perceptual luminance of top 15% strip of wallpaper where bar sits."""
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


def material_tonal_spot_roles(source_hex: str, is_dark: bool = True, vendor_dir: str | None = None) -> dict:
    """Material Color Utilities Tonal Spot, 2021 specification."""
    if vendor_dir and vendor_dir not in sys.path:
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


def material_chameleon_variant(variant_id, source_hex, roles, wallpaper, wallpaper_mtime, alpha, semantics):
    is_light = variant_id == "chameleon-light"
    is_oled = variant_id == "chameleon-oled"
    names = {
        "chameleon": "Chameleon",
        "chameleon-light": "Chameleon Light",
        "chameleon-oled": "Chameleon OLED",
    }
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
        "id": variant_id,
        "name": names[variant_id],
        "category": "light" if is_light else "dark",
        "description": "Material Tonal Spot do papel de parede" + (" com fundo preto" if is_oled else ""),
        "wallpaper": str(wallpaper),
        "wallpaper_mtime": wallpaper_mtime,
        "sourceColor": source_hex,
        "accent": roles["primary"],
        "colors": colors,
    }


def get_chameleon_fallback(variant: str = "chameleon", *, vendor_dir: str | None = None):
    target = variant if variant in ("chameleon", "chameleon-light", "chameleon-oled") else "chameleon"
    source = "#6750a4"
    light = target == "chameleon-light"
    roles = material_tonal_spot_roles(source, is_dark=not light, vendor_dir=vendor_dir)
    semantics = generate_harmonized_semantics(280.0, 0.95 if light else 1.1, is_light=light)
    return material_chameleon_variant(target, source, roles, "", 0, 0.85, semantics)


def wallpaper_candidates(path):
    from PIL import Image
    with Image.open(path) as opened:
        img = opened.convert("RGB")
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
        if all(
            math.sqrt(
                (L - other[0]) ** 2
                + (C - other[1]) ** 2
                + (min(abs(h - other[2]), 360 - abs(h - other[2])) / 180 * 0.25) ** 2
            ) >= 0.12
            for other in selected
        ):
            selected.append((L, C, h, rgb))
            if len(selected) == 5:
                break
    return ["#{:02x}{:02x}{:02x}".format(*item[3]) for item in selected], img


def wallpaper_identity(path) -> str:
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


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
    elif str(info.get("category", "")).lower() == "light":
        slots = [
            fg, red, green, yellow, blue, pink, cyan, off_white,
            darken_hex(grey, 0.08),
            darken_hex(red, 0.06),
            darken_hex(green, 0.06),
            darken_hex(yellow, 0.06),
            darken_hex(blue, 0.06),
            darken_hex(pink, 0.06),
            darken_hex(cyan, 0.06),
            darken_hex(fg, 0.04),
        ]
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

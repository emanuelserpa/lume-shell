"""Declarative community theme package validation, discovery, import, and export (v1)."""

from __future__ import annotations

import json
import math
import os
from pathlib import Path
import re

from theme_colors import brighten_hex, darken_hex, hex_to_rgb, rgb_to_hex
from theme_system.ownership import atomic_write_text

SCHEMA_VERSION = 1
MAX_THEME_FILE_BYTES = 256 * 1024
MAX_NORMALIZED_OUTPUT_BYTES = 256 * 1024
MAX_VARIANTS_PER_PACKAGE = 8
MAX_USER_PACKAGES = 128
MAX_JSON_DEPTH = 16

RESERVED_INTERNAL_IDS = {
    "default", "system", "auto", "lume", "lume-shell", "original", "chameleon",
}

ID_PATTERN = re.compile(r"^[a-z0-9][a-z0-9_-]{1,62}$")
HEX_COLOR_PATTERN = re.compile(r"^#[0-9a-fA-F]{6}$")

FORBIDDEN_EXECUTABLE_KEYS = {
    "script", "scripts", "command", "commands", "exec", "shell", "qml",
    "hook", "hooks", "run", "onapply", "dependencies", "install", "plugin",
}

PACKAGE_ALLOWED_KEYS = {
    "schemaVersion", "id", "family", "name", "author", "license",
    "description", "variants",
}

VARIANT_ALLOWED_KEYS = {
    "id", "name", "category", "variant", "description", "accent",
    "colors", "functionalAccents", "ansi",
}

COLOR_ALLOWED_KEYS = {
    "backgroundAlpha", "backgroundOpaque", "surface", "surfaceHover",
    "surfaceElevated", "surfaceSelected", "surfaceVariant", "border",
    "borderSubtle", "foreground", "offWhite", "grey", "textMuted",
    "textDisabled", "red", "green", "yellow", "blue", "pink", "violet",
    "cyan", "orange", "accent", "accentMuted", "secondary", "tertiary",
    "selectionAccent", "heroBackdropStart", "heroBackdropCenter",
    "heroBackdropEnd",
    # Optional Material Design 3 tokens (supported when exporting Chameleon snapshots)
    "primary", "onPrimary", "primaryContainer", "onPrimaryContainer",
    "secondaryContainer", "onSecondaryContainer", "error", "onError",
    "errorContainer", "onErrorContainer", "surfaceContainerLowest",
    "surfaceContainerLow", "surfaceContainer", "surfaceContainerHigh",
    "surfaceContainerHighest", "onSurface", "onSurfaceVariant",
    "outline", "outlineVariant",
}

REQUIRED_COLOR_KEYS = ("backgroundOpaque", "surface", "foreground", "accent")

FUNCTIONAL_ACCENT_KEYS = (
    "navigation", "workspace", "media", "notifications",
    "clock", "weather", "power", "network", "update",
)

ANSI_ALLOWED_KEYS = {
    "palette", "cursor", "cursorText", "selectionBackground",
    "selectionForeground", "border", "activeTabBackground",
    "activeTabForeground", "inactiveTabBackground", "inactiveTabForeground",
}


class ThemeValidationError(ValueError):
    """Raised when a declarative theme package fails strict validation."""


def user_themes_dir(data_home: Path | None = None) -> Path:
    """Return the XDG user-installed theme directory."""
    base = Path(data_home) if data_home is not None else Path(
        os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share")
    )
    return base / "lume-shell" / "themes"


def _mix(hex_a: str, hex_b: str, weight_b: float) -> str:
    r1, g1, b1 = hex_to_rgb(hex_a)
    r2, g2, b2 = hex_to_rgb(hex_b)
    w = max(0.0, min(1.0, float(weight_b)))
    return rgb_to_hex(
        r1 * (1.0 - w) + r2 * w,
        g1 * (1.0 - w) + g2 * w,
        b1 * (1.0 - w) + b2 * w,
    )


def _check_safe_keys(mapping: dict, allowed: set[str], scope: str) -> None:
    lowered = {str(k).lower(): k for k in mapping.keys()}
    for bad in FORBIDDEN_EXECUTABLE_KEYS:
        if bad in lowered:
            raise ThemeValidationError(
                f"Chave executável ou insegura '{lowered[bad]}' não é permitida em {scope}."
            )
    unknown = [str(k) for k in mapping.keys() if k not in allowed]
    if unknown:
        raise ThemeValidationError(
            f"Chaves não reconhecidas em {scope}: {', '.join(sorted(unknown))}."
        )


def _validate_id(raw: object, scope: str) -> str:
    if not isinstance(raw, str) or not raw.strip():
        raise ThemeValidationError(f"Identificador obrigatório ausente em {scope}.")
    clean = raw.strip()
    if "/" in clean or "\\" in clean or ".." in clean or "\x00" in clean:
        raise ThemeValidationError(f"Identificador inseguro em {scope}: '{clean}'.")
    if not ID_PATTERN.fullmatch(clean):
        raise ThemeValidationError(
            f"Identificador inválido em {scope}: '{clean}' (use apenas [a-z0-9_-], 2..63 chars)."
        )
    return clean


def _validate_str(raw: object, scope: str, *, required: bool = False, max_len: int = 120, default: str = "") -> str:
    if raw is None:
        if required:
            raise ThemeValidationError(f"Campo obrigatório ausente: {scope}.")
        return default
    if not isinstance(raw, str):
        raise ThemeValidationError(f"Campo '{scope}' deve ser texto.")
    cleaned = raw.strip()
    if required and not cleaned:
        raise ThemeValidationError(f"Campo '{scope}' não pode ser vazio.")
    if len(cleaned) > max_len:
        raise ThemeValidationError(f"Campo '{scope}' excede o limite de {max_len} caracteres.")
    if any(ord(ch) < 32 and ch not in ("\t",) for ch in cleaned):
        raise ThemeValidationError(f"Campo '{scope}' contém caracteres de controle inválidos.")
    return cleaned


def _validate_hex(raw: object, scope: str) -> str:
    if not isinstance(raw, str) or not HEX_COLOR_PATTERN.fullmatch(raw.strip()):
        raise ThemeValidationError(f"Cor inválida em '{scope}': esperado formato #RRGGBB.")
    return raw.strip().lower()


def _complete_palette_colors(raw_colors: dict, category: str) -> dict:
    if not isinstance(raw_colors, dict):
        raise ThemeValidationError("'colors' deve ser um objeto JSON.")
    _check_safe_keys(raw_colors, COLOR_ALLOWED_KEYS, "colors")

    for req in REQUIRED_COLOR_KEYS:
        if req not in raw_colors:
            raise ThemeValidationError(f"Cor obrigatória ausente em 'colors': '{req}'.")

    parsed: dict[str, object] = {}
    for key, value in raw_colors.items():
        if key == "backgroundAlpha":
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise ThemeValidationError("'backgroundAlpha' deve ser numérico.")
            alpha = float(value)
            if not math.isfinite(alpha) or alpha < 0.2 or alpha > 1.0:
                raise ThemeValidationError("'backgroundAlpha' deve estar entre 0.2 e 1.0.")
            parsed[key] = round(alpha, 3)
        else:
            parsed[key] = _validate_hex(value, f"colors.{key}")

    is_light = category == "light"
    bg = str(parsed["backgroundOpaque"])
    surf = str(parsed["surface"])
    fg = str(parsed["foreground"])
    acc = str(parsed["accent"])

    defaults = {
        "backgroundAlpha": 0.92 if is_light else 0.85,
        "surfaceHover": darken_hex(surf, 0.05) if is_light else brighten_hex(surf, 0.06),
        "surfaceElevated": brighten_hex(surf, 0.03) if is_light else brighten_hex(surf, 0.06),
        "surfaceSelected": _mix(surf, acc, 0.16),
        "surfaceVariant": darken_hex(surf, 0.04) if is_light else brighten_hex(surf, 0.06),
        "border": _mix(surf, fg, 0.20),
        "borderSubtle": _mix(surf, fg, 0.12),
        "offWhite": _mix(fg, bg, 0.18),
        "grey": _mix(fg, bg, 0.45),
        "textMuted": _mix(fg, bg, 0.45),
        "textDisabled": _mix(fg, bg, 0.62),
        "red": "#b82844" if is_light else "#f38ba8",
        "green": "#1e703e" if is_light else "#a6e3a1",
        "yellow": "#8f5800" if is_light else "#f9e2af",
        "blue": acc if is_light else acc,
        "pink": "#b8246b" if is_light else "#f5c2e7",
        "violet": "#6d41b8" if is_light else "#bd93f9",
        "cyan": "#006f80" if is_light else "#8be9fd",
        "orange": "#aa421e" if is_light else "#fab387",
        "accentMuted": _mix(surf, acc, 0.24),
        "selectionAccent": acc,
        "heroBackdropStart": darken_hex(bg, 0.05) if is_light else darken_hex(bg, 0.08),
        "heroBackdropCenter": bg,
        "heroBackdropEnd": darken_hex(bg, 0.09) if is_light else "#07090e",
    }
    for k, v in defaults.items():
        parsed.setdefault(k, v)
    return parsed


def _validate_functional_accents(raw: object) -> dict[str, str] | None:
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ThemeValidationError("'functionalAccents' deve ser um objeto JSON.")
    _check_safe_keys(raw, set(FUNCTIONAL_ACCENT_KEYS), "functionalAccents")
    return {str(k): _validate_hex(v, f"functionalAccents.{k}") for k, v in raw.items()}


def _validate_ansi(raw: object) -> dict | None:
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ThemeValidationError("'ansi' deve ser um objeto JSON.")
    _check_safe_keys(raw, ANSI_ALLOWED_KEYS, "ansi")
    out: dict[str, object] = {}
    if "palette" in raw:
        pal = raw["palette"]
        if not isinstance(pal, list) or len(pal) != 16:
            raise ThemeValidationError("'ansi.palette' deve conter exatamente 16 cores #RRGGBB.")
        out["palette"] = [_validate_hex(c, f"ansi.palette[{idx}]") for idx, c in enumerate(pal)]
    for k in ANSI_ALLOWED_KEYS - {"palette"}:
        if k in raw:
            out[k] = _validate_hex(raw[k], f"ansi.{k}")
    return out or None


def _check_json_depth(node: object, depth: int = 0) -> None:
    if depth > MAX_JSON_DEPTH:
        raise ThemeValidationError(
            f"Profundidade de JSON excede o limite seguro ({MAX_JSON_DEPTH})."
        )
    if isinstance(node, dict):
        for val in node.values():
            _check_json_depth(val, depth + 1)
    elif isinstance(node, list):
        for val in node:
            _check_json_depth(val, depth + 1)


def _check_reserved_collision(
    identifier: str,
    *,
    scope: str,
    reserved_official: set[str],
    reserved_legacy: set[str],
    reserved_deprecated: set[str],
    reserved_families: set[str],
) -> None:
    low = identifier.lower()
    if low in reserved_official:
        raise ThemeValidationError(
            f"ID de {scope} '{identifier}' conflita com tema oficial/dinâmico embutido."
        )
    if low in reserved_families or low in RESERVED_INTERNAL_IDS:
        raise ThemeValidationError(
            f"ID de {scope} '{identifier}' conflita com família oficial ou identificador reservado."
        )
    if low in reserved_legacy:
        raise ThemeValidationError(
            f"ID de {scope} '{identifier}' conflita com tema legado embutido."
        )
    if low in reserved_deprecated:
        raise ThemeValidationError(
            f"ID de {scope} '{identifier}' refere-se a tema depreciado/não redistribuível."
        )


def validate_theme_package(
    raw_package: object,
    *,
    reserved_official_ids: set[str] | None = None,
    reserved_legacy_ids: set[str] | None = None,
    reserved_deprecated_ids: set[str] | None = None,
    reserved_family_ids: set[str] | None = None,
) -> dict:
    """Validate and normalize a schemaVersion=1 declarative theme package."""
    if not isinstance(raw_package, dict):
        raise ThemeValidationError("Pacote de tema inválido: raiz deve ser um objeto JSON.")
    _check_json_depth(raw_package)
    _check_safe_keys(raw_package, PACKAGE_ALLOWED_KEYS, "package")

    ver = raw_package.get("schemaVersion")
    if isinstance(ver, bool) or ver != SCHEMA_VERSION:
        raise ThemeValidationError(
            f"'schemaVersion' não suportado ({ver!r}); esperado {SCHEMA_VERSION}."
        )

    reserved_official = {str(x).lower() for x in (reserved_official_ids or set())}
    reserved_legacy = {str(x).lower() for x in (reserved_legacy_ids or set())}
    reserved_deprecated = {str(x).lower() for x in (reserved_deprecated_ids or set())}
    reserved_families = {str(x).lower() for x in (reserved_family_ids or set())}

    pkg_id = _validate_id(raw_package.get("id"), "id")
    _check_reserved_collision(
        pkg_id,
        scope="pacote",
        reserved_official=reserved_official,
        reserved_legacy=reserved_legacy,
        reserved_deprecated=reserved_deprecated,
        reserved_families=reserved_families,
    )
    pkg_name = _validate_str(raw_package.get("name"), "name", required=True, max_len=80)
    author = _validate_str(raw_package.get("author"), "author", max_len=100, default="Community")
    license_id = _validate_str(raw_package.get("license"), "license", required=True, max_len=64)
    description = _validate_str(raw_package.get("description"), "description", max_len=240, default="")
    family = _validate_id(raw_package.get("family", pkg_id), "family")
    _check_reserved_collision(
        family,
        scope="família",
        reserved_official=reserved_official,
        reserved_legacy=reserved_legacy,
        reserved_deprecated=reserved_deprecated,
        reserved_families=reserved_families,
    )

    raw_variants = raw_package.get("variants")
    if not isinstance(raw_variants, dict) or not raw_variants:
        raise ThemeValidationError("'variants' deve ser um objeto não vazio.")
    if len(raw_variants) > MAX_VARIANTS_PER_PACKAGE:
        raise ThemeValidationError(f"Número de variantes excede o máximo permitido ({MAX_VARIANTS_PER_PACKAGE}).")

    variants_out: dict[str, dict] = {}
    used_variant_ids: set[str] = set()

    for var_key, var_data in raw_variants.items():
        clean_vkey = _validate_id(var_key, f"variants.{var_key}")
        if not isinstance(var_data, dict):
            raise ThemeValidationError(f"Variante '{clean_vkey}' deve ser um objeto JSON.")
        _check_safe_keys(var_data, VARIANT_ALLOWED_KEYS, f"variants.{clean_vkey}")

        default_vid = pkg_id if (len(raw_variants) == 1 or (clean_vkey == "dark" and pkg_id not in used_variant_ids)) else f"{pkg_id}-{clean_vkey}"
        vid = _validate_id(var_data.get("id", default_vid), f"variants.{clean_vkey}.id")
        _check_reserved_collision(
            vid,
            scope="variante",
            reserved_official=reserved_official,
            reserved_legacy=reserved_legacy,
            reserved_deprecated=reserved_deprecated,
            reserved_families=reserved_families,
        )
        if vid in used_variant_ids:
            raise ThemeValidationError(f"ID de variante duplicado no pacote: '{vid}'.")
        used_variant_ids.add(vid)

        variant_slug = (
            _validate_id(var_data["variant"], f"variants.{clean_vkey}.variant")
            if "variant" in var_data and var_data["variant"] is not None
            else clean_vkey
        )

        inferred_cat = "light" if clean_vkey == "light" else "dark"
        raw_cat = var_data.get("category", inferred_cat)
        if not isinstance(raw_cat, str) or raw_cat.strip().lower() not in ("dark", "light"):
            raise ThemeValidationError(f"Categoria inválida em '{clean_vkey}': use 'dark' ou 'light'.")
        category = raw_cat.strip().lower()

        default_vname = pkg_name if len(raw_variants) == 1 else f"{pkg_name} {clean_vkey.capitalize()}"
        vname = _validate_str(var_data.get("name"), f"variants.{clean_vkey}.name", max_len=80, default=default_vname)
        vdesc = _validate_str(var_data.get("description"), f"variants.{clean_vkey}.description", max_len=240, default=description or "Tema comunitário")

        colors = _complete_palette_colors(var_data.get("colors"), category)
        accent = _validate_hex(var_data.get("accent"), f"variants.{clean_vkey}.accent") if "accent" in var_data else str(colors["accent"])
        colors["accent"] = accent

        variant_entry: dict[str, object] = {
            "id": vid,
            "packageId": pkg_id,
            "family": family,
            "variant": variant_slug,
            "license": license_id,
            "author": author,
            "origin": "user",
            "schemaVersion": SCHEMA_VERSION,
            "name": vname,
            "category": category,
            "description": vdesc,
            "accent": accent,
            "colors": colors,
        }
        func_acc = _validate_functional_accents(var_data.get("functionalAccents"))
        if func_acc:
            variant_entry["functionalAccents"] = func_acc
        ansi = _validate_ansi(var_data.get("ansi"))
        if ansi:
            variant_entry["ansi"] = ansi

        variants_out[clean_vkey] = variant_entry

    normalized = {
        "schemaVersion": SCHEMA_VERSION,
        "id": pkg_id,
        "family": family,
        "name": pkg_name,
        "author": author,
        "license": license_id,
        "description": description,
        "variants": variants_out,
    }
    encoded_bytes = len(json.dumps(export_package_dict(normalized), ensure_ascii=False).encode("utf-8"))
    if encoded_bytes > MAX_NORMALIZED_OUTPUT_BYTES:
        raise ThemeValidationError(
            f"Saída normalizada do pacote excede o limite de {MAX_NORMALIZED_OUTPUT_BYTES // 1024} KiB ({encoded_bytes} bytes)."
        )
    return normalized


def _read_bounded_theme_json(path: Path, root_dir: Path | None = None) -> dict:
    if path.is_symlink():
        raise ThemeValidationError(f"Symlinks não são permitidos em pacotes de tema: {path.name}.")
    if path.parent.is_symlink():
        raise ThemeValidationError(f"Diretório pai symlink não permitido para pacote: {path.name}.")
    resolved = path.resolve()
    if root_dir is not None and not resolved.is_relative_to(root_dir.resolve()):
        raise ThemeValidationError(f"Caminho fora do diretório permitido de temas: {path}.")
    if not resolved.is_file():
        raise ThemeValidationError(f"Arquivo de tema não encontrado: {path}.")

    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    try:
        fd = os.open(os.fspath(path), flags)
    except OSError as exc:
        raise ThemeValidationError(f"Falha ao abrir arquivo de tema '{path.name}': {exc}.") from exc

    try:
        with os.fdopen(fd, "rb") as handle:
            raw_bytes = handle.read(MAX_THEME_FILE_BYTES + 1)
    except OSError as exc:
        raise ThemeValidationError(f"Falha ao ler arquivo de tema '{path.name}': {exc}.") from exc

    if len(raw_bytes) > MAX_THEME_FILE_BYTES:
        raise ThemeValidationError(
            f"Arquivo de tema '{path.name}' excede o limite de {MAX_THEME_FILE_BYTES // 1024} KiB."
        )
    try:
        raw_text = raw_bytes.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ThemeValidationError(f"Codificação UTF-8 inválida em '{path.name}': {exc}.") from exc

    try:
        parsed = json.loads(raw_text)
    except (json.JSONDecodeError, RecursionError) as exc:
        raise ThemeValidationError(f"JSON inválido em '{path.name}': {exc}.") from exc
    _check_json_depth(parsed)
    return parsed


def discover_user_themes(
    themes_dir: Path | None = None,
    *,
    reserved_official_ids: set[str] | None = None,
    reserved_legacy_ids: set[str] | None = None,
    reserved_deprecated_ids: set[str] | None = None,
    reserved_family_ids: set[str] | None = None,
    max_packages: int = MAX_USER_PACKAGES,
) -> tuple[dict[str, dict], list[dict], list[dict]]:
    """Discover, strictly validate, and deduplicate user themes deterministically."""
    root = Path(themes_dir) if themes_dir is not None else user_themes_dir()
    themes_out: dict[str, dict] = {}
    families_out: list[dict] = []
    errors_out: list[dict] = []
    if not root.is_dir():
        return themes_out, families_out, errors_out

    candidates: list[Path] = []
    try:
        for entry in sorted(root.iterdir(), key=lambda p: p.name.lower()):
            if entry.is_symlink():
                errors_out.append({"file": entry.name, "error": "Symlinks não são permitidos em temas de usuário."})
                continue
            if entry.is_file() and entry.suffix.lower() == ".json":
                candidates.append(entry)
            elif entry.is_dir():
                tj = entry / "theme.json"
                if tj.is_symlink():
                    errors_out.append({"file": f"{entry.name}/theme.json", "error": "Symlinks não são permitidos em temas de usuário."})
                elif tj.exists():
                    candidates.append(tj)
    except OSError as exc:
        errors_out.append({"file": str(root), "error": str(exc)})
        return themes_out, families_out, errors_out

    if len(candidates) > max_packages:
        errors_out.append({
            "file": str(root),
            "error": f"Número de pacotes de tema excede o limite ({max_packages}); pacotes excedentes foram ignorados.",
        })
        candidates = candidates[:max_packages]

    seen_pkg_ids: set[str] = set()
    seen_families: set[str] = set()
    for cand in candidates:
        try:
            raw = _read_bounded_theme_json(cand, root_dir=root)
            pkg = validate_theme_package(
                raw,
                reserved_official_ids=reserved_official_ids,
                reserved_legacy_ids=reserved_legacy_ids,
                reserved_deprecated_ids=reserved_deprecated_ids,
                reserved_family_ids=reserved_family_ids,
            )
            pkg_id = pkg["id"]
            if pkg_id in seen_pkg_ids:
                raise ThemeValidationError(f"ID de pacote duplicado '{pkg_id}' em '{cand.name}'.")
            variant_entries = pkg["variants"]
            conflict = [v["id"] for v in variant_entries.values() if v["id"] in themes_out]
            if conflict:
                raise ThemeValidationError(f"ID(s) de variante duplicado(s) '{', '.join(conflict)}' em '{cand.name}'.")
            fam_id = pkg["family"]
            if fam_id in seen_families:
                raise ThemeValidationError(f"ID de família duplicado '{fam_id}' em '{cand.name}'.")
            seen_pkg_ids.add(pkg_id)
            seen_families.add(fam_id)

            var_ids: list[str] = []
            var_labels: list[str] = []
            for vkey, vdata in variant_entries.items():
                vcopy = dict(vdata)
                vcopy["sourcePath"] = str(cand)
                themes_out[vcopy["id"]] = vcopy
                var_ids.append(vcopy["id"])
                var_labels.append(vkey.capitalize())

            if len(var_ids) > 1:
                families_out.append({
                    "id": pkg["family"],
                    "name": pkg["name"],
                    "variants": var_ids,
                    "labels": var_labels,
                    "defaultId": var_ids[0],
                    "origin": "user",
                    "accent": themes_out[var_ids[0]]["accent"],
                })
        except ThemeValidationError as exc:
            errors_out.append({"file": cand.name, "error": str(exc)})

    return themes_out, families_out, errors_out


def import_theme_package(
    source_path: Path | str,
    themes_dir: Path | None = None,
    *,
    reserved_official_ids: set[str] | None = None,
    reserved_legacy_ids: set[str] | None = None,
    reserved_deprecated_ids: set[str] | None = None,
    reserved_family_ids: set[str] | None = None,
    overwrite: bool = False,
) -> dict:
    """Validate an external theme JSON file and install it safely inside XDG user themes dir."""
    src = Path(source_path)
    if src.is_symlink():
        raise ThemeValidationError("Symlinks não podem ser importados como tema.")
    raw = _read_bounded_theme_json(src, root_dir=None)
    pkg = validate_theme_package(
        raw,
        reserved_official_ids=reserved_official_ids,
        reserved_legacy_ids=reserved_legacy_ids,
        reserved_deprecated_ids=reserved_deprecated_ids,
        reserved_family_ids=reserved_family_ids,
    )
    root = Path(themes_dir) if themes_dir is not None else user_themes_dir()
    root.mkdir(parents=True, exist_ok=True)
    root_resolved = root.resolve()

    target = (root / f"{pkg['id']}.json")
    if target.is_symlink():
        raise ThemeValidationError(f"Destino de importação '{target.name}' é um symlink inseguro.")
    target_resolved = target.resolve()
    if not target_resolved.is_relative_to(root_resolved):
        raise ThemeValidationError("Caminho de destino inseguro.")

    # Inspect already installed packages before mutating disk so collisions fail before install.
    existing_themes, _, _ = discover_user_themes(
        root,
        reserved_official_ids=reserved_official_ids,
        reserved_legacy_ids=reserved_legacy_ids,
        reserved_deprecated_ids=reserved_deprecated_ids,
        reserved_family_ids=reserved_family_ids,
    )
    previous_variant_ids: list[str] = []
    for vid, vinfo in existing_themes.items():
        same_pkg = vinfo.get("packageId") == pkg["id"]
        src_path = Path(str(vinfo.get("sourcePath", "")))
        if same_pkg:
            previous_variant_ids.append(vid)
            # An explicit --overwrite must ONLY replace its canonical target file, not shadow a different file.
            if not overwrite:
                raise ThemeValidationError(
                    f"Tema '{pkg['id']}' já está instalado (use --overwrite para substituir)."
                )
            if src_path.resolve() != target_resolved:
                raise ThemeValidationError(
                    f"Pacote '{pkg['id']}' já existe em outro caminho ('{src_path.name}'); remoção manual necessária."
                )
            continue
        if vid in {v["id"] for v in pkg["variants"].values()}:
            raise ThemeValidationError(
                f"Variante '{vid}' já existe no pacote comunitário '{vinfo.get('packageId', '?')}'."
            )
        if vinfo.get("family") == pkg["family"]:
            raise ThemeValidationError(
                f"Família '{pkg['family']}' já existe no pacote comunitário '{vinfo.get('packageId', '?')}'."
            )

    if target.exists() and not overwrite:
        raise ThemeValidationError(f"Tema '{pkg['id']}' já está instalado (use --overwrite para substituir).")

    serializable = export_package_dict(pkg)
    content = json.dumps(serializable, indent=2, ensure_ascii=False) + "\n"
    atomic_write_text(target, content, reject_symlink=True)
    new_variant_ids = [v["id"] for v in pkg["variants"].values()]
    removed_variants = [vid for vid in previous_variant_ids if vid not in new_variant_ids]
    return {
        "package": serializable,
        "path": str(target),
        "removed_variant_ids": removed_variants,
        "variant_ids": new_variant_ids,
    }


def export_package_dict(pkg_or_theme: dict) -> dict:
    """Normalize a validated package or single built-in theme dict into schemaVersion=1 JSON."""
    if "variants" in pkg_or_theme and "schemaVersion" in pkg_or_theme:
        clean_variants = {}
        for vkey, vdata in pkg_or_theme["variants"].items():
            entry: dict[str, object] = {
                "id": vdata["id"],
                "name": vdata["name"],
                "category": vdata["category"],
                "description": vdata.get("description", ""),
                "accent": vdata["accent"],
                "colors": dict(vdata["colors"]),
            }
            if vdata.get("functionalAccents"):
                entry["functionalAccents"] = dict(vdata["functionalAccents"])
            if vdata.get("ansi"):
                entry["ansi"] = dict(vdata["ansi"])
            clean_variants[vkey] = entry
        return {
            "schemaVersion": SCHEMA_VERSION,
            "id": pkg_or_theme["id"],
            "family": pkg_or_theme.get("family", pkg_or_theme["id"]),
            "name": pkg_or_theme["name"],
            "author": pkg_or_theme.get("author", "Community"),
            "license": pkg_or_theme.get("license", "MIT"),
            "description": pkg_or_theme.get("description", ""),
            "variants": clean_variants,
        }

    tid = _validate_id(pkg_or_theme.get("id", "exported-theme"), "export.id")
    vkey = _validate_id(pkg_or_theme.get("variant", pkg_or_theme.get("category", "dark")), "export.variant")
    variant_obj: dict[str, object] = {
        "id": tid,
        "name": str(pkg_or_theme.get("name", tid)),
        "category": "light" if pkg_or_theme.get("category") == "light" else "dark",
        "description": str(pkg_or_theme.get("description", "")),
        "accent": str(pkg_or_theme.get("accent") or pkg_or_theme.get("colors", {}).get("accent", "#36d9e7")).lower(),
        "colors": dict(pkg_or_theme.get("colors", {})),
    }
    if pkg_or_theme.get("functionalAccents"):
        variant_obj["functionalAccents"] = dict(pkg_or_theme["functionalAccents"])
    if pkg_or_theme.get("ansi"):
        variant_obj["ansi"] = dict(pkg_or_theme["ansi"])
    return {
        "schemaVersion": SCHEMA_VERSION,
        "id": tid,
        "family": str(pkg_or_theme.get("family") or tid),
        "name": str(pkg_or_theme.get("name", tid)),
        "author": str(pkg_or_theme.get("author", "Lume Shell")),
        "license": str(pkg_or_theme.get("license", "MIT")),
        "description": str(pkg_or_theme.get("description", "")),
        "variants": {vkey: variant_obj},
    }


def remove_user_theme(identifier: str, themes_dir: Path | None = None) -> dict:
    """Safely remove a user-installed theme package inside XDG user themes directory."""
    clean = _validate_id(identifier, "remove-theme")
    root = Path(themes_dir) if themes_dir is not None else user_themes_dir()
    if not root.is_dir():
        raise ThemeValidationError(f"Tema de usuário '{clean}' não encontrado.")

    user_themes, _, _ = discover_user_themes(root)
    target_files: set[Path] = set()
    pkg_file = root / f"{clean}.json"
    pkg_dir_file = root / clean / "theme.json"
    if pkg_file.is_symlink() or pkg_dir_file.is_symlink():
        raise ThemeValidationError(f"Arquivo de tema '{clean}' é um symlink e não pode ser removido automaticamente.")
    if pkg_file.is_file():
        target_files.add(pkg_file)
    elif pkg_dir_file.is_file():
        target_files.add(pkg_dir_file)
    elif clean in user_themes and user_themes[clean].get("sourcePath"):
        cand = Path(str(user_themes[clean]["sourcePath"]))
        if cand.is_symlink():
            raise ThemeValidationError(f"Arquivo de tema '{cand.name}' é um symlink.")
        target_files.add(cand)
    else:
        for info in user_themes.values():
            if info.get("packageId") == clean or info.get("family") == clean:
                cand = Path(str(info.get("sourcePath", "")))
                if cand.is_file() and not cand.is_symlink():
                    target_files.add(cand)

    if not target_files:
        raise ThemeValidationError(f"Tema instalado pelo usuário '{clean}' não encontrado.")

    removed_paths: list[str] = []
    removed_variant_ids: set[str] = set()
    root_resolved = root.resolve()
    resolved_targets: set[str] = set()
    for target in sorted(target_files):
        resolved = target.resolve()
        if not resolved.is_relative_to(root_resolved):
            raise ThemeValidationError(f"Caminho fora do diretório de temas do usuário: {target}")
        resolved_targets.add(str(resolved))
        resolved.unlink()
        removed_paths.append(str(resolved))
        if resolved.name == "theme.json" and resolved.parent != root_resolved:
            try:
                if not any(resolved.parent.iterdir()):
                    resolved.parent.rmdir()
            except OSError:
                pass
    for vid, info in user_themes.items():
        sp = info.get("sourcePath")
        if sp and str(Path(str(sp)).resolve()) in resolved_targets:
            removed_variant_ids.add(vid)
    if clean in user_themes:
        removed_variant_ids.add(clean)
    return {"id": clean, "removed": removed_paths, "removed_variant_ids": sorted(removed_variant_ids)}

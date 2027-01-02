"""Centralized adapter catalog, strict opt-in preferences validation, and authorization policy."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re

from .ownership import (
    atomic_write_text,
    get_ownership_record,
    has_explicit_lume_marker,
    ownership_file_path,
)

PREFS_SCHEMA_VERSION = 1

ADAPTER_CATALOG = (
    {"id": "gtk3", "name": "GTK 3", "category": "toolkits", "description": "Tema gerado e Preferências GTK 3", "restartRequired": True, "supportsRestore": True},
    {"id": "gtk4", "name": "GTK 4", "category": "toolkits", "description": "Tema GTK 4 e color-scheme GSettings", "restartRequired": True, "supportsRestore": True},
    {"id": "libadwaita", "name": "Libadwaita", "category": "toolkits", "description": "Bloco CSS gerenciado e accent GSettings", "restartRequired": True, "supportsRestore": True},
    {"id": "qt", "name": "Qt 5 / Qt 6", "category": "toolkits", "description": "Aplicar o tema do Lume aos aplicativos Qt (qtengine/qt6ct/KDE e environment.d); pode afetar outras sessões deste usuário.", "restartRequired": True, "supportsRestore": True},
    {"id": "kitty", "name": "Kitty", "category": "terminals", "description": "Paleta ANSI 16 cores e remote-control restrito por socket", "restartRequired": False, "supportsRestore": True},
    {"id": "ghostty", "name": "Ghostty", "category": "terminals", "description": "Tema de terminal e broadcast OSC ao vivo", "restartRequired": False, "supportsRestore": True},
    {"id": "hyprland", "name": "Hyprland", "category": "compositors", "description": "Bordas, grupos e realce em tempo real via theme.lua", "restartRequired": False, "supportsRestore": True},
    {"id": "hyprlock", "name": "Hyprlock", "category": "compositors", "description": "Variáveis de cor para tela de bloqueio", "restartRequired": False, "supportsRestore": True},
    {"id": "mango", "name": "MangoWC", "category": "compositors", "description": "Decoradores de abas/grupos em config.conf", "restartRequired": False, "supportsRestore": True},
    {"id": "labwc", "name": "labwc", "category": "compositors", "description": "themerc-override e recarga segura de decorações", "restartRequired": False, "supportsRestore": True},
    {"id": "sway", "name": "Sway / SwayFX", "category": "compositors", "description": "Cores de bordas e janelas via ~/.cache/sway/theme.conf", "restartRequired": False, "supportsRestore": True},
    {"id": "regreet", "name": "ReGreet", "category": "system", "description": "Wallpaper e CSS compartilhados do greeter (sem reiniciar)", "restartRequired": False, "supportsRestore": False},
    {"id": "btop", "name": "Btop", "category": "terminals", "description": "Gerador de chameleon.theme e seleção no btop.conf", "restartRequired": True, "supportsRestore": True},
    {"id": "mousepad", "name": "Mousepad (GtkSourceView)", "category": "toolkits", "description": "Esquema chameleon.xml em gtksourceview-4 e color-scheme do Mousepad", "restartRequired": True, "supportsRestore": True},
    {"id": "fastfetch", "name": "Fastfetch", "category": "terminals", "description": "Cores de logo, títulos e chaves no config.jsonc", "restartRequired": False, "supportsRestore": True},
    {"id": "omarchy", "name": "Omarchy", "category": "system", "description": "colors.toml e qtengine.colors quando gerenciados pelo Lume", "restartRequired": False, "supportsRestore": True},
    {"id": "fluxer", "name": "Fluxer", "category": "apps", "description": "Gera fluxer-theme.css em state/lume-shell para colar em Custom CSS Overrides", "restartRequired": False, "supportsRestore": True},
)
EXTERNAL_ADAPTER_IDS = tuple(item["id"] for item in ADAPTER_CATALOG)
ADAPTER_CATALOG_MAP = {item["id"]: item for item in ADAPTER_CATALOG}

_GTK4_MANAGED_BEGIN = "/* BEGIN Lume Shell libadwaita integration */"


def _read_text_quiet(path: Path) -> str:
    try:
        if path.is_symlink() or not path.is_file():
            return ""
        return path.read_text(encoding="utf-8", errors="ignore")
    except OSError:
        return ""


def _parse_strict_prefs_file(path: Path) -> tuple[dict[str, bool] | None, list[str], list[str], bool]:
    """Parse adapter-preferences.json strictly without legacy fallback or lossy bool coercion.

    Returns (parsed_prefs_or_None_on_fatal_error, errors, warnings, file_present).
    """
    if not path.exists() and not path.is_symlink():
        return None, [], [], False
    if path.is_symlink():
        return None, [f"Arquivo de preferências é um symlink inesperado: {path}"], [], True
    if not path.is_file():
        return None, [f"Caminho de preferências não é um arquivo regular: {path}"], [], True

    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        return None, [f"Falha ao ler preferências '{path.name}': {exc}"], [], True

    if not isinstance(raw, dict):
        return None, [f"Formato inválido em '{path.name}': raiz deve ser objeto JSON."], [], True

    errors: list[str] = []
    warnings: list[str] = []

    if "version" in raw:
        ver = raw.get("version")
        if isinstance(ver, bool) or ver != PREFS_SCHEMA_VERSION:
            return (
                None,
                [f"Versão de schema não suportada em '{path.name}': {ver!r}."],
                warnings,
                True,
            )
        raw_adapters = raw.get("adapters")
        if not isinstance(raw_adapters, dict):
            return (
                None,
                [f"Campo 'adapters' ausente ou inválido em '{path.name}'."],
                warnings,
                True,
            )
    else:
        raw_adapters = raw.get("adapters") if "adapters" in raw else raw
        if not isinstance(raw_adapters, dict):
            return (
                None,
                [f"Estrutura de preferências inválida em '{path.name}'."],
                warnings,
                True,
            )

    parsed = {aid: False for aid in EXTERNAL_ADAPTER_IDS}
    for key, val in raw_adapters.items():
        if key == "gtk" and not any(k in raw_adapters for k in ("gtk3", "gtk4", "libadwaita")):
            if isinstance(val, bool):
                parsed["gtk3"] = parsed["gtk4"] = parsed["libadwaita"] = val
            else:
                errors.append(
                    f"Valor booleano inválido para adaptador legado 'gtk': {val!r}; mantido desativado."
                )
            continue
        if key not in ADAPTER_CATALOG_MAP:
            warnings.append(f"Adaptador desconhecido em '{path.name}' ignorado: '{key}'.")
            continue
        if not isinstance(val, bool):
            errors.append(
                f"Valor booleano inválido para '{key}' ({val!r}); tratado conservadoramente como desativado."
            )
            parsed[key] = False
            continue
        parsed[key] = val

    return parsed, errors, warnings, True


def inspect_adapter_evidence(
    adapter_id: str,
    *,
    prior_state: dict,
    state_dir: Path,
    cfg_home: Path,
    kitty_config_path: Path,
    ghostty_config_path: Path,
    hypr_theme_lua: Path,
    hyprlock_colors_conf: Path,
    mango_config_path: Path,
    fastfetch_config_path: Path,
    omarchy_colors_path: Path,
    regreet_share_dir: Path,
) -> tuple[str, str]:
    """Classify non-consented on-disk evidence WITHOUT granting consent.

    Returns (evidence_state, ownership_certainty):
      evidence_state in: 'awaiting_consent', 'ambiguous', 'third_party', 'fresh'
      ownership_certainty in: 'verified_lume', 'legacy_lume', 'mixed', 'ambiguous', 'external', 'none'
    """
    # 1. Explicit ownership record from hardened Lume runs
    has_ownership_store = ownership_file_path(state_dir).is_file()
    if has_ownership_store:
        dest_map = {
            "kitty": kitty_config_path,
            "ghostty": ghostty_config_path,
            "hyprland": hypr_theme_lua,
            "hyprlock": hyprlock_colors_conf,
            "mango": mango_config_path,
            "fastfetch": fastfetch_config_path,
            "omarchy": omarchy_colors_path,
            "fluxer": state_dir / "fluxer-theme.css",
            "labwc": cfg_home / "labwc" / "themerc-override",
            "sway": Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "sway" / "theme.conf",
            "btop": cfg_home / "btop" / "btop.conf",
            "mousepad": Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share")) / "gtksourceview-4" / "styles" / "chameleon.xml",
            "gtk3": cfg_home / "gtk-3.0" / "settings.ini",
            "gtk4": cfg_home / "gtk-4.0" / "settings.ini",
            "libadwaita": cfg_home / "gtk-4.0" / "lume-libadwaita.css",
            "qt": cfg_home / "kdeglobals",
        }
        cand_dest = dest_map.get(adapter_id)
        if cand_dest and get_ownership_record(state_dir, adapter_id, cand_dest) is not None:
            return "awaiting_consent", "verified_lume"

    def _prior_sync_ok(key: str) -> bool:
        entry = prior_state.get(key)
        return isinstance(entry, dict) and entry.get("ok") is True

    if adapter_id == "kitty":
        txt = _read_text_quiet(kitty_config_path)
        if "# BEGIN Lume Shell theme integration" in txt or "# BEGIN Quickshell theme integration" in txt:
            return "awaiting_consent", "legacy_lume"
        if txt:
            return "third_party", "external"
        return ("awaiting_consent", "legacy_lume") if _prior_sync_ok("kitty") else ("fresh", "none")

    if adapter_id == "ghostty":
        txt = _read_text_quiet(ghostty_config_path)
        m = re.search(r"^\s*theme\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        if val.startswith("lume-user-") or val in ("lume-original", "lume-original-light", "lume-original-oled"):
            theme_file = ghostty_config_path.parent / "themes" / val
            if has_explicit_lume_marker(_read_text_quiet(theme_file)) or _prior_sync_ok("ghostty"):
                return "awaiting_consent", "legacy_lume"
            return "ambiguous", "ambiguous"
        if val == "chameleon":
            theme_file = ghostty_config_path.parent / "themes" / "chameleon"
            if has_explicit_lume_marker(_read_text_quiet(theme_file)) or _prior_sync_ok("ghostty"):
                return "awaiting_consent", "legacy_lume"
            return "ambiguous", "ambiguous"
        if val:
            return "third_party", "external"
        return ("third_party", "external") if txt else ("fresh", "none")

    if adapter_id == "hyprland":
        txt = _read_text_quiet(hypr_theme_lua)
        if txt:
            if has_explicit_lume_marker(txt):
                return "awaiting_consent", "legacy_lume"
            if "Generated by" in txt:
                return "ambiguous", "ambiguous"
            return "third_party", "external"
        return ("awaiting_consent", "legacy_lume") if _prior_sync_ok("hyprland") else ("fresh", "none")

    if adapter_id == "hyprlock":
        txt = _read_text_quiet(hyprlock_colors_conf)
        if txt:
            if has_explicit_lume_marker(txt):
                return "awaiting_consent", "legacy_lume"
            return "ambiguous", "ambiguous"
        return "fresh", "none"

    if adapter_id == "labwc":
        txt = _read_text_quiet(cfg_home / "labwc" / "themerc-override")
        if txt:
            if has_explicit_lume_marker(txt):
                return "awaiting_consent", "legacy_lume"
            if "Generated by" in txt or "Lume" in txt or "Quickshell" in txt:
                return "ambiguous", "ambiguous"
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "sway":
        sway_theme = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "sway" / "theme.conf"
        txt = _read_text_quiet(sway_theme)
        if txt:
            if has_explicit_lume_marker(txt):
                return "awaiting_consent", "legacy_lume"
            if "Generated by" in txt or "Lume" in txt:
                return "ambiguous", "ambiguous"
            return "third_party", "external"
        return ("awaiting_consent", "legacy_lume") if _prior_sync_ok("sway") else ("fresh", "none")

    if adapter_id in ("gtk3", "gtk4"):
        sub = "gtk-3.0" if adapter_id == "gtk3" else "gtk-4.0"
        ini_txt = _read_text_quiet(cfg_home / sub / "settings.ini")
        m = re.search(r"^\s*gtk-theme-name\s*=\s*(.+?)\s*$", ini_txt, flags=re.MULTILINE)
        val = m.group(1).strip().lower() if m else ""
        if val.startswith("lume-shell-"):
            return "awaiting_consent", "legacy_lume"
        if val == "chameleon":
            if _prior_sync_ok(adapter_id) or _prior_sync_ok("gtk"):
                return "awaiting_consent", "legacy_lume"
            return "ambiguous", "ambiguous"
        if val:
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "libadwaita":
        adw_txt = _read_text_quiet(cfg_home / "gtk-4.0" / "lume-libadwaita.css")
        entry_txt = _read_text_quiet(cfg_home / "gtk-4.0" / "gtk.css")
        if (_GTK4_MANAGED_BEGIN in entry_txt or "Quickshell Theme Manager: libadwaita" in entry_txt) and has_explicit_lume_marker(adw_txt or entry_txt):
            return "awaiting_consent", "legacy_lume"
        if adw_txt:
            return ("awaiting_consent", "legacy_lume") if has_explicit_lume_marker(adw_txt) else ("ambiguous", "ambiguous")
        if entry_txt:
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "qt":
        qte_scheme = _read_text_quiet(cfg_home / "qtengine" / "lume.colors")
        kde_txt = _read_text_quiet(cfg_home / "kdeglobals")
        qt6_txt = _read_text_quiet(cfg_home / "qt6ct" / "qt6ct.conf")
        qt5_txt = _read_text_quiet(cfg_home / "qt5ct" / "qt5ct.conf")
        kv_txt = _read_text_quiet(cfg_home / "Kvantum" / "kvantum.kvconfig")
        if has_explicit_lume_marker(qte_scheme):
            return "awaiting_consent", "legacy_lume"
        for ver_dir in ("qt6ct", "qt5ct"):
            ch_txt = _read_text_quiet(cfg_home / ver_dir / "colors" / "Chameleon.colors")
            if has_explicit_lume_marker(ch_txt):
                return "awaiting_consent", "legacy_lume"
        if "ColorScheme=Lume" in kde_txt or "Chameleon.colors" in qt6_txt or "Chameleon.colors" in qt5_txt or "theme=chameleon" in kv_txt:
            return ("awaiting_consent", "legacy_lume") if _prior_sync_ok("qt") else ("ambiguous", "ambiguous")
        if kde_txt or qt6_txt or qt5_txt or kv_txt:
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "btop":
        conf_txt = _read_text_quiet(cfg_home / "btop" / "btop.conf")
        theme_txt = _read_text_quiet(cfg_home / "btop" / "themes" / "chameleon.theme")
        m = re.search(r'^\s*color_theme\s*=\s*"?([^"\n]+)"?', conf_txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        if has_explicit_lume_marker(theme_txt) and val == "chameleon":
            return "awaiting_consent", "legacy_lume"
        if val == "chameleon" or theme_txt:
            return ("awaiting_consent", "legacy_lume") if _prior_sync_ok("btop") else ("ambiguous", "ambiguous")
        if conf_txt:
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "mousepad":
        data_home = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share"))
        xml_path = data_home / "gtksourceview-4" / "styles" / "chameleon.xml"
        xml_txt = _read_text_quiet(xml_path)
        if xml_txt:
            if has_explicit_lume_marker(xml_txt):
                return "awaiting_consent", "legacy_lume"
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "omarchy":
        txt = _read_text_quiet(omarchy_colors_path)
        if txt:
            if has_explicit_lume_marker(txt):
                return "awaiting_consent", "legacy_lume"
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "fluxer":
        txt = _read_text_quiet(state_dir / "fluxer-theme.css")
        if txt:
            if has_explicit_lume_marker(txt):
                return "awaiting_consent", "legacy_lume"
            return "third_party", "external"
        return "fresh", "none"

    if adapter_id == "regreet":
        css = _read_text_quiet(regreet_share_dir / "regreet.css")
        if css:
            return ("awaiting_consent", "legacy_lume") if _prior_sync_ok("regreet") else ("ambiguous", "ambiguous")
        return "fresh", "none"

    if adapter_id in ("mango", "fastfetch"):
        target = mango_config_path if adapter_id == "mango" else fastfetch_config_path
        if target.is_file():
            return ("awaiting_consent", "legacy_lume") if _prior_sync_ok(adapter_id) else ("third_party", "external")
        return "fresh", "none"

    return "fresh", "none"


def load_adapter_preferences_report(
    prefs_file: Path,
    *,
    legacy_prefs_files: tuple[Path, ...] = (),
    prior_state: dict | None = None,
    evidence_fn=None,
) -> dict:
    """Load opt-in adapter preferences strictly & conservatively.

    Confirmed consent ONLY comes from valid explicit boolean values in an
    adapter-preferences.json file (current or migrated legacy sibling).
    Corrupted preference files NEVER fall back to legacy detection or enable adapters.
    """
    parsed, errors, warnings, file_present = _parse_strict_prefs_file(prefs_file)
    if file_present:
        if parsed is None:
            # Corrupted or schema-invalid preference file: fail closed cleanly.
            defaults = {aid: False for aid in EXTERNAL_ADAPTER_IDS}
            consent = {aid: "disabled" for aid in EXTERNAL_ADAPTER_IDS}
            return {
                "prefs": defaults,
                "consent": consent,
                "source": "invalid",
                "hadFile": True,
                "errors": errors,
                "warnings": warnings,
            }
        consent = {}
        for aid in EXTERNAL_ADAPTER_IDS:
            consent[aid] = "confirmed" if parsed[aid] else "disabled"
        return {
            "prefs": parsed,
            "consent": consent,
            "source": "prefs_file",
            "hadFile": True,
            "errors": errors,
            "warnings": warnings,
        }

    # No current adapter-preferences.json: check read-only legacy sibling preferences.
    for leg in legacy_prefs_files:
        leg_parsed, leg_err, leg_warn, leg_present = _parse_strict_prefs_file(leg)
        if leg_present:
            if leg_parsed is not None:
                return {
                    "prefs": leg_parsed,
                    "consent": {aid: ("confirmed" if leg_parsed[aid] else "disabled") for aid in EXTERNAL_ADAPTER_IDS},
                    "source": "migrated_legacy_prefs",
                    "hadFile": True,
                    "errors": leg_err,
                    "warnings": leg_warn,
                }
            # Corrupted legacy prefs file: fail conservatively!
            return {
                "prefs": {aid: False for aid in EXTERNAL_ADAPTER_IDS},
                "consent": {aid: "disabled" for aid in EXTERNAL_ADAPTER_IDS},
                "source": "invalid",
                "hadFile": True,
                "errors": leg_err,
                "warnings": leg_warn,
            }

    # No preference file anywhere -> NEVER auto-enable on upgrade from heuristics/history!
    defaults = {aid: False for aid in EXTERNAL_ADAPTER_IDS}
    consent = {}
    ownership_map = {}
    for aid in EXTERNAL_ADAPTER_IDS:
        if evidence_fn is not None:
            ev_state, own_cert = evidence_fn(aid)
            consent[aid] = ev_state
            ownership_map[aid] = own_cert
        else:
            consent[aid] = "fresh"
            ownership_map[aid] = "none"
    return {
        "prefs": defaults,
        "consent": consent,
        "ownershipCertainty": ownership_map,
        "source": "absent",
        "hadFile": False,
        "errors": [],
        "warnings": [],
    }


def save_adapter_preferences_file(prefs: dict[str, bool], prefs_file: Path) -> dict[str, bool]:
    normalized: dict[str, bool] = {}
    for aid in EXTERNAL_ADAPTER_IDS:
        val = prefs.get(aid, False)
        normalized[aid] = bool(val) if isinstance(val, bool) else False
    payload = {"version": PREFS_SCHEMA_VERSION, "adapters": normalized}
    atomic_write_text(
        prefs_file,
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n",
        reject_symlink=True,
    )
    return normalized


def authorize_adapter_operation(
    adapter_id: str,
    *,
    prefs: dict[str, bool],
    action: str = "sync",
    explicit_authorize: bool = False,
) -> tuple[bool, str | None]:
    """Centralized opt-in policy check for every external adapter entry point."""
    aid = str(adapter_id or "").strip().lower()
    if aid not in ADAPTER_CATALOG_MAP:
        return False, f"Adaptador desconhecido: '{aid}'."
    if explicit_authorize and action == "sync-regreet":
        return True, None
    if not bool(prefs.get(aid, False)):
        if action == "retry":
            return (
                False,
                f"Integração '{aid}' está desativada (opt-in). Ative-a explicitamente antes de reaplicar.",
            )
        return (
            False,
            f"Integração '{aid}' está desativada (opt-in) e não modificará configurações externas.",
        )
    return True, None

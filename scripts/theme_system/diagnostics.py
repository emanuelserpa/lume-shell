"""Strictly read-only diagnostics, destination/ownership inspection, and reporting."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil

from theme_schema import user_themes_dir

from .ownership import (
    check_standalone_write_permission,
    get_ownership_record,
    has_explicit_lume_marker,
    is_lume_mousepad_xml,
)
from .preferences import ADAPTER_CATALOG


def _read_text_quiet(path: Path) -> str:
    try:
        if path.is_symlink() or not path.is_file():
            return ""
        return path.read_text(encoding="utf-8")
    except Exception:
        return ""


def detect_compositor_info() -> dict:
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
    elif os.environ.get("SWAYSOCK") or "sway" in desktop_parts or "swayfx" in desktop_parts:
        detected = "sway"
    elif desktop_parts:
        detected = desktop_parts[0]
    return {
        "detected": detected,
        "sessionType": session_type or "unknown",
        "xdgCurrentDesktop": desktop or None,
    }


def adapter_destination_and_ownership(
    adapter_id: str,
    cfg_home: Path,
    *,
    state_dir: Path,
    kitty_config_path: Path,
    kitty_theme_file: Path,
    ghostty_config_path: Path,
    hypr_cache_dir: Path,
    hypr_theme_lua: Path,
    hyprlock_colors_conf: Path,
    mango_config_path: Path,
    fastfetch_config_path: Path,
    omarchy_colors_path: Path,
    regreet_share_dir: Path,
    is_lume_gtk_theme_fn,
    strip_gtk4_block_fn,
    gtk4_managed_begin: str,
    detect_qt_env_fn,
    is_hyprland_session_fn,
    is_external_omarchy_fn,
) -> tuple[str, str, bool, str, list[str], list[str]]:
    """Return (destination, ownership, available, detected_summary, missing_deps, conflicts) read-only."""
    missing: list[str] = []
    conflicts: list[str] = []
    if adapter_id == "gtk3":
        ini = cfg_home / "gtk-3.0" / "settings.ini"
        txt = _read_text_quiet(ini)
        m = re.search(r"^\s*gtk-theme-name\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        has_rec = get_ownership_record(state_dir, "gtk3", ini) is not None
        own = "lume-managed" if (has_rec or is_lume_gtk_theme_fn(val)) else ("user" if val else "none")
        if ini.is_symlink():
            conflicts.append(f"'{ini}' é um symlink inesperado.")
        avail = (cfg_home / "gtk-3.0").is_dir() or shutil.which("gtk-launch") is not None or (Path.home() / ".themes").is_dir()
        return str(ini), own, bool(avail), val or "unconfigured", missing, conflicts
    if adapter_id == "gtk4":
        ini = cfg_home / "gtk-4.0" / "settings.ini"
        txt = _read_text_quiet(ini)
        m = re.search(r"^\s*gtk-theme-name\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        has_rec = get_ownership_record(state_dir, "gtk4", ini) is not None
        own = "lume-managed" if (has_rec or is_lume_gtk_theme_fn(val)) else ("user" if val else "none")
        if ini.is_symlink():
            conflicts.append(f"'{ini}' é um symlink inesperado.")
        return str(ini), own, bool((cfg_home / "gtk-4.0").is_dir() or ini.is_file() or shutil.which("gsettings")), val or "unconfigured", missing, conflicts
    if adapter_id == "libadwaita":
        adw_css = cfg_home / "gtk-4.0" / "lume-libadwaita.css"
        entry = cfg_home / "gtk-4.0" / "gtk.css"
        entry_txt = _read_text_quiet(entry)
        has_block = gtk4_managed_begin in entry_txt
        has_user = bool(strip_gtk4_block_fn(entry_txt))
        allowed, _, reason = check_standalone_write_permission(state_dir, "libadwaita", adw_css)
        if adw_css.exists() and not allowed and reason:
            conflicts.append(reason)
        own = "mixed" if (has_block and has_user) else ("lume-managed" if (adw_css.is_file() and allowed) or has_block else ("user" if (entry.is_file() or adw_css.exists()) else "none"))
        if not shutil.which("gsettings"):
            missing.append("gsettings")
        return str(adw_css), own, bool(shutil.which("gsettings") or (cfg_home / "gtk-4.0").is_dir()), ("managed @import active" if has_block else "unconfigured"), missing, conflicts
    if adapter_id == "qt":
        env = detect_qt_env_fn(config_home=cfg_home)
        missing.extend(env.get("missing_plugins", []))
        backends = env.get("backends", [])
        kde_txt = _read_text_quiet(cfg_home / "kdeglobals")
        own = "mixed" if ("ColorScheme=Lume" in kde_txt and "[KFileDialog" in kde_txt) else ("lume-managed" if "ColorScheme=Lume" in kde_txt or "qt6ct" in backends or "qt5ct" in backends or "qtengine" in backends else "none")
        return str(cfg_home / "qt6ct" / "qt6ct.conf"), own, bool(backends or shutil.which("qt6ct") or shutil.which("qt5ct")), ", ".join(backends) or "unconfigured", missing, conflicts
    if adapter_id == "kitty":
        txt = _read_text_quiet(kitty_config_path)
        has_block = "# BEGIN Lume Shell theme integration" in txt or "# BEGIN Quickshell theme integration" in txt
        own = "mixed" if (has_block and kitty_config_path.is_file()) else ("user" if kitty_config_path.is_file() else "none")
        if kitty_config_path.is_symlink() or kitty_theme_file.is_symlink():
            conflicts.append("Destino Kitty é um symlink inesperado.")
        if not shutil.which("kitty"):
            missing.append("kitty")
        return str(kitty_config_path), own, kitty_config_path.is_file(), ("Lume include present" if has_block else ("config exists without Lume include" if kitty_config_path.is_file() else "missing config")), missing, conflicts
    if adapter_id == "ghostty":
        txt = _read_text_quiet(ghostty_config_path)
        m = re.search(r"^\s*theme\s*=\s*(.+?)\s*$", txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        if ghostty_config_path.is_symlink():
            conflicts.append("ghostty/config é um symlink inesperado.")
        own = "mixed" if (val and ghostty_config_path.is_file()) else ("user" if ghostty_config_path.is_file() else "none")
        if not shutil.which("ghostty"):
            missing.append("ghostty")
        return str(ghostty_config_path), own, ghostty_config_path.is_file(), val or "unconfigured", missing, conflicts
    if adapter_id == "hyprland":
        allowed, _, reason = check_standalone_write_permission(state_dir, "hyprland", hypr_theme_lua)
        txt = _read_text_quiet(hypr_theme_lua)
        if hypr_theme_lua.exists() and not allowed and reason:
            conflicts.append(reason)
        own = "lume-managed" if (hypr_theme_lua.is_file() and allowed) else ("user" if hypr_theme_lua.exists() else "none")
        avail = is_hyprland_session_fn() or hypr_cache_dir.is_dir() or shutil.which("Hyprland") is not None
        return str(hypr_theme_lua), own, bool(avail), ("theme.lua present" if txt else "missing"), missing, conflicts
    if adapter_id == "hyprlock":
        allowed, _, reason = check_standalone_write_permission(state_dir, "hyprlock", hyprlock_colors_conf)
        txt = _read_text_quiet(hyprlock_colors_conf)
        if hyprlock_colors_conf.exists() and not allowed and reason:
            conflicts.append(reason)
        own = "lume-managed" if (hyprlock_colors_conf.is_file() and allowed) else ("user" if hyprlock_colors_conf.exists() else "none")
        avail = shutil.which("hyprlock") is not None or hyprlock_colors_conf.is_file() or hypr_cache_dir.is_dir()
        return str(hyprlock_colors_conf), own, bool(avail), ("hyprlock_colors.conf present" if txt else "missing"), missing, conflicts
    if adapter_id == "mango":
        txt = _read_text_quiet(mango_config_path)
        if mango_config_path.is_symlink():
            conflicts.append("mango/config.conf é um symlink inesperado.")
        own = "mixed" if "group_bar_decorate_focus_bg_color" in txt else ("user" if mango_config_path.is_file() else "none")
        return str(mango_config_path), own, mango_config_path.is_file(), ("decorate keys present" if "group_bar_decorate_focus_bg_color" in txt else "unconfigured"), missing, conflicts
    if adapter_id == "labwc":
        p = cfg_home / "labwc" / "themerc-override"
        allowed, _, reason = check_standalone_write_permission(state_dir, "labwc", p)
        txt = _read_text_quiet(p)
        if p.exists() and not allowed and reason:
            conflicts.append(reason)
        own = "lume-managed" if (p.is_file() and allowed) else ("user" if p.exists() else "none")
        avail = (cfg_home / "labwc").is_dir() or shutil.which("labwc") is not None
        return str(p), own, bool(avail), ("themerc-override present" if txt else "missing"), missing, conflicts
    if adapter_id == "sway":
        p = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "sway" / "theme.conf"
        allowed, _, reason = check_standalone_write_permission(state_dir, "sway", p)
        txt = _read_text_quiet(p)
        if p.exists() and not allowed and reason:
            conflicts.append(reason)
        own = "lume-managed" if (p.is_file() and allowed) else ("user" if p.exists() else "none")
        avail = (cfg_home / "sway").is_dir() or shutil.which("sway") is not None
        return str(p), own, bool(avail), ("theme.conf present" if txt else "missing"), missing, conflicts
    if adapter_id == "regreet":
        writable = regreet_share_dir.is_dir() and os.access(regreet_share_dir, os.W_OK | os.X_OK)
        has_css = (regreet_share_dir / "regreet.css").is_file()
        own = "lume-managed" if has_css else "none"
        if regreet_share_dir.is_dir() and not writable:
            conflicts.append("Diretório ReGreet sem permissão de escrita para o usuário atual.")
        return str(regreet_share_dir), own, bool(writable), ("provisioned & writable" if writable else "not provisioned / read-only"), missing, conflicts
    if adapter_id == "btop":
        bconf = cfg_home / "btop" / "btop.conf"
        btheme = cfg_home / "btop" / "themes" / "chameleon.theme"
        if bconf.is_symlink():
            conflicts.append("btop.conf é um symlink inesperado.")
        if btheme.exists():
            allowed, _, reason = check_standalone_write_permission(state_dir, "btop", btheme)
            if not allowed and reason:
                conflicts.append(reason)
        txt = _read_text_quiet(bconf)
        m = re.search(r'^\s*color_theme\s*=\s*"?([^"\n]+)"?', txt, flags=re.MULTILINE)
        val = m.group(1).strip() if m else ""
        own = "mixed" if val == "chameleon" else ("user" if bconf.is_file() else "none")
        if not shutil.which("btop"):
            missing.append("btop")
        return str(bconf), own, bconf.is_file(), val or "unconfigured", missing, conflicts
    if adapter_id == "mousepad":
        data_home = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share"))
        xml_path = data_home / "gtksourceview-4" / "styles" / "chameleon.xml"
        if xml_path.is_symlink():
            conflicts.append("chameleon.xml é um symlink inesperado.")
        if xml_path.exists():
            allowed, _, reason = check_standalone_write_permission(
                state_dir, "mousepad", xml_path, legacy_marker_check=is_lume_mousepad_xml
            )
            if not allowed and reason:
                conflicts.append(reason)
        has_mousepad = bool(shutil.which("mousepad"))
        has_gsettings = bool(shutil.which("gsettings"))
        if not has_mousepad:
            missing.append("mousepad")
        if not has_gsettings:
            missing.append("gsettings")
        txt = _read_text_quiet(xml_path)
        own = "lume-managed" if is_lume_mousepad_xml(txt) else ("user" if xml_path.is_file() else "none")
        state_lbl = "chameleon.xml present" if xml_path.is_file() else "unconfigured"
        return str(xml_path), own, (has_mousepad and has_gsettings), state_lbl, missing, conflicts
    if adapter_id == "fastfetch":
        txt = _read_text_quiet(fastfetch_config_path)
        if fastfetch_config_path.is_symlink():
            conflicts.append("fastfetch/config.jsonc é um symlink inesperado.")
        own = "mixed" if fastfetch_config_path.is_file() else "none"
        if not shutil.which("fastfetch"):
            missing.append("fastfetch")
        return str(fastfetch_config_path), own, fastfetch_config_path.is_file(), ("config.jsonc present" if txt else "missing config"), missing, conflicts
    if adapter_id == "omarchy":
        txt = _read_text_quiet(omarchy_colors_path)
        ext = is_external_omarchy_fn(omarchy_colors_path, None)
        own = "user" if ext else ("lume-managed" if txt else "none")
        if ext:
            conflicts.append("Arquivo colors.toml gerenciado por Omarchy externo; Lume preserva sem sobrescrever.")
        avail = (not ext) and omarchy_colors_path.parent.parent.parent.is_dir()
        return str(omarchy_colors_path), own, bool(avail), ("external Omarchy" if ext else ("lume-managed" if txt else "unconfigured")), missing, conflicts
    if adapter_id == "fluxer":
        fluxer_css = state_dir / "fluxer-theme.css"
        allowed, _, reason = check_standalone_write_permission(state_dir, "fluxer", fluxer_css)
        txt = _read_text_quiet(fluxer_css)
        if fluxer_css.exists() and not allowed and reason:
            conflicts.append(reason)
        own = "lume-managed" if (fluxer_css.is_file() and allowed) else ("user" if fluxer_css.exists() else "none")
        has_fluxer = shutil.which("fluxer") is not None
        if not has_fluxer:
            missing.append("fluxer")
        avail = has_fluxer or fluxer_css.is_file()
        return str(fluxer_css), own, bool(avail), ("fluxer-theme.css ready (paste in Custom CSS Overrides)" if txt else "missing"), missing, conflicts
    return "", "none", False, "unknown", missing, conflicts


def build_integrations_list(
    theme_id: str,
    theme_dict: dict,
    *,
    pstate: dict,
    enabled_map: dict[str, bool],
    adapter_state: dict,
    expected_hash: str,
    dest_fn,
    in_sync_fn,
) -> list[dict]:
    """Assemble per-adapter status + consent + ownership + restoration availability cleanly."""
    consent_map = pstate.get("consent", {})
    certainty_map = pstate.get("ownershipCertainty", {})
    items: list[dict] = []

    for meta in ADAPTER_CATALOG:
        aid = meta["id"]
        dest, ownership, available, detected, missing, conflicts = dest_fn(aid)
        enabled = bool(enabled_map.get(aid, False))
        consent_state = consent_map.get(aid, "confirmed" if enabled else "disabled")
        ownership_certainty = certainty_map.get(
            aid,
            "verified_lume" if ownership == "lume-managed" else ("mixed" if ownership == "mixed" else ("external" if ownership == "user" else "none")),
        )
        raw = adapter_state.get(aid, {}) if isinstance(adapter_state.get(aid), dict) else {}
        in_sync = in_sync_fn(aid, theme_id, theme_dict) if enabled else False
        recorded_status = str(raw.get("status", "")).strip()

        if not enabled:
            status = "disabled"
        elif conflicts or recorded_status == "conflict":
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
            for c in conflicts:
                if c not in warnings:
                    warnings.append(c)
        if not enabled and consent_state == "awaiting_consent":
            warnings.append("Configuração prévia do Lume preservada (aguardando autorização explícita).")
        elif not enabled and consent_state == "ambiguous":
            warnings.append("Configuração legada ambígua detectada e preservada intacta.")

        restore_available = bool(meta["supportsRestore"]) and (
            ownership in ("lume-managed", "mixed") or consent_state == "awaiting_consent"
        )
        restore_status = (
            "unsupported" if not meta["supportsRestore"]
            else ("conflict" if conflicts else ("available" if restore_available else "none"))
        )

        actions: list[str] = []
        if not enabled and consent_state == "awaiting_consent":
            actions.append("Ative a integração para autorizar sincronização, mantenha desativada ou use Restaurar.")
        elif enabled and status in ("available_unconfigured", "partial", "failed"):
            actions.append("Execute Retry / Reaplicar para sincronizar o destino.")
        if conflicts:
            actions.append("Resolva o conflito manualmente ou preserve sua configuração personalizada.")
        if enabled and meta["restartRequired"] and status in ("configured", "restart_required"):
            actions.append("Reabra aplicativos afetados para aplicar as novas cores em execução.")

        items.append({
            "id": aid,
            "name": meta["name"],
            "category": meta["category"],
            "description": meta["description"],
            "enabled": enabled,
            "consentState": consent_state,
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
            "ownershipCertainty": ownership_certainty,
            "runtimeAppearanceVerified": False,
            "expectedTheme": theme_id,
            "detectedState": detected,
            "missingDependencies": missing,
            "conflicts": conflicts,
            "restartRequired": bool(meta["restartRequired"]),
            "supportsRestore": bool(meta["supportsRestore"]),
            "restoreAvailable": restore_available,
            "restoreStatus": restore_status,
            "recommendedActions": actions,
        })
    return items


def build_diagnose_report(
    *,
    all_themes: dict,
    user_errors: list[dict],
    raw_id: str,
    current: str,
    origin: str,
    migration_notice: str | None,
    chameleon_palette_file: Path,
    canonical_palette_file: Path,
    get_chameleon_fallback_fn,
    inspect_gsettings_fn,
    detect_qt_env_fn,
    load_prefs_state_fn,
    inspect_integrations_fn,
) -> dict:
    """Strictly read-only diagnostic report builder."""
    resolved_from = raw_id if (raw_id and raw_id != current) else None

    theme_dict = all_themes.get(current, {})
    if current.startswith("chameleon"):
        if chameleon_palette_file.is_file() and not chameleon_palette_file.is_symlink():
            try:
                cached = json.loads(chameleon_palette_file.read_text(encoding="utf-8"))
                variants = cached.get("variants", {})
                if isinstance(variants, dict) and current in variants:
                    theme_dict = variants[current]
                elif isinstance(cached.get("colors"), dict) and current == "chameleon":
                    theme_dict = cached
            except Exception:
                theme_dict = get_chameleon_fallback_fn(current)
        else:
            theme_dict = get_chameleon_fallback_fn(current)

    canonical_valid = False
    canonical_id = ""
    canonical_color_count = 0
    if canonical_palette_file.is_file() and not canonical_palette_file.is_symlink():
        try:
            cp = json.loads(canonical_palette_file.read_text(encoding="utf-8"))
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

    gs = inspect_gsettings_fn()
    qt_env = detect_qt_env_fn(config_home=Path(cfg_home))
    pstate = load_prefs_state_fn()
    integrations = inspect_integrations_fn(current, theme_dict, prefs=pstate["prefs"], prefs_state=pstate)
    collisions = [
        err for err in user_errors
        if any(tok in str(err.get("error", "")).lower() for tok in ("conflita", "duplicado", "depreciado", "reservado"))
    ]

    return {
        "ok": True,
        "schemaVersion": 1,
        "readOnly": True,
        "activeTheme": current,
        "activeVariant": theme_dict.get("variant", "dark"),
        "themeOrigin": origin,
        "resolvedFrom": resolved_from,
        "migrationNotice": migration_notice,
        "preferenceStatus": {
            "source": pstate["source"],
            "valid": len(pstate["errors"]) == 0,
            "errors": pstate["errors"],
            "warnings": pstate["warnings"],
        },
        "canonicalPalette": {
            "path": str(canonical_palette_file),
            "exists": canonical_palette_file.is_file(),
            "valid": canonical_valid,
            "id": canonical_id or None,
            "colorCount": canonical_color_count,
        },
        "userThemesDir": str(user_themes_dir()),
        "userThemeErrors": user_errors,
        "registryCollisions": collisions,
        "xdg": {
            "HOME": str(Path.home()),
            "XDG_CONFIG_HOME": cfg_home,
            "XDG_STATE_HOME": state_home_eff,
            "XDG_DATA_HOME": data_home,
            "XDG_CACHE_HOME": cache_home,
            "XDG_RUNTIME_DIR": runtime_dir,
        },
        "compositor": detect_compositor_info(),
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
            f"  - {item['id']:11s} [{en}] status={item['status']:22s} consent={item.get('consentState', 'unknown'):16s} orig={item.get('ownershipCertainty', item['ownership']):12s} dest={item['destination']}"
        )
        for warn in item.get("warnings", []):
            lines.append(f"      ! {warn}")
    return "\n".join(lines)

"""Safe qt5ct/qt6ct and KDE configuration adapters.

This module owns the file update mechanics for Qt color schemes and KDE colors.
Theme Manager remains responsible for adapter consent and orchestration.
"""

from __future__ import annotations

from pathlib import Path
import re
import shutil
import subprocess

from .ownership import (
    atomic_write_text,
    check_safe_destination,
    check_standalone_write_permission,
    get_ownership_record,
    save_ownership_record,
    sha256_text,
)
from .palettes import kde_scheme_blocks


def _read_text(path: Path) -> str:
    try:
        if path.is_symlink() or not path.is_file():
            return ""
        return path.read_text(encoding="utf-8")
    except OSError:
        return ""


def sync_qtct_config(conf_path: Path, colors_file: Path, scheme_text: str,
                     *, state_dir: Path) -> bool:
    """Write a managed color scheme while preserving the user's selected Qt style."""
    if not conf_path.is_file():
        return False
    safe_conf, _ = check_safe_destination(conf_path, allow_missing=False)
    allowed_scheme, orig_scheme_existed, _ = check_standalone_write_permission(
        state_dir, "qt", colors_file
    )
    if not safe_conf or not allowed_scheme:
        return False
    try:
        atomic_write_text(colors_file, scheme_text, reject_symlink=True)
        save_ownership_record(
            state_dir, "qt", colors_file, operation="create_file",
            original_existed=orig_scheme_existed, content_hash=sha256_text(scheme_text),
        )
        text = conf_path.read_text(encoding="utf-8")
        m_csp = re.search(r"^[ \t]*color_scheme_path=(.+)$", text, flags=re.MULTILINE)
        m_cp = re.search(r"^[ \t]*custom_palette=(.+)$", text, flags=re.MULTILINE)
        prev_csp = m_csp.group(1).strip() if m_csp else None
        prev_cp = m_cp.group(1).strip() if m_cp else None
        if m_csp:
            text = re.sub(r"^[ \t]*color_scheme_path=.*$", f"color_scheme_path={colors_file}", text, flags=re.MULTILINE, count=1)
        else:
            text = text.rstrip() + f"\ncolor_scheme_path={colors_file}\n"
        if m_cp:
            text = re.sub(r"^[ \t]*custom_palette=.*$", "custom_palette=true", text, flags=re.MULTILINE, count=1)
        else:
            text = text.rstrip() + "\ncustom_palette=true\n"
        existing_conf_rec = get_ownership_record(state_dir, "qt", conf_path)
        is_lume_created = bool(existing_conf_rec and existing_conf_rec.get("operation") == "create_file")
        atomic_write_text(conf_path, text, reject_symlink=True)
        save_ownership_record(
            state_dir,
            "qt",
            conf_path,
            operation="create_file" if is_lume_created else "modify_keys",
            original_existed=not is_lume_created,
            original_values=None if is_lume_created else {"color_scheme_path": prev_csp, "custom_palette": prev_cp},
            applied_values={"color_scheme_path": str(colors_file), "custom_palette": "true"},
            managed_keys=["color_scheme_path", "custom_palette"],
            content_hash=sha256_text(text) if is_lume_created else None,
        )
        return True
    except OSError:
        return False


def merge_kdeglobals(existing_text: str, updates: list[tuple[str, dict[str, str]]],
                     replace_sections: set[str]) -> str:
    """Merge managed KDE sections without rewriting unrelated user settings."""
    updates_map = dict(updates)
    parsed: list[tuple[str | None, list[str]]] = []
    current_sec: str | None = None
    current_lines: list[str] = []
    for line in existing_text.splitlines(keepends=True):
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            if current_sec is not None or current_lines:
                parsed.append((current_sec, current_lines))
            current_sec, current_lines = stripped[1:-1], []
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
            out.extend(f"{key}={value}\n" for key, value in entries.items())
            out.append("\n")
            continue
        kept: list[str] = []
        for raw_line in lines:
            stripped = raw_line.strip()
            if "=" in stripped and not stripped.startswith(("#", ";")):
                if stripped.split("=", 1)[0].strip() in entries:
                    continue
            if stripped or kept:
                kept.append(raw_line)
        while kept and not kept[-1].strip():
            kept.pop()
        out.append(f"[{sec}]\n")
        out.extend(kept)
        out.extend(f"{key}={value}\n" for key, value in entries.items())
        out.append("\n")
    for sec, entries in updates:
        if sec in seen:
            continue
        if out and not out[-1].endswith("\n\n") and out[-1].endswith("\n") and out[-1] != "\n":
            out.append("\n")
        out.append(f"[{sec}]\n")
        out.extend(f"{key}={value}\n" for key, value in entries.items())
        out.append("\n")
    return "".join(out).rstrip() + "\n"


def _ini_value(text: str, section: str, key: str) -> str | None:
    current = None
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            current = stripped[1:-1]
        elif current == section and "=" in stripped and not stripped.startswith(("#", ";")):
            name, value = stripped.split("=", 1)
            if name.strip() == key:
                return value.strip()
    return None


def sync_kdeglobals(theme_id: str, palette: dict, path: Path, *, state_dir: Path) -> bool:
    """Apply Lume's KDE color sections while preserving unrelated sections and keys."""
    blocks = kde_scheme_blocks(palette, theme_id)
    if not blocks:
        return False
    safe, _ = check_safe_destination(path, allow_missing=True)
    if not safe:
        return False
    is_light = str(palette.get("category", "")).lower() == "light"
    icon_theme = "breeze" if is_light else "breeze-dark"
    updates = [("Icons", {"Theme": icon_theme}), ("General", {"ColorScheme": "Lume"}),
               ("KDE", {"contrast": "0"}), *blocks]
    try:
        existed = path.is_file()
        existing = _read_text(path)
        original = {
            "General.ColorScheme": _ini_value(existing, "General", "ColorScheme"),
            "Icons.Theme": _ini_value(existing, "Icons", "Theme"),
        }
        rendered = merge_kdeglobals(existing, updates, {section for section, _ in blocks})
        atomic_write_text(path, rendered, reject_symlink=True)
        save_ownership_record(
            state_dir, "qt", path, operation="modify_keys", original_existed=existed,
            original_values=original,
            applied_values={"General.ColorScheme": "Lume", "Icons.Theme": icon_theme},
            managed_keys=["General.ColorScheme", "Icons.Theme", "KDE.contrast"],
        )
        return True
    except Exception:
        return False


QT_ENV_DROPIN_NAME = "90-lume-shell-qt.conf"
_QT_ENV_HEADER = "# Generated by Lume Shell Theme Manager (Qt platform theme).\n"
ALLOWED_QT_PLATFORMTHEMES = frozenset({"qtengine", "qt6ct"})


def _read_live_systemd_platformtheme() -> tuple[str, str | None]:
    if not shutil.which("systemctl"):
        return "", "systemctl não encontrado para consultar QT_QPA_PLATFORMTHEME."
    try:
        res = subprocess.run(
            ["systemctl", "--user", "show-environment"],
            capture_output=True, text=True, timeout=2,
        )
        if res.returncode != 0:
            detail = (res.stderr or res.stdout or "").strip()
            return "", f"systemctl show-environment saiu com {res.returncode}" + (f": {detail}" if detail else "")
        for line in res.stdout.splitlines():
            if line.startswith("QT_QPA_PLATFORMTHEME="):
                return line.split("=", 1)[1].strip(), None
        return "", None
    except (OSError, subprocess.TimeoutExpired) as exc:
        return "", f"systemctl show-environment falhou: {exc}"


def restore_qt_live_environment(expected_value: str) -> tuple[bool, str | None]:
    """Unset QT_QPA_PLATFORMTHEME in systemd --user only if it still matches Lume's value."""
    expected = str(expected_value or "").strip()
    if expected not in ALLOWED_QT_PLATFORMTHEMES:
        return True, None
    live_value, read_err = _read_live_systemd_platformtheme()
    if read_err:
        return False, read_err
    if not live_value or live_value != expected:
        return True, None
    if not shutil.which("systemctl"):
        return False, "systemctl não encontrado para remover QT_QPA_PLATFORMTHEME."
    try:
        res = subprocess.run(
            ["systemctl", "--user", "unset-environment", "QT_QPA_PLATFORMTHEME"],
            capture_output=True, text=True, timeout=2,
        )
        if res.returncode != 0:
            detail = (res.stderr or res.stdout or "").strip()
            return False, f"systemctl saiu com {res.returncode}" + (f": {detail}" if detail else "")
    except (OSError, subprocess.TimeoutExpired) as exc:
        return False, f"systemctl falhou: {exc}"
    return True, None


def sync_qt_environment_dropin(
    config_home: Path,
    backend: str,
    *,
    state_dir: Path,
    current_platformtheme: str = "",
    apply_live: bool = False,
) -> tuple[bool, str | None]:
    """Write a managed environment.d drop-in for QT_QPA_PLATFORMTHEME when safe."""
    target_backend = str(backend or "").strip()
    if target_backend not in ALLOWED_QT_PLATFORMTHEMES:
        return False, (f"Backend Qt inválido: {target_backend}" if target_backend else None)
    dropin_path = config_home / "environment.d" / QT_ENV_DROPIN_NAME
    record = get_ownership_record(state_dir, "qt", dropin_path)
    prev_applied = str((record.get("appliedValues") or {}).get("QT_QPA_PLATFORMTHEME", "")).strip() if isinstance(record, dict) else ""
    current = str(current_platformtheme or "").strip()
    if current and current != target_backend and current != prev_applied:
        return False, f"QT_QPA_PLATFORMTHEME={current} já definido externamente; drop-in preservado."
    safe, err = check_safe_destination(dropin_path, allow_missing=True)
    if not safe:
        return False, err
    allowed, orig_existed, perm_err = check_standalone_write_permission(
        state_dir, "qt", dropin_path
    )
    if not allowed:
        return False, perm_err
    content = f"{_QT_ENV_HEADER}QT_QPA_PLATFORMTHEME={target_backend}\n"
    try:
        atomic_write_text(dropin_path, content, reject_symlink=True)
        save_ownership_record(
            state_dir,
            "qt",
            dropin_path,
            operation="create_file",
            original_existed=orig_existed,
            applied_values={"QT_QPA_PLATFORMTHEME": target_backend},
            content_hash=sha256_text(content),
        )
    except OSError as exc:
        return False, f"Falha ao escrever '{dropin_path}': {exc}"

    if apply_live:
        assignment = f"QT_QPA_PLATFORMTHEME={target_backend}"
        live_errors: list[str] = []
        for cmd in (
            ["dbus-update-activation-environment", "--systemd", assignment],
            ["systemctl", "--user", "set-environment", assignment],
        ):
            if not shutil.which(cmd[0]):
                live_errors.append(f"{cmd[0]} não encontrado")
                continue
            try:
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=2)
                if res.returncode != 0:
                    detail = (res.stderr or res.stdout or "").strip()
                    live_errors.append(
                        f"{cmd[0]} saiu com {res.returncode}" + (f": {detail}" if detail else "")
                    )
            except (OSError, subprocess.TimeoutExpired) as exc:
                live_errors.append(f"{cmd[0]} falhou: {exc}")
        if live_errors:
            return False, "Drop-in salvo, mas falha ao aplicar ao vivo: " + "; ".join(live_errors)
    return True, None

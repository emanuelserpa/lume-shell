"""Read-only detection of configured Qt appearance backends."""

from __future__ import annotations

import os
from pathlib import Path
import re
import shutil
import subprocess


def _read_text_safe(path: Path) -> str:
    try:
        if path.is_symlink() or not path.is_file():
            return ""
        return path.read_text(encoding="utf-8")
    except Exception:
        return ""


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
    kde_conf = base / "kdeglobals"

    backends: list[str] = []
    if qtengine_conf.is_file():
        backends.append("qtengine")
    if qt6_conf.is_file():
        backends.append("qt6ct")
    if qt5_conf.is_file():
        backends.append("qt5ct")
    if kde_conf.is_file():
        backends.append("kdeglobals")

    qt6_dirs, qt5_dirs = _qt_plugin_dirs()
    installed_plugins: list[str] = []
    if qt6_dirs:
        if any((d / "platformthemes" / "libqt6engine-plugin.so").is_file() for d in qt6_dirs):
            installed_plugins.append("qtengine")
        if any((d / "platformthemes" / "libqt6ct.so").is_file() for d in qt6_dirs):
            installed_plugins.append("qt6ct")

    recommended_platformtheme = ""
    if "qtengine" in installed_plugins and "qtengine" in backends:
        recommended_platformtheme = "qtengine"
    elif "qt6ct" in installed_plugins and "qt6ct" in backends:
        recommended_platformtheme = "qt6ct"
    elif "qtengine" in installed_plugins:
        recommended_platformtheme = "qtengine"
    elif "qt6ct" in installed_plugins:
        recommended_platformtheme = "qt6ct"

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
        if style == "breeze" and roots:
            has_breeze = any((d / "styles" / name).is_file() for d in roots for name in ("breeze6.so", "breeze5.so", "breeze.so"))
            if not has_breeze:
                missing_plugins.append(f"{ver_name}:breeze")

    return {
        "shell_env": shell_env,
        "systemd_env": systemd_env,
        "backends": backends,
        "installed_plugins": installed_plugins,
        "recommended_platformtheme": recommended_platformtheme,
        "qt6_style": _read_ini_appearance_value(qt6_conf, "style"),
        "qt5_style": _read_ini_appearance_value(qt5_conf, "style"),
        "missing_plugins": missing_plugins,
    }

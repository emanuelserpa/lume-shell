"""Small subprocess and query helpers shared by standalone backend scripts."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess


def run_command(
    args,
    timeout=20,
    *,
    strip_output=True,
    error_code=1,
    timeout_code=124,
    timeout_message="tempo esgotado",
):
    """Run a bounded command while preserving each caller's result contract."""
    try:
        proc = subprocess.run(
            args,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=timeout,
        )
        stdout, stderr = proc.stdout or "", proc.stderr or ""
        if strip_output:
            stdout, stderr = stdout.strip(), stderr.strip()
        return proc.returncode, stdout, stderr
    except subprocess.TimeoutExpired as exc:
        if timeout_code is None:
            return error_code, "", str(exc)
        return timeout_code, "", timeout_message
    except Exception as exc:  # noqa: BLE001
        return error_code, "", str(exc)


def detect_current_wallpaper(
    cache_file: Path | None = None,
    state_file: Path | None = None,
) -> str | None:
    """Detect active wallpaper via awww/swww/hyprpaper, then cached/state fallbacks."""
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR", "")
    wayland_display = os.environ.get("WAYLAND_DISPLAY", "")
    wayland_socket_live = bool(
        runtime_dir and wayland_display and (Path(runtime_dir) / wayland_display).exists()
    )

    queries: list[tuple[bool, list[str], str]] = [
        (
            wayland_socket_live and bool(shutil.which("awww")),
            ["awww", "query"],
            r"(?:currently displaying:\s*)?image:\s*(.+)$",
        ),
        (
            wayland_socket_live and bool(shutil.which("swww")),
            ["swww", "query"],
            r"image:\s*(.+)$",
        ),
        (
            bool(os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") and shutil.which("hyprctl")),
            ["hyprctl", "hyprpaper", "listactive"],
            r"=\s*(.+)$",
        ),
    ]
    for enabled, argv, pattern in queries:
        if not enabled:
            continue
        rc, stdout, _ = run_command(argv, timeout=1)
        if rc == 0 and stdout:
            m = re.search(pattern, stdout, re.MULTILINE)
            if m:
                candidate = Path(m.group(1).strip())
                if candidate.is_file():
                    return str(candidate)

    if cache_file is not None and cache_file.is_file():
        if state_file is not None and state_file.is_file():
            try:
                data = json.loads(state_file.read_text(encoding="utf-8"))
                if isinstance(data, dict):
                    saved = data.get("wallpaper")
                    if isinstance(saved, str) and saved and Path(saved).is_file():
                        return saved
            except (OSError, ValueError, TypeError):
                pass
        return str(cache_file)

    return None

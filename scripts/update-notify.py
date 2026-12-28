#!/usr/bin/env python3
"""Smart update notifications, reboot detection, and interactive terminal updates."""

from __future__ import annotations

import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lume_paths import cache_dir

CRITICAL_PACKAGE_RE = re.compile(
    r"^(linux|lume-shell|quickshell|hyprland|mesa|nvidia|systemd)(-[a-z0-9-]+)?$",
    re.IGNORECASE,
)


def snapshot_path(env: dict[str, str] | None = None) -> Path:
    return cache_dir(env or os.environ) / "update-snapshot.json"


def envelope(ok: bool, data: dict[str, Any] | None = None, error: str | None = None) -> dict[str, Any]:
    return {"ok": ok, "version": 1, "data": data or {}, "error": error}


def _collect_items(payload: dict[str, Any]) -> tuple[dict[str, int], list[str], list[str]]:
    counts: dict[str, int] = {}
    entries: list[str] = []
    critical: list[str] = []
    seen_critical: set[str] = set()

    for key in ("repo", "aur", "flatpak", "brew", "appimage"):
        section = payload.get(key)
        if not isinstance(section, dict):
            counts[key] = 0
            continue
        raw_items = section.get("items") or []
        items = [str(item).strip() for item in raw_items if str(item).strip()]
        try:
            count = int(section.get("count") or len(items))
        except (TypeError, ValueError):
            count = len(items)
        counts[key] = max(0, count)
        for item in items:
            entries.append(f"{key}:{item}")
            pkg_name = item.split()[0]
            if CRITICAL_PACKAGE_RE.match(pkg_name) and pkg_name.lower() not in seen_critical:
                seen_critical.add(pkg_name.lower())
                critical.append(pkg_name)
    entries.sort()
    return counts, entries, critical


def compute_fingerprint(entries: list[str], counts: dict[str, int]) -> str:
    canonical = json.dumps({"counts": counts, "entries": entries}, sort_keys=True, ensure_ascii=False)
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()[:16]


def read_snapshot(env: dict[str, str] | None = None) -> dict[str, Any]:
    path = snapshot_path(env)
    try:
        if path.is_file():
            data = json.loads(path.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                return data
    except (OSError, json.JSONDecodeError):
        pass
    return {}


def write_snapshot(data: dict[str, Any], env: dict[str, str] | None = None) -> None:
    path = snapshot_path(env)
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".update-snapshot-", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(data, handle, ensure_ascii=False)
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def send_notification(
    summary: str,
    body: str,
    *,
    urgency: str = "normal",
    icon: str = "system-software-update",
    app_name: str = "Lume Shell",
) -> bool:
    notify_bin = shutil.which("notify-send")
    if not notify_bin:
        return False
    cmd = [
        notify_bin,
        "--app-name",
        app_name,
        "--urgency",
        urgency,
        "--icon",
        icon,
        summary,
        body,
    ]
    try:
        res = subprocess.run(cmd, check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
        return res.returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def _format_breakdown(counts: dict[str, int]) -> str:
    labels = (
        ("repo", "Repo"),
        ("aur", "AUR"),
        ("flatpak", "Flatpak"),
        ("brew", "Brew"),
        ("appimage", "AppImage"),
    )
    parts = [f"{counts[k]} {label}" for k, label in labels if counts.get(k, 0) > 0]
    return ", ".join(parts)


def check_and_notify(payload: dict[str, Any], env: dict[str, str] | None = None) -> dict[str, Any]:
    counts, entries, critical = _collect_items(payload)
    total = sum(counts.values())
    if total == 0:
        write_snapshot({"fingerprint": "", "total": 0}, env)
        return envelope(True, {"notified": False, "fingerprint": "", "total": 0, "critical": []})

    fp = compute_fingerprint(entries, counts)
    prev = read_snapshot(env)
    if prev.get("fingerprint") == fp:
        return envelope(True, {"notified": False, "fingerprint": fp, "total": total, "critical": critical})

    breakdown = _format_breakdown(counts)
    noun = "atualização disponível" if total == 1 else "atualizações disponíveis"
    summary = f"{total} {noun}"
    body_lines = [breakdown] if breakdown else []
    if critical:
        body_lines.append("Críticos: " + ", ".join(critical[:5]))
    body = "\n".join(body_lines) or "Abra Atualizações na barra para revisar."

    notified = send_notification(summary, body, urgency="normal")
    write_snapshot({"fingerprint": fp, "total": total, "critical": critical}, env)
    return envelope(True, {"notified": notified, "fingerprint": fp, "total": total, "critical": critical})


def post_status(modules_dir: Path | None = None, running_kernel: str | None = None) -> dict[str, Any]:
    running = running_kernel or platform.release()
    mod_root = modules_dir or Path("/usr/lib/modules")
    installed: list[str] = []
    reboot_required = False
    try:
        if mod_root.is_dir():
            installed = sorted(
                p.name
                for p in mod_root.iterdir()
                if p.is_dir() and ((p / "modules.dep").is_file() or (p / "vmlinuz").is_file())
            )
            if installed and running and running not in installed:
                reboot_required = True
    except OSError:
        pass
    return envelope(
        True,
        {
            "reboot_required": reboot_required,
            "running_kernel": running,
            "installed_kernels": installed,
        },
    )


def notify_done(ok: bool, text: str, reboot_required: bool = False) -> dict[str, Any]:
    if ok:
        summary = "Atualização concluída"
        body = f"{text}\nReinício pendente (novo kernel instalado)." if reboot_required else text
        urgency = "normal"
        icon = "software-update-available" if reboot_required else "emblem-default"
    else:
        summary = "Falha na atualização"
        body = f"{text}\nAbra o log na barra para ver os detalhes."
        urgency = "critical"
        icon = "dialog-error"
    sent = send_notification(summary, body, urgency=urgency, icon=icon)
    return envelope(True, {"notified": sent, "ok": ok, "reboot_required": reboot_required})


def build_terminal_command(mode: str, env: dict[str, str] | None = None) -> str:
    path_env = (env or os.environ).get("PATH")
    has_yay = shutil.which("yay", path=path_env) is not None
    has_flatpak = shutil.which("flatpak", path=path_env) is not None
    if mode == "repo":
        cmd = "sudo pacman -Syu"
    elif mode == "aur":
        cmd = "yay -Syu --aur" if has_yay else "echo 'yay não está instalado.'"
    elif mode == "flatpak":
        cmd = "flatpak update && flatpak uninstall --unused"
    elif mode == "brew":
        cmd = "brew update && brew upgrade && brew cleanup"
    elif mode == "appimage":
        cmd = "flatpak run it.mijorus.gearlever --update --all"
    else:
        parts = ["yay -Syu" if has_yay else "sudo pacman -Syu"]
        if has_flatpak:
            parts.append("flatpak update")
        cmd = " && ".join(parts)
    pause = "printf '\\nPressione Enter para fechar...'; read -r _"
    return f"{cmd}; {pause}"


def open_terminal_update(mode: str, env: dict[str, str] | None = None) -> dict[str, Any]:
    env = env or os.environ
    shell_cmd = build_terminal_command(mode, env)
    launcher = SCRIPT_DIR / "open-terminal.sh"
    if not launcher.is_file():
        return envelope(False, error="open-terminal.sh não encontrado.")
    try:
        subprocess.Popen(
            [str(launcher), "--", "bash", "-c", shell_cmd],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except OSError as exc:
        return envelope(False, error=str(exc))
    return envelope(True, {"mode": mode, "command": shell_cmd})


def _parse_arg_value(argv: list[str], flag: str, default: str = "") -> str:
    try:
        idx = argv.index(flag)
    except ValueError:
        return default
    return argv[idx + 1] if idx + 1 < len(argv) else default


def main(argv: list[str]) -> int:
    command = argv[1] if len(argv) > 1 else "post-status"
    if command == "post-status":
        mod_override = os.environ.get("LUME_MODULES_DIR")
        res = post_status(Path(mod_override) if mod_override else None)
        print(json.dumps(res, ensure_ascii=False))
        return 0
    if command == "check-and-notify":
        if len(argv) > 2 and argv[2] != "-":
            raw = argv[2]
        elif not sys.stdin.isatty():
            raw = sys.stdin.read().strip()
        else:
            raw = "{}"
        try:
            payload = json.loads(raw) if raw else {}
        except json.JSONDecodeError as exc:
            print(json.dumps(envelope(False, error=f"JSON inválido: {exc}"), ensure_ascii=False))
            return 2
        if not isinstance(payload, dict):
            print(json.dumps(envelope(False, error="Payload JSON deve ser um objeto."), ensure_ascii=False))
            return 2
        print(json.dumps(check_and_notify(payload), ensure_ascii=False))
        return 0
    if command == "notify-done":
        ok = _parse_arg_value(argv, "--ok", "false").lower() in ("true", "1", "yes")
        text = _parse_arg_value(argv, "--text", "Atualização concluída.")
        reboot = _parse_arg_value(argv, "--reboot", "false").lower() in ("true", "1", "yes")
        print(json.dumps(notify_done(ok, text, reboot), ensure_ascii=False))
        return 0
    if command == "open-terminal":
        mode = argv[2] if len(argv) > 2 else "all"
        res = open_terminal_update(mode)
        print(json.dumps(res, ensure_ascii=False))
        return 0 if res["ok"] else 1
    print("uso: update-notify.py {post-status|check-and-notify|notify-done|open-terminal [modo]}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))

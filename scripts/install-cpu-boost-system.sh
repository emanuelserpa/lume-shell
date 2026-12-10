#!/usr/bin/env bash
set -euo pipefail

if [[ "$EUID" -ne 0 ]]; then
    echo "Run with sudo: sudo $0" >&2
    exit 1
fi

target_uid="${SUDO_UID:-${PKEXEC_UID:-}}"
if [[ -z "$target_uid" || "$target_uid" == 0 ]]; then
    echo "Run this installer through sudo from the target user's session." >&2
    exit 1
fi

target_user="$(id -un "$target_uid")"
if [[ ! "$target_user" =~ ^[a-z_][a-z0-9_-]*\$?$ ]]; then
    echo "Unsupported account name: $target_user" >&2
    exit 1
fi

target_gid="$(id -g "$target_uid")"
target_home="$(getent passwd "$target_uid" | cut -d: -f6)"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
rust_helper="$repo_root/system/lumeshell-session/target/release/lumeshell-session"
if [[ ! -x "$rust_helper" ]]; then
    echo "Compiled lumeshell-session binary not found at $rust_helper; build it with cargo build --release --offline." >&2
    exit 1
fi

install -D -o root -g root -m 0755 \
    "$rust_helper" \
    /usr/lib/lumeshell/lumeshell-cpu-boost
install -D -o root -g root -m 0644 \
    "$repo_root/system/polkit/50-lumeshell-cpu-boost.rules" \
    /etc/polkit-1/rules.d/50-lumeshell-cpu-boost.rules

runuser -u "$target_user" -- mkdir -p "$target_home/.config/systemd/user"
install -D -o "$target_uid" -g "$target_gid" -m 0644 \
    "$repo_root/system/systemd/user/lumeshell-cpu-boost-restore.service" \
    "$target_home/.config/systemd/user/lumeshell-cpu-boost-restore.service"

echo "Installed the CPU boost helper, its polkit rule, and the user service (disabled by default until enabled in Lume)."
runtime_dir="/run/user/$target_uid"
if [[ -S "$runtime_dir/bus" ]]; then
    session_env=(env "XDG_RUNTIME_DIR=$runtime_dir" "DBUS_SESSION_BUS_ADDRESS=unix:path=$runtime_dir/bus")
    runuser -u "$target_user" -- "${session_env[@]}" systemctl --user daemon-reload || true
fi

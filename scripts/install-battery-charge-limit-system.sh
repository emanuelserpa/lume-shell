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

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
rust_helper="$repo_root/system/lumeshell-session/target/release/lumeshell-session"
if [[ ! -x "$rust_helper" ]]; then
    echo "Compiled lumeshell-session binary not found at $rust_helper; build it with cargo build --release --offline." >&2
    exit 1
fi
install -D -o root -g root -m 0755 \
    "$rust_helper" \
    /usr/lib/lumeshell/lumeshell-battery-charge-limit
install -D -o root -g root -m 0644 \
    "$repo_root/system/polkit/50-lumeshell-battery-charge-limit.rules" \
    /etc/polkit-1/rules.d/50-lumeshell-battery-charge-limit.rules
install -D -o root -g root -m 0644 \
    "$repo_root/system/systemd/lumeshell-power-source-policy.service" \
    /etc/systemd/system/lumeshell-power-source-policy.service

systemctl daemon-reload
systemctl disable --now quickshell-power-source-policy.service 2>/dev/null || true
if systemctl is-active --quiet lumeshell-power-source-policy.service 2>/dev/null; then
    systemctl try-restart lumeshell-power-source-policy.service
fi
echo "Installed the charge helper and unit for $target_user (opt-in automations stay OFF until enabled in Lume)."

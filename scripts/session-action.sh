#!/usr/bin/env bash
# =============================================================================
# session-action.sh — Desktop Session Action Dispatcher
# =============================================================================
# Encapsulates session commands (lock, suspend, logout, reboot, poweroff)
# so that UI QML components remain decoupled from specific compositor tools.
# Uses compositor-specific commands only in that compositor's session.
# =============================================================================
set -euo pipefail

ACTION="${1:-}"
CURRENT_DESKTOP="${XDG_CURRENT_DESKTOP:-}"
CURRENT_DESKTOP="${CURRENT_DESKTOP,,}"

if [ -z "$ACTION" ]; then
    echo "Usage: session-action.sh <lock|suspend|logout|reboot|poweroff>" >&2
    exit 1
fi

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
if [ "${LUME_SESSION_FORCE_SH:-}" != "1" ]; then
    if [ -x /usr/lib/lume-shell/lumeshell-session ]; then
        exec /usr/lib/lume-shell/lumeshell-session session "$ACTION"
    elif [ -x "$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session" ]; then
        exec "$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session" session "$ACTION"
    fi
fi

has_cmd() {
    command -v "$1" >/dev/null 2>&1
}

is_hyprland() {
    [ -z "${LABWC_PID:-}" ] && [[ ":${CURRENT_DESKTOP}:" == *:hyprland:* ]]
}

is_mango() {
    [[ ":${CURRENT_DESKTOP}:" == *:mango:* ]]
}

is_sway() {
    [ -n "${SWAYSOCK:-}" ] \
        || [[ ":${CURRENT_DESKTOP}:" == *:sway:* ]] \
        || [[ ":${CURRENT_DESKTOP}:" == *:swayfx:* ]]
}

case "$ACTION" in
    lock)
        LUME_BIN="${LUME_SHELL_BIN:-/usr/bin/lume-shell}"
        if [ -x "$LUME_BIN" ]; then
            exec "$LUME_BIN" lock
        fi
        SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
        LOCKSCREEN_QML="$SCRIPT_DIR/../lockscreen.qml"
        if [ -r "$LOCKSCREEN_QML" ] && [ -n "${XDG_RUNTIME_DIR:-}" ] && command -v quickshell >/dev/null 2>&1; then
            if flock -n -E 75 "$XDG_RUNTIME_DIR/lume-shell-lock.lock" \
                /bin/sh -c 'rm -f "$1/lume-shell-lock.ready" && exec quickshell --path "$2"' \
                sh "$XDG_RUNTIME_DIR" "$LOCKSCREEN_QML"; then
                exit 0
            else
                rc=$?
                [ "$rc" -eq 75 ] && exit 0
                exit "$rc"
            fi
        fi
        exec loginctl lock-session
        ;;

    suspend)
        exec systemctl suspend
        ;;

    logout)
        if [ -n "${LABWC_PID:-}" ] || [[ ":${CURRENT_DESKTOP}:" == *:labwc:* ]]; then
            exec labwc --exit
        elif is_mango && has_cmd mmsg; then
            exec mmsg dispatch quit
        elif is_sway && has_cmd swaymsg; then
            exec swaymsg exit
        elif is_hyprland; then
            if { [ -n "${UWSM_FINALIZE_VARNAMES:-}" ] || [ -n "${UWSM_WAIT_VARNAMES:-}" ]; } && has_cmd uwsm; then
                exec uwsm stop
            elif has_cmd hyprctl; then
                hyprctl eval 'hl.dispatch(hl.dsp.exit())' >/dev/null 2>&1 || exec hyprctl dispatch exit
            else
                echo "Compositor sem ação de saída configurada." >&2
                exit 1
            fi
        else
            echo "Compositor sem ação de saída configurada." >&2
            exit 1
        fi
        ;;

    reboot)
        exec systemctl reboot
        ;;

    poweroff|shutdown)
        exec systemctl poweroff
        ;;

    *)
        echo "Unknown session action: $ACTION" >&2
        echo "Valid actions: lock, suspend, logout, reboot, poweroff" >&2
        exit 1
        ;;
esac

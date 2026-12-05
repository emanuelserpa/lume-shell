#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
DEV_BIN="$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session"
if [ -x "$DEV_BIN" ]; then
    exec "$DEV_BIN" "$@"
fi

if [ -x /usr/lib/lume-shell/lumeshell-session ]; then
    exec /usr/lib/lume-shell/lumeshell-session "$@"
fi

case "${1:-}" in
    usage)
        shift
        exec python3 -B "$SCRIPT_DIR/system-usage.py" "$@"
        ;;
    sensors)
        exec python3 -B "$SCRIPT_DIR/hardware-sensors.py"
        ;;
    network-status)
        shift
        exec python3 -B "$SCRIPT_DIR/network-status.py" "$@"
        ;;
    bluetooth-status)
        exec python3 -B "$SCRIPT_DIR/bluetooth-status.py"
        ;;
    kdeconnect-status)
        exec python3 -B "$SCRIPT_DIR/kdeconnect-status.py"
        ;;
    brightness-status)
        exec python3 -B "$SCRIPT_DIR/brightness-status.py"
        ;;
    brightness-action)
        shift
        exec python3 -B "$SCRIPT_DIR/brightness-action.py" "$@"
        ;;
    battery-health)
        exec python3 -B "$SCRIPT_DIR/battery-health.py"
        ;;
    battery-charge-limit-status)
        exec python3 -B "$SCRIPT_DIR/battery-charge-limit.py" status
        ;;
    cpu-boost-status)
        exec python3 -B "$SCRIPT_DIR/cpu-boost.py" status
        ;;
    game-status)
        exec python3 -B "$SCRIPT_DIR/game-status.py"
        ;;
    recording-status)
        exec python3 -B "$SCRIPT_DIR/screen-recording.py" status
        ;;
    run-bounded)
        shift
        exec python3 -B "$SCRIPT_DIR/bounded-command.py" "$@"
        ;;
esac

exit 0

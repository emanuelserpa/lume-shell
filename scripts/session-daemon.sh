#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
if [ -x /usr/lib/lume-shell/lumeshell-session ]; then
    exec /usr/lib/lume-shell/lumeshell-session "$@"
fi

DEV_BIN="$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session"
if [ -x "$DEV_BIN" ]; then
    exec "$DEV_BIN" "$@"
fi

case "${1:-}" in
    usage)
        shift
        exec python3 -B "$SCRIPT_DIR/system-usage.py" "$@"
        ;;
    sensors)
        exec python3 -B "$SCRIPT_DIR/hardware-sensors.py"
        ;;
esac

exit 0

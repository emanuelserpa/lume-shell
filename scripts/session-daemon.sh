#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
if [ -n "${LUMESHELL_SESSION_BIN:-}" ] && [ -x "$LUMESHELL_SESSION_BIN" ]; then
    exec "$LUMESHELL_SESSION_BIN" "$@"
fi
DEV_BIN="$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session"
if [ -x "$DEV_BIN" ]; then
    exec "$DEV_BIN" "$@"
fi
DEBUG_BIN="$SCRIPT_DIR/../system/lumeshell-session/target/debug/lumeshell-session"
if [ -x "$DEBUG_BIN" ]; then
    exec "$DEBUG_BIN" "$@"
fi

if [ -x /usr/lib/lume-shell/lumeshell-session ]; then
    exec /usr/lib/lume-shell/lumeshell-session "$@"
fi

printf 'lumeshell-session binary not found; compile system/lumeshell-session or install lume-shell\n' >&2
exit 127

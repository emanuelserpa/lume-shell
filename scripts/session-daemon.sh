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

printf 'lumeshell-session binary not found; compile system/lumeshell-session or install lume-shell\n' >&2
exit 127

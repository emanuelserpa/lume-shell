#!/usr/bin/env bash
set -u

CMD="${1:-}"

if [[ -z "$CMD" ]]; then
    exit 0
fi

DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
SHELL_BIN="${SHELL:-/bin/bash}"
run_shell=(sh -lc "$CMD; status=\$?; printf '\n[exit %s]\n' \"\$status\"; exec \"$SHELL_BIN\"")

exec "$DIR/open-terminal.sh" -- "${run_shell[@]}"

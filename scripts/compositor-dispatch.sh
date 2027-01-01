#!/usr/bin/env bash
# =============================================================================
# compositor-dispatch.sh — Agnostic Compositor Dispatcher
# =============================================================================
# Encapsulates compositor-specific IPC and syntax (Lua vs classic conf) so that
# visible QML surfaces remain decoupled from compositor internal syntax.
# =============================================================================
set -euo pipefail

ACTION="${1:-}"
CURRENT_DESKTOP="${XDG_CURRENT_DESKTOP:-}"
CURRENT_DESKTOP="${CURRENT_DESKTOP,,}"

if [ -z "$ACTION" ]; then
    echo "Usage: compositor-dispatch.sh <workspace|window|close-window|submap|display-projection|dpms|shell-blur> [args...]" >&2
    exit 1
fi

# Apply only Lume's layer effects; never change the compositor-wide blur setting.
# Hyprland's existing glass-settings backend handles its native layer rules.
if [ "$ACTION" = "shell-blur" ]; then
    BLUR_STATE="${2:-}"
    if [ "$BLUR_STATE" != "on" ] && [ "$BLUR_STATE" != "off" ]; then
        printf '%s\n' '{"ok":false,"version":1,"error":"O desfoque aceita on ou off."}'
        exit 2
    fi
    if [[ ":${CURRENT_DESKTOP}:" != *:sway:* && ":${CURRENT_DESKTOP}:" != *:swayfx:* && -z "${SWAYSOCK:-}" ]]; then
        printf '%s\n' '{"ok":false,"version":1,"error":"Este controle requer uma sessão SwayFX."}'
        exit 1
    fi
    if ! command -v swaymsg >/dev/null 2>&1; then
        printf '%s\n' '{"ok":false,"version":1,"error":"Não foi possível acessar o SwayFX."}'
        exit 1
    fi
    BLUR_EFFECT=disable
    BLUR_JSON=false
    if [ "$BLUR_STATE" = "on" ]; then
        BLUR_EFFECT=enable
        BLUR_JSON=true
    fi
    layer_commands=(
        "layer_effects \"quickshell\" blur $BLUR_EFFECT"
        'layer_effects "lume-shell-transparent-bar" blur disable'
    )
    if [ "$BLUR_STATE" = "on" ]; then
        layer_commands=('layer_effects "quickshell" blur_ignore_transparent enable' "${layer_commands[@]}")
    fi
    for layer_command in "${layer_commands[@]}"; do
        if ! layer_response=$(swaymsg -r -- "$layer_command" 2>/dev/null); then
            printf '%s\n' '{"ok":false,"version":1,"error":"Não foi possível aplicar o desfoque no SwayFX."}'
            exit 1
        fi
        if ! python3 -B -c '
import json, sys
try:
    reply = json.loads(sys.argv[1])
    valid = isinstance(reply, list) and len(reply) > 0 and all(
        isinstance(item, dict) and item.get("success") is True for item in reply)
except (ValueError, TypeError):
    valid = False
sys.exit(0 if valid else 1)
' "$layer_response"; then
            printf '%s\n' '{"ok":false,"version":1,"error":"O compositor não aceitou o controle de desfoque do Lume."}'
            exit 1
        fi
    done
    printf '{"ok":true,"version":1,"error":null,"blur":%s}\n' "$BLUR_JSON"
    exit 0
fi

# Mango uses numeric tags rather than the ext-workspace protocol. Keep its
# native IPC and argument grammar at this backend boundary; UI passes a stable
# tag number and optional output name only.
if [[ ":${CURRENT_DESKTOP}:" == *:mango:* ]]; then
    case "$ACTION" in
        workspace)
            TARGET="${2:-1}"
            OUTPUT="${3:-}"
            if [[ ! "$TARGET" =~ ^[1-9]$ ]]; then
                echo "mango: only numeric tags 1-9 are supported (got '$TARGET')" >&2
                exit 1
            fi
            if ! command -v mmsg >/dev/null 2>&1; then
                echo "mango: mmsg not found" >&2
                exit 1
            fi
            if [ -n "$OUTPUT" ]; then
                if [[ ! "$OUTPUT" =~ ^[[:alnum:]_.:-]+$ ]]; then
                    echo "mango: invalid output name" >&2
                    exit 1
                fi
                exec mmsg dispatch "viewcrossmon,$TARGET,$OUTPUT"
            fi
            exec mmsg dispatch "view,$TARGET"
            ;;
        dpms)
            STATE="${2:-on}"
            if [ "$STATE" != "on" ] && [ "$STATE" != "off" ]; then
                echo "mango: dpms expects on or off" >&2
                exit 1
            fi
            if command -v wlopm >/dev/null 2>&1; then
                exec wlopm "--$STATE" '*'
            fi
            exit 0
            ;;
        *)
            echo "Unknown action: $ACTION" >&2
            exit 1
            ;;
    esac
fi

# labwc has no IPC: numeric desktop switching is injected as Logo+N through
# wtype, which requires matching W-1..N keybinds (GoToDesktop) in rc.xml.
# Checked before hyprctl because the binary may exist while idle in a labwc
# session. Only numeric targets are supported (no e±1 scrolling, no direct
# window focus).
if [ -n "${LABWC_PID:-}" ] || [[ "${XDG_CURRENT_DESKTOP:-}" == *labwc* ]]; then
    case "$ACTION" in
        workspace)
            TARGET="${2:-1}"
            if [[ ! "$TARGET" =~ ^([1-9]|10)$ ]]; then
                echo "labwc: only numeric desktops supported (got '$TARGET')" >&2
                exit 1
            fi
            if ! command -v wtype >/dev/null 2>&1; then
                echo "labwc: wtype not found" >&2
                exit 1
            fi
            if [ "$TARGET" = 10 ]; then TARGET=0; fi
            exec wtype -M logo -k "$TARGET"
            ;;
        window)
            echo "labwc: direct window focus unsupported" >&2
            exit 1
            ;;
        dpms)
            STATE="${2:-on}"
            if [ "$STATE" != "on" ] && [ "$STATE" != "off" ]; then
                echo "labwc: dpms expects on or off" >&2
                exit 1
            fi
            if command -v wlopm >/dev/null 2>&1; then
                exec wlopm "--$STATE" '*'
            fi
            if command -v wlr-randr >/dev/null 2>&1; then
                exec wlr-randr --output eDP-1 "--$STATE"
            fi
            exit 0
            ;;
        *)
            echo "Unknown action: $ACTION" >&2
            exit 1
            ;;
    esac
fi

# Hyprland dispatch handling. A binary installed on the system does not mean
# the current Wayland session is Hyprland.
is_valid_hypr_workspace() {
    local value="$1"
    [[ "$value" =~ ^([1-9][0-9]*|[erm]?[+-][1-9][0-9]*|special(:[A-Za-z0-9_.-]+)?|name:[A-Za-z0-9_.-]+|[A-Za-z][A-Za-z0-9_.:-]{0,63})$ ]]
}

is_valid_hypr_address() {
    local value="$1"
    [[ "$value" =~ ^(0[xX])?[0-9a-fA-F]{1,32}$ ]]
}

if [[ ":${CURRENT_DESKTOP}:" == *:hyprland:* ]] && command -v hyprctl >/dev/null 2>&1; then
    # Use the native Rust socket dispatcher in production; fake-PATH tests still test bash logic below.
    if [ "$ACTION" != "display-projection" ] && [ "$(command -v hyprctl 2>/dev/null || true)" = "/usr/bin/hyprctl" ]; then
        SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
        RUST_SESSION=""
        if [ -x /usr/lib/lume-shell/lumeshell-session ]; then
            RUST_SESSION=/usr/lib/lume-shell/lumeshell-session
        elif [ -x "$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session" ]; then
            RUST_SESSION="$SCRIPT_DIR/../system/lumeshell-session/target/release/lumeshell-session"
        fi
        if [ -n "$RUST_SESSION" ]; then
            exec "$RUST_SESSION" dispatch "$@"
        fi
    fi
    case "$ACTION" in
        submap)
            exec hyprctl submap
            ;;
        display-projection)
            MODE="${2:-}"
            case "$MODE" in
                computer|duplicate|extend|external) ;;
                *) echo "hyprland: invalid display projection mode" >&2; exit 1 ;;
            esac
            SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
            exec python3 -B "$SCRIPT_DIR/display-projection.py" apply "$MODE"
            ;;
        workspace)
            TARGET="${2:-1}"
            if ! is_valid_hypr_workspace "$TARGET"; then
                echo "hyprland: invalid workspace target '$TARGET'" >&2
                exit 1
            fi
            # 1. Try Lua dispatcher (Hyprland 0.55+ with Lua configuration)
            if hyprctl dispatch "hl.dsp.focus({ workspace = \"$TARGET\" })" >/dev/null 2>&1; then
                exit 0
            fi
            # 2. Fallback to classic hyprlang dispatcher syntax
            exec hyprctl dispatch workspace "$TARGET"
            ;;

        window)
            ADDR="${2:-}"
            WS="${3:-}"
            if ! is_valid_hypr_address "$ADDR"; then
                echo "hyprland: invalid window address '$ADDR'" >&2
                exit 1
            fi
            if [ -n "$WS" ] && ! is_valid_hypr_workspace "$WS"; then
                echo "hyprland: invalid workspace '$WS'" >&2
                exit 1
            fi

            if [ -n "$WS" ] && [[ ! "$WS" =~ ^special(:|$) ]]; then
                LUA="(function() hl.dispatch(hl.dsp.focus({ workspace = \"$WS\" })); return hl.dsp.focus({ window = \"address:$ADDR\" }) end)()"
                if hyprctl dispatch "$LUA" >/dev/null 2>&1; then
                    exit 0
                fi
                hyprctl dispatch workspace "$WS" >/dev/null 2>&1 || true
            else
                LUA="hl.dsp.focus({ window = \"address:$ADDR\" })"
                if hyprctl dispatch "$LUA" >/dev/null 2>&1; then
                    exit 0
                fi
            fi

            # Fallback to classic hyprlang dispatcher syntax
            exec hyprctl dispatch focuswindow "address:$ADDR"
            ;;

        close-window)
            ADDR="${2:-}"
            if ! is_valid_hypr_address "$ADDR"; then
                echo "hyprland: invalid window address '$ADDR'" >&2
                exit 1
            fi
            exec hyprctl dispatch killwindow "address:$ADDR"
            ;;

        dpms)
            STATE="${2:-on}"
            if [ "$STATE" != "on" ] && [ "$STATE" != "off" ]; then
                echo "hyprland: dpms expects on or off" >&2
                exit 1
            fi
            if hyprctl dispatch "hl.dsp.dpms({ action = \"$STATE\" })" >/dev/null 2>&1; then
                exit 0
            fi
            exec hyprctl dispatch dpms "$STATE"
            ;;

        *)
            echo "Unknown action: $ACTION" >&2
            exit 1
            ;;
    esac
fi

# Fallback for future compositor support (e.g. swaymsg, niri msg)
echo "No supported compositor detected or command failed." >&2
exit 1

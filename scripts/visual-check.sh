#!/usr/bin/env bash
# =============================================================================
# visual-check.sh — Lightweight Visual Regression & Environment Verification
# =============================================================================
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

BOLD="\033[1m"
GREEN="\033[32m"
YELLOW="\033[33m"
RED="\033[31m"
CYAN="\033[36m"
RESET="\033[0m"

echo -e "${BOLD}${CYAN}=== Quickshell Visual Regression & Surface Verification ===${RESET}\n"

FAIL_COUNT=0
SHELL_ACTIVE=false
CURRENT_DESKTOP="${XDG_CURRENT_DESKTOP:-}"
CURRENT_DESKTOP="${CURRENT_DESKTOP,,}"

# 1. Lume Service Health
echo -e "${BOLD}[1/4] Checking the active shell service...${RESET}"
if systemctl --user is-active --quiet lume-shell.service; then
    SHELL_ACTIVE=true
    echo -e "  ${GREEN}✓${RESET} lume-shell.service is running (active)"
elif systemctl --user is-active --quiet quickshell.service; then
    SHELL_ACTIVE=true
    echo -e "  ${YELLOW}!${RESET} Legacy quickshell.service is active; package unit is lume-shell.service"
else
    echo -e "  ${RED}✗${RESET} No active lume-shell.service or legacy quickshell.service"
    FAIL_COUNT=$((FAIL_COUNT + 1))
fi

# 2. Wayland Layer-Shell Surfaces (hyprctl layers)
echo -e "\n${BOLD}[2/4] Verifying Wayland Layer-Shell surfaces...${RESET}"
if [[ ":${CURRENT_DESKTOP}:" == *:hyprland:* ]] && command -v hyprctl >/dev/null 2>&1; then
    layers_output=""
    if [[ "$SHELL_ACTIVE" == true ]]; then
        # systemd can report the unit active before Quickshell has mapped its bar.
        # Give the compositor a short bounded window to expose the layer surface.
        for ((attempt = 0; attempt < 20; attempt++)); do
            layers_output="$(hyprctl layers 2>/dev/null || true)"
            if echo "$layers_output" | grep -E "namespace: (quickshell|lume-shell-transparent-bar)\b" >/dev/null 2>&1; then
                break
            fi
            if (( attempt < 19 )); then
                sleep 0.25
            fi
        done
    else
        layers_output="$(hyprctl layers 2>/dev/null || true)"
    fi
    if echo "$layers_output" | grep -E "namespace: (quickshell|lume-shell-transparent-bar)\b" >/dev/null 2>&1; then
        echo -e "  ${GREEN}✓${RESET} lume-shell layer-shell surface detected"

        # Check height metric against known BarStyle presets (30, 34, 35, or 37px)
        if echo "$layers_output" | grep -E -C 1 "namespace: (quickshell|lume-shell-transparent-bar)\b" | grep -E "xywh: [0-9]+ [0-9]+ [0-9]+ (30|34|35|37)\b" >/dev/null 2>&1; then
            echo -e "  ${GREEN}✓${RESET} Bar height verified (matches active bar style preset)"
        else
            echo -e "  ${YELLOW}!${RESET} Notice: bar height differs from standard presets (30/34/35/37px)"
        fi
    else
        echo -e "  ${RED}✗${RESET} No quickshell layer surface found in hyprctl layers"
        FAIL_COUNT=$((FAIL_COUNT + 1))
    fi
else
    echo -e "  ${YELLOW}!${RESET} Hyprland layer check not applicable to this compositor"
fi

# 3. Typography Verification (Noto Sans & JetBrainsMono)
echo -e "\n${BOLD}[3/4] Checking required typography...${RESET}"
if command -v fc-list >/dev/null 2>&1; then
    has_noto=false
    has_mono=false
    if fc-list : family | grep -iE "Adwaita Sans|Noto Sans" >/dev/null 2>&1; then
        has_noto=true
        echo -e "  ${GREEN}✓${RESET} Primary UI font found (Adwaita Sans / Noto Sans)"
    else
        echo -e "  ${RED}✗${RESET} Primary UI font missing (expected Adwaita Sans or Noto Sans)"
        FAIL_COUNT=$((FAIL_COUNT + 1))
    fi

    if fc-list : family | grep -i "JetBrainsMono" >/dev/null 2>&1; then
        has_mono=true
        echo -e "  ${GREEN}✓${RESET} Monospace & Nerd Font found: JetBrainsMono Nerd Font"
    else
        echo -e "  ${YELLOW}!${RESET} Monospace font warning: JetBrainsMono Nerd Font"
    fi
else
    echo -e "  ${YELLOW}!${RESET} fc-list not available (skipped font check)"
fi

# 4. Visual Checklist Summary
echo -e "\n${BOLD}[4/4] Visual Checklist Reference:${RESET}"
echo -e "  Detailed contract: ${CYAN}docs/visual-regression-checklist.md${RESET}"
echo -e "  Key visual items to confirm visually on desktop:"
echo -e "    - [ ] Top bar margins (3px inset, 9px radius, centered clusters)"
echo -e "    - [ ] Center dashboard (Escape dismiss, 3 proportional columns, page dots < 840px)"
echo -e "    - [ ] Spotlight launcher (SUPER+D: 560px modal, SUPER+C: 820x500px split-view)"
echo -e "    - [ ] Hardware popups (Network after Tray, Bluetooth, Audio sliders, Media blur)"
echo -e "    - [ ] Notification toasts (Top-right 12px margins, zero ghost bubbles)"

echo ""
if [ "$FAIL_COUNT" -eq 0 ]; then
    echo -e "${GREEN}${BOLD}Visual environment verification passed!${RESET}\n"
    exit 0
else
    echo -e "${RED}${BOLD}Visual verification reported $FAIL_COUNT issue(s).${RESET}\n"
    exit 1
fi

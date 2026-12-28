#!/usr/bin/env bash
# Runs update backends without a terminal and streams JSON progress to Quickshell.
set -u

MODE="${1:-all}"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
LOG_FILE="$(python3 -B "$SCRIPT_DIR/update-log.py" prepare 2>/dev/null)" \
  || LOG_FILE="/tmp/lume-shell-update-${UID:-unknown}.log"
[[ -n "$LOG_FILE" ]] || LOG_FILE="/tmp/lume-shell-update-${UID:-unknown}.log"

FAILED=()
STEP=0
TOTAL=1

emit_stage() {
  STEP=$((STEP + 1))
  local text="$1"
  python3 -B -c 'import json, sys; print(json.dumps({"type":"stage","step":int(sys.argv[1]),"total":int(sys.argv[2]),"text":sys.argv[3]}, ensure_ascii=False, separators=(",", ":")))' \
    "$STEP" "$TOTAL" "$text"
  printf 'Etapa %d/%d: %s\n' "$STEP" "$TOTAL" "$text" >>"$LOG_FILE"
}

run_arch_stage() {
  local label="$1"
  shift
  emit_stage "$label"
  set -o pipefail
  "$@" 2>&1 \
    | tr '\r' '\n' \
    | while IFS= read -r line; do
        printf '%s\n' "$line" >>"$LOG_FILE"
        if [[ "$line" =~ ^[[:space:]]*\(([[:space:]]*[0-9]+)/([[:space:]]*[0-9]+)\)[[:space:]]+(upgrading|installing|reinstalling|downloading|removing|atualizando|instalando|reinstalando|baixando|removendo|checking|verificando)[[:space:]] ]]; then
          local cur="${BASH_REMATCH[1]// /}"
          local tot="${BASH_REMATCH[2]// /}"
          local verb="${BASH_REMATCH[3]}"
          if (( tot > 0 )); then
            local pct=$(( cur * 100 / tot ))
            (( pct > 100 )) && pct=100
            printf '{"type":"progress","backend":"arch","percent":%d,"item":%d,"items":%d,"text":"%s"}\n' \
              "$pct" "$cur" "$tot" "$verb"
          fi
        fi
      done
  local rc=${PIPESTATUS[0]}
  set +o pipefail
  if (( rc != 0 )); then
    FAILED+=("$label")
    printf '%s: falhou (código %d)\n' "$label" "$rc" >>"$LOG_FILE"
  else
    printf '%s: concluído\n' "$label" >>"$LOG_FILE"
  fi
}

run_stage() {
  local label="$1"
  shift
  emit_stage "$label"
  if "$@" >>"$LOG_FILE" 2>&1; then
    printf '%s: concluído\n' "$label" >>"$LOG_FILE"
  else
    local rc=$?
    FAILED+=("$label")
    printf '%s: falhou (código %d)\n' "$label" "$rc" >>"$LOG_FILE"
  fi
}

run_flatpak_stage() {
  emit_stage "Flatpak"
  set -o pipefail
  flatpak update -y 2>&1 \
    | tr '\r' '\n' \
    | while IFS= read -r line; do
        printf '%s\n' "$line" >>"$LOG_FILE"
        if [[ "$line" =~ (Updating|Atualizando)[[:space:]]+([0-9]+)/([0-9]+).*[^0-9]([0-9]{1,3})% ]]; then
          printf '{"type":"progress","percent":%d,"item":%d,"items":%d}\n' \
            "${BASH_REMATCH[4]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}"
          printf 'Flatpak: %s/%s · %s%%\n' \
            "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}" "${BASH_REMATCH[4]}" >>"$LOG_FILE"
        fi
      done
  local rc=${PIPESTATUS[0]}
  set +o pipefail
  if (( rc != 0 )); then
    FAILED+=("Flatpak")
    printf 'Flatpak: falhou (código %d)\n' "$rc" >>"$LOG_FILE"
  else
    printf 'Flatpak: concluído\n' >>"$LOG_FILE"
  fi
}

run_repo() {
  if ! command -v pkexec >/dev/null 2>&1; then
    FAILED+=("Repositórios (pkexec ausente)")
    emit_stage "Polkit não encontrado para atualizar os repositórios"
    return
  fi
  run_arch_stage "Repositórios oficiais" pkexec /usr/bin/pacman -Syu --noconfirm
}

run_aur() {
  if ! command -v yay >/dev/null 2>&1; then
    FAILED+=("AUR (yay ausente)")
    emit_stage "yay não encontrado; etapa AUR ignorada"
    return
  fi
  run_arch_stage "Pacotes AUR" yay -Syu --aur --noconfirm \
    --answerdiff None --answeredit None --answerclean None \
    --sudo "$SCRIPT_DIR/yay-pkexec.sh"
}

run_arch_all() {
  if ! command -v yay >/dev/null 2>&1; then
    run_repo
    FAILED+=("AUR (yay ausente)")
    emit_stage "AUR ignorado; yay não está instalado"
    return
  fi
  # A single yay transaction covers official repositories and AUR packages.
  # Running pacman -Syu first and yay -Syu afterward duplicated elevation.
  run_arch_stage "Repositórios e AUR" yay -Syu --noconfirm \
    --answerdiff None --answeredit None --answerclean None \
    --sudo "$SCRIPT_DIR/yay-pkexec.sh"
}

run_flatpak() {
  if ! command -v flatpak >/dev/null 2>&1; then
    emit_stage "Flatpak não instalado; etapa ignorada"
    return
  fi
  run_flatpak_stage
  if [[ ${#FAILED[@]} -eq 0 || "${FAILED[-1]}" != "Flatpak" ]]; then
    flatpak uninstall --unused -y >>"$LOG_FILE" 2>&1 || true
  fi
}

find_brew() {
  if command -v brew >/dev/null 2>&1; then
    command -v brew
    return
  fi
  for candidate in \
    /opt/brew/bin/brew \
    /home/linuxbrew/.linuxbrew/bin/brew \
    /usr/local/bin/brew \
    /opt/homebrew/bin/brew
  do
    [[ -x "$candidate" ]] && { printf '%s\n' "$candidate"; return; }
  done
}

run_brew() {
  local brew_bin
  brew_bin="$(find_brew || true)"
  if [[ -z "$brew_bin" ]]; then
    emit_stage "Homebrew não instalado; etapa ignorada"
    return
  fi
  run_stage "Homebrew" run_brew_updates "$brew_bin"
}

run_brew_updates() {
  local brew_bin="$1"
  "$brew_bin" update && "$brew_bin" upgrade || return $?
  "$brew_bin" cleanup || true
}

run_appimage() {
  if ! command -v flatpak >/dev/null 2>&1 \
      || ! flatpak info it.mijorus.gearlever >>"$LOG_FILE" 2>&1; then
    emit_stage "Gear Lever não instalado; etapa AppImage ignorada"
    return
  fi
  run_stage "AppImages (Gear Lever)" flatpak run it.mijorus.gearlever --update --all --yes
}

case "$MODE" in
  repo|aur|flatpak|brew|appimage) TOTAL=1 ;;
  all) TOTAL=4 ;;
  *) printf '{"type":"done","ok":false,"text":"Modo de atualização inválido."}\n'; exit 2 ;;
esac

case "$MODE" in
  repo) run_repo ;;
  aur) run_aur ;;
  flatpak) run_flatpak ;;
  brew) run_brew ;;
  appimage) run_appimage ;;
  all)
    if ! command -v yay >/dev/null 2>&1; then TOTAL=5; fi
    run_arch_all
    run_flatpak
    run_brew
    run_appimage
    ;;
esac

if (( ${#FAILED[@]} == 0 )); then
  summary="Atualização concluída."
  ok=true
else
  summary="Concluída com ${#FAILED[@]} falha(s): ${FAILED[*]}"
  ok=false
fi
reboot_required=false
if [[ -f "$SCRIPT_DIR/update-notify.py" ]]; then
  if python3 -B "$SCRIPT_DIR/update-notify.py" post-status 2>/dev/null | grep -Eq '"reboot_required":[[:space:]]*true'; then
    reboot_required=true
  fi
fi
python3 -B -c 'import json, sys; print(json.dumps({"type":"done","ok":sys.argv[1]=="true","text":sys.argv[2],"reboot_required":sys.argv[3]=="true"}, ensure_ascii=False, separators=(",", ":")))' \
  "$ok" "$summary" "$reboot_required"
printf '%s\n' "$summary" >>"$LOG_FILE"
python3 -B "$SCRIPT_DIR/update-log.py" record-status "$ok" "$summary" "$LOG_FILE" >/dev/null 2>&1 || true
if [[ -f "$SCRIPT_DIR/update-notify.py" && "${LUME_SKIP_UPDATE_NOTIFY:-0}" != "1" ]]; then
  python3 -B "$SCRIPT_DIR/update-notify.py" notify-done --ok "$ok" --text "$summary" --reboot "$reboot_required" >/dev/null 2>&1 || true
fi

#!/usr/bin/env bash
set -u

pause_before_exit() {
    local code="${1:-0}"
    printf '\n'
    if [[ "$code" -eq 0 ]]; then
        printf 'Operação concluída. Pressione Enter para fechar...'
    else
        printf 'Operação falhou (código %s). Pressione Enter para fechar...' "$code"
    fi
    read -r _ </dev/tty 2>/dev/null || read -r _ || true
    exit "$code"
}

validate_name() {
    [[ "${1:-}" =~ ^[a-zA-Z0-9][a-zA-Z0-9_.-]*$ ]]
}

validate_runtime() {
    [[ "${1:-}" == "podman" || "${1:-}" == "docker" ]]
}

validate_distrobox_bin() {
    local bin="${1:-}"
    [[ -n "$bin" && "$bin" != "-" && -x "$bin" ]]
}

wait_distrobox_init_ready() {
    local runtime="$1"
    local name="$2"
    local running
    running="$("$runtime" inspect --format '{{.State.Running}}' "$name" 2>/dev/null || true)"
    [[ "$running" == "true" ]] || return 0
    if "$runtime" exec "$name" test -e /.containersetupdone >/dev/null 2>&1; then
        return 0
    fi
    printf 'Container %s está concluindo a configuração inicial (distrobox-init).\n' "$name"
    printf 'Acompanhe o progresso abaixo; o terminal abrirá automaticamente ao finalizar:\n\n'
    "$runtime" logs --tail 25 -f "$name" 2>&1 &
    local logs_pid=$!
    while true; do
        running="$("$runtime" inspect --format '{{.State.Running}}' "$name" 2>/dev/null || true)"
        if [[ "$running" != "true" ]]; then
            kill "$logs_pid" >/dev/null 2>&1 || true
            wait "$logs_pid" >/dev/null 2>&1 || true
            printf '\nO container %s encerrou durante a inicialização.\n' "$name" >&2
            return 1
        fi
        if "$runtime" exec "$name" test -e /.containersetupdone >/dev/null 2>&1; then
            kill "$logs_pid" >/dev/null 2>&1 || true
            wait "$logs_pid" >/dev/null 2>&1 || true
            printf '\nConfiguração inicial concluída!\n\n'
            return 0
        fi
        sleep 1
    done
}

ACTION="${1:-}"
shift || true

case "$ACTION" in
    shell)
        RUNTIME="${1:-podman}"
        NAME="${2:-}"
        DBX_BIN="${3:--}"
        validate_runtime "$RUNTIME" || { printf 'Runtime inválido.\n' >&2; pause_before_exit 2; }
        validate_name "$NAME" || { printf 'Nome de container inválido.\n' >&2; pause_before_exit 2; }
        if validate_distrobox_bin "$DBX_BIN"; then
            wait_distrobox_init_ready "$RUNTIME" "$NAME" || pause_before_exit 1
            "$DBX_BIN" enter "$NAME" --no-workdir
            rc=$?
            [[ "$rc" -eq 0 ]] && exit 0
            pause_before_exit "$rc"
        fi
        "$RUNTIME" start "$NAME" >/dev/null 2>&1 || true
        if "$RUNTIME" exec -it "$NAME" /bin/sh -lc 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'; then
            exit 0
        else
            pause_before_exit "$?"
        fi
        ;;
    logs)
        RUNTIME="${1:-podman}"
        NAME="${2:-}"
        validate_runtime "$RUNTIME" || { printf 'Runtime inválido.\n' >&2; pause_before_exit 2; }
        validate_name "$NAME" || { printf 'Nome de container inválido.\n' >&2; pause_before_exit 2; }
        "$RUNTIME" logs -f --tail 200 "$NAME"
        pause_before_exit "$?"
        ;;
    upgrade)
        DBX_BIN="${1:-}"
        NAME="${2:-}"
        validate_distrobox_bin "$DBX_BIN" || { printf 'Distrobox indisponível.\n' >&2; pause_before_exit 2; }
        validate_name "$NAME" || { printf 'Nome de container inválido.\n' >&2; pause_before_exit 2; }
        for rt in podman docker; do
            if command -v "$rt" >/dev/null 2>&1 && "$rt" inspect "$NAME" >/dev/null 2>&1; then
                wait_distrobox_init_ready "$rt" "$NAME" || pause_before_exit 1
                break
            fi
        done
        "$DBX_BIN" upgrade "$NAME"
        pause_before_exit "$?"
        ;;
    upgrade-all)
        DBX_BIN="${1:-}"
        validate_distrobox_bin "$DBX_BIN" || { printf 'Distrobox indisponível.\n' >&2; pause_before_exit 2; }
        "$DBX_BIN" upgrade --all
        pause_before_exit "$?"
        ;;
    create)
        DBX_BIN="${1:-}"
        NAME="${2:-}"
        IMAGE="${3:-}"
        FLAGS="${4:-}"
        validate_distrobox_bin "$DBX_BIN" || { printf 'Distrobox indisponível.\n' >&2; pause_before_exit 2; }
        validate_name "$NAME" || { printf 'Nome de container inválido.\n' >&2; pause_before_exit 2; }
        [[ -n "$IMAGE" && "$IMAGE" != -* ]] || { printf 'Imagem inválida.\n' >&2; pause_before_exit 2; }
        ARGS=(create --yes --name "$NAME" --image "$IMAGE")
        IFS=',' read -ra flag_items <<<"$FLAGS"
        for flag in "${flag_items[@]}"; do
            case "$flag" in
                init) ARGS+=(--init --additional-packages systemd) ;;
                nvidia) ARGS+=(--nvidia) ;;
                root) ARGS+=(--root) ;;
                no-entry) ARGS+=(--no-entry) ;;
            esac
        done
        "$DBX_BIN" "${ARGS[@]}"
        pause_before_exit "$?"
        ;;
    clone)
        DBX_BIN="${1:-}"
        SOURCE_NAME="${2:-}"
        NEW_NAME="${3:-}"
        validate_distrobox_bin "$DBX_BIN" || { printf 'Distrobox indisponível.\n' >&2; pause_before_exit 2; }
        validate_name "$SOURCE_NAME" || { printf 'Container origem inválido.\n' >&2; pause_before_exit 2; }
        validate_name "$NEW_NAME" || { printf 'Nome do clone inválido.\n' >&2; pause_before_exit 2; }
        "$DBX_BIN" create --yes --clone "$SOURCE_NAME" --name "$NEW_NAME"
        pause_before_exit "$?"
        ;;
    *)
        printf 'Ação desconhecida: %s\n' "$ACTION" >&2
        pause_before_exit 2
        ;;
esac

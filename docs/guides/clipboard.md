# Clipboard Manager (Native Backend)

## Visão Geral

O histórico do clipboard usa um backend nativo de Wayland integrado ao Quickshell.

A arquitetura combina:
- **`wl-paste --watch`**: observador de eventos de seleção do Wayland em tempo real;
- **`lumeshell-session clipboard-daemon`** (`system/lumeshell-session/src/clipboard_daemon.rs`): daemon nativo em Rust responsável pela supervisão e captura;
- **`lumeshell-session clipboard_store`** (`system/lumeshell-session/src/clipboard_store.rs`): camada de persistência em Rust com SQLite (modo WAL) e transações seguras;
- **Blob storage**: armazenamento eficiente de imagens em disco no diretório dedicado;
- **`launcher/Spotlight.qml`**: frontend estilo Raycast / Alfred (`#` ou `SUPER+C`) com visualização instantânea, split-view e preview rico.

Ao reabrir o histórico, a interface mantém os itens já carregados em memória
enquanto uma única consulta ao SQLite atualiza a lista. Na primeira abertura,
exibe o estado de carregamento até essa consulta terminar. O arquivo de índice
em cache continua disponível para compatibilidade, mas não é lido em paralelo
com a consulta ao abrir o launcher.

Itens em cache permanecem visíveis durante a atualização, sem repetir o rótulo
“atualizando…” em cada linha; miniaturas e mudanças no estado `fresh` atualizam
os itens no lugar sem reconstruir a lista nem deslocar a seleção.

Enquanto o modo clipboard está aberto, a interface observa
`~/.cache/lume-shell/clipboard-change`. O backend atualiza esse marcador depois
de confirmar uma mudança no SQLite; o Spotlight agrupa eventos próximos e
reconsulta o histórico, preservando a seleção pelo ID do item. Fora desse
modo, não há consultas periódicas ao banco.

O callback do observador consome o conteúdo enviado por `wl-paste --watch` no
`stdin` antes de consultar MIME e gravar o item. Isso impede que uma captura
PNG grande bloqueie o pipe e paralise eventos seguintes.

O botão **Pausar** no cabeçalho do clipboard persiste a preferência em
`$XDG_STATE_HOME/lume-shell/clipboard-capture.json` (ou
`~/.local/state/lume-shell/clipboard-capture.json`). Enquanto pausado, uma faixa
de aviso no topo do modo `#` deixa o estado visível com ação direta de
**Retomar**; os callbacks ainda drenam o pipe do Wayland, mas não consultam MIME
nem armazenam a seleção. **Retomar** volta a capturar as próximas mudanças; não
importa retroativamente o conteúdo atual. A preferência sobrevive à
reinicialização do shell. O recurso pausa toda captura e não tenta reconhecer
senhas ou outros conteúdos sensíveis automaticamente. Se a preferência existir
mas estiver corrompida ou inacessível, a captura fica pausada por segurança;
apagar o arquivo restaura o padrão ativo.

Atalhos de ação do item selecionado mantêm o foco no Spotlight mesmo após
interagir com o texto da prévia: `Enter` restaura e fecha, `Ctrl+Enter` executa
a ação secundária (`Abrir imagem` ou copiar mantendo aberto com indicação
`Copiado ✓`), `Del` remove o item e `→` ou `Ctrl+K` abre o painel de ações.

The paused `--capture` callback is covered through its real subprocess entrypoint
with a 2.1 MiB stdin payload and temporary XDG directories. It exits without
calling a sentinel `wl-paste` or creating the clipboard database. A second
integration check runs the daemon against a headless Labwc compositor and
`wl-copy`: an event sent while paused is absent from the isolated history, and
the next event after resume is captured. The script
`python3 -B scripts/test-clipboard-wayland-isolated.py` requires Labwc,
`dbus-run-session`, and `wl-clipboard`; it uses temporary XDG directories and
clears only its test compositor's selection on shutdown. It never connects to
the active desktop clipboard. `ClipboardPreview` was also inspected in a
Wayland harness with controlled stores in both Pausar and Retomar states; the
headless integration check verifies the corresponding persistence and event
effects.

Remover um item também apaga seu blob e thumbnail quando não há mais referência
no banco e atualiza o snapshot de compatibilidade. SQLite/WAL, snapshots do
sistema de arquivos e backups podem manter cópias físicas; remoção do histórico
não é garantia de apagamento forense.

---

## Arquitetura do Sistema

```
Wayland Compositor (Hyprland)
            │
            ▼ (seleção alterada)
   wl-paste --watch
            │
            ▼
scripts/session-daemon.sh clipboard-capture (chamado via wl-paste --watch)
            │
            ├─► Detecção de tipos MIME (wl-paste --list-types)
            │   ├─► Imagens: captura blob e calcula SHA-256
            │   └─► Texto: decodifica UTF-8, sanitiza e classifica (link, código, texto)
            │
            ├─► Deduplicação & Prevenção de loop
            │   ├─► Idêntico ao topo atual: ignora (sem loop de restore)
            │   └─► Já existente no histórico: promove para o topo
            │
            └─► Persistência SQLite & Blobs
                    │
                    ▼
     ~/.local/share/lume-shell/clipboard/
         ├── clipboard.db (WAL mode)
         └── blobs/<hash>.<ext>
```

---

## Localização dos Arquivos e Diretórios

### Diretório de Dados (XDG Data)
`~/.local/share/lume-shell/clipboard/`
- **`clipboard.db`**: banco SQLite principal (com WAL journaling ativo).
- **`blobs/`**: imagens (`.png`, `.jpg`, `.webp`, `.svg`, etc.) nomeadas com seu hash SHA-256.
- **`daemon.lock`**: arquivo de lock com `fcntl.flock` para impedir instâncias concorrentes do daemon.

### Diretório de Cache (XDG Cache)
`~/.cache/lume-shell/`
- **`clipboard-index.json`**: snapshot serializado de compatibilidade, atualizado pelo caminho legado; o SQLite é a fonte de verdade.

---

## Esquema da Tabela SQLite

```sql
CREATE TABLE clipboard_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    primary_mime TEXT,
    mime_types TEXT NOT NULL,
    text_preview TEXT,
    full_text TEXT,
    line_count INTEGER DEFAULT 0,
    char_count INTEGER DEFAULT 0,
    item_type TEXT NOT NULL,
    blob_path TEXT,
    pinned INTEGER DEFAULT 0
);

CREATE INDEX idx_clipboard_created ON clipboard_items(created_at DESC);
CREATE INDEX idx_clipboard_hash ON clipboard_items(content_hash);
```

### Características dos IDs:
- **IDs Permanentes**: O campo `id` é um inteiro autoincrementado do SQLite.
- Diferente da lógica antiga de índices posicionais de listas, a remoção ou inserção de itens nunca altera o `id` de itens existentes, eliminando condições de corrida ou erros de itens que "voltam" ao apagar.

---

## Captura e Prioridade de Tipos MIME

Quando a área de transferência do Wayland é atualizada, os tipos disponíveis são consultados via `wl-paste --list-types`:

1. **Imagens** (Prioridade alta se presente):
   - `image/png`, `image/jpeg`, `image/webp`, `image/gif`, `image/bmp`, `image/svg+xml`.
   - Limite de segurança: até 25 MiB.
   - O arquivo original é gravado em `blobs/<hash>.<ext>`.
2. **Textos**:
   - `text/plain;charset=utf-8`, `text/plain`, `UTF8_STRING`, `text/uri-list`, `text/html`.
   - Limite de segurança: até 2 MiB.
   - Textos têm quebras de linha e caracteres contados, e recebem classificação semântica:
     - URL (`http://` ou `https://`): ícone `󰌷`
     - Código (`{`, `function`, `import `, `def `, `<`): ícone `󰘐`
     - Texto comum: ícone `󰅇`

---

## Deduplicação e Prevenção de Loops

Ao restaurar um item com `wl-copy`, o Wayland gera um novo evento de seleção. Para evitar loops infinitos e entradas duplicadas:
- O daemon calcula o `content_hash` canônico do item copiado.
- Se o item mais recente do banco já possuir esse mesmo `content_hash`, a captura é um no-op silencioso.
- Se o conteúdo copiado já existe em uma posição anterior do histórico, sua data de criação (`created_at`) é atualizada para o timestamp atual, promovendo-o ao topo do histórico sem criar registros duplicados nem replicar blobs em disco.
- Capturas concorrentes obtêm o bloqueio de escrita do SQLite antes de consultar o hash. O snapshot mostra uma entrada por hash mesmo se uma corrida antiga deixou duplicatas no banco; os registros antigos não são apagados automaticamente.

---

## Retenção e Limpeza de Histórico

- **Spotlight**: carrega e exibe até 200 itens recentes no modo clipboard (`#` ou `SUPER+C`).
- **Capacidade padrão**: 500 itens não fixados (`pinned = 0`).
- Ao ultrapassar 500 itens, os registros mais antigos não fixados são apagados automaticamente.
- Itens com `pinned = 1` são preservados permanentemente da limpeza automática.
- Ao excluir um item (manual ou via retenção), o arquivo em `blobs/` é removido se e somente se nenhum outro registro no banco ainda apontar para ele.

---

## Restauração (`clipboard-restore`)

Ao pressionar `Enter` (ou clicar duas vezes) sobre um item no Spotlight:
- O helper consulta o item pelo seu `id` permanente no SQLite.
- Se for imagem, envia os bytes do blob para `wl-copy --type <primary_mime>`.
- Se for texto, envia o conteúdo completo em UTF-8 para `wl-copy --type <primary_mime>`.
- O item é promovido para o topo do histórico.
- O Spotlight fecha imediatamente após a confirmação.

Links de texto contendo somente uma URL HTTP(S) também oferecem “Baixar vídeo”
e “Baixar áudio” no painel de ações (`Ctrl+K` ou botão “Ações” no rodapé).
Também oferecem “Abrir no Aurora MPV”, que chama esse aplicativo diretamente;
se ele não estiver instalado, o Lume tenta `mpv`. `Enter` continua restaurando
o link ao clipboard.
O painel substitui temporariamente o preview; `Esc` retorna ao preview do item.
A detecção é local e não consulta
`yt-dlp` até a ação ser escolhida. `Enter` continua restaurando o link ao
clipboard; textos com URL acompanhada de conteúdo adicional não recebem ações
de download.

No modo Clipboard, `→` abre as ações do item selecionado e o rodapé indica esse
atalho.

---

## Remoção (`clipboard-remove`)

Ao pressionar `Shift+Delete` (ou clicar em `󰆴 Del` no cabeçalho do preview):
- O item é removido imediatamente da lista local na interface, proporcionando feedback visual com latência zero.
- O comando `clipboard-remove <id> <signature>` é enviado ao backend.
- O SQLite deleta a linha permanentemente e o arquivo blob correspondente é apagado caso não esteja em uso.
- A remoção atualiza `clipboard-index.json` quando ele existe, evitando que o item reapareça em consumidores legados após reinicializações. O cache é gravado por substituição atômica e pode ser descartado se estiver inválido; o SQLite continua sendo a fonte de verdade.

---

## Ciclo de Vida do Daemon

O daemon `clipboard-daemon` (`lumeshell-session clipboard-daemon`) é gerenciado diretamente pelo Quickshell via `services/ClipboardService.qml` instanciado no `ShellRoot` de `shell.qml`:
- Inicia uma única vez por sessão do desktop (nunca por monitor).
- Escuta sinais `SIGTERM`, `SIGINT` e `SIGHUP` para encerrar o processo filho `wl-paste` de forma limpa.
- Se o `wl-paste` encerrar inesperadamente (por exemplo, durante reinício do compositor), o supervisor reinicia o monitor após 1 segundo.
- Um lockfile em `~/.local/share/lume-shell/clipboard/daemon.lock` garante que apenas uma instância do daemon opere simultaneamente.

---

## Dependências

- **lumeshell-session** (binário Rust nativo em `/usr/lib/lume-shell/lumeshell-session`, linkado a `libsqlite3`).
- **wl-clipboard** (`wl-paste` e `wl-copy`).

Se o `wl-clipboard` não estiver disponível no `PATH`, o backend retorna:
```json
{
  "available": false,
  "backend": "native",
  "error": "wl-clipboard não disponível",
  "items": []
}
```
e a interface exibe a mensagem de indisponibilidade de forma amigável.

---

## Troubleshooting

1. **Verificar status do clipboard**:
   ```bash
   scripts/session-daemon.sh clipboard-status
   ```
2. **Testar captura pontual**:
   ```bash
   wl-copy "Teste manual"
   scripts/session-daemon.sh clipboard-capture < /dev/null
   ```
3. **Verificar processo em execução**:
   ```bash
   ps aux | grep clipboard-daemon
   ```
4. **Executar suite de testes unitários**:
   ```bash
   python3 -m unittest discover -s tests -p "test_*.py"
   cargo test --manifest-path system/lumeshell-session/Cargo.toml --offline
   ```

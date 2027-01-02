# Declarative Theme Schema v1, Adapter Matrix & Rust Migration Boundaries

Este documento descreve o formato declarativo comunitário do Theme System 2.0, a matriz de compatibilidade de adaptadores externos (incluindo limites de Flatpak), garantias de propriedade/restauração e os contratos modulares para futura migração em Rust.

## 1. Schema Declarativo (`schemaVersion: 1`)

Diretório de instalação por usuário:

```text
$XDG_DATA_HOME/lume-shell/themes/
```

Suporta `<id>.json` ou `<id>/theme.json`. Exemplo mínimo válido (tokens semânticos opcionais são derivados automaticamente por `scripts/theme_colors.py`):

```json
{
  "schemaVersion": 1,
  "id": "example-theme",
  "name": "Example Theme",
  "author": "Theme Author",
  "license": "MIT",
  "description": "Minimal community theme",
  "variants": {
    "dark": {
      "category": "dark",
      "colors": {
        "backgroundOpaque": "#10131c",
        "surface": "#171c29",
        "foreground": "#e6edf7",
        "accent": "#36d9e7"
      },
      "functionalAccents": {
        "navigation": "#36d9e7",
        "media": "#bd93f9",
        "notifications": "#ff6b9d"
      },
      "ansi": {
        "palette": [
          "#202638", "#ff5470", "#72d89c", "#e6b450",
          "#6c9eff", "#bd93f9", "#36d9e7", "#c7d2e5",
          "#58657d", "#ff8294", "#a4f5b0", "#ffd980",
          "#9abcff", "#e0b3ff", "#83f3f5", "#f0f4fc"
        ],
        "cursor": "#36d9e7"
      }
    }
  }
}
```

### Restrições de segurança (`scripts/theme_schema.py`)

- Dados estritamente declarativos (allowlist fechada de chaves; rejeita `script`, `exec`, `command`, `shell`, `qml`, `hook`, etc.).
- Cores validadas estritamente como `#RRGGBB` e `backgroundAlpha` numérico finito (`0.2..1.0`).
- Identificadores restritos a `^[a-z0-9][a-z0-9_-]{1,62}$` (sem `/`, `\`, `..`, symlinks externos ou escape de diretório XDG).
- Limite máximo de arquivo de **256 KiB** e até **8** variantes por pacote.
- Colisões com IDs oficiais (`lume-original`, `catppuccin-mocha`, `chameleon*`, etc.) e IDs duplicados entre arquivos são rejeitados explicitamente.

Comandos CLI:

```bash
python3 ~/.config/lume-shell/scripts/theme-manager.py validate-theme meu-tema.json
python3 ~/.config/lume-shell/scripts/theme-manager.py import-theme meu-tema.json
python3 ~/.config/lume-shell/scripts/theme-manager.py export-theme lume-original copia.json
python3 ~/.config/lume-shell/scripts/theme-manager.py remove-theme meu-tema
```

## 2. Matriz de Compatibilidade de Adaptadores & Flatpak

Todos os 14 adaptadores externos iniciam **desativados (opt-in)** em instalações novas. A paleta interna do Lume (`lume-shell`) permanece sempre independente.

| Adaptador | Destino gerenciado / bloco | Recarga / reinício | Restauração segura (`restore-adapter`) | Notas & limitações |
|---|---|---|---|---|
| **GTK 3** | `gtk-3.0/settings.ini`, `~/.themes/lume-shell-*` ou `chameleon` | Apps abertos podem exigir reinício | Remove `gtk-theme-name`/`prefer-dark` Lume mantendo fonte e ícones | Template determinístico embutido (`scripts/templates/gtk-chameleon.css`) |
| **GTK 4** | `gtk-4.0/settings.ini` + `gsettings color-scheme` | `reload_requested` / apps variam | Remove apenas chaves Lume do INI | Independente de GTK 3 e libadwaita |
| **Libadwaita** | `gtk-4.0/lume-libadwaita.css` + bloco `@import` delimitado em `gtk.css` | CSS exige reabrir app; `accent-color` opcional | Remove apenas `lume-libadwaita.css` e bloco delimitado | Chave `accent-color` ausente vira `partial`, nunca falso completo |
| **Qt 5 / Qt 6 / KDE** | `qt5ct.conf`, `qt6ct.conf`, `qtengine/lume.colors`, `kdeglobals`, `$XDG_DATA_HOME/color-schemes/Lume.colors`, `environment.d/90-lume-shell-qt.conf` | `restart_required` explícito | Remove apenas valores/arquivos comprovadamente gerenciados, preserva `style=`/`widgetStyle=` e remove `QT_QPA_PLATFORMTHEME` do `systemd --user` apenas se ainda coincidir com o valor aplicado pelo Lume | Trata Qt 5 e Qt 6 separadamente; Kvantum não é ativo. Em instalação limpa com plugin `qtengine`/`qt6ct`, inicializa o backend e grava `environment.d/90-lume-shell-qt.conf` (que é carregado pelo `systemd --user` em outras sessões do usuário como Plasma/GNOME, salvo se já houver `QT_QPA_PLATFORMTHEME` externo). Use `set-adapter qt off` / `restore-adapter qt` para desfazer. Compositors iniciados direto pelo `greetd` sem `uwsm` (ex.: `Exec=sway`) ainda exigem exportar a variável para apps abertos fora do `systemd --user`/Spotlight |
| **Kitty** | `kitty-theme.conf` + bloco `# BEGIN Lume Shell` no `kitty.conf` | Socket restrito (`socket-only`) / `SIGUSR1` | Remove bloco Lume e `kitty-theme.conf` | Sem socket aberto mantém restrição de segurança |
| **Ghostty** | `~/.config/ghostty/themes/*` + `theme = ...` | `SIGUSR2` + OSC PTY | Remove linha apenas se pertencer a `chameleon`/`lume-original*` | Suporta temas de usuário como `lume-user-<id>` |
| **Hyprland** | `$XDG_CACHE_HOME/hypr/theme.lua` + `hyprctl eval` | Tempo real | Remove `theme.lua` assinado pelo Lume | Requer `source` opcional do usuário no `hyprland.conf` |
| **Hyprlock** | `$XDG_CACHE_HOME/hypr/hyprlock_colors.conf` | Próximo bloqueio | Remove arquivo gerado | Gerado sem reiniciar sessão |
| **labwc** | `labwc/themerc-override` + `labwc --reconfigure` | Tempo real | Remove apenas se assinado pelo Lume | Inclui estados de borda, botões hover e snapping |
| **MangoWC** | Chaves `group_bar_decorate_*` em `mango/config.conf` | Recarga suportada | Manual | Atualiza apenas chaves existentes |
| **Btop** | `btop/themes/chameleon.theme` + `color_theme` | Exige reabrir `btop` | Remove tema e `color_theme = "chameleon"` | Preserva demais ajustes em `btop.conf` |
| **Fastfetch** | Cores em `fastfetch/config.jsonc` | Próxima execução | Manual | Usa `functionalAccents` no Lume Original |
| **Omarchy** | `$XDG_STATE_HOME/omarchy/current/theme/*` | Variável | Remove apenas arquivos com assinatura Lume | Nunca sobrescreve tema externo sem assinatura Lume |
| **ReGreet** | `/var/lib/lume-greeter/*` | Próximo login | Privilegiado / manual | Nunca reinicia `greetd` durante troca comum |
| **Zen Browser** | Editor nativo do navegador | Nativo | Não aplicável | Adaptador experimental permanece removido |

### Flatpak como alvo separado

- Aplicativos GTK/Qt em Flatpak não são considerados validados automaticamente pelos equivalentes nativos.
- O Lume **não** grava overrides globais silenciosos do Flatpak nem concede acesso irrestrito à `$HOME`; integrações Flatpak dependem exclusivamente de portais XDG (`xdg-desktop-portal`, `color-scheme` / `accent-color`) ou permissões granulares autorizadas manualmente pelo usuário (`xdg-config/gtk-3.0:ro`, `xdg-config/gtk-4.0:ro`, `$XDG_DATA_HOME/themes:ro`).

## 3. Fronteiras Modulares para Futura Migração Rust

A lógica de temas segue separada por responsabilidade em `scripts/` para manter paridade binária quando for portada ao `lumeshell-session` em Rust:

1. **`theme_catalog.py` (`registry`)**: catálogos `OFFICIAL_THEMES`, `LEGACY_THEMES`, `OFFICIAL_FAMILIES`, resolução de IDs e origens (`official`/`dynamic`/`legacy`/`unavailable`).
2. **`theme_colors.py` (`palettes/math`)**: conversões sRGB/HSL/OKLCH e geração tonal Chameleon / WCAG.
3. **`theme_schema.py` (`schema` + pacotes `user`)**: contrato v1 JSON, normalização determinística e segurança em `$XDG_DATA_HOME/lume-shell/themes/`.
4. **`theme-manager.py` (`persistence`, `adapters`, `diagnostics`)**: preferências opt-in (`adapter-preferences.json`), ciclo explícito por adaptador (`discover -> validate -> generate -> apply -> verify -> reload -> report`), restauração isolada e diagnóstico `diagnose` read-only.

## Hardening Contract (Registry, Safety & Removal)

- **Reserved Identifiers:** Packages, families, and variants cannot shadow official
  IDs, official families, legacy OSS IDs (`tokyo-night`, `kanagawa`, `solarized-dark`,
  `ghostty`), deprecated proprietary IDs (`dracula-pro*`), or internal IDs
  (`default`, `system`, `auto`, `lume`, `lume-shell`, `original`, `chameleon`).
- **Import Pre-Validation & Limits:** Bounded `O_NOFOLLOW` reads (256 KiB input limit,
  max JSON depth 16, strict UTF-8, max 256 KiB normalized output, up to 128 packages /
  8 variants each) and pre-write collision checks against existing installed packages
  reject invalid or colliding imports atomically without altering existing files.
- **Active Theme Removal / Overwrite:** Removing an active community theme persists
  fallback to `lume-original`, updates `current_palette.json`, cleans Lume-owned
  Ghostty user theme files, and synchronizes enabled adapters without touching disabled
  integrations or resurrecting the deleted ID across restarts.

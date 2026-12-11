# Theme System 2.0 — Plano Mestre e Registro de Decisões

Rastreador GitHub: [Issue #49](https://github.com/emanuelserpa/lume-shell/issues/49)

Este documento acompanha a consolidação do subsistema de temas do Lume Shell em lotes independentes (**Lote A → Lote F**).

## 1. Inventário do Baseline (Auditoria Inicial)

| Componente | Responsabilidade atual | Achados confirmados no baseline |
|---|---|---|
| [Theme.qml](../../Theme.qml) | Tokens semânticos QML/MD3, alpha por compositor e tokens funcionais opcionais | Expõe os 9 acentos funcionais (`navigationAccent`..`updateAccent`) com fallback neutro para preservar Chameleon e demais famílias. |
| [services/ThemeState.qml](../../services/ThemeState.qml) | Cache QML, debounce de seleção (`ThemeRequest.js`), watchers | Default `lume-original`, paletas `lume-original*` sincronizadas com `functionalAccents` e suporte dinâmico ao Chameleon. |
| [scripts/theme_schema.py](../../scripts/theme_schema.py) | Schema declarativo `v1` para temas da comunidade | Validação estrita sem execução de código, descoberta em `$XDG_DATA_HOME/lume-shell/themes/`, import/export e remoção segura. |
| [launcher/ThemePreviewPane.qml](../../launcher/ThemePreviewPane.qml) | Theme Studio (Wallpapers, Temas, Integrações e Barra) | Fatiado no Lote D ([ThemeIntegrationsSection.qml](../../launcher/ThemeIntegrationsSection.qml)) e estendido no Lote E com filtro **Comunidade** e remoção segura de temas de usuário. |
| [launcher/ThemeIntegrationsSection.qml](../../launcher/ThemeIntegrationsSection.qml) | Painel de controles por adaptador + diagnóstico no Theme Studio | Exibe disponibilidade, estado opt-in, pendência, erros acionáveis, conflitos, dependências, restaurar e diagnóstico read-only. |
| [scripts/theme_catalog.py](../../scripts/theme_catalog.py) | Catálogo Python estático e mapa Ghostty | Misturava temas oficiais, temas legados OSS e variantes proprietárias `dracula-pro*` sem campo `origin` nem `license`. |
| [scripts/theme_colors.py](../../scripts/theme_colors.py) | Conversões RGB/HSL/OKLCH e harmonização semântica | Base matemática limpa reutilizada pelo Chameleon. |
| [scripts/theme-manager.py](../../scripts/theme-manager.py) | CLI, lock (`theme-manager.lock`), Chameleon Material You e adaptadores | Lote C removeu agregações `or` enganosas em GTK/Qt, separou `gtk3`/`gtk4`/`libadwaita`/`qt5`/`qt6`, removeu paths pessoais (`catppuccin-mocha-pink-standard-default`, `/usr/share/color-schemes/CatppuccinMochaPink.colors`), preservou engines Qt/GTK CSS do usuário e introduziu status estruturado (`adapter_results`). |
| [tests/test_theme.py](../../tests/test_theme.py) | Regressão de paletas, contraste, Chameleon, lock e adaptadores | Boa base isolada; precisava validação explícita de curadoria oficial vs legado, remoção proprietária e fallback. |

## 2. Auditoria de Licenciamento

| Família / Tema | Licença Upstream | Status no Theme System 2.0 |
|---|---|---|
| Lume Original (Dark / Light / OLED) | MIT (próprio Lume Shell) | Oficial (Lote B) — padrão para novas instalações |
| Chameleon (Dark / Light / OLED) | MIT + Apache-2.0 (`materialyoucolor` vendored) | Oficial (preservado integralmente) |
| Catppuccin (Mocha, Frappé, Macchiato, Latte) | MIT | Oficial |
| Gruvbox Dark | MIT | Oficial |
| Nord Dark | MIT | Oficial |
| Rosé Pine (Main, Moon, Dawn) | MIT | Oficial |
| Everforest Dark | MIT | Oficial |
| Dracula Classic | MIT | Oficial |
| Tokyo Night / Kanagawa Wave / Solarized Dark / Ghostty | MIT / MIT-compatível | Movidos para registro `legacy` (não exibidos no catálogo oficial padrão; usuários existentes preservados) |
| Dracula Pro / Blade / Van Helsing | **Proprietária / Comercial** | **Removidos** do repositório (paletas e branches removidos; IDs antigos migram em runtime para `dracula` Classic sem sobrescrever `theme.json`, com aviso explícito) |

## 3. Catálogo Oficial Alvo (8 Famílias / 17 Variantes)

1. **Lume Original**: Dark, Light, OLED *(entra no Lote B)*
2. **Chameleon**: Dark (`chameleon`), Light (`chameleon-light`), OLED (`chameleon-oled`)
3. **Catppuccin**: Mocha, Frappé, Macchiato, Latte
4. **Gruvbox**: Dark (`gruvbox`)
5. **Nord**: Dark (`nord`)
6. **Rosé Pine**: Main (`rose-pine`), Moon (`rose-pine-moon`), Dawn (`rose-pine-dawn`)
7. **Everforest**: Dark (`everforest`)
8. **Dracula**: Classic (`dracula`)

## 4. Estratégia de Origens e Migração

- **`origin = "dynamic"`:** variantes Chameleon derivadas do papel de parede.
- **`origin = "official"`:** temas estáticos do catálogo oficial curado.
- **`origin = "legacy"`:** temas OSS legados (`tokyo-night`, `kanagawa`, `solarized-dark`, `ghostty`). Usuários que já possuem um deles ativo continuam carregando normalmente após upgrade e o adaptador Ghostty mantém seu mapeamento; instalações novas veem apenas o catálogo oficial.
- **`origin = "user"`:** reservado ao schema declarativo JSON v1 em `$XDG_DATA_HOME/lume-shell/themes/` (Lote E).
- **Temas proprietários removidos (`dracula-pro*`):** `resolve_theme_id()` resolve em runtime para `dracula` Classic com `migration_notice` explícito, preservando `theme.json` caso o usuário instale sua própria definição local futuramente via Lote E.

## 5. Status dos Lotes e Débitos Mapeados

Este quadro registra a entrega original. Atualização: a integração ativa com
Kvantum foi removida; o Theme Manager mantém apenas restauração segura de
arquivos antigos gerados pelo Lume. Consulte o [mapa atual](../current-state.md)
e o [guia de temas](../guides/theme-management.md) para os contratos vigentes.

| Lote | Escopo | Status | Observações |
|---|---|---|---|
| **Lote A** | Auditoria, licenciamento, catálogo curado, separação de origens, sincronização Python→QML e testes base | Concluído | Catálogo inicial curado (7 famílias / 14 variantes) + migração segura de `dracula-pro*`. |
| **Lote B** | Identidade **Lume Original** (Dark/Light/OLED), acentos funcionais opcionais, ANSI 16 cores, contraste WCAG AA e default `lume-original` | Concluído nesta entrega | Catálogo completo com **8 famílias / 17 variantes**, contraste AA validado em todos os papéis, exportadores Ghostty/Kitty/OSC/Fastfetch com ANSI 16 cores e módulos da barra integrados sem alterar outros temas. |
| **Lote C** | Adaptadores GTK3/4/libadwaita, Qt5/6, templates determinísticos (remover paths pessoais) e status estruturado | Concluído nesta entrega | `gtk3`/`gtk4`/`libadwaita`, `qt5`/`qt6`/`qtengine` e `kdeglobals` com status estruturado; Kvantum foi desativado depois e não é mais aplicado. |
| **Lote D** | Preferências opt-in por adaptador, restauração segura, `diagnose` read-only, fatiamento de integrações no Theme Studio | Concluído nesta entrega | 14 integrações externas em modo opt-in por padrão em instalações novas (preservando upgrades com autoria prévia do Lume); ações `set-adapter`/`retry-adapter`/`restore-adapter`; `diagnose [--human]` 100% somente leitura; componente coeso [ThemeIntegrationsSection.qml](../../launcher/ThemeIntegrationsSection.qml) integrado ao Theme Studio. |
| **Lote E** | Schema declarativo comunitário `schemaVersion: 1` em `$XDG_DATA_HOME/lume-shell/themes/` | Concluído nesta entrega | Validação estrita [theme_schema.py](../../scripts/theme_schema.py) (bloqueio de chaves executáveis, path traversal, symlinks externos, limite 256 KiB e IDs reservados), CLI (`validate-theme`/`import-theme`/`remove-theme`/`export-theme`), adaptador Ghostty customizado (`lume-user-<id>`) e filtro/remoção **Comunidade** no Theme Studio. |
| **Lote F** | Modularização interna, empacotamento, performance e documentação | Concluído nesta entrega | Tokens Dock/Taskbar (`dockSurface`, `dockBorder`, `taskbarActiveIndicator`, `taskbarSurfaceHover`), `labwc` snapping/light contrast, guias ([theme-management.md](../guides/theme-management.md), [theme-schema.md](../guides/theme-schema.md), [theme-portability.md](../guides/theme-portability.md)), otimização de latência em `detect_current_wallpaper`/`build_catalog_payload` (~3,4 s → ~0,25 s) e verificação limpa do pacote Arch. |

## 6. Medições de Desempenho (Ambiente Isolado pós-otimização)

- `cmd_get()`: **247,97 ms** (antes: 3.387,48 ms)
- `cmd_list()`: **101,47 ms** (antes: 3.189,72 ms)
- `cmd_set("lume-original")`: **160,75 ms** (antes: 3.790,72 ms)
- `cmd_diagnose()`: **58,80 ms** (somente leitura)
- `extract_chameleon_palette(640x360)`: **38,10 ms** (43 tokens)

## Final Hardening Status (PR #51)

### Implemented & Automated-Verified
- **Ownership & Non-Destructive Sync/Restore:** `scripts/theme_system/ownership.py` tracks
  provenance in `$XDG_STATE_HOME/lume-shell/adapter-ownership.json` with `O_CREAT|O_EXCL`
  atomic writes, symlink checks, hash verification, empty-only directory pruning, and
  targeted INI/KV restoration (`restore-adapter`).
- **Centralized Opt-In & Conservative Consent:** `scripts/theme_system/preferences.py` enforces
  `authorize_adapter_operation` across CLI (`sync-hyprlock`, `sync-regreet [--authorize]`,
  `retry-adapter`, `update-wallpaper`), startup `ThemeState.qml`, and `apply_all_adapters`;
  strict schema checks fail closed on malformed or non-boolean values and classify prior
  unconsented configs as `awaiting_consent`.
- **Schema Registry & Active Removal:** `scripts/theme_schema.py` enforces reserved official/
  legacy/deprecated/family/internal IDs, depth/UTF-8/normalized-size limits, pre-write
  collision checks, and `cmd_remove_theme` persists `lume-original` fallback cleanly.
- **Read-Only Diagnostics & Modular Boundaries:** `scripts/theme_system/diagnostics.py` passes
  zero-mutation filesystem snapshot verification; `ownership.py`, `preferences.py`,
  `chameleon.py`, `palettes.py`, and `diagnostics.py` extracted cleanly (remaining
  adapter-specific writers have since been split selectively; qt5ct/qt6ct and KDE
  updates now live in `theme_system/qt_adapters.py`.

### Remaining Validation Outside Headless CI
- Live visual checks inside compositors and external apps after PR #51 hardening fixes:
  `Lume Original` Dark/Light/OLED & Theme Studio `Integrações` tab interactions, `labwc`
  decorations, `GTK 3/4` & `libadwaita`, `Qt 5/6` (`qt5ct`/`qt6ct`), KDE, `Flatpak`
  portals, `Ghostty`, `Hyprlock`, `MangoWC`, and `ReGreet` installation/login flow.

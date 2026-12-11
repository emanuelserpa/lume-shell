# Lume Bluetooth — Plano de Arquitetura, Auditoria e Implementação Incremental

Este documento acompanha o projeto **Lume Bluetooth** (gerenciador Bluetooth standalone para desktop Linux em Qt 6 / QML com backend compartilhado em Rust + BlueZ D-Bus) desde a auditoria inicial (**Fase A**) até a estabilização final (**Fase F**).

**Regra de estado:** as **Fases A, B e C** estão concluídas (`docs/plans/lume-bluetooth.md`, crate `system/lume-bluetooth-core/` e app standalone Qt 6/QML `apps/lume-bluetooth/`); as **Fases D–F** estão planejadas e o popup atual do Lume Shell segue preservado sem alterações de runtime até a Fase D.

---

## 1. Visão do Produto e Filosofia

- **Objetivo:** um gerenciador Bluetooth leve, moderno, independente de compositor e independente de Lume Shell ("um backend autoritativo, duas interfaces, zero duplicação de lógica de negócio").
- **Inspiração conceitual:** simplicidade cotidiana do **Blueberry** aliada à interoperabilidade direta com **BlueZ** do **Blueman**, sem acoplamento ao GNOME (`gnome-bluetooth`) e sem expor complexidade técnica desnecessária no fluxo principal.
- **Escopo inicial do MVP (Fase C/E):**
  - Janela desktop Qt 6 / Qt Quick convencional (~440–500 × 560–680 px iniciais, redimensionável, navegação completa por teclado), compatível com Wayland e X11 via backends padrão do Qt.
  - Liga/desliga do adaptador, descoberta sob demanda (com timeout automático), listagem segmentada (`Conectados`, `Dispositivos Pareados`, `Dispositivos Próximos`), conexão/desconexão, pareamento autenticado (`org.bluez.Agent1`), renomear, confiar/remover confiança, esquecer com confirmação explícita, bateria via `org.bluez.Battery1`, suporte a múltiplos adaptadores, tema Lume Original (Dark/Light/OLED) + sincronização opcional com Theme System 2.0, localização (`en` / `pt_BR`) e empacotamento Arch independente.
- **Fora do escopo inicial:** transferência de arquivos OBEX, PAN/tethering, portas seriais RFCOMM, inspetor GATT/BLE avançado, firmware DFU, gerenciador de codecs/mixer PipeWire ou bandeja persistente obrigatória.

---

## 2. Auditoria do Baseline Atual (Fase A)

Inventário verificado no repositório em `main` (`a7a20b5`):

| Arquivo | Função atual | Achados confirmados no código |
|---|---|---|
| [bar/Bluetooth.qml](../../bar/Bluetooth.qml) | Indicador na barra e controlador do popup | Montado na ilha direita (`BarZoneCluster.qml:37`, `BarLayout.js:18,142`). Usa `CommandJson` (`session-daemon.sh bluetooth-status`) com polling de **2 s** (popup aberto) / **8 s** (fechado) (`Bluetooth.qml:27-34`). Inicia scan via `Process` direto `bluetoothctl scan on`/`off` (`:96-104`) e `Timer` de `1800 ms` (`:106-115`). Dispara ações por `CommandAction` chamando `scripts/bluetooth-action.py` (`:80-92`). Botão de configurações chama `Quickshell.execDetached(["blueberry"])` (`:191`). |
| [bar/BluetoothPopup.qml](../../bar/BluetoothPopup.qml) | Popup rápido do shell | `PopupWindow` Quickshell (`:7-53`). Usa `PopupHeader` (`:130-211`), filtro com debounce a partir de 4 dispositivos (`:279-300`), `EmptyState` (`:302-311, 552-560`), 3 listas via `PopupListRow` (`CONECTADOS`, `MEUS DISPOSITIVOS`, `DISPOSITIVOS PRÓXIMOS`), bateria quando `battery >= 0`, heurística `iconFor()` (`:82-109`) e atalho `Escape` (`:647-650`). Não possui diálogos de PIN/Passkey, detalhes expansíveis, renomear, confiar/desconfiar nem seletor de adaptador. |
| [bar/QuickStatusIndicators.qml](../../bar/QuickStatusIndicators.qml) | Indicador legado não montado | Marcado na linha 1 como `// LEGADO: componente não montado no shell atual`. Mantém referências antigas de Bluetooth apenas em código morto. |
| [launcher/SpotlightActions.qml](../../launcher/SpotlightActions.qml) | Ação rápida do Spotlight | Linhas 226–234 executam `["blueberry"]` fixo sob `"Dispositivos Bluetooth"`. |
| [system/lumeshell-session/src/status.rs](../../system/lumeshell-session/src/status.rs) | Leitura de estado BlueZ em Rust | `bluetooth_status_json()` (`:333-342`) já consulta `SystemBus::get_managed_objects("org.bluez", "/", 4000)` diretamente via D-Bus, lendo `org.bluez.Adapter1`, `Device1` e `Battery1` e filtrando nomes genéricos por `has_human_name()` (`:163-169`). **Limitações:** lê apenas o **primeiro** `Adapter1` (`:180-189`), não expõe lista de adaptadores/RSSI/UUIDs, e opera por snapshot sob polling em vez de sinais D-Bus. |
| [system/lumeshell-session/src/dbus.rs](../../system/lumeshell-session/src/dbus.rs) | Camada D-Bus FFI (`libdbus-1`) | Já encapsula `libdbus-1` sem crates externas (`init_threads`, `dbus_bus_request_name`, `dbus_bus_add_match`, loop de sinais `run_system_bus_loop`, `get_managed_objects`, `get_all_props`), mas ainda não tem escrita de variantes `Properties.Set`, registro de `org.bluez.Agent1` com resposta assíncrona nem retorno de `DBusError`. |
| [scripts/bluetooth-action.py](../../scripts/bluetooth-action.py) + [scripts/bt_ctl.py](../../scripts/bt_ctl.py) | Execução mutante via `bluetoothctl` | Serializados por lock `/tmp/lume-shell-bluetoothctl.lock` e 1 retry para contornar `SIGABRT` do `bluetoothctl 5.87` (`bluez/bluez#2434`, `bt_ctl.py:4-16`). `bluetooth-action.py:70,91` aplica `trust` **automaticamente** em `connect` e `pair`, e o pareamento (`:84-86`) assume dispositivos sem troca interativa de PIN/passkey, delegando casos avançados ao `blueberry`. |
| [components/](../../components/qmldir) | Primitivas visuais compartilhadas | Dos 27 componentes, `PopupListRow`, `PopupHeader`, `PopupIconButton`, `MaterialSwitch`, `SearchField`, `EmptyState`, `TablerIcon`, `ScrollableList`, `ScrollBar` e `WheelKinetic` dependem **apenas de `QtQuick`** (+ `QtQuick.Effects` em `TablerIcon`) e do objeto `theme`. Apenas 5 componentes importam `Quickshell` (`PopupOutsideClick`, `ToolTipBubble`, `NotificationCardContent`, `CommandJson`, `CommandAction`). |
| [Theme.qml](../../Theme.qml) + [scripts/theme-manager.py](../../scripts/theme-manager.py) | Tokens e Theme System 2.0 | `Theme.qml` importa `Quickshell` e `ThemeState`, mas o Theme System 2.0 já exporta a paleta canônica para `$XDG_STATE_HOME/lume-shell/current_palette.json` (`theme-manager.py:2158-2183`) com `colors`, `functionalAccents` e `ansi`. |
| [packaging/arch/PKGBUILD](../../packaging/arch/PKGBUILD) | Empacotamento Arch Linux | `bluez` está em `optdepends` (`:21`); `data/dependencies.json` referencia `bluetooth.service`, `bluetoothctl` (`bluez-utils`) e `blueberry`. |

### Resumo das dívidas confirmadas no baseline atual
1. **Assimetria leitura vs escrita:** a leitura já é D-Bus nativo em Rust (`lumeshell-session bluetooth-status`), mas discovery e ações ainda dependem de subprocessos `bluetoothctl` em Python/Quickshell.
2. **Polling contínuo quando o shell está rodando:** timer de 8 s em segundo plano e 2 s com popup aberto (mais 1,8 s durante scan).
3. **`trust` implícito em `connect` e `pair`:** contraria o princípio de menor confiança; deve ser explícito/separado no novo backend.
4. **Acoplamento ao `blueberry`:** tanto a engrenagem do popup quanto o Spotlight invocam `blueberry` sem checar disponibilidade nem oferecer solução nativa.
5. **Ausência de `Agent1` e multi-adaptador:** impossibilita PIN/Passkey no Lume e ignora adaptadores além do primeiro encontrado no `BTreeMap`.

---

## 3. Referências Externas e Fronteiras de Licenciamento

| Projeto | Licença Upstream | Aprendizados de UX / Interoperabilidade | Restrições para o Lume (`MIT`) |
|---|---|---|---|
| **Blueberry** (`linuxmint/blueberry`) | **GPL-3.0** | Fluxo simples e acolhedor: toggle principal, listas objetivas por estado, baixo ruído visual, foco no usuário comum. Acoplou-se a `gnome-bluetooth` + `rfkill`, o que quebrou fora do GNOME no GNOME 42 / `gnome-bluetooth` 3.0 e levou o Linux Mint 21 a substituí-lo. | **Não copiar código, assets ou UI Python/GTK.** Incompatível com a licença MIT do Lume; evitar dependência de `gnome-bluetooth` ou bibliotecas GTK específicas. |
| **Blueman** (`blueman-project/blueman`) | **GPL-3.0** | Comunicação direta com BlueZ via D-Bus (`Adapter1`, `Device1`, `Agent1`, `Battery1`), independência total de DE/compositor, tratamento sólido de estados intermediários e múltiplos adaptadores. | **Não copiar código GPL.** Também não replicar no MVP sua densidade técnica de janelas/plugins/OBEX. |

---

## 4. Arquitetura Alvo: Monorepo, Backend e Posse de Estado

```text
                       BlueZ (org.bluez / Sistema D-Bus)
                                     │
                 D-Bus (ObjectManager + Properties + Agent1)
                                     │
                 lume-bluetooth-core (crate / biblioteca Rust)
                     ┌───────────────┴───────────────┐
                     │                               │
         Modo Integrado / Sessão         Modo Standalone (sem Lume Shell)
        (coordenador em sessão)         (em processo no app Qt 6 / C++)
             ┌───────┴───────┐                       │
       Lume Shell       Lume Bluetooth         Lume Bluetooth
     BluetoothPopup     (app desktop)          (app desktop)
```

### 4.1 Organização prevista no repositório

```text
lume-shell/
├── system/
│   ├── Cargo.toml (workspace evoluído ou crate irmão)
│   ├── lume-bluetooth-core/          # Fase B: estado BlueZ, máquina de pareamento, discovery, contratos
│   └── lumeshell-session/            # Continua expondo contratos compatíveis / integração de sessão
├── apps/
│   └── lume-bluetooth/               # Fase C: launcher Qt 6 mínimo + QML desktop independente + i18n (.ts/.qm)
├── components/                       # Primitivas visuais puros (QtQuick) reutilizados por shell e app
├── packaging/arch/                   # Fase E: receitas/split packages sem dependência cruzada obrigatória
└── docs/plans/lume-bluetooth.md
```

### 4.2 Avaliação da biblioteca D-Bus em Rust (`zbus` vs `libdbus-1`)

Estado verificado no cache Cargo e ambiente de build offline (`system/lumeshell-session/Cargo.toml`):

| Critério | Estender camada `libdbus-1` existente (`dbus.rs`) | Adotar `zbus` (crate assíncrona pura) |
|---|---|---|
| **Dependências extras / build offline** | **0 crates novas**; já compila `--offline --locked` contra `dbus` (dependência de sistema já presente em `quickshell`/`systemd`). | Adiciona ~35+ crates transitivas (`zbus`, `zvariant`, async executor/futures), exigindo atualização controlada de `Cargo.lock` e vendor para builds offline. |
| **Ergonomia para `Agent1` e `Properties`** | Exige estender `dbus.rs` (~250–350 linhas bem delimitadas: `Properties.Set` com variant, `ObjectPath`/`u16` em mensagens e dispatcher de métodos para `org.bluez.Agent1`). | Excelente ergonomia declarativa com macros `#[proxy]` / `#[interface]`, despacho tipado de `Agent1` e menos código `unsafe`. |
| **Footprint em memória / binário** | Mínimo absoluto (mesmo runtime single/light-thread já em uso no Lume). | Maior tempo de compilação e tamanho de binário, embora ainda leve em runtime. |

**Decisão registrada para a Fase B:** implementar a lógica de domínio BlueZ em `lume-bluetooth-core` desacoplada do transporte D-Bus por trait/canal interno; iniciar avaliando extensão enxuta da camada `libdbus-1` já provada no projeto e só aprovar adição de `zbus` ao workspace se a complexidade de `Agent1` multi-fluxo superar a simplicidade de manter FFI isolado sem quebrar o empacotamento Arch offline.

### 4.3 Posse de estado, ciclo de vida e zero daemon desnecessário

- **Sem daemon permanente obrigatório fora do uso:**
  - **Standalone fora do Lume Shell:** abrir `lume-bluetooth` instancia o backend dentro do próprio aplicativo (via bridge em processo Qt C++/FFI ou processo filho gerenciado pelo app com JSON-lines event-driven) e encerra tudo ao fechar a janela.
  - **Quando Lume Shell + Lume Bluetooth coexistem na mesma sessão:** um único coordenador de sessão leve (ex.: sub-serviço sob demanda em `lumeshell-session` ou nome de sessão D-Bus sob demanda sem persistência quando o Bluetooth está inativo/ausente) centraliza cache de objetos BlueZ, fila de operações pendentes e roteamento do `Agent1`.
  - **Benefício:** evita dois frontends rodando scans concorrentes, elimina diálogos duplicados de PIN/Passkey e impede condições de corrida sobre o mesmo dispositivo.

---

## 5. Contratos do Backend Compartilhado

Todo evento/snapshot emitido pelo core preserva versionamento explícito (`"version": 1`) e separação estrita entre estado solicitado, pendente, confirmado, falho ou cancelado.

### 5.1 Interfaces BlueZ utilizadas
- `org.freedesktop.DBus.ObjectManager` (`GetManagedObjects`, sinais `InterfacesAdded`, `InterfacesRemoved`)
- `org.freedesktop.DBus.Properties` (`GetAll`, `Set`, sinal `PropertiesChanged`)
- `org.bluez.Adapter1` (`Powered`, `Discoverable`, `Pairable`, `PairableTimeout`, `DiscoverableTimeout`, `Alias`, `Address`, `Discovering`, `StartDiscovery`, `StopDiscovery`, `RemoveDevice`)
- `org.bluez.Device1` (`Address`, `Name`, `Alias`, `Icon`, `Class`, `Adapter`, `Paired`, `Trusted`, `Blocked`, `Connected`, `RSSI`, `UUIDs`, `Connect`, `Disconnect`, `Pair`, `CancelPairing`)
- `org.bluez.Battery1` (`Percentage`)
- `org.bluez.AgentManager1` (`RegisterAgent`, `UnregisterAgent`, nunca `RequestDefaultAgent` sem consentimento explícito)
- `org.bluez.Agent1` (`Release`, `RequestPinCode`, `DisplayPinCode`, `RequestPasskey`, `DisplayPasskey`, `RequestConfirmation`, `RequestAuthorization`, `AuthorizeService`, `Cancel`)

### 5.2 Identidade estável e modelo de dispositivo/adaptador
- **Identidade estável de adaptador:** object path BlueZ (ex.: `/org/bluez/hci0`) + `Address`; nunca assumir `hci0` fixo. Seleção persistida em `$XDG_STATE_HOME/lume-bluetooth/state.json`.
- **Identidade estável de dispositivo:** object path BlueZ (ex.: `/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF`) combinando adaptador + endereço MAC. Renomear `Alias` ou alterar `Name` nunca invalida seleção nem operação em andamento.
- **Estados explícitos de operação (`PendingOperation`):**
  - `op`: `"power" | "discoverable" | "pairable" | "scan" | "connect" | "disconnect" | "pair" | "cancel_pair" | "trust" | "rename" | "remove"`
  - `phase`: `"requested" | "pending" | "confirmed" | "failed" | "cancelled"`
  - **Regra de confirmação:** o retorno bem-sucedido de `Connect()`/`Pair()`/`Disconnect()`/`Powered` não marca a UI como concluída enquanto a propriedade correspondente (`Connected`, `Paired`, `Powered`) não for confirmada via `PropertiesChanged` ou leitura reconciliada, respeitando timeout limitado.
- **Códigos de erro estruturados (sem texto traduzido embutido na regra de negócio):**
  - `err_bluez_unavailable`, `err_no_adapter`, `err_adapter_off`, `err_device_not_found`, `err_auth_rejected`, `err_auth_timeout`, `err_auth_canceled`, `err_connection_failed`, `err_operation_in_flight`, `err_permission_denied`, `err_unsupported`.

### 5.3 Coexistência com outros agentes BlueZ (GNOME / KDE / Blueman)
1. **Regra padrão não invasiva:** `lume-bluetooth-core` registra um agente com escopo de aplicativo (ex.: `/org/lume/BluetoothAgent` com capacidade `"KeyboardDisplay"`) **sem chamar `RequestDefaultAgent`**.
2. Quando o usuário inicia `Pair` pelo Lume Shell ou pelo `lume-bluetooth`, solicita pareamento usando esse agente sob coordenação única para que **apenas um frontend** exiba o modal (preferência ao frontend que iniciou a ação; fallback para janela ativa visível).
3. Solicitações de pareamento iniciadas externamente (por Blueman, KDE BlueDevil, GNOME Bluetooth ou controle via terminal) continuam sendo roteadas pelo BlueZ ao agente padrão ativo do sistema.
4. Registro opcional como agente padrão (`RequestDefaultAgent`) só poderá existir atrás de preferência explícita **opt-in**, desabilitada por padrão, e sempre liberada com `UnregisterAgent` ao encerrar o serviço.

### 5.4 Ciclo de vida da descoberta (`StartDiscovery` / `StopDiscovery`)
- Descoberta é ativada apenas por solicitação explícita do usuário (botão "Buscar dispositivos" / abertura intencional com switch de scan) e com timer automático de encerramento (ex.: 30 s).
- Rastreia contagem de assinantes ativos do Lume (`active_scan_leases`). Só envia `StopDiscovery` quando a contagem de assinantes Lume cair a zero **e** a sessão de scan tiver sido aberta pelo Lume (nunca interrompendo scan alheio preexistente se `Adapter1.Discovering` já estava `true` antes).
- Desligar o adaptador ou encerrar o app limpa imediatamente o lease local.

---

## 6. Design da Aplicação Standalone, Temas, Áudio, i18n e Acessibilidade

### 6.1 Host Qt 6 e UI desktop independente
- Binário `lume-bluetooth` (launcher nativo mínimo em C++/Qt 6 Quick `QQmlApplicationEngine`, janela `Window`/`ApplicationWindow` padrão sem `Quickshell` e sem layer-shell).
- **Layout principal alinhado ao conceito visual Lume Bluetooth:**
  - Cabeçalho compacto: ícone Bluetooth, título `Lume Bluetooth`, subtítulo contextual, seletor discreto de adaptador *somente quando houver 2+ adaptadores*, engrenagem de configurações (preferências de tema, idioma/estado avançado, comportamento de agente) e switch principal do adaptador.
  - Seções claras: `CONECTADOS`, `DISPOSITIVOS PAREADOS` e `DISPOSITIVOS PRÓXIMOS` (com indicador `Buscando…`), além do botão inferior `Buscar dispositivos` e barra de busca reativa quando necessário.
  - Linha de dispositivo: ícone categórico (`headphones`, `mouse`, `bar-keyboard`, `device-mobile`, `device-desktop`, `bar-game`, `bar-clock`, `bluetooth`) com acentos funcionais Lume Original, status textual + capacidades (ex.: `Conectado · Áudio`), indicador compacto de bateria estilo cápsula Lume (`Battery1.Percentage`, nunca inventado quando ausente) e ações diretas (`Conectar`/`Desconectar`/`Parear`/`Cancelar`).
  - Detalhes expansíveis ao selecionar a linha: `Confiar`/`Remover confiança`, `Renomear`, `Esquecer dispositivo` (com modal de confirmação), tipo, adaptador associado e gaveta técnica recolhível para MAC e UUIDs.

### 6.2 Reuso de `components/` e desacoplamento de `Theme.qml`
- Criar uma ponte leve `LumeUiTheme` (sem importar `Quickshell`) que exponha os mesmos nomes de tokens consumidos por `components/PopupListRow.qml`, `PopupIconButton.qml`, `MaterialSwitch.qml`, `SearchField.qml`, `EmptyState.qml`, `TablerIcon.qml`, `ScrollBar.qml` e `WheelKinetic.qml`.
- **Carregamento de tema no standalone:**
  1. Se a sincronização com Lume estiver habilitada (padrão quando `$XDG_STATE_HOME/lume-shell/current_palette.json` existe e é válido), lê a paleta canônica JSON de forma passiva (nunca executa `theme-manager.py`, nunca altera arquivos GTK/Qt/compositor globais).
  2. Caso contrário ou se o usuário desabilitar a sincronização no app, seleciona entre os presets embutidos **Lume Original Dark**, **Lume Original Light** e **Lume Original OLED** (seguindo preferência claro/escuro do sistema via `Qt.styleHints.colorScheme` quando disponível).
- Nota para o `PopupHeader.qml` e `BluetoothPopup.qml`: nenhum dos dois exige reescrita na Fase A; `TablerIcon.qml` já usa caminho relativo `../assets/tabler/<name>.svg`, funcionando em app standalone desde que assets estejam instalados no mesmo prefixo compartilhado ou em QRC.

### 6.3 Integração de Áudio, Popup do Shell e Spotlight
- **Áudio:** identificar perfis Bluetooth de áudio (`AudioSink`, `Headset`, `Handsfree` nos `UUIDs`) apenas para exibição informativa e link opcional de navegação (sem duplicar `AudioPopup`, sem mixer PipeWire e sem trocar sink padrão automaticamente).
- **Popup do Lume Shell (Fase D):** manter UX atual estável (`docs/stability-contract.md`); trocar `Quickshell.execDetached(["blueberry"])` pela detecção segura de `lume-bluetooth` (ocultando o botão se nenhum gerenciador compatível estiver instalado para nunca deixar ação quebrada).
- **Spotlight (Fase D):** condicionar entradas de gerenciador Bluetooth em `SpotlightActions.qml` à disponibilidade real do binário `lume-bluetooth`, mantendo apenas ações permitidas e sem comandos arbitrários.

### 6.4 Internacionalização e Acessibilidade
- **Idiomas mínimos:** Inglês (`en`) e Português do Brasil (`pt_BR`) desde a Fase C, usando `qsTr()` com arquivos Qt Linguist (`.ts` compilados em `.qm` via `lupdate`/`lrelease` do pacote `qt6-tools`, sem strings traduzidas fixadas no backend Rust).
- **Acessibilidade:** ordem de Tab previsível, foco visível em todos os controles/linhas/modais, propriedades `Accessible.role`/`name`/`description`, alvo de clique confortável, texto escalável, estado semântico acompanhado de rótulo/ícone (não só cor) e respeito a animações reduzidas.

---

## 7. Segurança e Tratamento de Entradas Externas

- App e core rodam **100% sem root**, sem `pkexec` e sem alteração de regras Polkit (autorização BlueZ normal da sessão do usuário ativo).
- Nomes, aliases, endereços e strings vindas do BlueZ são tratados como entrada não confiável: sempre renderizados com `Text.PlainText` (sem HTML/RichText) e validados antes de qualquer ação.
- Nenhum PIN ou passkey pode ser gravado em logs/journal/stdout de debug.
- Nunca marcar `Trusted = true` automaticamente em descoberta, pareamento ou conexão (comportamento antigo de `bluetooth-action.py` será corrigido na Fase B/D).
- Limites rígidos de tamanho em filas de eventos, histórico de erros e lista de dispositivos descobertos.

---

## 8. Estratégia de Empacotamento e Distribuição

Separação planejada para a **Fase E** no `packaging/arch/PKGBUILD` (sem publicação automática):

| Pacote | Conteúdo | Dependências principais | Requer `lume-shell` / `quickshell`? |
|---|---|---|---|
| `lume-bluetooth-core` *(ou embutido se biblioteca estática + CLI única)* | Biblioteca/daemon sob demanda Rust com backend BlueZ compartilhado | `dbus` (ou `glibc` + `bluez`) | **Não** |
| `lume-bluetooth` | Executável `lume-bluetooth` (Qt 6 Quick), QML standalone, ícones Tabler usados, `.qm`, `.desktop`, ícone SVG e metadata AppStream | `qt6-base`, `qt6-declarative`, `qt6-5compat`, `qt6-svg`, `lume-bluetooth-core` | **Não** |
| `lume-shell` | Shell Quickshell; `lume-bluetooth` como `optdepends` (ou runtime compartilhando `lume-bluetooth-core`) | `quickshell`, ... | N/A |

- **ID de aplicação:** `io.github.emanuelserpa.lume-bluetooth` (derivado da posse real do repositório `github.com/emanuelserpa/lume-shell`, sem inventar domínio externo).
- **Propriedade limpa de arquivos:** nenhum arquivo compartilhado pode aparecer em dois pacotes ao mesmo tempo.

---

## 9. Plano de Fases e Matriz de Validação

| Fase | Escopo | Critério de conclusão | Status |
|---|---|---|---|
| **Fase A** | Auditoria do código/testes atuais, estudo Blueberry/Blueman/licenças, avaliação D-Bus Rust (`zbus` vs `libdbus-1`), contratos, plano e testes baseline de regressão no stack atual | Documento completo + testes de contrato do `bluetooth-action.py` / `status.rs` passando sem alterar UX atual | **Concluída** |
| **Fase B** | `lume-bluetooth-core` em Rust (modelos multi-adaptador, discovery com leases, máquina de pareamento + `Agent1`, erros estruturados) + mocks D-Bus | `system/lume-bluetooth-core/` compilando `--locked --offline` (`rlib` + `staticlib` C-ABI), transporte `LibdbusTransport` (`libdbus-1` privado + `DBusPendingCall` assíncrono) + máquina `BluetoothCore<T>` + 8 testes unitários com `MockTransport` | **Concluída** *(validado em mock; sessão real BlueZ nas Fases D/E)* |
| **Fase C** | App standalone Qt 6/QML (`apps/lume-bluetooth/`), tema Lume Original + leitura passiva `current_palette.json`, i18n (`en`/`pt_BR`), acessibilidade e atalhos de teclado | Binário Qt 6 `lume-bluetooth` compilando offline via CMake, carregamento limpo `--mock` (`en` e `pt_BR` com 96 strings), `qmllint` estrito sem avisos e `tst_lume_bluetooth.qml` no `qmltestrunner` | **Concluída** *(validado em `offscreen` / `qmltestrunner`; sessão gráfica Wayland/X11 + hardware real na Fase E)* |
| **Fase D** | Conectar `bar/BluetoothPopup.qml` e `bar/Bluetooth.qml` ao mesmo backend, substituir chamadas diretas a `blueberry`/`bluetoothctl` mantendo visual/comportamento estáveis e integrar Spotlight | Paridade comportamental confirmada + validação manual em hardware real + remoção segura de legados substituídos | Planejada |
| **Fase E** | Split package Arch (`PKGBUILD`), `.desktop`, AppStream, testes sem Lume Shell e em outro WM/DE, medições reais de CPU/RAM/latência | Builds limpos em container, zero dependência de `quickshell` no pacote standalone e métricas registradas | Planejada |
| **Fase F** | Polimento pós-validação, auditoria final de segurança, recuperação de erros e fechamento documental | Sem regressões abertas e documentação sincronizada | Planejada |

### Cobertura automatizada exigida por camada (Sem exigir hardware Bluetooth em CI)
- **Mocks D-Bus / fixtures Rust (Fase B — executados em `system/lume-bluetooth-core/src/lib.rs`):** 8 cenários cobrindo seleção/hotplug multi-adaptador sem assumir `hci0`, bateria ausente não sintetizada, confirmação via `PropertiesChanged`, rejeição de operações concorrentes e timeout de operação pendente, agente `Agent1` sem `RequestDefaultAgent` (confirmação numérica, PIN, redação de segredos em `Debug`, rejeição sem cliente ativo e cancelamento), leases de descoberta preservando scans externos preexistentes, reinício do `org.bluez` (`NameOwnerChanged`), remoção de dispositivo durante pareamento, limite de dispositivos não pareados descobertos (`<= 128`) e dispatcher JSON `CoreCommand`.
- **Observação de transporte ao vivo (`LibdbusTransport`):** o cliente `libdbus-1` em [bluez_dbus.rs](../../system/lume-bluetooth-core/src/bluez_dbus.rs) compila e linka offline sem novas crates externas (`Cargo.lock`), usando chamadas não bloqueantes `dbus_connection_send_with_reply` para métodos longos (`Pair`/`Connect`/`Disconnect`) para manter `Agent1` responsivo; o caminho contra o `bluetoothd` real será exercitado nas Fases D/E com hardware real.
- **Testes QML (`qmltestrunner` + `qmllint`, Fase C):** [tst_lume_bluetooth.qml](../../tests/qml/tst_lume_bluetooth.qml) valida agrupamento/filtragem em `BluetoothLogic.js`, `DeviceSectionList`, confirmação explícita em `DeviceDetailsDrawer` antes de esquecer, `PairingDialog` (`request_confirmation`) e preferências de tema em `SettingsDialog`, com `qmllint` estrito em `apps/lume-bluetooth/qml/*.qml`.
- **Testes de contrato existentes preservados na Fase A:**
  - `status::tests::bluetooth_missing_adapter_returns_error_contract`
  - `status::tests::bluetooth_powered_formats_connected_paired_and_discovered`
  - `status::tests::bluetooth_unpowered_and_multi_adapter_contracts` *(adicionado na Fase A)*
  - `tests/test_contracts.py`: `test_bluetooth_status_contract`, `test_bt_ctl_runner_contract`, `test_bluetooth_action_contract` (ampliado na Fase A com despacho `pair`/`connect`/`remove` e classificação de erros sem tocar no hardware real).
  - Nota: cobertura atual em ambiente isolado usa mocks/fixtures; validação com adaptadores/dispositivos reais fica explicitamente marcada para as Fases D/E.

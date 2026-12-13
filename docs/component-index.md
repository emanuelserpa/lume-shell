# Shared component and API index

Canonical list of reusable QML components and core helpers. QML components are
registered in [`components/qmldir`](../components/qmldir) as `qs.components 1.0`;
services are registered in [`services/qmldir`](../services/qmldir) as
`qs.services 1.0`. Required `theme` inputs use the root `Theme` singleton or an
owning component's theme alias. This is a usage guide, not a duplicate of every
QML property; inspect the implementation for uncommon options.

## Components

| Component | Purpose and essential API | Example | Signals / constraints |
| --- | --- | --- | --- |
| `qs.launcher.AppearanceSettingsPanel` | Theme variant, Chameleon source color and glass opacity controls. | `AppearanceSettingsPanel { themeColors: Theme; kbZone: "variant"; currentTheme: ThemeState.currentTheme; appearanceVariants: variants }` | Emits variant/color/glass requests; parent owns preview/application and `GlassState` writes. Keep bindings live for keyboard navigation. |
| `qs.launcher.WallpaperLocalPanel` | Local wallpaper coverflow preview and selection. | `WallpaperLocalPanel { themeColors: Theme; wallpaperItems: items; galleryTab: "local"; selectedIndex: index; previewColors: palette }` | Emits preview, selection, keyboard-zone, activation and movement requests; parent owns focus/service coordination and local thumbnail strip. |
| `qs.launcher.WallpaperOnlinePanel` | Wallhaven/Bing provider, filters, search, result grid and save/apply controls. | `WallpaperOnlinePanel { themeColors: Theme; wallpaperState: WallpaperState; galleryTab: "online"; selectedIndex: index; kbZone: zone; onlinePresets: presets }` | Emits filter/keyword and keyboard/index requests; parent owns focus routing and `WallpaperState` owns network/download operations. Covered by `tst_wallpaper_online_panel.qml`. |
| `PopupCard` | Popup `Rectangle`; required `theme`, `opened`; optional `cardColor`, `frameColor`, `cardClip`, `cornerRadius`. | `PopupCard { theme: Theme; opened: visible }` | Owns shared popup surface, focus and motion. Set window visibility separately; retain Escape handling. |
| `PopupHeader` | Title row; required `theme`; `title`, `subtitle`, `leadingIcon` or `leadingTablerIcon`; child items form the actions slot. | `PopupHeader { theme: Theme; title: "Network" }` | `titleActivated()` only when `titleInteractive`; `parentAnchored` controls placement. |
| `PopupListRow` | Themed row; required `theme`; `title`, `subtitle`, icon/image, `active`, optional `trailing`. | `PopupListRow { theme: Theme; title: name }` | No click signal or tap handler: owner supplies interaction. Default content is ignored in standard layout mode. |
| `PopupIconButton` | Icon action; required `theme`, `icon` or `tablerIcon`. | `PopupIconButton { theme: Theme; tablerIcon: "bar-refresh"; onClicked: console.log("refresh") }` | Emits `clicked()`; it is not keyboard-focusable by default. Add a focusable accessible wrapper when needed. |
| `PopupSettingsButton` | Settings-flavored `PopupIconButton`. | `PopupSettingsButton { theme: Theme; onClicked: console.log("settings") }` | Inherits `theme` and `clicked()`; icon is fixed to `bar-settings`. |
| `PopupOutsideClick` | Outside-dismiss focus grab; required `popupWindow`; `focusGrabEnabled`. | `PopupOutsideClick { popupWindow: popup; onDismissed: popup.visible = false }` | Emits `dismissed()`. Native focus grab is Hyprland-specific; keep explicit dismissal for other surfaces. |
| `ScrollableList` | Scrolling area; required `theme`; child-content mode or `model` + `delegate`; optional `footer`, `searchFieldComponent`, empty-state fields. | `ScrollableList { theme: Theme; showScrollBar: true; Text { text: "..." } }` | Exposes `contentY`, `flickable`, `scrollTarget`, `contentHeight`, `viewWidth`. Do not mix its two content modes. |
| `SearchField` | Styled `TextInput`; required `theme`; `placeholderText`, `debounceInterval`. | `SearchField { theme: Theme; placeholderText: "Search"; onQueryChanged: console.log(query) }` | Emits `queryChanged(string)` immediately or after debounce. |
| `EmptyState` | Non-interactive empty-state presentation; `title`, `subtitle`, `icon` or `tablerIcon`, `horizontal`. | `EmptyState { title: "No results"; subtitle: "Try another search" }` | Parent owns visibility and actions. |
| `MaterialSwitch` | Themed Qt Quick Controls `Switch`; required `theme`, `accessibleLabel`. | `MaterialSwitch { theme: Theme; accessibleLabel: "Use glass"; onToggled: console.log(checked) }` | Uses inherited `checked` and `toggled`; keep persistence in the owning service. |
| `SettingToggleRow` | Setting label/description plus switch; required `theme`, `title`; optional `description`, `checked`, icon and colors. | `SettingToggleRow { theme: Theme; title: "Transparency"; onToggleRequested: console.log(checked) }` | Emits `toggleRequested(bool)`; owner decides when value becomes persistent. |
| `Pill` | Compact bar/status badge; required `theme`; `text`, `tablerIcon`, `highlighted`, `plain`, `spinning`, tooltip options. | `Pill { theme: Theme; text: "Ready" }` | Exposes `mouseArea` for legacy callers; preserve the surface click/focus contract. |
| `ActionFeedback` | Shared busy/error state; `begin(target, quiet)`, `finish()`, `succeed()`, `fail(message, target)`, `clearError()`. | `ActionFeedback { id: feedback }` then `feedback.begin("save", false)` | State-only helper; bind busy/error fields to the owning UI. |
| `PowerProfileSelector` | Profile choices; required `theme`, `profiles` (`id`, `label`, optional `icon`), `activeProfile`, `available`, `busy`. | `PowerProfileSelector { theme: Theme; profiles: profiles; onProfileRequested: console.log(profileId) }` | Caller performs the operation and updates active state. Empty profiles use the built-in fallback. |
| `TablerIcon` | Themed SVG icon; `iconName` basename under `assets/tabler/`, plus `iconColor`. | `TablerIcon { iconName: "bar-settings"; iconColor: Theme.primary }` | Recolors via `MultiEffect`; use an existing asset basename. |

Example, with action and state kept in the owning popup:

```qml
import qs.components

PopupCard {
    theme: Theme
    opened: true
    width: 320
    height: 240
    PopupHeader { theme: Theme; title: "Example" }
}
```

## Command and state interfaces

### Bluetooth core and native window

- Rust API: `lume_bluetooth_core::{BluetoothCore, LibdbusTransport,
  CoreSnapshot}`. Keep BlueZ work off the UI thread; pass typed commands and
  snapshots across the worker channel. A snapshot can be adapted to the
  existing popup contract with `snapshot.to_legacy_popup_value()`.
- Minimal backend setup: `let mut core = BluetoothCore::new(
  LibdbusTransport::connect()?, AgentConfig::default());` then
  `core.register_client("client-id")` and `core.init(now_ms)`.
- Discovery: `core.start_discovery(client_id, adapter_path, now_ms,
  Some(30_000))`; renew the lease while the UI is active and call
  `core.stop_discovery(client_id, now_ms)` when it closes. It will not stop an
  external session it did not start.
- The `apps/lume-bluetooth` window consumes `current_palette.json`; use
  `lume-bluetooth --mock` for hardware-free UI checks, or
  `lume-bluetooth --mock-state=low-battery` for a deterministic low-battery
  fixture. Mock mode requires an explicit argument and uses a separate
  `lume-bluetooth-mock.sock`; the real popup/Spotlight launch uses
  `lume-bluetooth.sock`. Repeated activation only focuses a window of the same
  mode.
- `lumeshell-session bluetooth-discovery` is the popup's long-running discovery
  owner. Let the Quickshell `Process` lifetime own it; do not add a direct
  `bluetoothctl scan off` that could stop another client.

| API | Use it for | Contract |
| --- | --- | --- |
| `CommandJson` | Bounded helper queries, polling and debounced searches; used by WeatherCard city lookup and UpdateState saved-result lookup. | `CommandJson { command: [helper, "search", query]; interval: 0; timeoutMs: 10000; autoStart: false }`; consume normalized `result`/`payload`; call `refresh()`, `restart()` or `cancel()`. `running` includes queued/in-flight work; `startupTimeoutMs` bounds failed startup detection. Use for bounded queries, not one-shot writes. Covered by `tst_command_json.qml`. |
| `CommandAction` | One-shot JSON actions with optional bounded execution. | Set `baseCommand`, then call `run(args)`. Exactly one `succeeded` or `failed` precedes one `finished`; `started` means the process started. A positive `timeoutMs` uses the Rust bounded runner; `timeoutMs: 0` preserves direct Process behavior. Optional `refreshTarget` refreshes once after any terminal result. No streaming contract. |
| `CommandActionResult.js` + `CommandResult.js` | Normalize helper responses. | `CommandActionResult.complete(exitCode, stdout, stderr, fallback)` combines process status and decoded `{ok, version, data, error}`; `CommandResult.decode(text)` and `.normalize(value)` handle the envelope. |
| `CommandProcessLifecycle.js` | Restart/start state used by command components. | Pure state helpers coordinate a queued restart and detect a failed process start; keep its lifecycle rules covered by `tst_process_lifecycle.qml`. |
| `SettingsBinding` | Small settings helper queue for singleton services. | Register under `qs.services 1.0`; set `loadCommand`, `value`, `saveCommandFactory(snapshot, kind)`, optional `resetCommandFactory(snapshot, kind)`, then call `scheduleSave(kind)` or `reset(kind)`. Example: `SettingsBinding { id: binding; value: root.config; saveCommandFactory: function(v) { return [helper, "set", JSON.stringify(v)] } }`. | Serializes bounded load/reset/save requests (`timeoutMs`, default 15 s), debounces/coalesces saves per kind, decodes `{ok: true}` JSON after process streams close, and exposes `loaded`, `busy`, `error`, `operationFinished`. Owners retain defaults/normalization; stage and merge edits made before initial load when a save contains a complete snapshot. Keep commands short and non-interactive; do not use for streaming or authentication. Covered by `tst_settings_binding.qml`. |
| `scripts/command_utils.py` | Python subprocess calls. | `run()` returns exit code, stdout and stderr; pass explicit timeout/output options where the caller needs them. Do not put secrets in argv. |
| `system/lumeshell-session/src/bounded.rs` | Rust system commands with bounded execution/output. | Reuse the bounded runner and its explicit limits; `CommandJson` always uses it, while `CommandAction` opts in with `timeoutMs > 0`. The runner buffers output, so keep streaming or interactive operations on specialized processes. |
| `ShellPaths.qml`, `scripts/lume_paths.py`, `paths.rs` | Application-owned paths and migration. | Use the existing XDG-aware `lume-shell` locations and migration helpers; do not derive a second path scheme. |
| `session_settings.rs` | Durable shell preferences. | `bar-settings`, `workspace-settings`, `glass-settings` validate/normalize JSON and persist atomically. Domain defaults stay in their owning service. |
| `scripts/theme_system/` | Theme Manager internals. | Reuse `chameleon`, `diagnostics`, `ownership`, `palettes` and `preferences`; keep CLI/JSON compatibility and ownership safeguards in `theme-manager.py`. |
| `scripts/theme_system/qt_environment.py` | Read-only Qt5/Qt6 environment detection. | `detect_qt_environment(config_home=...)` reports configured Qt style and missing plugins. It does not activate or change a style. |
| `scripts/theme_system/qt_adapters.py` | qt5ct/qt6ct palette writes and KDE color updates. | Use `sync_qtct_config(..., state_dir=...)` and `sync_kdeglobals(..., state_dir=...)` through Theme Manager. Preserve selected Qt style, unrelated keys, consent and ownership checks; legacy Kvantum files are restoration-only. |

For module ownership and regression tests, see the [current-state map](current-state.md).
For process/security boundaries, read the relevant section of the
[architecture guide](architecture.md) and [stability contract](stability-contract.md).

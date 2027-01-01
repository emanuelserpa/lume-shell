# Current shell map

`shell.qml` mounts the bar, OSD and notification toasts per screen, plus
Spotlight and clipboard services. The bar composition is explicit in
`bar/Bar.qml`; the active surface order and hidden modules are summarized below.
Use this map to locate the owning code, public boundary, tests and first
validation command. Read only the linked guide and contracts needed for the task.

## Mounted surfaces

| Position | Mounted content |
| --- | --- |
| Left | StartButton, Workspaces; conditional Hyprland Submap |
| Center | Weather and Clock; Clock opens the weather/calendar dashboard |
| Between center and right | MPRIS MediaIsland and active-mode StatusIsland |
| Right | Tray, Network, Bluetooth, Printer, SystemMonitor, UpdateControl, Battery, Audio, NotificationControl |

Visibility can be conditional. NotificationControl opens notifications and Quick
Settings and hosts recording controls. Brightness uses Quick Settings and OSD.

## Subsystem entry points

| Task | Implementation and owner | Public boundary | Tests | Guide and scope |
| --- | --- | --- | --- | --- |
| Bar and workspaces | `bar/Bar.qml`, `bar/BarZoneCluster.qml`, `bar/Workspaces.qml`, `launcher/BarLayoutSection.qml`; `services/BarLayout.js`, `BarPreferenceState.qml`, `WorkspacePreferenceState.qml`, `SettingsBinding.qml`, `WorkspacePreferences.js`, `WorkspaceModel.js`; Rust `session_settings.rs` | Services own defaults, nested per-zone island normalization (with flat-layout migration) and configurable `islandSpacing`; `SettingsBinding` serializes bounded load/save/reset operations; Rust `bar-settings`/`workspace-settings` persist under `$XDG_CONFIG_HOME/lume-shell/` | `test_bar_settings.py`, `test_workspace_settings.py`; `tst_settings_binding.qml`, `tst_bar_layout.qml`, `tst_bar_layout_section.qml`, `tst_workspace_model.qml`, `tst_workspace_preferences.qml` | [bar flexibility](plans/bar-flexibility-plan.md); `settings` |
| Spotlight | `launcher/Spotlight.qml`, `SpotlightSearchController.qml`, `SpotlightQueryRouter.qml`, `SpotlightRanking.qml`, action catalog/executor; app and window providers | Query router selects app, window, action and mode providers; action execution stays separate from catalog/ranking | `test_spotlight_actions.py`, `test_emoji_ranking.py`; `tst_spotlight_action_logic.qml`, `tst_spotlight_query_router.qml`, `tst_spotlight_ranking.qml`, app/icon tests | [Spotlight](guides/spotlight.md); `spotlight` |
| Clipboard | `services/ClipboardService.qml`, `launcher/SpotlightClipboard.qml`, `launcher/ClipboardPreview.qml`; `clipboard_daemon.rs`, `clipboard_store.rs` | `lumeshell-session clipboard-*` commands; service owns capture and history coordination | `test_clipboard.py`; command-result and process-lifecycle QML tests | [clipboard](guides/clipboard.md); `clipboard` |
| Themes | `Theme.qml`, `services/ThemeState.qml`, `launcher/ThemePreviewPane.qml`, `launcher/AppearanceSettingsPanel.qml`, `launcher/WallpaperLocalPanel.qml`, `launcher/WallpaperOnlinePanel.qml`, `scripts/theme-manager.py`, `scripts/theme_system/` | Theme Manager keeps CLI/JSON, consent and orchestration; `ThemeState` owns active theme; Qt adapters own read-only detection and managed qt5ct/qt6ct/KDE color updates; Kvantum is restoration-only for verified legacy Lume files | `test_theme.py`; theme/state/gallery/appearance/online-panel QML tests | [theme management](guides/theme-management.md), [portability](guides/theme-portability.md); `themes` |
| Materials and transparency | `services/GlassState.qml`, `services/SettingsBinding.qml`, `Theme.qml`; Rust `glass-settings` in `session_settings.rs` | GlassState owns alpha bounds; `SettingsBinding` coordinates helper I/O; theme tokens provide material surfaces | `test_bar_settings.py`; `tst_settings_binding.qml`, `tst_glass_state.qml`, `tst_theme_state_logic.qml` | [theme management](guides/theme-management.md); `settings` |
| Wallpaper | `services/WallpaperState.qml`, `launcher/ThemePreviewPane.qml`, `launcher/WallpaperLocalPanel.qml`, `launcher/WallpaperOnlinePanel.qml`, `scripts/wallpaper-action.py`, `scripts/theme-manager.py` | `WallpaperState` owns local/online data and download/apply operations; panels present local selection and online browsing; ThemePreviewPane routes selection and Chameleon color requests | `test_wallpaper_action.py`, `test_wallpaper_online.py`; `tst_gallery_nav.qml`, `tst_wallpaper_online_panel.qml` | [theme management](guides/theme-management.md), [wallpaper colors](plans/wallpaper-color-plan.md); `themes` |
| Notifications | `notifications/NotificationToasts.qml`, `bar/NotificationControl.qml`, `bar/NotificationPopup.qml`, `services/NotificationState.qml`, `NotificationStoreQueue.js`; Rust `notification_store.rs` | Quickshell NotificationServer plus session-helper store commands; state owns history and DND | `test_notifications_store.py`; `tst_notification_content.qml`, `tst_notification_store_queue.qml` | [notifications](guides/notifications.md), [Quick Settings](guides/control-center.md); `ui` |
| Audio and media | `bar/AudioPopup.qml`, `bar/MediaPopup.qml`, `bar/MediaIsland.qml`, `services/MediaState.qml`; PipeWire and MPRIS adapters | `MediaState` owns player selection; audio controls use the system audio APIs | `tst_media_player_dots.qml`, `tst_process_lifecycle.qml` | [stability contract](stability-contract.md), [EasyEffects](guides/easyeffects.md); `ui` |
| Bluetooth | `system/lume-bluetooth-core/src/{core,bluez_dbus}.rs`, `system/lumeshell-session/src/bluetooth_service.rs`, `services/BluetoothState.qml`, `services/BluetoothModel.js`, `bar/Bluetooth.qml`, `bar/BluetoothPopup.qml`, `launcher/ConnectivityPane.qml`, `launcher/connectivity/bluetooth/*.qml`, `launcher/SpotlightActions.qml` | Single `lumeshell-session bluetooth-service` JSON-lines worker sharing `BluetoothCore` over one private D-Bus connection with command correlation, lock-aware prompt redaction/cancellation, and discovery lease reconciliation; `BluetoothState` drives the bar indicator, quick popup, modular Spotlight `Connectivity` pane, and single-instance `BluetoothPairingWindow` | core operation/discovery/auth tests, `lumeshell-session` service/action tests, `test_bluetooth_action.py`, `tst_bluetooth_model.qml`, `tst_spotlight_ranking.qml` | [Bluetooth](guides/bluetooth.md); `bluetooth` |
| Network | `services/NetworkState.qml`, `bar/Network.qml`, `NetworkPopup.qml`, `NetworkPasswordDialog.qml`, `launcher/ConnectivityPane.qml`, `launcher/connectivity/network/NetworkPane.qml`; `scripts/network-action.py`, session helper and NetworkManager | Shared `NetworkState` singleton feeds bar, quick popup, and Spotlight `Conectividade → Rede` (Wi-Fi, Ethernet, VPN, forget, QR); protected Wi-Fi passwords go to `nmcli --ask` through stdin | `test_network_action.py`, `test_network_ping.py`, `tst_network_action_logic.qml`, `tst_network_ping_logic.qml`, `tst_network_pane.qml`, `tst_network_state.qml` | [network](guides/network.md); `network` |
| Power | `services/PowerProfileState.qml`, `BatteryAlertState.qml`, `IdlePowerState.qml`; battery/power commands in session helper | `energy-profile`, battery and idle-power JSON interfaces | `test_battery_charge_limit.py`, `test_brightness.py`, `test_cpu_boost.py`, `test_energy_profile.py`; battery/idle/power-selector QML tests | [power controls](guides/power-controls.md); `power` |
| Lockscreen | `lockscreen.qml`, `lockscreen/LockscreenIsland.qml`, `services/IdlePowerState.qml`; session-lock code in `system/lumeshell-session/` | Wayland session-lock surfaces; lock actions use session helper commands | `test_lock_auth.py`; process and power-policy QML tests | [lockscreen](guides/lockscreen-prototype.md); `ui` |
| Compositors | `services/CompositorState.qml`, `MangoState.qml`, `WorkspaceModel.js`, `scripts/compositor-dispatch.sh`; Rust `compositor.rs` | Shared Wayland protocols first; approved native adapters for confirmed gaps | `test_compositor_dispatch.py`; `tst_compositor_backend.qml`, `tst_mango_workspace.qml` | [compositor integration](setup/compositor-integration.md); `ui` |
| Shared UI | `components/`, `Theme.qml`, `services/CommandResult.js` | QML module `qs.components`; see [component/API index](component-index.md) | `test_contracts.py`; QML command, selector, workspace and component tests | [architecture](architecture.md); `ui` |
| Process execution | `components/CommandJson.qml`, `CommandAction.qml`, `CommandActionResult.js`, `services/CommandProcessLifecycle.js`, `CommandResult.js`; Python `command_utils.py`; Rust `bounded.rs` | `CommandJson` for bounded JSON polling/searches; `CommandAction` for one-shot actions, optionally bounded with `timeoutMs`; EasyEffects uses the bounded path. Keep stdin, streaming and long-running operations specialized; see [component/API index](component-index.md) | `test_bounded_command.py`, `test_command_utils.py`; `tst_command_json.qml`, `tst_command_action.qml`, `tst_command_result.qml`, `tst_command_action_result.qml`, `tst_process_lifecycle.qml` | [architecture](architecture.md); `clipboard` |
| Settings persistence and paths | `services/SettingsBinding.qml`, `BarPreferenceState.qml`, `WorkspacePreferenceState.qml`, `GlassState.qml`, `ShellPaths.qml`; Rust `session_settings.rs`, `paths.rs`; Python `lume_paths.py` | Shared QML request queue; domain services own normalization; Rust commands persist atomically at XDG paths | `test_bar_settings.py`, `test_workspace_settings.py`, `test_lume_paths.py`; `tst_settings_binding.qml` | [architecture](architecture.md); `settings` |
| Other mounted helpers | `services/WeatherState.qml`, `UpdateState.qml`, `ScreenRecordingState.qml`, `DownloadState.qml`; `bar/WeatherCard.qml`; matching `bar/` or `launcher/` surface | WeatherCard city search and UpdateState saved-result lookup use `CommandJson`; see implementation and feature guide for other request/response contracts | Weather, update, recording and download tests under `tests/` and `tests/qml/` | [feature guide index](README.md#refer%C3%AAncia-por-recurso-guides); `ui` |

`./scripts/validate.sh --scope <name>` runs the scoped checks above. The full
offline validator remains required before integration and release. The scope
definitions and shared contract checks are documented in
[build and validation](deploy-and-validation.md).

## Representative task context

| Change | Read first | Validation |
| --- | --- | --- |
| Bar icon | Bar row; component index only if adding a shared icon API | `--scope ui` |
| Add a preference | Settings row and the owning service/API | `--scope settings` |
| Modify a popup | Owning subsystem row and component index; visual guide only for layout changes | Owning scope, or `ui` if cross-cutting |
| Add a theme integration | Themes row, theme-management guide and ownership contract | `--scope themes` |
| Add a Spotlight action | Spotlight row and action catalog/executor interface | `--scope spotlight` |

Spotlight's system-information panel uses Fastfetch and closes only with Escape.
Popup dismissal is surface-specific; consult the owning guide and
[design guidelines](design-guidelines.md). The [stability contract](stability-contract.md)
records behavior that must survive refactoring. Update this map when ownership,
entry points or public interfaces change; keep detailed behavior in its guide.

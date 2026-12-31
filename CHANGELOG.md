# Changelog

The numbered entries below record functional milestones; they are not the
package version. Public package releases are defined by Git tags.

## 0.3.7

- **Connectivity Hardening & Modularization (#101):**
  - Strictly validate PIN (`1..=16` non-control characters, preserving leading
    zeros) and passkey (`/^\d{1,6}$/`, `0..=999999`) in both QML and Rust with
    zero silent coercion, redact auth parse errors, prevent duplicate auth
    submissions, and cancel/redact active pairing prompts while locked.
  - Separate `backendState`, `stale`, `bluezAvailable`, `available`, `powered`,
    and `scanOwnedByLume` in `BluetoothState`, add optional command correlation
    `id` (`ack`/`error`), reject commands while disconnected instead of dropping
    them, invalidate transient state on backend loss, and apply bounded
    exponential restart backoff (`2s → 30s`).
  - Reconcile discovery leases against confirmed `scanOwnedByLume` with
    renewal-failure suppression and safe transfer across adapter switches.
  - Add single-instance global `BluetoothPairingWindow` in `shell.qml`
    (suppressed while Spotlight Connectivity is visible), switch device sorting
    to stable identity order, expose unnamed devices in a collapsible group, and
    split `ConnectivityPane.qml` (1,245 → 129 lines) into cohesive modules under
    `launcher/connectivity/bluetooth/`.

## 0.3.6

- **Connectivity Architecture Consolidation (#100):** Retire the standalone
  `lume-bluetooth` desktop application (-4,485 net lines) and consolidate
  Bluetooth management into native Lume Shell surfaces sharing one source of
  truth:
  - Add `lumeshell-session bluetooth-service`, a newline-delimited JSON worker
    backed by `lume-bluetooth-core` over one private D-Bus connection with push
    snapshots, bounded discovery leases, and `PR_SET_PDEATHSIG` lifecycle.
  - Add `services/BluetoothState.qml` and pure `services/BluetoothModel.js`
    with duplicate-free device partitioning, battery thresholds (including
    `0%`), and shared scan lease coordination.
  - Streamline `bar/Bluetooth.qml` and `bar/BluetoothPopup.qml` to eliminate
    polling and unconfirmed device removal, linking directly to Spotlight.
  - Add `launcher/ConnectivityPane.qml` (`:conectividade`, `:connectivity`,
    `:bluetooth`, `:bt`) with adapter switching, discoverable toggle, scan lease
    control, inline auth prompts for all `AuthRequestKind` variants, explicit
    trust toggle, inline rename, and two-step confirmed device removal.

## 0.3.5

- **Sway / SwayFX Integration:** Add the dynamic `sway` border theme adapter
  (`~/.cache/sway/theme.conf` + `swaymsg reload`) with inactive tab contrast and
  divider polish (#92, #96, #97), raise `PopupWindow` opacity to `0.95` under
  Sway/SwayFX (#91), support Sway logout and Hyprland >= 0.55 Lua/UWSM exit
  (#93), sort numeric `ext-workspace-v1` workspaces ascending (#95), and document
  live SwayFX 0.6.1 validation (#94).
- **Omarchy Compatibility & Theme Adapters:** Render
  `$XDG_CONFIG_HOME/omarchy/themed/*.tpl` (`{{ key }}`, `{{ key_strip }}`,
  `{{ mix a b pct% }}`) and run executable `theme-set.d/*` hooks with non-fatal
  warnings (#98), ensure the Omarchy `themed` and `hooks/theme-set.d` directories
  exist so apps like Spotifast and ZapFast auto-integrate on first launch (#99),
  add opt-in Fluxer CSS (#82) and Mousepad (`GtkSourceView 4`) (#77) adapters,
  and refine GTK/light-mode styling, ANSI/Kitty contrast, theme reload bouncing,
  and GNOME 51 Adwaita icon compatibility (#71, #72, #76, #86).
- **Audio & PipeWire Headphone EQ:** Add a native PipeWire headphone EQ preset
  selector list in `AudioPopup`, hide virtual EQ sinks/filter streams, highlight
  the active physical sink (#88, #89, #90), and pass `--hide-window` with
  `--service-mode` when launching EasyEffects (#87).
- **System Updates:** Add smart update notifications, Arch progress reporting,
  reboot detection, and terminal fallback (#84), plus redesigned
  `SystemUpdatePopup` and `UpdateBackendRow` UI (#85).
- **Shell, Spotlight, Power & Lockscreen:** Add flexible nested bar islands and
  spacing controls (#70), UI/mono font and global scale settings with two-column
  studio panes (#76), organized Spotlight action categories and shortcut badges
  (#75), a Distrobox/Podman/Docker container manager (#73, #74), enhanced Ultra
  Eco savings with automatic Hyprland blur IPC (#72), and fixes for lockscreen
  media controls (#83) and online wallpaper panel focus (#69).
- **Refactors & Hardening:** Replace manual D-Bus and syscall FFI in Rust with
  `zbus` and `libc` with bounded BlueZ event queues and timeouts (#67), and
  consolidate Python wallpaper detection, command timeouts, and theme config I/O
  (#68).

## 0.3.0

- **Theme System 2.0 & Studio:** Curate the official theme catalog (`Lume Original`
  Dark/Light/OLED, `Chameleon`, Catppuccin, Gruvbox, Nord, Rosé Pine, Everforest,
  Dracula), add functional semantic accents, safe XDG ownership tracking and opt-in
  external theme integrations, declarative user themes, online Wallhaven/Bing
  wallpapers, transparent/flat/Omarchy bar styles, and full bar/workspace layout
  customization in Spotlight.
- **Opt-in Power & Display/Energy Studio:** Make all system power automations
  (AC/battery switching, 80% charge threshold, deep sleep override, CPU boost
  restore) opt-in on fresh installations with transactional sysfs/systemd rollback
  and a dedicated Display & Energy pane.
- **Native Rust Backends & Standalone Bluetooth:** Port clipboard history/daemon,
  Spotlight launcher providers, notification SQLite storage, and Phase A hardware/power
  controls into `lumeshell-session`; ship the standalone `lume-bluetooth` desktop
  application backed by `lume-bluetooth-core` (shared BlueZ D-Bus backend with
  the bar popup, removing `bluetoothctl`/`bluez-utils`).
- **Consolidation & Hardening:** Add `oom-kill` notifications, Swappy screenshot/
  clipboard editing, remove unused KDE Connect and legacy unmounted QML components,
  respect `$TERMINAL` with optional Kitty, consolidate HTTP fetches onto Python
  stdlib `urllib.request` (removing `python-requests`), and enforce strict CI/offline
  validation across Rust, Python, QML, and Arch packaging.
- **UI & Power Refinements (PRs #78–#81):** Balance `:tela` (`Energia & Automações`)
  columns and `RowLayout` pill sizing, switch icon font family from `Noto Sans Nerd Font`
  to `Symbols Nerd Font` (`ttf-nerd-fonts-symbols`), keep Hyprland blur quality unchanged
  in Ultra Eco, migrate `bar/Battery.qml` charge-limit and CPU boost actions to
  `scripts/session-daemon.sh` with a contract test guard for QML script/daemon references,
  size Spotlight result lists dynamically so expanded rows do not clip, fall back to
  silent `easyeffects --service-mode` startup when opening without an active socket, and
  allow manual `80%`/`100%` battery charge limit changes on both AC and battery.

## 0.2.20

- Move `run-bounded` (`CommandJson` process-group/timeout/64 KiB wrapper),
  `brightness-status`/`brightness-action` (direct `/sys/class/backlight/*`
  status + control), `kdeconnect-status` (native session D-Bus via `libdbus-1`),
  `battery-health`, `battery-charge-limit-status`, `cpu-boost-status`,
  `game-status` (`/proc` Steam scan), and idle `recording-status` into native
  Rust inside `lumeshell-session`, cutting wrapper/polling latency by ~5.7–79x.

## 0.2.19

- Move periodic `network-status` and `bluetooth-status` polling (`8s` idle / `2s`
  popup open) from Python + repeated `nmcli`/`bluetoothctl` spawns into native
  Rust D-Bus queries inside `lumeshell-session` (`libdbus-1` `ObjectManager`
  on `org.bluez` and `org.freedesktop.NetworkManager` + direct net sysfs counters),
  cutting status polling latency by ~12–26x while preserving full JSON v1 parity.

## 0.2.18

- Integrate Wayland idle timers (`IdlePowerState.qml`, `Quickshell.Wayland.IdleMonitor`),
  `lume-shell lock` synchronization (`WlSessionLock.secure`), `lumeshell-session`
  native Rust helper (`libdbus-1` + `NETLINK_KOBJECT_UEVENT` for `handle-lid-switch`,
  `sleep` delay lock, `org.freedesktop.ScreenSaver`, USB-C unplug suspend, 2s CPU/RAM
  telemetry stream, sensors, root battery charge watcher, and compositor/session
  dispatch), tune the cat CPU pill back to CatWalk's lightweight cadence (~1.6% CPU),
  add live CPU % bar/readout to `SystemMonitorPopup`, and decouple legacy `hyprlock`
  checks from `doctor.sh`.

## 0.2.17

- Center the cat SVG sprites vertically to align pixel-for-pixel with sibling bar
  icons (`y=18.0` centerline) and increase animation fluidity to 20 walk frames
  (`bar-cat-walk-0..19`) and 12 spline-interpolated gallop frames
  (`bar-cat-run-0..11`) down to `16ms` frames while preserving CatWalk's stride cadence.

## 0.2.16

- Restore the smooth `24x22` rounded chubby vector cat silhouette while keeping
  the biomechanically accurate 8-frame walk (`bar-cat-walk-0..7`) and 6-frame
  suspension gallop (`bar-cat-run-0..5`).

## 0.2.15

- Upgrade the cat CPU indicator to crisp `20x18` pixel-art MIT sprites with an
  8-frame diagonal walk (`bar-cat-walk-0..7`), a 6-frame asymmetric suspension
  gallop (`bar-cat-run-0..5`), and a 1:1 `20x18` container in `SystemMonitor`.

## 0.2.14

- Redraw all 10 MIT cat sprites (`bar-cat-idle`, `bar-cat-walk-0..3`,
  `bar-cat-run-0..4`) with chubby CatWalk-like proportions and match CatWalk's
  `ceil(5000 / sqrt(cpu + 35) - 400)` ms speed curve with 2s bar polling.

## 0.2.13

- Add a dedicated 4-frame walking animation (`bar-cat-walk-0`..`bar-cat-walk-3`)
  for low CPU load (`0%–14%`) before switching to the 5-frame running gallop at
  `15%+`, reserving `bar-cat-idle` only for unavailable telemetry.

## 0.2.12

- Refine `bar-cat-idle` and `bar-cat-run-0`..`bar-cat-run-4` silhouettes to
  compact `24x22` CatWalk-style proportions (taller ears, chunkier torso/legs,
  and crisp diagonal tail) for high legibility at bar icon sizes.

## 0.2.11

- Replace the static CPU pill icon in `bar/SystemMonitor.qml` with a
  RunCat-style animated cat indicator (`bar-cat-idle` sitting below 10% CPU and
  `bar-cat-run-0`..`bar-cat-run-4` accelerating monotonically from 10% to 100%
  via `services/CpuRunnerLogic.js`).

## 0.2.10

- Keep kernel `deep` sleep selected on both AC and battery in
  `system/battery-charge-limit-privileged` so AMD laptops that reject `s2idle`
  suspend cleanly when closing the lid on AC, and abort/defer `fprintd`
  activation in `lockscreen/LockAuth.qml` while `PreparingForSleep` is active so
  USB fingerprint readers do not fail `deep` sleep with `xhci_hcd` `-EBUSY`.

## 0.2.9

- Automatically lift auto-activated Ultra Eco (`extra-low-power`) when waking or
  booting on battery above the 18% hysteresis threshold (e.g., charged while
  suspended), and recognize `UPowerDeviceState.PendingCharge` as plugged-in AC
  so hardware battery charge thresholds (such as 80% Eco mode) exit Ultra Eco.

## 0.2.8

- Fix `gtk-launch` invocation in Spotlight and archived notifications for desktop
  entries whose app ID already ends in `.desktop` (such as `org.telegram.desktop`)
  by resolving the exact `<id>.desktop` target via shared `DesktopLaunch.js`.

## 0.2.7

- Mirror Lume Shell's active palette (`[Colors:*]`, `[General]`, `[Icons]`,
  `[KDE]`) into `~/.config/kdeglobals` (while preserving unrelated sections such
  as `[KFileDialog Settings]`) so Qt/KDE Flatpak runtimes (`KDEPlasmaPlatformTheme`
  + Breeze) follow Lume themes alongside native `qtengine`.

## 0.2.6

- Export Lume Shell's dynamic palette to Omarchy-compatible Qt theming via
  `qtengine` (`qtengine.colors` KDE color scheme with active/inactive roles
  and `~/.config/qtengine/config.json` synchronization) alongside `qt5ct`/`qt6ct`
  fallback support (#29).

## 0.2.5

- Export Lume Shell's active and Chameleon palettes to Omarchy's runtime
  `$XDG_STATE_HOME/omarchy/current/theme/colors.toml` via a new `omarchy`
  adapter in `scripts/theme-manager.py` (with `mode`, semantic/surface roles,
  and ANSI colors), while preserving external Omarchy installations (#28).

## 0.2.4

- Prevent `QSGRenderThread` segfaults (`QQuickItemGrabResult` /
  `QObjectPrivate::ConnectionData::cleanOrphanedConnectionsImpl`) during
  notification image archiving by replacing `grabToImage()` on transient
  `MultiEffect` cards with a serialized, persistent `Canvas` archiver
  (`components/NotificationImageArchiver.qml` mounted in `bar/Bar.qml`),
  queuing `image://qsimage/` captures directly in `NotificationState.qml`
  and guaranteeing notification retention release on both success and failure
  (#27).

## 0.2.3

- Cap notification history and active `NotificationServer` tracking at 20 items
  per app group (`MAX_PER_APP = 20` in `scripts/notification_store.py`,
  `NotificationContent.capByGroup()`, and `NotificationState.qml`) so noisy chat
  apps cannot evict other apps' alerts or bloat long-running sessions (#26).
- Fix UI-thread freezes during rapid notification bursts by adding a
  no-HTML/entity fast-path to `NotificationContent.formatText()`, unifying
  per-notification filtering/battery/fingerprint computation into a
  bounded Map-cached `trackedMetadata()` pass in `services/NotificationContent.js`
  and `services/NotificationState.qml`, and coercing action-row visibility to a
  strict boolean in `components/NotificationCardContent.qml` (#25).

## 0.2.2

- Standardize all Lume-owned XDG config, state, data, cache, and private runtime
  paths on `lume-shell` (replacing legacy `quickshell` and `lumeshell`
  directories), centralized in `services/ShellPaths.qml` and
  `scripts/lume_paths.py` (#24).
- Add automatic, idempotent startup migration (`scripts/migrate-paths.py` and
  `lume_paths.migrate_all()`) that preserves Quickshell's own runtime caches,
  updates archived notification image paths in SQLite, upgrades legacy Kitty
  theme blocks in place, and maintains a compatibility symlink at
  `~/.local/state/quickshell/current_palette.json` for downstream design-system
  consumers.

## 0.2.1

- Simplify `docs/architecture.md` in Portuguese with a Mermaid overview diagram
  and replace the 5 separate PlantUML files under `docs/uml/` that duplicated
  component inventories.
- Harden compositor dispatching, geolocation, and weather state handling (#21):
  - Validate Hyprland workspace selectors and window addresses in
    `scripts/compositor-dispatch.sh` before building Lua/fallback `hyprctl` calls.
  - Migrate IP geolocation in `scripts/weather-fetch.py` and
    `scripts/nightlight-manager.py` to HTTPS with coordinate validation and
    opt-out support (`auto_location: false` / `LUME_WEATHER_DISABLE_AUTO_GEO=1`).
  - Escape external values in weather HTML tooltips with `html.escape()`,
    validate `cities`/`selected`/IDs/coordinates across weather state and CLI
    helpers, add regression tests, and gate `.github/workflows/release-arch-package.yml`
    on automated validation.
- Remove the redundant embedded `QuickMediaPlayer` from `bar/NotificationPopup.qml`.

## 0.2.0

- Isolate Spotlight desktop app launches in their own `systemd-run --user --scope --slice=app.slice`
  cgroup via `gtk-launch`.
- Redesign `bar/AudioPopup.qml` so the primary output volume sits at the top,
  unify output/microphone endpoint cards with light-theme-safe `surfaceForeground`
  contrast and a clickable reset-to-100% boost pill, replace fixed 76 px nested
  device scrollboxes with dynamic selectors inside a single `ScrollableList`, and
  collapse unavailable EasyEffects controls to a compact action row at the bottom.

## 0.1.5

- Mark the 100% limit and 100–150% boost zone on the volume/microphone OSD, and
  add a 4-tick scroll detent at 100% across the Quick Settings sliders, bar audio
  pill, and lockscreen island before entering volume amplification.
- Add an `Ultra Eco` (`extra-low-power`) battery profile below `Economia` that
  combines `low-power` / `power-saver`, boost off, and a 1.6 GHz `schedutil`
  CPU frequency cap via a passwordless Polkit helper, automatically activates
  while discharging at `<= 15%` (switching cleanly to `balanced` on AC), and
  displays a leaf badge next to the bar battery indicator when active.
- Fix a Quickshell `KIconLoader` crash when opening the notification history by
  keeping `image://icon/` notification icon loads on the GUI thread, checking
  icon availability via `Quickshell.iconPath(name, true)`, and hiding the
  fallback `PopupListRow` glyph once `leadingImage` is ready.
- Mark 100% and shade the 100–150% boost region on audio sliders (`SliderRow`),
  keeping pointer drag aligned 1:1 within 0–100% while wheel/touchpad scroll
  pauses at 100% and unlocks boost up to 150% with aligned Quick Settings
  readouts.
- Poll network connectivity reliably while `NetworkPopup` is open, fall back from
  ICMP ping to NetworkManager connectivity and TCP latency probes when ICMP is
  blocked, and surface captive portals explicitly instead of mislabeling networks
  as offline.
- Use crisp monochrome Tabler SVG icons across Spotlight (`:`), actions (`Ctrl+K`),
  result rows, and clipboard thumbnails, bind `Spotlight` emoji cells to the color
  emoji font (filtering standalone skin-tone modifiers), and prevent stale extra
  list-model rows or circular fallback glyphs when filtering app categories.
- Replace internal notifications with matching `replaceKey` in place (avoiding
  stacked duplicate low/critical battery toasts), include active internal
  critical alerts in `NotificationControl`, switch `NotificationControl` to
  `bell`/`bell-off` icons, and highlight critical battery levels (`<= 15%`).
- Move the Spotlight clipboard capture pause/resume control to the mode header
  with an explicit paused banner, keep the preview header scoped to item
  metadata and removal, and add `"Copiado ✓"` feedback for stay-open copies.
- Fix Spotlight `Ctrl+Enter` (including keypad Enter and inside `Ctrl+K`
  actions), action-panel shortcut delivery when preview text had focus,
  subroute `Esc`/`Backspace` back-navigation in `:`, scrollable action panels,
  and agnostic terminal (`open-terminal.sh`), shell restart
  (`restart-shell.sh`), and live stop-recording actions.
- Stabilize Spotlight clipboard list selection across asynchronous refreshes,
  thumbnail loading, and item deletion, and remove the repeated “updating”
  label from cached rows.
- Fix redundant `chmod` metadata writes on `clipboard-change` so Quickshell's
  `FileView` does not loop refreshes and cancel clipboard thumbnail loading.
- Reduce idle screen-recording status checks from every 5 seconds to every 15;
  checks remain every 2 seconds while recording.
- Launch apps reopened from archived notifications in their own systemd app
  scope so they do not inflate Lume's service resource accounting.
- Slow background CPU and printer status probes while their popups are closed
  or the printer queue is idle; opening either popup refreshes its data.
- Add player selection by dots and wheel to the media island and popup, with a
  subtle playback pulse for non-selected players that are playing.
- Resolve themed tray and context-menu icons to file paths before rendering,
  avoiding the Quickshell icon-pixmap provider path involved in the crash.

## 0.1.3

- Bound notification image storage and in-memory image references, keeping
  notification text when old images are evicted.
- Make clipboard-derived cache files private and atomically replaced, and keep
  the installed shell from watching package files during upgrades.
- Give JSON query helpers a process-group timeout and a 64 KiB output cap.

## 0.1.2

- Add an optional ReGreet integration that follows the active wallpaper and
  Chameleon palette without changing the login manager configuration on install.
- Refresh the lock screen clock after system resume and recover its fingerprint
  reader when logind reports that the system has resumed.
- Improve AUR update checks with encoded, batched RPC requests and clear network
  error reporting.
- Remove the unreliable `hyprshutdown` path from session power actions.

## Pre-0.1.2 baseline

- Workspace labels now come from the compositor; Hyprland users can set them
  with workspace rules. The bar shows the active workspace and occupied ones,
  while the former icon map remains only as an example.
- Restored the NetworkManager connection editor action and hide its standalone
  applet icon when the shell tray already provides network controls.
- Native Wayland clipboard history using `wl-clipboard`, SQLite, and local
  image storage.
- Spotlight clipboard search, preview, restore, and stable item deletion.
- Multi-city weather, dynamic themes, native notifications, and quick settings.

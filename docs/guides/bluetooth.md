# Bluetooth

Lume Bluetooth is the shell's native device-management window. It stays in this
monorepo and is opened from the Bluetooth popup or Spotlight.

## Ownership and entry points

- `apps/lume-bluetooth/` is the Rust/egui window. It uses `eframe` with the
  `glow` renderer on Wayland and X11; `--mock` runs deterministic sample data.
- `system/lume-bluetooth-core/` owns typed BlueZ state, operations, discovery
  leases, authentication prompts and operation confirmation.
- The window uses a private D-Bus connection and performs BlueZ work on a
  worker thread. It does not start a daemon. A session socket activates the
  existing window on repeated launches.
- `lumeshell-session bluetooth-status` exposes the core's legacy popup JSON
  view. `lumeshell-session bluetooth-discovery` owns the popup's scan until
  that helper exits; BlueZ releases that client's discovery when its connection
  closes. External scans are not stopped by Lume.
- `bar/Bluetooth.qml` keeps its quick actions and opens the native window.
  `launcher/SpotlightActions.qml` registers one localized settings result.

## Behavior contracts

- Pairing, connection and explicit trust are separate operations. Pairing or
  connecting never trusts a device implicitly.
- Forget requires confirmation. Agent prompts are bounded, authenticated to the
  current `org.bluez` owner, time-limited and rejected if another interactive
  prompt is already active.
- `BluetoothCore::start_discovery` leases preserve externally owned discovery
  and coordinate clients sharing a connection. Keep discovery bounded and stop
  only sessions Lume started.
- Use the canonical `$XDG_STATE_HOME/lume-shell/current_palette.json`; semantic
  defaults match `Theme.qml`. Palette changes update the window without restart.
- Keep English and Brazilian Portuguese labels together in the small native
  translation table; honor the system `LANG`.

## Validation

Run `./scripts/validate.sh --scope bluetooth`. It covers Bluetooth helper
contracts, the session/core Rust tests, native app tests and QML lint for the
popup. `lume-bluetooth --mock` supports UI checks without Bluetooth hardware.
Its opaque palette surface and device-list layout were checked in a graphical
session. Keyboard/focus behavior, hardware pairing, BlueZ restart recovery and
external-manager coexistence still need a real session/device check before
release.

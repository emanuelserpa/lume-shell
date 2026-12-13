# Bluetooth

Lume Bluetooth is the shell's native device-management window. It stays in this
monorepo and is opened from the Bluetooth popup or Spotlight.

## Ownership and entry points

- `apps/lume-bluetooth/` is the Rust/egui window. It uses `eframe` with the
  `glow` renderer on Wayland and X11. `--mock` runs deterministic sample data;
  `--mock-state=disabled|no-adapter|empty|low-battery|error|pairing` selects a
  visual fixture. Mock mode is opt-in by argument and has its own activation
  socket, so it cannot replace or activate the real settings window.
- `system/lume-bluetooth-core/` owns typed BlueZ state, operations, discovery
  leases, authentication prompts and operation confirmation.
- The window uses a private D-Bus connection and performs BlueZ work on a
  worker thread. It does not start a daemon. The real and mock windows each
  have a mode-specific, permission-restricted session socket. Repeated launches
  activate only the matching mode; the popup and Spotlight launch the real
  binary without mock arguments.
- `lumeshell-session bluetooth-status` exposes the core's legacy popup JSON
  view. `lumeshell-session bluetooth-action <action> [mac]` executes the
  popup's quick actions (`power-on`, `power-off`, `connect`, `disconnect`,
  `trust`, `remove`, `pair`) directly through `BluetoothCore` without spawning
  `bluetoothctl`. `lumeshell-session bluetooth-discovery` owns the popup's scan
  until that helper exits; BlueZ releases that client's discovery when its
  connection closes. External scans are not stopped by Lume.
- `bar/Bluetooth.qml` keeps its quick actions (`BluetoothCore` via
  `lumeshell-session`) and opens the native window for pairing prompts,
  trust/rename management and diagnostics.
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
  Light/dark baselines follow the palette luminance. Battery is shown only for
  connected devices with a valid BlueZ Battery1 percentage; 0% is valid. Green
  is above 35%, yellow above 15% through 35%, and red at 15% or below. Battery
  status includes text as well as color.
- Keep English and Brazilian Portuguese labels together in the small native
  translation table; honor the system `LANG`.

## Validation

Run `./scripts/validate.sh --scope bluetooth`. It covers Bluetooth helper
contracts, session/core Rust tests, native app tests and QML lint for the popup.
Use explicit mock fixtures for hardware-free visual checks. Mock and real
activation are isolated; invoking Spotlight or the popup always targets the
real settings window. The application does not register as the global default
BlueZ agent, so authentication requests initiated externally may depend on the
desktop's active agent. Rfkill soft/hard block, suspend/resume, adapter
reinsertion, external-agent coexistence, and physical-device pairing require
hardware/session testing and are not established by mocked tests.

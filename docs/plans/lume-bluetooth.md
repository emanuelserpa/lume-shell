# Lume Bluetooth — draft status

Lume Bluetooth is the Bluetooth settings window inside Lume Shell. It is not a
separate desktop product. The draft replaces Blueberry while keeping the
popup's quick controls and the shell's existing Spotlight entry point.

## Current architecture

- `apps/lume-bluetooth/`: Rust + egui/eframe window using `glow`, X11 and
  Wayland. `--mock` provides deterministic devices for UI checks.
- `system/lume-bluetooth-core/`: typed BlueZ state and operations, shared by the
  window and `lumeshell-session` status/discovery commands. Discovery leases
  are tracked per adapter and per D-Bus connection; BlueZ releases a client's
  scan when its connection closes.
- `bar/Bluetooth.qml` keeps quick actions and starts a short-lived session
  helper for discovery. Its settings button and Spotlight open the same
  single-instance native window.
- The native window reads `current_palette.json`; the existing popup consumes
  the core's version-1 status JSON adapter. No settings daemon is added.

## Validation and remaining checks

`./scripts/validate.sh --scope bluetooth` runs Bluetooth helper, core, session,
app and Spotlight alias checks. The mock UI was opened in a graphical session
and its opaque palette surface and device list were visually checked. The draft
still needs focus/keyboard review, repeated-launch focus activation, theme
reload, BlueZ restart recovery, physical-device pairing and coexistence with an
external manager before it is ready to leave draft. See the
[Bluetooth guide](../guides/bluetooth.md) for ownership and behavior contracts.

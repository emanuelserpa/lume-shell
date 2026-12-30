# Bluetooth & Connectivity

Bluetooth management is integrated directly into Lume Shell using a single
shared source of truth across the bar indicator, quick popup, and Spotlight
**Connectivity** pane (`:conectividade`, `:connectivity`, `:bluetooth`, `:bt`).
The standalone `lume-bluetooth` application has been retired.

## Ownership and entry points

- `system/lume-bluetooth-core/` owns typed BlueZ state, operations, discovery
  leases, authentication prompts, and operation confirmation.
- `system/lumeshell-session/src/bluetooth_service.rs` runs
  `lumeshell-session bluetooth-service`, a line-delimited JSON worker backed by
  a single private D-Bus connection to `BluetoothCore`. It pushes snapshots only
  when state changes, renews discovery leases while requested, and exits with
  the shell (`PR_SET_PDEATHSIG`).
- `services/BluetoothState.qml` and `services/BluetoothModel.js` provide the
  single QML source of truth (`qs.services`), device partitioning without
  duplicates (`connected` → `paired` → `available`), battery/category helpers,
  and discovery lease coordination (`setScanHolder`).
- `bar/Bluetooth.qml` and `bar/BluetoothPopup.qml` provide quick power toggle,
  connected devices (with battery), known/paired connect/disconnect actions,
  progress/error states, and a direct entry point into **Connectivity →
  Bluetooth** (`quickshell ipc call spotlight bluetooth`).
- `launcher/ConnectivityPane.qml` owns deep management: adapter switching,
  discoverable toggle, bounded scanning (preserving external scans), inline
  pairing/authentication prompts, explicit trust toggle, inline rename, and
  two-step confirmed device removal.
- `lumeshell-session bluetooth-status`, `bluetooth-action`, and
  `bluetooth-discovery` remain available for CLI compatibility and tests.

## Behavior contracts

- Pairing, connection, and explicit trust are separate operations. Pairing or
  connecting never trusts a device implicitly.
- Removing/forgetting a device always requires confirmation (in Spotlight
  `Connectivity`). The quick popup never removes devices directly.
- Agent prompts are bounded, authenticated to the current `org.bluez` owner,
  and time-limited. All `AuthRequestKind` variants are rendered inline.
- `BluetoothCore::start_discovery` leases preserve externally owned discovery.
  `ConnectivityPane` releases its scan holder when closed or switched away.
- Battery is shown only for connected devices with a valid BlueZ `Battery1`
  percentage (`0%` is valid): green above 35%, yellow 16–35%, red at 15% or
  below, always accompanied by text.
- All colors use centralized `Theme` tokens; no hardcoded hex colors are used
  in QML surfaces.

## Validation

Run `./scripts/validate.sh --scope bluetooth`. It covers `bluetooth_service`,
`bluetooth_discovery`, and `lume-bluetooth-core` Rust tests,
`test_bluetooth_action.py`, `tst_bluetooth_model.qml`,
`tst_spotlight_ranking.qml`, and QML checks for the Bluetooth and Connectivity
surfaces. Physical rfkill, suspend/resume, adapter reinsertion,
external-agent coexistence, and hardware pairing still require live session
testing.

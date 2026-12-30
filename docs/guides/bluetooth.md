# Bluetooth & Connectivity

Bluetooth management is integrated directly into Lume Shell using a single
shared source of truth across the bar indicator, quick popup, global pairing
overlay, and modular Spotlight **Connectivity** pane (`:conectividade`,
`:connectivity`, `:bluetooth`, `:bt`). The standalone `lume-bluetooth`
application has been retired.

## Ownership and entry points

- `system/lume-bluetooth-core/` owns typed BlueZ state, operations, discovery
  leases, authentication prompts, and operation confirmation.
- `system/lumeshell-session/src/bluetooth_service.rs` runs
  `lumeshell-session bluetooth-service`, a newline-delimited JSON worker backed
  by one private D-Bus connection to `BluetoothCore`:
  - Optional command correlation `id` echoed in `ack` and `error` frames.
  - Redacts parse error messages that may contain authentication inputs.
  - Checks `sysfs::is_lume_lock_ready()`: cancels active pairing prompts and
    redacts them from emitted snapshots while the session is locked.
  - Reconciles discovery leases across adapter switches, power-off, and renewal
    failures (clearing `scan_requested` on failure instead of looping).
  - Exits cleanly with the shell (`PR_SET_PDEATHSIG`), releasing only Lume-owned
    discovery leases.
- `services/BluetoothState.qml` and `services/BluetoothModel.js` provide the
  single QML source of truth (`qs.services`):
  - Separates `backendState` (`starting`, `ready`, `restarting`, `unavailable`),
    `stale`, `bluezAvailable`, `available`, `powered`, and `scanOwnedByLume`.
  - Invalidates stale prompts/operations on backend loss and reconnects with
    bounded exponential backoff (`2s → 4s → 8s → 16s → 30s`).
  - Rejects commands issued while disconnected with explicit error feedback
    instead of silently dropping or replaying non-idempotent actions.
  - Validates PIN (`1..=16` non-control string, preserving leading zeros) and
    passkey (`/^\d{1,6}$/`, `0..=999999`, never coercing invalid values).
  - Partitions devices stably by identity (`connected` → `paired` → `available`
    → collapsible `unnamed`) without RSSI-induced row jumping.
- `bar/Bluetooth.qml` and `bar/BluetoothPopup.qml` provide quick power toggle,
  connected devices (with battery), known/paired connect/disconnect actions,
  backend-loss states, and direct navigation to **Connectivity → Bluetooth**.
- `launcher/ConnectivityPane.qml` composes the modular Bluetooth UI under
  `launcher/connectivity/bluetooth/`:
  - `BluetoothPane.qml`: adapter selector, discoverable toggle, scan lease
    control (preserving external scans), states, and error banner.
  - `BluetoothDeviceList.qml` & `BluetoothDeviceRow.qml`: categorized list with
    collapsible unnamed devices (`SEM NOME`).
  - `BluetoothDeviceDetails.qml`: metadata, contextual primary action, explicit
    trust toggle, inline rename, and two-step confirmed removal.
  - `BluetoothPairingPrompt.qml`: reusable strict-validation auth prompt for all
    `AuthRequestKind` variants, guarding against duplicate submissions.
  - `BluetoothPairingWindow.qml`: single-instance global overlay mounted in
    `shell.qml`, suppressed while Spotlight Connectivity is visible so prompts
    never duplicate across surfaces or monitors.
- `lumeshell-session bluetooth-status`, `bluetooth-action`, and
  `bluetooth-discovery` remain available for CLI compatibility and tests.

## Behavior contracts

- Pairing, connection, and explicit trust are separate operations. Pairing or
  connecting never trusts a device implicitly.
- Removing/forgetting a device always requires confirmation (in Spotlight
  `Connectivity`). The quick popup never removes devices directly.
- Agent prompts are bounded, authenticated to the current `org.bluez` owner,
  time-limited, never logged with secrets, and cancelled/redacted when locked.
- `BluetoothCore::start_discovery` leases preserve externally owned discovery.
  `BluetoothPane` releases its scan holder when closed or destroyed.
- Battery is shown only for connected devices with a valid BlueZ `Battery1`
  percentage (`0%` is valid): green above 35%, yellow 16–35%, red at 15% or
  below, always accompanied by text.
- All colors use centralized `Theme` tokens; no hardcoded hex colors are used
  in QML surfaces.

## Validation

Run `./scripts/validate.sh --scope bluetooth`. It covers `bluetooth_service`,
`bluetooth_discovery`, and `lume-bluetooth-core` Rust tests,
`test_bluetooth_action.py`, `tst_bluetooth_model.qml`,
`tst_spotlight_ranking.qml`, and QML checks for all Bluetooth and Connectivity
surfaces. Physical rfkill, suspend/resume, adapter reinsertion,
external-agent coexistence, and hardware pairing still require live session
testing.

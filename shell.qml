pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import qs.bar
import qs.osd
import qs.launcher
import qs.launcher.connectivity.bluetooth
import qs.notifications
import qs.services

ShellRoot {
    readonly property bool hyprlandActive: (Quickshell.env("XDG_CURRENT_DESKTOP") ?? "")
                                             .toLowerCase().includes("hyprland")

    Component.onCompleted: {
        BatteryAlertState.start()
        IdlePowerState.start()
        NightLightState.syncSession()
        GlassState.syncCompositor()
    }

    Connections {
        // qmllint disable unqualified
        target: hyprlandActive ? Hyprland : null
        // qmllint enable unqualified

        function onRawEvent(event) {
            if (event.name === "configreloaded")
                GlassState.syncCompositor()
        }
    }

    Process {
        id: pathMigrationProc
        running: true
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "migrate-paths"]
    }

    ClipboardService {
        id: clipboardService
    }

    Spotlight {
        id: spotlight
    }

    BluetoothPairingWindow {
        id: bluetoothPairingOverlay
        // Avoid duplicating prompts when Connectivity is already showing inline.
        // qmllint disable unqualified
        suppressedByInlineSurface: spotlight.visible && spotlight.connectivityMode
        // qmllint enable unqualified
    }

    Variants {
        model: BarPreferenceState.loaded && !BarPreferenceState.styleSpec.hasTopScrim
               ? Quickshell.screens
               : []

        delegate: Bar {
            required property var modelData
            screen: modelData
            // qmllint disable unqualified
            launcherController: spotlight
            // qmllint enable unqualified
        }
    }

    Variants {
        model: BarPreferenceState.loaded && BarPreferenceState.styleSpec.hasTopScrim
               ? Quickshell.screens
               : []

        delegate: Bar {
            required property var modelData
            screen: modelData
            // qmllint disable unqualified
            launcherController: spotlight
            // qmllint enable unqualified
        }
    }

    Variants {
        model: Quickshell.screens

        delegate: Osd {
            required property var modelData
            screen: modelData
        }
    }

    Variants {
        model: Quickshell.screens

        delegate: NotificationToasts {
            required property var modelData
            screen: modelData
        }
    }
}

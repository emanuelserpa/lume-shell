pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Wayland
import qs
import qs.components
import qs.services

// Global single-instance authentication overlay: ensures BlueZ pairing prompts
// remain reachable even when Spotlight Connectivity is closed, without ever
// duplicating prompts across monitors. Locked sessions are already cancelled
// and redacted by the backend worker.
PanelWindow {
    id: root

    property bool suppressedByInlineSurface: false

    readonly property bool shouldShow: BluetoothState.activePrompt !== null
        && !root.suppressedByInlineSurface

    Theme { id: palette }

    visible: root.shouldShow
    anchors {
        top: true
        right: true
    }
    margins {
        top: 56
        right: 16
    }
    implicitWidth: 380
    implicitHeight: card.implicitHeight
    color: "transparent"
    surfaceFormat.opaque: false
    exclusionMode: ExclusionMode.Ignore
    exclusiveZone: 0
    focusable: true
    WlrLayershell.keyboardFocus: WlrKeyboardFocus.OnDemand
    aboveWindows: true

    PopupCard {
        id: card
        theme: palette
        cardColor: palette.background
        opened: root.visible
        width: parent.width
        implicitHeight: promptContent.implicitHeight + 16
        cardClip: true

        BluetoothPairingPrompt {
            id: promptContent
            anchors.fill: parent
            anchors.margins: 8
            themeColors: palette
        }
    }
}

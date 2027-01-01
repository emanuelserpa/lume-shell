pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import Quickshell
import Quickshell.Wayland

// Layer-shell host for bar popups so compositors that blur wlr-layer-shell
// surfaces (Hyprland, SwayFX) apply real blur behind translucent PopupCards,
// while leaving xdg_popup quirks behind.
// qmllint disable uncreatable-type
PanelWindow {
    // The compositor plugin provides the concrete PanelWindow implementation.
    // qmllint enable uncreatable-type
    id: root

    required property var theme
    required property Item target

    property real popupWidth: 340
    property real popupHeight: 200
    property real topGap: root.theme ? root.theme.popupInsets.small : 6
    property real edgeMargin: root.theme
        ? (root.theme.barPanelInset + root.theme.spacingTokens.sm)
        : 9
    // "center", "left", or "right" relative to target item.
    property string align: "center"
    property bool grabFocus: true
    property bool backdropEnabled: root.grabFocus
    property bool dismissOnBackdropClick: true
    property bool blockContainerClicks: true

    property real anchorX: 0
    property real anchorY: 0

    signal dismissRequested()

    default property alias contentData: popupContainer.data

    function updatePosition() {
        const winWidth = root.width > 0 ? root.width : (root.screen ? root.screen.width : 1920)
        const winHeight = root.height > 0 ? root.height : (root.screen ? root.screen.height : 1080)
        const barHeight = root.theme ? root.theme.barHeight : 37
        const barInset = root.theme ? root.theme.barPanelInset : 3
        let rawX = winWidth - root.popupWidth - root.edgeMargin
        let targetBottom = barHeight - barInset

        if (root.target) {
            const p = root.target.mapToItem(null, 0, 0)
            const tWidth = root.target.width
            const tHeight = root.target.height
            if (root.align === "right")
                rawX = p.x + tWidth - root.popupWidth
            else if (root.align === "left")
                rawX = p.x
            else
                rawX = p.x + (tWidth - root.popupWidth) / 2
            targetBottom = Math.max(barHeight - barInset, p.y + tHeight)
        }

        const maxX = Math.max(root.edgeMargin, winWidth - root.popupWidth - root.edgeMargin)
        const maxY = Math.max(root.edgeMargin, winHeight - root.popupHeight - root.edgeMargin)
        root.anchorX = Math.round(Math.max(root.edgeMargin, Math.min(maxX, rawX)))
        root.anchorY = Math.round(Math.max(root.edgeMargin, Math.min(maxY, targetBottom + root.topGap)))
    }

    screen: {
        const win = root.target ? root.target.Window.window : null
        const targetScreen = win ? win.screen : null
        if (!targetScreen)
            return null
        const name = String(targetScreen.name ?? "")
        if (name.length === 0)
            return null
        for (let i = 0; i < Quickshell.screens.length; i++) {
            if (Quickshell.screens[i].name === name)
                return Quickshell.screens[i]
        }
        return null
    }

    anchors {
        top: true
        bottom: true
        left: true
        right: true
    }

    color: "transparent"
    surfaceFormat.opaque: false
    exclusionMode: ExclusionMode.Ignore
    exclusiveZone: 0
    focusable: root.grabFocus
    aboveWindows: true
    mask: root.backdropEnabled ? null : cardMaskRegion
    WlrLayershell.namespace: "quickshell"
    WlrLayershell.keyboardFocus: root.grabFocus
        ? WlrKeyboardFocus.OnDemand
        : WlrKeyboardFocus.None
    visible: false

    onVisibleChanged: {
        if (visible) {
            root.updatePosition()
            Qt.callLater(root.updatePosition)
        }
    }
    onWidthChanged: if (visible) root.updatePosition()
    onHeightChanged: if (visible) root.updatePosition()
    onPopupWidthChanged: if (visible) root.updatePosition()
    onPopupHeightChanged: if (visible) root.updatePosition()
    onTargetChanged: if (visible) root.updatePosition()

    // Full-screen transparent backdrop catches outside clicks without adding
    // alpha (ignored by Hyprland ignore_alpha and SwayFX blur_ignore_transparent).
    MouseArea {
        anchors.fill: parent
        visible: root.backdropEnabled
        acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
        onPressed: {
            root.dismissRequested()
            if (root.dismissOnBackdropClick)
                root.visible = false
        }
    }

    Item {
        id: popupContainer
        x: root.anchorX
        y: root.anchorY
        width: root.popupWidth
        height: root.popupHeight

        // Absorb clicks on empty areas inside the popup card so they do not
        // fall through to the dismiss backdrop.
        MouseArea {
            anchors.fill: parent
            z: -1
            visible: root.blockContainerClicks
            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
        }
    }

    Region {
        id: cardMaskRegion
        item: popupContainer
    }
}

import QtQuick
import Quickshell
import qs.components
import qs.services

Item {
    id: root

    required property var theme
    property bool plain: false
    property var launcherController: null

    visible: BluetoothState.available || !BluetoothState.initialized
    implicitWidth: visible ? (root.theme ? root.theme.barIndicatorSize : pill.implicitWidth) : 0
    implicitHeight: root.theme ? root.theme.pillHeight : 25

    property Item popupTarget: null
    property Item popupActivationTarget: null
    readonly property bool popupVisible: popup.visible

    function refresh() {
        BluetoothState.refresh()
    }

    function openPopup(targetItem) {
        root.popupActivationTarget = targetItem ?? null
        popup.visible = true
    }

    function togglePopup(targetItem) {
        if (popup.visible)
            popup.visible = false
        else
            root.openPopup(targetItem)
    }

    Pill {
        id: pill
        anchors.fill: parent
        theme: root.theme
        plain: root.plain
        text: ""
        tablerIcon: BluetoothState.powered ? "bluetooth" : "bluetooth-off"
        iconSize: root.theme.barIconSize
        fontPixelSize: root.theme.iconTokens.lg
        textColor: BluetoothState.powered
                   ? (BluetoothState.connectedCount > 0
                      ? root.theme.networkAccent
                      : root.theme.surfaceForeground)
                   : root.theme.surfaceVariantForeground
        highlighted: popup.visible
        tooltipText: BluetoothState.tooltip

        BluetoothPopup {
            id: popup
            theme: root.theme
            target: root.popupActivationTarget
                    ? root.popupActivationTarget
                    : (root.popupTarget ? root.popupTarget : pill)

            onOpenedChanged: function(opened) {
                if (opened)
                    BluetoothState.refresh()
                else
                    root.popupActivationTarget = null
            }

            onManageRequested: {
                popup.visible = false
                if (root.launcherController && typeof root.launcherController.openWithPrefix === "function")
                    root.launcherController.openWithPrefix(":conectividade ")
                else
                    Quickshell.execDetached(["quickshell", "ipc", "--path", Quickshell.shellDir, "call", "spotlight", "bluetooth"])
            }
        }

        mouseArea.onClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton) {
                popup.visible = !popup.visible
            } else if (mouse.button === Qt.MiddleButton || mouse.button === Qt.RightButton) {
                if (!BluetoothState.available)
                    return
                BluetoothState.setPowered(!BluetoothState.powered)
            }
        }
    }
}

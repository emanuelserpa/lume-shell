pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Window
import "../../../components"
import "BluetoothLogic.js" as Logic

Window {
    id: root

    required property var controller
    required property var theme

    property bool settingsOpen: false

    readonly property var snapshot: root.controller ? root.controller.snapshot : ({})
    readonly property var adapters: snapshot.adapters || []
    readonly property var activeAdapter: Logic.activeAdapter(snapshot)
    readonly property string activeAdapterPath: activeAdapter ? String(activeAdapter.path || "") : ""
    readonly property bool bluezAvailable: Boolean(snapshot.bluez_available)
    readonly property bool powered: Boolean(activeAdapter && activeAdapter.powered)
    readonly property bool scanActive: Boolean(snapshot.scan_active)
    readonly property var grouped: Logic.filterAdapterDevices(snapshot, "")
    readonly property var powerPending: Logic.pendingOpForTarget(snapshot, activeAdapterPath)
    readonly property bool powerBusy: Boolean(powerPending && powerPending.kind === "power")
    readonly property string errorBannerText: Logic.localizedError(
        root.controller ? root.controller.lastErrorCode : ""
    )

    width: 460
    height: 620
    minimumWidth: 380
    minimumHeight: 460
    visible: true
    title: qsTr("Lume Bluetooth")
    color: root.theme.backgroundOpaque

    onClosing: function() {
        if (root.controller)
            root.controller.stopDiscovery()
    }

    Rectangle {
        anchors.fill: parent
        color: root.theme.backgroundOpaque

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: root.theme.popupInsets.panel
            spacing: root.theme.spacingTokens.lg

            AdapterHeader {
                Layout.fillWidth: true
                theme: root.theme
                adapters: root.adapters
                activeAdapter: root.activeAdapter
                bluezAvailable: root.bluezAvailable
                powered: root.powered
                powerBusy: root.powerBusy
                scanActive: root.scanActive
                connectedCount: root.grouped.connected.length
                onAdapterSelected: function(path) {
                    if (root.controller)
                        root.controller.selectAdapter(path)
                }
                onPowerToggled: function(en) {
                    if (root.controller)
                        root.controller.setPowered(root.activeAdapterPath, en)
                }
                onSettingsClicked: root.settingsOpen = true
            }

            // Semantic non-color-only error banner
            Rectangle {
                visible: root.errorBannerText.length > 0
                Layout.fillWidth: true
                implicitHeight: errRow.implicitHeight + root.theme.popupInsets.compact * 2
                radius: root.theme.radiusSm
                color: root.theme.withAlpha(root.theme.red, 0.14)
                border.width: 1
                border.color: root.theme.withAlpha(root.theme.red, 0.45)

                RowLayout {
                    id: errRow
                    anchors.fill: parent
                    anchors.margins: root.theme.popupInsets.compact
                    spacing: root.theme.spacingTokens.sm

                    TablerIcon {
                        Layout.preferredWidth: root.theme.iconTokens.mdPlus
                        Layout.preferredHeight: root.theme.iconTokens.mdPlus
                        iconName: "bluetooth-off"
                        iconColor: root.theme.red
                    }

                    Text {
                        Layout.fillWidth: true
                        text: root.errorBannerText
                        textFormat: Text.PlainText
                        wrapMode: Text.WordWrap
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                    }

                    CloseButton {
                        theme: root.theme
                        buttonSize: 20
                        accessibleLabel: qsTr("Dismiss error")
                        onClicked: {
                            if (root.controller)
                                root.controller.dismissError()
                        }
                    }
                }
            }

            DeviceSectionList {
                Layout.fillWidth: true
                Layout.fillHeight: true
                theme: root.theme
                snapshot: root.snapshot
                powered: root.powered
                scanActive: root.scanActive
                onConnectRequested: function(dp) { if (root.controller) root.controller.connectDevice(dp) }
                onDisconnectRequested: function(dp) { if (root.controller) root.controller.disconnectDevice(dp) }
                onPairRequested: function(dp) { if (root.controller) root.controller.pairDevice(dp) }
                onCancelPairRequested: function(dp) { if (root.controller) root.controller.cancelPairing(dp) }
                onTrustToggled: function(dp, tr) { if (root.controller) root.controller.setTrusted(dp, tr) }
                onRenameRequested: function(dp, al) { if (root.controller) root.controller.renameDevice(dp, al) }
                onRemoveRequested: function(dp) { if (root.controller) root.controller.removeDevice(dp) }
            }

            // Bottom scan / stop-scan button matching Lume Bluetooth concept
            Rectangle {
                visible: root.bluezAvailable && Boolean(root.activeAdapter)
                Layout.fillWidth: true
                implicitHeight: 40
                radius: root.theme.radiusMd
                opacity: root.powered ? 1.0 : 0.45
                color: scanBtnHover.hovered && root.powered
                    ? root.theme.surfaceElevated
                    : root.theme.surface
                border.width: activeFocus ? 2 : 1
                border.color: activeFocus
                    ? root.theme.accent
                    : (root.scanActive ? root.theme.networkAccent : root.theme.borderSubtle)
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: root.scanActive ? qsTr("Stop searching") : qsTr("Search for devices")
                Keys.onReturnPressed: {
                    if (!root.powered || !root.controller) return
                    if (root.scanActive) root.controller.stopDiscovery()
                    else root.controller.startDiscovery(root.activeAdapterPath)
                }
                Keys.onSpacePressed: {
                    if (!root.powered || !root.controller) return
                    if (root.scanActive) root.controller.stopDiscovery()
                    else root.controller.startDiscovery(root.activeAdapterPath)
                }

                Row {
                    anchors.centerIn: parent
                    spacing: root.theme.spacingTokens.sm

                    TablerIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        width: root.theme.iconTokens.lg
                        height: root.theme.iconTokens.lg
                        iconName: root.scanActive ? "bar-refresh" : "bar-search"
                        iconColor: root.theme.networkAccent

                        RotationAnimation on rotation {
                            from: 0
                            to: 360
                            duration: 1200
                            loops: Animation.Infinite
                            running: root.theme.qmlAnimationsEnabled && root.scanActive
                        }
                    }

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.scanActive ? qsTr("Stop searching") : qsTr("Search for devices")
                        color: root.theme.networkAccent
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.bodyEmphasis
                        font.weight: Font.DemiBold
                    }
                }

                HoverHandler {
                    id: scanBtnHover
                    cursorShape: root.powered ? Qt.PointingHandCursor : Qt.ArrowCursor
                }
                TapHandler {
                    enabled: root.powered
                    onTapped: {
                        if (!root.controller) return
                        if (root.scanActive) root.controller.stopDiscovery()
                        else root.controller.startDiscovery(root.activeAdapterPath)
                    }
                }
            }
        }

        PairingDialog {
            anchors.fill: parent
            theme: root.theme
            prompt: root.snapshot.active_prompt ?? null
            onReplySubmitted: function(reqId, action, val) {
                if (root.controller)
                    root.controller.replyAgent(reqId, action, val)
            }
        }

        SettingsDialog {
            anchors.fill: parent
            theme: root.theme
            activeAdapter: root.activeAdapter
            powered: root.powered
            opened: root.settingsOpen
            onClosed: root.settingsOpen = false
            onDiscoverableToggled: function(en) {
                if (root.controller)
                    root.controller.setDiscoverable(root.activeAdapterPath, en)
            }
        }
    }
}

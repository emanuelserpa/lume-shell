pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services
import "../../../services/BluetoothModel.js" as BluetoothModel

Rectangle {
    id: root

    required property var themeColors
    property var device: null
    property bool busy: false
    property string primaryLabel: ""

    property string renamingPath: ""
    property string renameText: ""
    property string pendingForgetPath: ""

    signal primaryRequested()
    signal searchFocusRequested()

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cCardHover: root.themeColors.adaptiveCardHoverSurface
    readonly property color cBorder: root.themeColors.adaptiveCardBorder

    readonly property string devPath: String(root.device?.path ?? "")
    readonly property var devOp: BluetoothState.pendingOpFor(root.devPath)
    readonly property var devBat: BluetoothModel.batteryInfo(root.device)
    readonly property bool isRenaming: root.renamingPath === root.devPath && root.devPath.length > 0
    readonly property bool isConfirmingForget: root.pendingForgetPath === root.devPath && root.devPath.length > 0
    readonly property bool canInteract: BluetoothState.backendReady && !root.busy

    radius: root.themeColors.radiusMd
    color: root.themeColors.adaptiveCardSurface
    border.width: 1
    border.color: root.cBorder

    onDevPathChanged: {
        root.renamingPath = ""
        root.pendingForgetPath = ""
    }

    function batteryColor(status) {
        if (status === "low")
            return root.themeColors.red
        if (status === "medium")
            return root.themeColors.yellow
        return root.themeColors.green
    }

    function submitRename() {
        const trimmed = root.renameText.trim()
        if (root.renamingPath.length > 0 && trimmed.length > 0)
            BluetoothState.rename(root.renamingPath, trimmed)
        root.renamingPath = ""
        root.searchFocusRequested()
    }

    EmptyState {
        visible: root.device === null
        anchors.centerIn: parent
        width: parent.width - 24
        theme: root.themeColors
        tablerIcon: "bluetooth"
        title: I18n.t("btpane.select_title")
        subtitle: I18n.t("btpane.select_subtitle")
    }

    ColumnLayout {
        visible: root.device !== null
        anchors.fill: parent
        anchors.margins: 14
        spacing: root.themeColors.spacingTokens.md

        RowLayout {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.sm

            Rectangle {
                width: 40
                height: 40
                radius: root.themeColors.radiusSm
                color: root.device?.connected
                    ? root.themeColors.withAlpha(root.cAccent, 0.20)
                    : root.cCardHover

                TablerIcon {
                    anchors.centerIn: parent
                    width: 22
                    height: 22
                    iconName: BluetoothModel.iconFor(root.device?.category, root.device?.icon, root.device?.name)
                    iconColor: root.device?.connected ? root.cAccent : root.cForeground
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Text {
                    text: BluetoothModel.displayName(root.device)
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.subtitle
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                Text {
                    text: String(root.device?.address ?? "")
                    color: root.cSecondary
                    font.family: root.themeColors.monoFontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }
            }
        }

        Flow {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.xs

            Rectangle {
                height: 22
                implicitWidth: catText.implicitWidth + 14
                radius: root.themeColors.radiusSm
                color: root.cCardHover

                Text {
                    id: catText
                    anchors.centerIn: parent
                    text: BluetoothModel.categoryLabel(root.device?.category)
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }
            }

            Rectangle {
                visible: root.devBat !== null
                height: 22
                implicitWidth: batText.implicitWidth + 14
                radius: root.themeColors.radiusSm
                color: root.themeColors.withAlpha(root.devBat ? root.batteryColor(root.devBat.status) : root.themeColors.green, 0.18)

                Text {
                    id: batText
                    anchors.centerIn: parent
                    text: root.devBat ? root.devBat.label : ""
                    color: root.devBat ? root.batteryColor(root.devBat.status) : root.themeColors.green
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.Medium
                }
            }

            Rectangle {
                visible: root.device?.rssi !== null && root.device?.rssi !== undefined
                height: 22
                implicitWidth: rssiText.implicitWidth + 14
                radius: root.themeColors.radiusSm
                color: root.cCardHover

                Text {
                    id: rssiText
                    anchors.centerIn: parent
                    text: I18n.t("btpane.signal_dbm", { rssi: String(root.device?.rssi ?? "") })
                    color: root.cSecondary
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }
            }

            Rectangle {
                visible: Boolean(root.device?.has_audio)
                height: 22
                implicitWidth: audioText.implicitWidth + 14
                radius: root.themeColors.radiusSm
                color: root.cCardHover

                Text {
                    id: audioText
                    anchors.centerIn: parent
                    text: I18n.t("recording.audio")
                    color: root.cSecondary
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }
            }
        }

        Rectangle {
            Layout.fillWidth: true
            height: 34
            radius: root.themeColors.radiusSm
            opacity: root.canInteract && (!root.devOp || Boolean(root.device?.pairing)) ? 1.0 : 0.6
            color: (root.device?.connected || root.device?.pairing)
                ? root.themeColors.withAlpha(root.themeColors.red, 0.18)
                : root.themeColors.withAlpha(root.cAccent, 0.20)
            border.width: 1
            border.color: (root.device?.connected || root.device?.pairing) ? root.themeColors.red : root.cAccent

            Text {
                anchors.centerIn: parent
                text: root.devOp
                    ? BluetoothModel.opStatusLabel(root.devOp.kind)
                    : root.primaryLabel
                color: (root.device?.connected || root.device?.pairing) ? root.themeColors.red : root.cAccent
                font.family: root.themeColors.fontFamily
                font.pixelSize: root.themeColors.typeTokens.body
                font.weight: Font.DemiBold
            }

            TapHandler {
                enabled: root.canInteract && (Boolean(root.device?.pairing) || root.devOp === null)
                onTapped: root.primaryRequested()
            }
        }

        SettingToggleRow {
            visible: Boolean(root.device?.paired || root.device?.connected || root.device?.trusted)
            Layout.fillWidth: true
            theme: root.themeColors
            title: I18n.t("btpane.trusted")
            description: "Permite conexões automáticas iniciadas pelo dispositivo"
            checked: Boolean(root.device?.trusted)
            enabled: root.canInteract && root.devOp === null
            onToggleRequested: function(enabled) {
                BluetoothState.setTrusted(root.devPath, enabled)
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.xs

            Rectangle {
                visible: !root.isRenaming
                Layout.fillWidth: true
                height: 30
                radius: root.themeColors.radiusSm
                color: renameHover.hovered ? root.cCardHover : "transparent"
                border.width: 1
                border.color: root.cBorder

                Text {
                    anchors.centerIn: parent
                    text: I18n.t("btpane.rename")
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }

                HoverHandler { id: renameHover }
                TapHandler {
                    enabled: root.canInteract
                    onTapped: {
                        root.pendingForgetPath = ""
                        root.renamingPath = root.devPath
                        root.renameText = BluetoothModel.displayName(root.device)
                    }
                }
            }

            RowLayout {
                visible: root.isRenaming
                Layout.fillWidth: true
                spacing: root.themeColors.spacingTokens.xs

                Rectangle {
                    Layout.fillWidth: true
                    height: 30
                    radius: root.themeColors.radiusSm
                    color: root.cCardHover
                    border.width: 1
                    border.color: root.cAccent

                    TextInput {
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        verticalAlignment: TextInput.AlignVCenter
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        text: root.renameText
                        onTextChanged: root.renameText = text
                        onAccepted: root.submitRename()
                        Keys.onEscapePressed: {
                            root.renamingPath = ""
                            root.searchFocusRequested()
                        }
                    }
                }

                Rectangle {
                    height: 30
                    implicitWidth: saveRenameLabel.implicitWidth + 16
                    radius: root.themeColors.radiusSm
                    opacity: root.renameText.trim().length > 0 ? 1.0 : 0.45
                    color: root.themeColors.withAlpha(root.cAccent, 0.22)
                    border.width: 1
                    border.color: root.cAccent

                    Text {
                        id: saveRenameLabel
                        anchors.centerIn: parent
                        text: I18n.t("common.save")
                        color: root.cAccent
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    TapHandler {
                        enabled: root.canInteract && root.renameText.trim().length > 0
                        onTapped: root.submitRename()
                    }
                }
            }
        }

        Item { Layout.fillHeight: true }

        ColumnLayout {
            visible: Boolean(root.device?.paired || root.device?.trusted || root.device?.connected)
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.xs

            Rectangle {
                visible: !root.isConfirmingForget
                Layout.fillWidth: true
                height: 30
                radius: root.themeColors.radiusSm
                color: forgetHover.hovered ? root.themeColors.withAlpha(root.themeColors.red, 0.16) : "transparent"
                border.width: 1
                border.color: root.themeColors.withAlpha(root.themeColors.red, 0.40)

                Text {
                    anchors.centerIn: parent
                    text: I18n.t("btpane.forget")
                    color: root.themeColors.red
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }

                HoverHandler { id: forgetHover }
                TapHandler {
                    enabled: root.canInteract
                    onTapped: root.pendingForgetPath = root.devPath
                }
            }

            RowLayout {
                visible: root.isConfirmingForget
                Layout.fillWidth: true
                spacing: root.themeColors.spacingTokens.xs

                Rectangle {
                    Layout.fillWidth: true
                    height: 30
                    radius: root.themeColors.radiusSm
                    color: root.themeColors.withAlpha(root.themeColors.red, 0.24)
                    border.width: 1
                    border.color: root.themeColors.red

                    Text {
                        anchors.centerIn: parent
                        text: I18n.t("common.confirm_remove")
                        color: root.themeColors.red
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    TapHandler {
                        enabled: root.canInteract
                        onTapped: {
                            BluetoothState.remove(root.devPath)
                            root.pendingForgetPath = ""
                        }
                    }
                }

                Rectangle {
                    height: 30
                    implicitWidth: cancelForgetLabel.implicitWidth + 16
                    radius: root.themeColors.radiusSm
                    color: root.cCardHover
                    border.width: 1
                    border.color: root.cBorder

                    Text {
                        id: cancelForgetLabel
                        anchors.centerIn: parent
                        text: I18n.t("common.cancel")
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                    }

                    TapHandler { onTapped: root.pendingForgetPath = "" }
                }
            }
        }
    }
}

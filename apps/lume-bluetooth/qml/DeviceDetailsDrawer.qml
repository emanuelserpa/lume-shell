pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../../../components"
import "BluetoothLogic.js" as Logic

Rectangle {
    id: root

    required property var theme
    required property var device
    required property bool pending
    required property bool powered

    property bool editingAlias: false
    property bool confirmForget: false
    property bool showTechnical: false

    signal connectRequested(string devicePath)
    signal disconnectRequested(string devicePath)
    signal pairRequested(string devicePath)
    signal cancelPairRequested(string devicePath)
    signal trustToggled(string devicePath, bool trusted)
    signal renameRequested(string devicePath, string newAlias)
    signal removeRequested(string devicePath)

    onDeviceChanged: {
        confirmForget = false
        editingAlias = false
    }

    Layout.fillWidth: true
    implicitHeight: innerCol.implicitHeight + root.theme.popupInsets.large * 2
    radius: root.theme.radiusMd
    color: root.theme.surfaceElevated
    border.width: 1
    border.color: root.theme.border

    ColumnLayout {
        id: innerCol
        anchors.fill: parent
        anchors.margins: root.theme.popupInsets.large
        spacing: root.theme.spacingTokens.smPlus

        // Primary device actions
        RowLayout {
            Layout.fillWidth: true
            spacing: root.theme.spacingTokens.sm

            Button {
                visible: Boolean(root.device.paired) && !Boolean(root.device.connected)
                enabled: root.powered && !root.pending
                text: qsTr("Connect")
                onClicked: root.connectRequested(String(root.device.path))
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: parent.hovered ? root.theme.withAlpha(root.theme.accent, 0.28) : root.theme.withAlpha(root.theme.accent, 0.16)
                    border.width: parent.activeFocus ? 2 : 1
                    border.color: root.theme.accent
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.accent
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: Font.DemiBold
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }

            Button {
                visible: Boolean(root.device.connected)
                enabled: root.powered && !root.pending
                text: qsTr("Disconnect")
                onClicked: root.disconnectRequested(String(root.device.path))
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: parent.hovered ? root.theme.withAlpha(root.theme.red, 0.24) : root.theme.withAlpha(root.theme.red, 0.12)
                    border.width: parent.activeFocus ? 2 : 1
                    border.color: parent.activeFocus ? root.theme.red : root.theme.withAlpha(root.theme.red, 0.40)
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.red
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: Font.DemiBold
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }

            Button {
                visible: !Boolean(root.device.paired) && !Boolean(root.device.pairing)
                enabled: root.powered && !root.pending
                text: qsTr("Pair")
                onClicked: root.pairRequested(String(root.device.path))
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: parent.hovered ? root.theme.withAlpha(root.theme.accent, 0.28) : root.theme.withAlpha(root.theme.accent, 0.16)
                    border.width: parent.activeFocus ? 2 : 1
                    border.color: root.theme.accent
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.accent
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: Font.DemiBold
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }

            Button {
                visible: Boolean(root.device.pairing)
                text: qsTr("Cancel pairing")
                onClicked: root.cancelPairRequested(String(root.device.path))
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: root.theme.withAlpha(root.theme.red, 0.15)
                    border.width: 1
                    border.color: root.theme.red
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.red
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }

            Button {
                visible: Boolean(root.device.paired) && !root.editingAlias
                enabled: root.powered && !root.pending
                text: qsTr("Rename")
                onClicked: {
                    aliasInput.text = Logic.deviceDisplayName(root.device)
                    root.editingAlias = true
                    aliasInput.forceActiveFocus()
                }
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: parent.hovered ? root.theme.surfaceSelected : root.theme.surface
                    border.width: parent.activeFocus ? 2 : 1
                    border.color: parent.activeFocus ? root.theme.accent : root.theme.borderSubtle
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.foreground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }

            Item { Layout.fillWidth: true }

            Button {
                visible: (Boolean(root.device.paired) || Boolean(root.device.trusted)) && !root.confirmForget
                enabled: root.powered && !root.pending
                text: qsTr("Forget")
                onClicked: root.confirmForget = true
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: parent.hovered ? root.theme.withAlpha(root.theme.red, 0.20) : "transparent"
                    border.width: parent.activeFocus ? 2 : 1
                    border.color: parent.activeFocus ? root.theme.red : root.theme.withAlpha(root.theme.red, 0.35)
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.red
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }
        }

        // Inline rename form
        RowLayout {
            visible: root.editingAlias
            Layout.fillWidth: true
            spacing: root.theme.spacingTokens.sm

            TextField {
                id: aliasInput
                Layout.fillWidth: true
                maximumLength: 128
                color: root.theme.foreground
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.body
                placeholderText: qsTr("Device name")
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: root.theme.surface
                    border.width: 1
                    border.color: aliasInput.activeFocus ? root.theme.accent : root.theme.border
                }
                Keys.onReturnPressed: {
                    root.renameRequested(String(root.device.path), aliasInput.text)
                    root.editingAlias = false
                }
                Keys.onEscapePressed: root.editingAlias = false
            }

            Button {
                text: qsTr("Save")
                onClicked: {
                    root.renameRequested(String(root.device.path), aliasInput.text)
                    root.editingAlias = false
                }
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: root.theme.accent
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.primaryForeground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: Font.DemiBold
                }
            }

            Button {
                text: qsTr("Cancel")
                onClicked: root.editingAlias = false
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: root.theme.surface
                    border.width: 1
                    border.color: root.theme.border
                }
                contentItem: Text {
                    text: parent.text
                    color: root.theme.offWhite
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                }
            }
        }

        // Explicit confirmation before forgetting paired device
        Rectangle {
            visible: root.confirmForget
            Layout.fillWidth: true
            implicitHeight: confirmRow.implicitHeight + root.theme.popupInsets.compact * 2
            radius: root.theme.radiusSm
            color: root.theme.withAlpha(root.theme.red, 0.10)
            border.width: 1
            border.color: root.theme.withAlpha(root.theme.red, 0.40)

            RowLayout {
                id: confirmRow
                anchors.fill: parent
                anchors.margins: root.theme.popupInsets.compact
                spacing: root.theme.spacingTokens.sm

                Text {
                    Layout.fillWidth: true
                    text: qsTr("Forget \"%1\"? You will need to pair again.").arg(Logic.deviceDisplayName(root.device))
                    textFormat: Text.PlainText
                    wrapMode: Text.WordWrap
                    color: root.theme.foreground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                }

                Button {
                    text: qsTr("Cancel")
                    onClicked: root.confirmForget = false
                    background: Rectangle {
                        radius: root.theme.radiusSm
                        color: root.theme.surface
                    }
                    contentItem: Text {
                        text: parent.text
                        color: root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                    }
                }

                Button {
                    text: qsTr("Confirm")
                    onClicked: {
                        root.confirmForget = false
                        root.removeRequested(String(root.device.path))
                    }
                    background: Rectangle {
                        radius: root.theme.radiusSm
                        color: root.theme.red
                    }
                    contentItem: Text {
                        text: parent.text
                        color: root.theme.errorForeground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                    }
                }
            }
        }

        // Trust switch row (explicit consent only)
        RowLayout {
            visible: Boolean(root.device.paired)
            Layout.fillWidth: true
            spacing: root.theme.spacingTokens.sm

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 1

                Text {
                    text: qsTr("Trusted device")
                    color: root.theme.foreground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: Font.DemiBold
                }

                Text {
                    Layout.fillWidth: true
                    text: qsTr("Allow automatic incoming service connections")
                    wrapMode: Text.WordWrap
                    color: root.theme.textMuted
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.caption
                }
            }

            MaterialSwitch {
                id: trustSwitch
                theme: root.theme
                checked: Boolean(root.device.trusted)
                enabled: root.powered && !root.pending
                accessibleLabel: qsTr("Trusted device")
                onClicked: root.trustToggled(String(root.device.path), trustSwitch.checked)
            }
        }

        // Progressive disclosure for technical Bluetooth metadata
        RowLayout {
            Layout.fillWidth: true
            spacing: root.theme.spacingTokens.xs

            TablerIcon {
                Layout.preferredWidth: root.theme.iconTokens.smPlus
                Layout.preferredHeight: root.theme.iconTokens.smPlus
                iconName: root.showTechnical ? "dashboard-arrow-down" : "dashboard-chevron-right"
                iconColor: root.theme.textMuted
            }

            Text {
                text: qsTr("Technical details")
                color: root.theme.textMuted
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.caption
                font.weight: Font.DemiBold
            }

            Item { Layout.fillWidth: true }

            TapHandler {
                onTapped: root.showTechnical = !root.showTechnical
            }
        }

        ColumnLayout {
            visible: root.showTechnical
            Layout.fillWidth: true
            spacing: 2

            Text {
                Layout.fillWidth: true
                text: qsTr("Address: %1").arg(String(root.device.address || ""))
                textFormat: Text.PlainText
                color: root.theme.offWhite
                font.family: root.theme.monoFontFamily
                font.pixelSize: root.theme.typeTokens.caption
                elide: Text.ElideRight
            }

            Text {
                Layout.fillWidth: true
                text: qsTr("Adapter: %1").arg(String(root.device.adapter_path || ""))
                textFormat: Text.PlainText
                color: root.theme.textMuted
                font.family: root.theme.monoFontFamily
                font.pixelSize: root.theme.typeTokens.caption
                elide: Text.ElideRight
            }

            Text {
                visible: root.device.rssi !== null && root.device.rssi !== undefined
                Layout.fillWidth: true
                text: qsTr("Signal: %1 dBm").arg(Number(root.device.rssi || 0))
                textFormat: Text.PlainText
                color: root.theme.textMuted
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.caption
            }

            Text {
                visible: Boolean(root.device.has_audio)
                Layout.fillWidth: true
                text: qsTr("Capabilities: Audio profile supported")
                textFormat: Text.PlainText
                color: root.theme.mediaAccent
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.caption
            }
        }
    }
}

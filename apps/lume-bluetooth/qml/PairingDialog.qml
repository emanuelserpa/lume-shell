pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../../../components"
import "BluetoothLogic.js" as Logic

Item {
    id: root

    required property var theme
    required property var prompt

    signal replySubmitted(var requestId, string action, var value)

    visible: Boolean(root.prompt)

    readonly property var auth: root.prompt ? root.prompt.auth : ({})
    readonly property string authKind: String(auth.kind || "")
    readonly property bool isDisplayOnly: authKind === "display_pin_code" || authKind === "display_passkey"

    onPromptChanged: {
        if (root.prompt) {
            pinInput.text = ""
            if (authKind === "request_pin_code" || authKind === "request_passkey") {
                pinInput.forceActiveFocus()
            } else {
                acceptBtn.forceActiveFocus()
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        color: root.theme.withAlpha(root.theme.backgroundOpaque, 0.72)

        TapHandler { }
    }

    Rectangle {
        anchors.centerIn: parent
        width: Math.min(parent.width - 32, 380)
        implicitHeight: col.implicitHeight + root.theme.popupInsets.panel * 2
        radius: root.theme.radiusLg
        color: root.theme.surface
        border.width: 1
        border.color: root.theme.border

        Keys.onEscapePressed: {
            if (root.prompt)
                root.replySubmitted(root.prompt.request_id, "cancel", null)
        }

        ColumnLayout {
            id: col
            anchors.fill: parent
            anchors.margins: root.theme.popupInsets.panel
            spacing: root.theme.spacingTokens.md

            RowLayout {
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.sm

                TablerIcon {
                    Layout.preferredWidth: root.theme.iconTokens.hero
                    Layout.preferredHeight: root.theme.iconTokens.hero
                    iconName: "network-shield"
                    iconColor: root.theme.accent
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2

                    Text {
                        Layout.fillWidth: true
                        text: qsTr("Bluetooth Pairing Request")
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.title
                        font.weight: Font.Bold
                        Accessible.role: Accessible.Heading
                    }

                    Text {
                        Layout.fillWidth: true
                        text: root.prompt ? String(root.prompt.device_name || root.prompt.device_address || "") : ""
                        textFormat: Text.PlainText
                        color: root.theme.textMuted
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        elide: Text.ElideRight
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
                color: root.theme.offWhite
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.body
                text: {
                    switch (root.authKind) {
                    case "request_confirmation":
                        return qsTr("Confirm that this passkey is shown on the other device:")
                    case "display_passkey":
                    case "display_pin_code":
                        return qsTr("Enter this code on your device to finish pairing:")
                    case "request_pin_code":
                        return qsTr("Enter the PIN code for this device:")
                    case "request_passkey":
                        return qsTr("Enter the 6-digit passkey shown on this device:")
                    case "authorize_service":
                        return qsTr("Allow access to Bluetooth service %1?").arg(String(root.auth.uuid || ""))
                    default:
                        return qsTr("Allow pairing with this Bluetooth device?")
                    }
                }
            }

            // Large numeric display for RequestConfirmation / DisplayPasskey / DisplayPinCode
            Rectangle {
                visible: root.authKind === "request_confirmation"
                    || root.authKind === "display_passkey"
                    || root.authKind === "display_pin_code"
                Layout.fillWidth: true
                implicitHeight: 54
                radius: root.theme.radiusMd
                color: root.theme.surfaceElevated
                border.width: 1
                border.color: root.theme.borderSubtle

                Text {
                    anchors.centerIn: parent
                    text: root.authKind === "display_pin_code"
                        ? String(root.auth.pincode || "")
                        : Logic.formatPasskey6(root.auth.passkey)
                    textFormat: Text.PlainText
                    color: root.theme.accent
                    font.family: root.theme.monoFontFamily
                    font.pixelSize: root.theme.typeTokens.display
                    font.weight: Font.Bold
                    font.letterSpacing: 4
                }
            }

            // Text entry for RequestPinCode / RequestPasskey
            TextField {
                id: pinInput
                visible: root.authKind === "request_pin_code" || root.authKind === "request_passkey"
                Layout.fillWidth: true
                maximumLength: root.authKind === "request_passkey" ? 6 : 16
                inputMethodHints: root.authKind === "request_passkey" ? Qt.ImhDigitsOnly : Qt.ImhNone
                placeholderText: root.authKind === "request_passkey" ? "000000" : qsTr("PIN code")
                color: root.theme.foreground
                font.family: root.theme.monoFontFamily
                font.pixelSize: root.theme.typeTokens.title
                background: Rectangle {
                    radius: root.theme.radiusSm
                    color: root.theme.surfaceElevated
                    border.width: pinInput.activeFocus ? 1.5 : 1
                    border.color: pinInput.activeFocus ? root.theme.accent : root.theme.border
                }
                Keys.onReturnPressed: acceptBtn.clicked()
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.sm

                Item { Layout.fillWidth: true }

                Button {
                    text: root.isDisplayOnly ? qsTr("Cancel pairing") : qsTr("Reject")
                    onClicked: {
                        if (root.prompt)
                            root.replySubmitted(root.prompt.request_id, "reject", null)
                    }
                    background: Rectangle {
                        radius: root.theme.radiusSm
                        color: root.theme.surfaceElevated
                        border.width: parent.activeFocus ? 2 : 1
                        border.color: parent.activeFocus ? root.theme.red : root.theme.border
                    }
                    contentItem: Text {
                        text: parent.text
                        color: root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                    }
                }

                Button {
                    id: acceptBtn
                    visible: !root.isDisplayOnly
                    text: root.authKind === "request_confirmation" ? qsTr("Confirm") : qsTr("Accept")
                    onClicked: {
                        if (!root.prompt)
                            return
                        if (root.authKind === "request_pin_code") {
                            root.replySubmitted(root.prompt.request_id, "pin_code", pinInput.text)
                        } else if (root.authKind === "request_passkey") {
                            root.replySubmitted(root.prompt.request_id, "passkey", parseInt(pinInput.text || "0", 10))
                        } else {
                            root.replySubmitted(root.prompt.request_id, "accept", null)
                        }
                    }
                    background: Rectangle {
                        radius: root.theme.radiusSm
                        color: root.theme.accent
                        border.width: parent.activeFocus ? 2 : 0
                        border.color: root.theme.foreground
                    }
                    contentItem: Text {
                        text: parent.text
                        color: root.theme.primaryForeground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                        font.weight: Font.DemiBold
                    }
                }
            }
        }
    }
}

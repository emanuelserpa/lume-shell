pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services
import "../../../services/BluetoothModel.js" as BluetoothModel

Rectangle {
    id: root

    required property var themeColors
    property var prompt: BluetoothState.activePrompt
    property string inputText: ""
    property string localError: ""

    readonly property var auth: root.prompt?.auth ?? null
    readonly property string authKind: String(root.auth?.kind ?? "")
    readonly property int requestId: Number(root.prompt?.request_id ?? -1)
    readonly property bool needsInput: root.authKind === "request_pin_code" || root.authKind === "request_passkey"
    readonly property bool isDisplayOnly: root.authKind === "display_pin_code" || root.authKind === "display_passkey"
    readonly property bool isSubmitting: root.requestId >= 0 && BluetoothState.authSubmittingRequestId === root.requestId
    readonly property var validation: root.needsInput
        ? BluetoothModel.validateAuthInput(root.authKind, root.inputText)
        : ({ valid: true, error: "", value: undefined })
    readonly property bool canConfirm: !root.isDisplayOnly && !root.isSubmitting && root.validation.valid

    visible: root.prompt !== null
    implicitHeight: promptCol.implicitHeight + 20
    radius: root.themeColors.radiusMd
    color: root.themeColors.withAlpha(root.themeColors.accent ?? root.themeColors.primary, 0.12)
    border.width: 1
    border.color: root.themeColors.accent ?? root.themeColors.primary

    onRequestIdChanged: {
        // Clear previous entry only when a different authentication request arrives.
        root.inputText = ""
        root.localError = ""
    }

    function promptDescription() {
        const devName = String(root.prompt?.device_name || root.prompt?.device_address || "Dispositivo")
        switch (root.authKind) {
        case "request_confirmation":
            return "Confirme se o código abaixo aparece em " + devName + ":"
        case "request_pin_code":
            return "Digite o código PIN exigido por " + devName + ":"
        case "request_passkey":
            return "Digite a passkey numérica (000000–999999) de " + devName + ":"
        case "display_pin_code":
            return "Digite este PIN em " + devName + ":"
        case "display_passkey":
            return "Digite esta passkey em " + devName + ":"
        case "request_authorization":
            return "Autorizar o pareamento com " + devName + "?"
        case "authorize_service":
            return "Autorizar serviço " + String(root.auth?.uuid ?? "") + " em " + devName + "?"
        default:
            return "Confirmação solicitada por " + devName
        }
    }

    function submitConfirm() {
        if (!root.prompt || root.isDisplayOnly || root.isSubmitting)
            return
        if (root.needsInput) {
            const check = BluetoothModel.validateAuthInput(root.authKind, root.inputText)
            if (!check.valid) {
                root.localError = check.error
                return
            }
            root.localError = ""
            if (root.authKind === "request_pin_code")
                BluetoothState.replyAuth(root.requestId, "pin_code", root.inputText)
            else
                BluetoothState.replyAuth(root.requestId, "passkey", root.inputText)
            return
        }
        root.localError = ""
        BluetoothState.replyAuth(root.requestId, "accept")
    }

    function submitReject() {
        if (!root.prompt || root.isSubmitting)
            return
        root.localError = ""
        BluetoothState.replyAuth(root.requestId, "reject")
    }

    function submitCancel() {
        if (!root.prompt || root.isSubmitting)
            return
        root.localError = ""
        BluetoothState.replyAuth(root.requestId, "cancel")
    }

    ColumnLayout {
        id: promptCol
        anchors.fill: parent
        anchors.margins: 10
        spacing: root.themeColors.spacingTokens.sm

        Text {
            text: root.promptDescription()
            color: root.themeColors.surfaceForeground
            font.family: root.themeColors.fontFamily
            font.pixelSize: root.themeColors.typeTokens.body
            font.weight: Font.Medium
            wrapMode: Text.WordWrap
            Layout.fillWidth: true
        }

        Text {
            visible: root.authKind === "request_confirmation"
                || root.authKind === "display_passkey"
                || root.authKind === "display_pin_code"
            text: {
                if (!root.auth)
                    return ""
                if (root.authKind === "display_pin_code")
                    return String(root.auth.pincode ?? "")
                if (root.authKind === "display_passkey")
                    return BluetoothModel.formatPasskey(root.auth.passkey)
                        + (Number(root.auth.entered ?? 0) > 0 ? "  (" + root.auth.entered + " digitados)" : "")
                return BluetoothModel.formatPasskey(root.auth.passkey)
            }
            color: root.themeColors.accent ?? root.themeColors.primary
            font.family: root.themeColors.monoFontFamily
            font.pixelSize: 22
            font.weight: Font.Bold
            font.letterSpacing: 3
        }

        Rectangle {
            visible: root.needsInput
            Layout.fillWidth: true
            height: 32
            radius: root.themeColors.radiusSm
            color: root.themeColors.adaptiveCardSurface
            border.width: 1
            border.color: (root.localError.length > 0 || (root.inputText.length > 0 && !root.validation.valid))
                ? root.themeColors.red
                : (authInput.activeFocus ? (root.themeColors.accent ?? root.themeColors.primary) : root.themeColors.adaptiveCardBorder)

            TextInput {
                id: authInput
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                verticalAlignment: TextInput.AlignVCenter
                color: root.themeColors.surfaceForeground
                font.family: root.themeColors.monoFontFamily
                font.pixelSize: root.themeColors.typeTokens.body
                maximumLength: root.authKind === "request_passkey" ? 6 : 16
                echoMode: TextInput.Normal
                text: root.inputText
                enabled: !root.isSubmitting
                onTextChanged: {
                    root.inputText = text
                    if (root.localError.length > 0)
                        root.localError = ""
                }
                onAccepted: root.submitConfirm()
                Keys.onEscapePressed: root.submitCancel()
            }
        }

        Text {
            visible: root.needsInput
                && (root.localError.length > 0 || (root.inputText.length > 0 && !root.validation.valid))
            text: root.localError.length > 0 ? root.localError : root.validation.error
            color: root.themeColors.red
            font.family: root.themeColors.fontFamily
            font.pixelSize: root.themeColors.typeTokens.caption
            wrapMode: Text.WordWrap
            Layout.fillWidth: true
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.sm

            Rectangle {
                visible: !root.isDisplayOnly
                height: 28
                implicitWidth: acceptLabel.implicitWidth + 24
                radius: root.themeColors.radiusSm
                opacity: root.canConfirm ? 1.0 : 0.45
                color: root.themeColors.withAlpha(root.themeColors.green, 0.20)
                border.width: 1
                border.color: root.themeColors.green

                Text {
                    id: acceptLabel
                    anchors.centerIn: parent
                    text: root.isSubmitting ? I18n.t("btpane.sending") : I18n.t("common.confirm")
                    color: root.themeColors.green
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                }

                TapHandler {
                    enabled: root.canConfirm
                    onTapped: root.submitConfirm()
                }
            }

            Rectangle {
                visible: !root.isDisplayOnly
                height: 28
                implicitWidth: rejectLabel.implicitWidth + 24
                radius: root.themeColors.radiusSm
                opacity: root.isSubmitting ? 0.45 : 1.0
                color: root.themeColors.withAlpha(root.themeColors.red, 0.16)
                border.width: 1
                border.color: root.themeColors.red

                Text {
                    id: rejectLabel
                    anchors.centerIn: parent
                    text: I18n.t("common.reject")
                    color: root.themeColors.red
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                }

                TapHandler {
                    enabled: !root.isSubmitting
                    onTapped: root.submitReject()
                }
            }

            Rectangle {
                height: 28
                implicitWidth: cancelLabel.implicitWidth + 20
                radius: root.themeColors.radiusSm
                opacity: root.isSubmitting ? 0.45 : 1.0
                color: root.themeColors.adaptiveCardSurface
                border.width: 1
                border.color: root.themeColors.adaptiveCardBorder

                Text {
                    id: cancelLabel
                    anchors.centerIn: parent
                    text: I18n.t("common.cancel")
                    color: root.themeColors.surfaceForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                }

                TapHandler {
                    enabled: !root.isSubmitting
                    onTapped: root.submitCancel()
                }
            }
        }
    }
}

import QtQuick
import Quickshell
import qs.components
import qs.services

BarPopupWindow {
    id: root
    property string ssid: ""
    property string uuid: ""
    property string errorText: ""
    property bool busy: false
    property bool showPassword: false

    signal connectRequested(string ssid, string password)

    popupWidth: root.theme.popupWidths.medium
    popupHeight: 184
    topGap: root.theme.popupInsets.small
    align: "right"
    visible: false
    grabFocus: true


    Shortcut {
        sequence: "Escape"
        enabled: root.visible
        onActivated: root.visible = false
    }

    function openFor(networkName, profileUuid) {
        ssid = networkName
        uuid = profileUuid === undefined ? "" : String(profileUuid)
        showPassword = false
        passwordField.text = ""
        visible = true
        passwordField.forceActiveFocus()
    }

    function submit() {
        if (busy || passwordField.text.length === 0) return
        const value = passwordField.text
        passwordField.text = ""
        showPassword = false
        connectRequested(ssid, value)
    }

    onVisibleChanged: {
        if (visible) passwordField.forceActiveFocus()
        else {
            passwordField.text = ""
            showPassword = false
        }
    }

    PopupCard {
        id: card
        theme: root.theme
        cardColor: root.theme.background
        opened: root.visible
        anchors.fill: parent
        focus: true

        Column {
            anchors.fill: parent
            anchors.margins: root.theme.popupInsets.outer
            spacing: root.theme.spacingTokens.lg

            PopupHeader {
                theme: root.theme
                parentAnchored: false
                headerHeight: 42
                title: I18n.t("network.password.title")
                titlePixelSize: root.theme.typeTokens.titleMedium
                titleWeight: Font.Bold
                subtitle: root.ssid
                subtitleColor: root.theme.cyan
                subtitlePixelSize: root.theme.typeTokens.subtitle
                subtitleSpacing: root.theme.spacingTokens.lg
            }

            Rectangle {
                width: parent.width
                height: 34
                radius: root.theme.radiusSm
                color: root.theme.glassCardSurface
                border.width: 1
                border.color: passwordField.activeFocus ? root.theme.primary : root.theme.borderRegular

                SearchField {
                    id: passwordField
                    theme: root.theme
                    anchors.left: parent.left
                    anchors.right: eyeButton.left
                    anchors.leftMargin: root.theme.popupInsets.standard
                    anchors.rightMargin: root.theme.spacingTokens.xs
                    anchors.verticalCenter: parent.verticalCenter
                    placeholderText: I18n.t("network.password.placeholder")
                    placeholderColor: root.theme.grey
                    placeholderWhileFocused: false
                    echoMode: root.showPassword ? TextInput.Normal : TextInput.Password
                    color: root.theme.foreground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.bodyEmphasis
                    enabled: !root.busy
                    onAccepted: root.submit()
                }

                Item {
                    id: eyeButton
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    width: 34
                    height: 32

                    Text {
                        anchors.centerIn: parent
                        text: root.showPassword ? "󰈈" : "󰈉"
                        color: eyeHover.hovered ? root.theme.primary : root.theme.offWhite
                        font.family: root.theme.nerdFontFamily
                        font.pixelSize: root.theme.iconTokens.lg
                    }

                    HoverHandler { id: eyeHover }
                    TapHandler { onTapped: root.showPassword = !root.showPassword }
                }
            }

            Text {
                width: parent.width
                height: 18
                text: root.busy ? I18n.t("common.connecting") : root.errorText
                color: root.busy ? root.theme.primary : root.theme.red
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.body
                elide: Text.ElideRight
            }

            Row {
                anchors.right: parent.right
                spacing: root.theme.spacingTokens.md

                Rectangle {
                    width: 76
                    height: 28
                    radius: root.theme.radiusSm
                    color: cancelHover.hovered ? root.theme.glassHoverSurface : root.theme.glassCardSurface
                    Text {
                        anchors.centerIn: parent
                        text: I18n.t("common.cancel")
                        color: root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                    }
                    HoverHandler { id: cancelHover }
                    TapHandler { onTapped: root.visible = false }
                }

                Rectangle {
                    width: 78
                    height: 28
                    radius: root.theme.radiusSm
                    opacity: root.busy ? 0.5 : 1
                    color: connectHover.hovered ? root.theme.withAlpha(root.theme.primary, 0.85) : root.theme.primary
                    Text {
                        anchors.centerIn: parent
                        text: I18n.t("common.connect")
                        color: root.theme.primaryForeground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                        font.weight: Font.DemiBold
                    }
                    HoverHandler { id: connectHover }
                    TapHandler { enabled: !root.busy; onTapped: root.submit() }
                }
            }
        }
    }
}

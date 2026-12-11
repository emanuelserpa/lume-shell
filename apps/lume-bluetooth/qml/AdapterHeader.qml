pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import "../../../components"

ColumnLayout {
    id: root

    required property var theme
    required property var adapters
    required property var activeAdapter
    required property bool bluezAvailable
    required property bool powered
    required property bool powerBusy
    required property bool scanActive
    required property int connectedCount

    signal adapterSelected(string adapterPath)
    signal powerToggled(bool enabled)
    signal settingsClicked()

    spacing: root.theme.spacingTokens.md

    RowLayout {
        Layout.fillWidth: true
        spacing: root.theme.spacingTokens.md

        TablerIcon {
            Layout.preferredWidth: root.theme.iconTokens.hero
            Layout.preferredHeight: root.theme.iconTokens.hero
            iconName: root.powered ? "bluetooth" : "bluetooth-off"
            iconColor: root.powered ? root.theme.networkAccent : root.theme.grey
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2

            Text {
                Layout.fillWidth: true
                text: qsTr("Lume Bluetooth")
                color: root.theme.foreground
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.heading
                font.weight: Font.Bold
                elide: Text.ElideRight
                Accessible.role: Accessible.Heading
            }

            Text {
                Layout.fillWidth: true
                text: {
                    if (!root.bluezAvailable || !root.activeAdapter)
                        return qsTr("No adapter available")
                    if (!root.powered)
                        return qsTr("Bluetooth disabled")
                    if (root.scanActive)
                        return qsTr("Searching for nearby devices…")
                    if (root.connectedCount > 0)
                        return qsTr("Manage your devices") + " · " + root.connectedCount + " " + (root.connectedCount === 1 ? qsTr("connected") : qsTr("connected", "plural"))
                    return qsTr("Manage your devices")
                }
                color: root.theme.surfaceVariantForeground
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
                elide: Text.ElideRight
            }
        }

        PopupIconButton {
            id: settingsBtn
            theme: root.theme
            tablerIcon: "bar-settings"
            normalBackground: "transparent"
            hoverBackground: root.theme.surfaceElevated
            normalForeground: root.theme.surfaceVariantForeground
            hoverForeground: root.theme.foreground
            activeFocusOnTab: true
            border.width: activeFocus ? 2 : 0
            border.color: root.theme.accent
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Open settings")
            Keys.onReturnPressed: root.settingsClicked()
            Keys.onSpacePressed: root.settingsClicked()
            onClicked: root.settingsClicked()
        }
    }

    // Adapter selector (visible only when 2+ adapters exist)
    Flow {
        visible: root.adapters.length > 1
        Layout.fillWidth: true
        spacing: root.theme.spacingTokens.sm

        Repeater {
            model: root.adapters

            delegate: Rectangle {
                id: adapterChip
                required property var modelData
                readonly property bool selected: root.activeAdapter
                    && String(adapterChip.modelData.path) === String(root.activeAdapter.path)
                implicitWidth: chipLabel.implicitWidth + 16
                implicitHeight: 26
                radius: root.theme.radiusSm
                color: adapterChip.selected ? root.theme.accentMuted : root.theme.surface
                border.width: activeFocus ? 2 : 1
                border.color: activeFocus
                    ? root.theme.accent
                    : (adapterChip.selected ? root.theme.accent : root.theme.borderSubtle)
                activeFocusOnTab: true
                Accessible.role: Accessible.RadioButton
                Accessible.name: String(adapterChip.modelData.alias || adapterChip.modelData.name || adapterChip.modelData.address)
                Accessible.checked: adapterChip.selected

                Text {
                    id: chipLabel
                    anchors.centerIn: parent
                    text: String(adapterChip.modelData.alias || adapterChip.modelData.address)
                    textFormat: Text.PlainText
                    color: adapterChip.selected ? root.theme.accent : root.theme.offWhite
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: adapterChip.selected ? Font.DemiBold : Font.Normal
                }

                Keys.onReturnPressed: root.adapterSelected(String(adapterChip.modelData.path))
                Keys.onSpacePressed: root.adapterSelected(String(adapterChip.modelData.path))

                TapHandler {
                    onTapped: root.adapterSelected(String(adapterChip.modelData.path))
                }
            }
        }
    }

    // Master adapter power card
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: 46
        radius: root.theme.radiusMd
        color: root.theme.surface
        border.width: 1
        border.color: root.theme.borderSubtle

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: root.theme.popupInsets.large
            anchors.rightMargin: root.theme.popupInsets.large
            spacing: root.theme.spacingTokens.md

            Text {
                Layout.fillWidth: true
                text: qsTr("Bluetooth")
                color: root.theme.foreground
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.title
                font.weight: Font.DemiBold
            }

            Text {
                visible: root.powerBusy
                text: qsTr("Applying…")
                color: root.theme.accent
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
            }

            MaterialSwitch {
                id: powerSwitch
                theme: root.theme
                checked: root.powered
                enabled: root.bluezAvailable && Boolean(root.activeAdapter) && !root.powerBusy
                accessibleLabel: qsTr("Bluetooth power")
                activeFocusOnTab: true
                Keys.onSpacePressed: if (powerSwitch.enabled) root.powerToggled(!powerSwitch.checked)
                Keys.onReturnPressed: if (powerSwitch.enabled) root.powerToggled(!powerSwitch.checked)
                onClicked: root.powerToggled(powerSwitch.checked)
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services
import "connectivity/bluetooth" as BluetoothUi

Item {
    id: root

    required property var themeColors
    property bool active: false
    property string filterText: ""
    property string section: "bluetooth"

    readonly property real preferredHeight: Math.max(520, headerRow.implicitHeight + bluetoothPane.preferredHeight + 28)
    readonly property string searchFilter: {
        const raw = String(root.filterText ?? "").trim()
        const match = raw.match(/^:(conectividade|connectivity|conexoes|conex|bluetooth|bt|rede|net)\s*(.*)$/i)
        return match ? String(match[2] ?? "").trim().toLowerCase() : ""
    }

    readonly property string primaryHint: bluetoothPane.primaryHint
    readonly property string contextSummary: {
        if (!BluetoothState.backendReady)
            return "Reconectando serviço Bluetooth…"
        if (!BluetoothState.bluezAvailable)
            return "BlueZ indisponível"
        const adapter = BluetoothState.activeAdapter
        if (!adapter)
            return "Nenhum adaptador Bluetooth"
        const scanText = BluetoothState.scanActive
            ? (BluetoothState.scanOwnedByLume ? "busca ativa" : "busca externa")
            : "busca pausada"
        return (adapter.alias || adapter.name)
            + " · " + BluetoothState.connectedCount + " conectado(s)"
            + " · " + scanText
    }

    signal searchFocusRequested()

    function cycleSection() {
        bluetoothPane.toggleScan()
    }

    function moveSelection(delta) {
        bluetoothPane.moveSelection(delta)
    }

    function activatePrimary() {
        bluetoothPane.activatePrimary()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: root.themeColors.spacingTokens.md

        RowLayout {
            id: headerRow
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.sm

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                RowLayout {
                    spacing: root.themeColors.spacingTokens.sm

                    TablerIcon {
                        width: root.themeColors.iconTokens.lg
                        height: root.themeColors.iconTokens.lg
                        iconName: BluetoothState.powered ? "bluetooth" : "bluetooth-off"
                        iconColor: BluetoothState.powered
                            ? (root.themeColors.accent ?? root.themeColors.primary)
                            : root.themeColors.surfaceVariantForeground
                    }

                    Text {
                        text: "Conectividade"
                        color: root.themeColors.surfaceForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.title
                        font.weight: Font.DemiBold
                    }

                    Rectangle {
                        height: 22
                        implicitWidth: sectionLabel.implicitWidth + 16
                        radius: root.themeColors.radiusSm
                        color: root.themeColors.withAlpha(root.themeColors.accent ?? root.themeColors.primary, 0.16)
                        border.width: 1
                        border.color: root.themeColors.withAlpha(root.themeColors.accent ?? root.themeColors.primary, 0.35)

                        Text {
                            id: sectionLabel
                            anchors.centerIn: parent
                            text: "Bluetooth"
                            color: root.themeColors.accent ?? root.themeColors.primary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }
                    }
                }

                Text {
                    text: root.contextSummary
                    color: root.themeColors.surfaceVariantForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
            }
        }

        BluetoothUi.BluetoothPane {
            id: bluetoothPane
            Layout.fillWidth: true
            Layout.fillHeight: true
            themeColors: root.themeColors
            active: root.active && root.section === "bluetooth"
            searchFilter: root.searchFilter
            onSearchFocusRequested: root.searchFocusRequested()
        }
    }
}

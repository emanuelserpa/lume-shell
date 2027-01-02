pragma ComponentBehavior: Bound

import QtQuick
import qs.components
import qs.services

Rectangle {
    id: root

    required property var themeColors
    property var connectedDevices: []
    property var pairedDevices: []
    property var availableDevices: []
    property var unnamedDevices: []
    property string selectedDevicePath: ""
    property string searchFilter: ""
    property bool showUnnamed: false

    signal deviceSelected(string path)

    readonly property int totalCount: root.connectedDevices.length
        + root.pairedDevices.length
        + root.availableDevices.length
        + root.unnamedDevices.length

    radius: root.themeColors.radiusMd
    color: root.themeColors.adaptiveCardSurface
    border.width: 1
    border.color: root.themeColors.adaptiveCardBorder
    clip: true

    Flickable {
        id: listFlick
        anchors.fill: parent
        anchors.margins: 8
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        contentWidth: width
        contentHeight: listCol.implicitHeight

        WheelKinetic { scrollTarget: listFlick }

        Column {
            id: listCol
            width: parent.width
            spacing: root.themeColors.spacingTokens.md

            EmptyState {
                visible: root.totalCount === 0
                width: parent.width
                height: 120
                theme: root.themeColors
                tablerIcon: "bluetooth"
                title: root.searchFilter.length > 0
                    ? "Nenhum dispositivo corresponde à busca"
                    : (BluetoothState.scanActive ? "Procurando dispositivos…" : "Nenhum dispositivo encontrado")
                subtitle: root.searchFilter.length > 0
                    ? "Tente outro nome ou endereço MAC"
                    : "Clique em Buscar para descobrir dispositivos próximos"
            }

            Column {
                visible: root.connectedDevices.length > 0
                width: parent.width
                spacing: root.themeColors.spacingTokens.xs

                Text {
                    text: I18n.t("bt.connected_section")
                    color: root.themeColors.surfaceVariantForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                    font.letterSpacing: 0.5
                }

                Repeater {
                    model: root.connectedDevices
                    delegate: BluetoothDeviceRow {
                        required property var modelData
                        width: parent.width
                        themeColors: root.themeColors
                        device: modelData
                        stateGroup: "connected"
                        selected: root.selectedDevicePath === String(modelData.path ?? "")
                        onActivated: root.deviceSelected(String(modelData.path ?? ""))
                    }
                }
            }

            Column {
                visible: root.pairedDevices.length > 0
                width: parent.width
                spacing: root.themeColors.spacingTokens.xs

                Text {
                    text: I18n.t("bt.known_section")
                    color: root.themeColors.surfaceVariantForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                    font.letterSpacing: 0.5
                }

                Repeater {
                    model: root.pairedDevices
                    delegate: BluetoothDeviceRow {
                        required property var modelData
                        width: parent.width
                        themeColors: root.themeColors
                        device: modelData
                        stateGroup: "paired"
                        selected: root.selectedDevicePath === String(modelData.path ?? "")
                        onActivated: root.deviceSelected(String(modelData.path ?? ""))
                    }
                }
            }

            Column {
                visible: root.availableDevices.length > 0
                width: parent.width
                spacing: root.themeColors.spacingTokens.xs

                Text {
                    text: I18n.t("btpane.available_section")
                    color: root.themeColors.surfaceVariantForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                    font.letterSpacing: 0.5
                }

                Repeater {
                    model: root.availableDevices
                    delegate: BluetoothDeviceRow {
                        required property var modelData
                        width: parent.width
                        themeColors: root.themeColors
                        device: modelData
                        stateGroup: "available"
                        selected: root.selectedDevicePath === String(modelData.path ?? "")
                        onActivated: root.deviceSelected(String(modelData.path ?? ""))
                    }
                }
            }

            // Collapsible group keeps discovery clean while preserving access to unnamed BLE/MAC devices.
            Column {
                visible: root.unnamedDevices.length > 0
                width: parent.width
                spacing: root.themeColors.spacingTokens.xs

                Rectangle {
                    width: parent.width
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: unnamedHover.hovered ? root.themeColors.adaptiveCardHoverSurface : "transparent"

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.leftMargin: 4
                        text: (root.showUnnamed || root.searchFilter.length > 0 ? "▾ " : "▸ ")
                            + "SEM NOME (" + root.unnamedDevices.length + ")"
                        color: root.themeColors.surfaceVariantForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    HoverHandler { id: unnamedHover }
                    TapHandler { onTapped: root.showUnnamed = !root.showUnnamed }
                }

                Repeater {
                    model: (root.showUnnamed || root.searchFilter.length > 0) ? root.unnamedDevices : []
                    delegate: BluetoothDeviceRow {
                        required property var modelData
                        width: parent.width
                        themeColors: root.themeColors
                        device: modelData
                        stateGroup: "available"
                        selected: root.selectedDevicePath === String(modelData.path ?? "")
                        onActivated: root.deviceSelected(String(modelData.path ?? ""))
                    }
                }
            }
        }
    }
}

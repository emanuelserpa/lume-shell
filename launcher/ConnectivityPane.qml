pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services
import "connectivity/bluetooth" as BluetoothUi
import "connectivity/network" as NetworkUi

Item {
    id: root

    required property var themeColors
    property bool active: false
    property string filterText: ""
    property string section: "bluetooth" // "bluetooth" | "network"
    property string lastSyncedPrefix: ""

    readonly property real preferredHeight: Math.max(
        520,
        headerRow.implicitHeight + (root.section === "network" ? networkPane.preferredHeight : bluetoothPane.preferredHeight) + 28
    )

    readonly property string routePrefix: {
        const raw = String(root.filterText ?? "").trim().toLowerCase()
        const match = raw.match(/^:(conectividade|connectivity|conexoes|conex|bluetooth|bt|rede|wifi|vpn|net)\b/)
        return match ? match[1] : ""
    }

    readonly property string searchFilter: {
        const raw = String(root.filterText ?? "").trim()
        const match = raw.match(/^:(conectividade|connectivity|conexoes|conex|bluetooth|bt|rede|wifi|vpn|net)\s*(.*)$/i)
        return match ? String(match[2] ?? "").trim().toLowerCase() : ""
    }

    readonly property string primaryHint: root.section === "network"
        ? networkPane.primaryHint
        : bluetoothPane.primaryHint

    readonly property string contextSummary: {
        if (root.section === "network") {
            if (NetworkState.statusError.length > 0)
                return "Estado de rede indisponível · Tab troca aba"
            if (!NetworkState.wifiStateReady)
                return "Carregando estado de rede…"
            const base = NetworkState.activeType === "ethernet"
                ? "Ethernet conectado"
                : (NetworkState.activeSsid.length > 0
                   ? "Wi-Fi: " + NetworkState.activeSsid
                   : (NetworkState.wifiEnabled ? "Wi-Fi ligado" : "Wi-Fi desligado"))
            return base + (NetworkState.vpnActive ? " · VPN ativa" : "") + " · Tab troca aba"
        }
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
            + " · " + scanText + " · Tab troca aba"
    }

    signal searchFocusRequested()

    onRoutePrefixChanged: root.syncSectionFromPrefix()
    onActiveChanged: if (root.active) root.syncSectionFromPrefix()

    function syncSectionFromPrefix() {
        const p = root.routePrefix
        if (p.length === 0 || p === root.lastSyncedPrefix)
            return
        root.lastSyncedPrefix = p
        if (p === "rede" || p === "wifi" || p === "vpn" || p === "net")
            root.section = "network"
        else if (p === "bluetooth" || p === "bt")
            root.section = "bluetooth"
    }

    function cycleSection() {
        root.section = root.section === "bluetooth" ? "network" : "bluetooth"
    }

    function moveSelection(delta) {
        if (root.section === "network")
            networkPane.moveSelection(delta)
        else
            bluetoothPane.moveSelection(delta)
    }

    function activatePrimary() {
        if (root.section === "network")
            networkPane.activatePrimary()
        else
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
                        iconName: root.section === "network" ? "bar-wifi" : (BluetoothState.powered ? "bluetooth" : "bluetooth-off")
                        iconColor: (root.themeColors.accent ?? root.themeColors.primary)
                    }

                    Text {
                        text: I18n.t("connectivity.title")
                        color: root.themeColors.surfaceForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.title
                        font.weight: Font.DemiBold
                    }

                    // Tab switcher: Bluetooth | Rede
                    Repeater {
                        model: [
                            { id: "bluetooth", label: "Bluetooth" },
                            { id: "network", label: I18n.t("connectivity.tab.network") }
                        ]

                        delegate: Rectangle {
                            id: tabChip
                            required property var modelData
                            readonly property bool selected: root.section === modelData.id
                            height: 24
                            implicitWidth: tabLabel.implicitWidth + 16
                            radius: root.themeColors.radiusSm
                            color: selected
                                ? root.themeColors.withAlpha(root.themeColors.accent ?? root.themeColors.primary, 0.20)
                                : (tabHover.hovered ? root.themeColors.adaptiveCardHoverSurface : "transparent")
                            border.width: 1
                            border.color: selected
                                ? (root.themeColors.accent ?? root.themeColors.primary)
                                : root.themeColors.adaptiveCardBorder

                            Text {
                                id: tabLabel
                                anchors.centerIn: parent
                                text: tabChip.modelData.label
                                color: tabChip.selected
                                    ? (root.themeColors.accent ?? root.themeColors.primary)
                                    : root.themeColors.surfaceVariantForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: tabChip.selected ? Font.DemiBold : Font.Medium
                            }

                            HoverHandler { id: tabHover }
                            TapHandler { onTapped: root.section = String(tabChip.modelData.id) }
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
            visible: root.section === "bluetooth"
            Layout.fillWidth: true
            Layout.fillHeight: true
            themeColors: root.themeColors
            active: root.active && root.section === "bluetooth"
            searchFilter: root.searchFilter
            onSearchFocusRequested: root.searchFocusRequested()
        }

        NetworkUi.NetworkPane {
            id: networkPane
            visible: root.section === "network"
            language: I18n.language
            Layout.fillWidth: true
            Layout.fillHeight: true
            themeColors: root.themeColors
            networkState: NetworkState
            active: root.active && root.section === "network"
            searchFilter: root.searchFilter
            onSearchFocusRequested: root.searchFocusRequested()
        }
    }
}

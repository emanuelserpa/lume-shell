pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services
import "../../../services/BluetoothModel.js" as BluetoothModel

Item {
    id: root

    required property var themeColors
    property bool active: false
    property string searchFilter: ""
    property string selectedDevicePath: ""

    readonly property real preferredHeight: Math.max(460, bodyCol.implicitHeight + 16)

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cCard: root.themeColors.adaptiveCardSurface
    readonly property color cCardHover: root.themeColors.adaptiveCardHoverSurface
    readonly property color cBorder: root.themeColors.adaptiveCardBorder

    function matchesQuery(dev) {
        const q = root.searchFilter
        if (q.length === 0)
            return true
        return BluetoothModel.displayName(dev).toLowerCase().includes(q)
            || String(dev.address ?? "").toLowerCase().includes(q)
            || BluetoothModel.categoryLabel(dev.category).toLowerCase().includes(q)
    }

    readonly property var filteredConnected: BluetoothState.connectedDevices.filter(root.matchesQuery)
    readonly property var filteredPaired: BluetoothState.pairedDevices.filter(root.matchesQuery)
    readonly property var filteredAvailable: BluetoothState.availableDevices.filter(root.matchesQuery)
    readonly property var filteredUnnamed: BluetoothState.unnamedDevices.filter(root.matchesQuery)
    readonly property var selectableDevices: root.filteredConnected
        .concat(root.filteredPaired)
        .concat(root.filteredAvailable)
        .concat(deviceList.showUnnamed || root.searchFilter.length > 0 ? root.filteredUnnamed : [])

    readonly property var selectedDevice: {
        const list = root.selectableDevices
        if (list.length === 0)
            return null
        const found = list.find(function(d) { return String(d.path ?? "") === root.selectedDevicePath })
        return found ?? list[0]
    }

    readonly property var powerOp: BluetoothState.activeAdapter
        ? BluetoothState.pendingOpFor(BluetoothState.activeAdapter.path)
        : null
    readonly property bool powerBusy: root.powerOp !== null && root.powerOp.kind === "power"
    readonly property bool discoverableBusy: root.powerOp !== null && root.powerOp.kind === "discoverable"

    readonly property string primaryHint: {
        if (!BluetoothState.backendReady)
            return "Reconectando…"
        if (!BluetoothState.available)
            return "Indisponível"
        const dev = root.selectedDevice
        if (!dev)
            return BluetoothState.powered ? "Buscar dispositivos" : "Ligar Bluetooth"
        if (dev.pairing)
            return "Cancelar pareamento"
        if (dev.connected)
            return "Desconectar"
        if (dev.paired)
            return "Conectar"
        return "Parear"
    }

    signal searchFocusRequested()

    onActiveChanged: {
        if (root.active) {
            BluetoothState.refresh()
            BluetoothState.setScanHolder("connectivity-bluetooth", true)
        } else {
            BluetoothState.setScanHolder("connectivity-bluetooth", false)
        }
    }

    Component.onDestruction: {
        BluetoothState.setScanHolder("connectivity-bluetooth", false)
    }

    function toggleScan() {
        if (!BluetoothState.powered || !BluetoothState.backendReady)
            return
        if (BluetoothState.scanOwnedByLume)
            BluetoothState.setScanHolder("connectivity-bluetooth", false)
        else
            BluetoothState.setScanHolder("connectivity-bluetooth", true)
    }

    function moveSelection(delta) {
        const list = root.selectableDevices
        if (list.length === 0)
            return
        const curPath = String(root.selectedDevice?.path ?? "")
        const idx = list.findIndex(function(d) { return String(d.path ?? "") === curPath })
        const nextIdx = idx < 0 ? 0 : (idx + delta + list.length) % list.length
        root.selectedDevicePath = String(list[nextIdx].path ?? "")
    }

    function activatePrimary() {
        if (!BluetoothState.backendReady || !BluetoothState.available)
            return
        if (!BluetoothState.powered) {
            BluetoothState.setPowered(true)
            return
        }
        const dev = root.selectedDevice
        if (!dev) {
            root.toggleScan()
            return
        }
        const path = String(dev.path ?? "")
        if (dev.pairing)
            BluetoothState.cancelPair(path)
        else if (dev.connected)
            BluetoothState.disconnect(path)
        else if (dev.paired)
            BluetoothState.connect(path)
        else
            BluetoothState.pair(path)
    }

    ColumnLayout {
        id: bodyCol
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        spacing: root.themeColors.spacingTokens.md

        // Adapter & discovery controls
        RowLayout {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.sm

            Flow {
                Layout.fillWidth: true
                spacing: root.themeColors.spacingTokens.xs

                Repeater {
                    model: BluetoothState.adapters.length > 1 ? BluetoothState.adapters : []

                    delegate: Rectangle {
                        id: adapterChip
                        required property var modelData
                        readonly property bool isCurrent: String(modelData.path ?? "") === BluetoothState.activeAdapterPath
                        height: 26
                        implicitWidth: adapterChipLabel.implicitWidth + 16
                        radius: root.themeColors.radiusSm
                        color: isCurrent ? root.themeColors.withAlpha(root.cAccent, 0.22) : root.cCard
                        border.width: 1
                        border.color: isCurrent ? root.cAccent : root.cBorder

                        Text {
                            id: adapterChipLabel
                            anchors.centerIn: parent
                            text: String(adapterChip.modelData.alias || adapterChip.modelData.name || adapterChip.modelData.address)
                            color: adapterChip.isCurrent ? root.cAccent : root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                        }

                        TapHandler {
                            enabled: BluetoothState.backendReady
                            onTapped: BluetoothState.selectAdapter(String(adapterChip.modelData.path ?? ""))
                        }
                    }
                }
            }

            Rectangle {
                visible: BluetoothState.available && BluetoothState.powered
                height: 28
                implicitWidth: visRow.implicitWidth + 16
                radius: root.themeColors.radiusSm
                opacity: root.discoverableBusy ? 0.6 : 1.0
                color: BluetoothState.discoverable
                    ? root.themeColors.withAlpha(root.cAccent, 0.20)
                    : (visHover.hovered ? root.cCardHover : root.cCard)
                border.width: 1
                border.color: BluetoothState.discoverable
                    ? root.themeColors.withAlpha(root.cAccent, 0.45)
                    : root.cBorder

                Row {
                    id: visRow
                    anchors.centerIn: parent
                    spacing: root.themeColors.spacingTokens.xs

                    TablerIcon {
                        width: root.themeColors.iconTokens.smPlus
                        height: root.themeColors.iconTokens.smPlus
                        iconName: "bar-eye"
                        iconColor: BluetoothState.discoverable ? root.cAccent : root.cSecondary
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Text {
                        text: BluetoothState.discoverable ? I18n.t("btpane.visible") : I18n.t("btpane.hidden")
                        color: BluetoothState.discoverable ? root.cAccent : root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.Medium
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                HoverHandler { id: visHover }
                TapHandler {
                    enabled: BluetoothState.backendReady && !root.discoverableBusy
                    onTapped: BluetoothState.setDiscoverable(!BluetoothState.discoverable)
                }
            }

            Rectangle {
                visible: BluetoothState.available && BluetoothState.powered
                height: 28
                implicitWidth: scanRow.implicitWidth + 16
                radius: root.themeColors.radiusSm
                color: BluetoothState.scanActive
                    ? root.themeColors.withAlpha(root.cAccent, 0.20)
                    : (scanHover.hovered ? root.cCardHover : root.cCard)
                border.width: 1
                border.color: BluetoothState.scanActive
                    ? root.themeColors.withAlpha(root.cAccent, 0.45)
                    : root.cBorder

                Row {
                    id: scanRow
                    anchors.centerIn: parent
                    spacing: root.themeColors.spacingTokens.xs

                    TablerIcon {
                        width: root.themeColors.iconTokens.smPlus
                        height: root.themeColors.iconTokens.smPlus
                        iconName: "bar-refresh"
                        iconColor: BluetoothState.scanActive ? root.cAccent : root.cForeground
                        anchors.verticalCenter: parent.verticalCenter

                        RotationAnimation on rotation {
                            from: 0
                            to: 360
                            duration: 1200
                            loops: Animation.Infinite
                            running: root.themeColors.qmlAnimationsEnabled && root.active && BluetoothState.scanActive
                        }
                    }

                    Text {
                        text: BluetoothState.scanOwnedByLume
                            ? "Parar busca"
                            : (BluetoothState.scanActive ? "Busca externa" : "Buscar")
                        color: BluetoothState.scanActive ? root.cAccent : root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.Medium
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                HoverHandler { id: scanHover }
                TapHandler {
                    enabled: BluetoothState.backendReady
                    onTapped: root.toggleScan()
                }
            }

            PopupIconButton {
                width: 28
                height: 28
                visible: BluetoothState.backendReady
                theme: root.themeColors
                tablerIcon: "bar-refresh"
                onClicked: BluetoothState.refresh()
            }

            MaterialSwitch {
                theme: root.themeColors
                checked: BluetoothState.powered
                enabled: BluetoothState.backendReady && BluetoothState.available && !root.powerBusy
                accessibleLabel: "Bluetooth"
                onClicked: BluetoothState.setPowered(checked)
            }
        }

        // Inline pairing prompt when Connectivity is visible
        BluetoothPairingPrompt {
            Layout.fillWidth: true
            themeColors: root.themeColors
        }

        // Error banner
        Rectangle {
            visible: BluetoothState.errorText.length > 0
            Layout.fillWidth: true
            implicitHeight: errRow.implicitHeight + 14
            radius: root.themeColors.radiusSm
            color: root.themeColors.withAlpha(root.themeColors.red, 0.14)
            border.width: 1
            border.color: root.themeColors.withAlpha(root.themeColors.red, 0.45)

            RowLayout {
                id: errRow
                anchors.fill: parent
                anchors.margins: 8
                spacing: root.themeColors.spacingTokens.sm

                Text {
                    text: BluetoothState.errorText
                    color: root.themeColors.red
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    wrapMode: Text.WordWrap
                    Layout.fillWidth: true
                }

                Text {
                    text: I18n.t("common.close")
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    TapHandler { onTapped: BluetoothState.clearError() }
                }
            }
        }

        // Backend unavailable / restarting
        EmptyState {
            visible: !BluetoothState.backendReady
            Layout.fillWidth: true
            Layout.preferredHeight: 160
            theme: root.themeColors
            tablerIcon: "bluetooth-off"
            title: I18n.t("bt.reconnecting")
            subtitle: I18n.t("btpane.reconnecting_subtitle")
        }

        // No BlueZ / no adapter
        EmptyState {
            visible: BluetoothState.backendReady && !BluetoothState.available
            Layout.fillWidth: true
            Layout.preferredHeight: 160
            theme: root.themeColors
            tablerIcon: "bluetooth-off"
            title: BluetoothState.bluezAvailable ? I18n.t("bt.no_adapter") : I18n.t("btpane.service_unavailable")
            subtitle: BluetoothState.bluezAvailable
                ? "Verifique se o adaptador está conectado ou desbloqueado (rfkill)."
                : "Verifique se o serviço bluetoothd (BlueZ) está ativo."
        }

        // Powered off
        Rectangle {
            visible: BluetoothState.backendReady && BluetoothState.available && !BluetoothState.powered
            Layout.fillWidth: true
            Layout.preferredHeight: 160
            radius: root.themeColors.radiusMd
            color: root.cCard
            border.width: 1
            border.color: root.cBorder

            ColumnLayout {
                anchors.centerIn: parent
                spacing: root.themeColors.spacingTokens.sm

                TablerIcon {
                    Layout.alignment: Qt.AlignHCenter
                    width: 28
                    height: 28
                    iconName: "bluetooth-off"
                    iconColor: root.cSecondary
                }

                Text {
                    Layout.alignment: Qt.AlignHCenter
                    text: I18n.t("btpane.is_off")
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.subtitle
                    font.weight: Font.Medium
                }

                Rectangle {
                    Layout.alignment: Qt.AlignHCenter
                    height: 30
                    implicitWidth: enableLabel.implicitWidth + 24
                    radius: root.themeColors.radiusSm
                    color: root.themeColors.withAlpha(root.cAccent, 0.20)
                    border.width: 1
                    border.color: root.cAccent

                    Text {
                        id: enableLabel
                        anchors.centerIn: parent
                        text: I18n.t("btpane.turn_on")
                        color: root.cAccent
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    TapHandler { onTapped: BluetoothState.setPowered(true) }
                }
            }
        }

        // Split-pane list + details
        RowLayout {
            visible: BluetoothState.backendReady && BluetoothState.available && BluetoothState.powered
            Layout.fillWidth: true
            Layout.preferredHeight: 370
            spacing: root.themeColors.spacingTokens.md

            BluetoothDeviceList {
                id: deviceList
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 320
                themeColors: root.themeColors
                connectedDevices: root.filteredConnected
                pairedDevices: root.filteredPaired
                availableDevices: root.filteredAvailable
                unnamedDevices: root.filteredUnnamed
                selectedDevicePath: String(root.selectedDevice?.path ?? "")
                searchFilter: root.searchFilter
                onDeviceSelected: function(path) { root.selectedDevicePath = path }
            }

            BluetoothDeviceDetails {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 300
                themeColors: root.themeColors
                device: root.selectedDevice
                primaryLabel: root.primaryHint
                onPrimaryRequested: root.activatePrimary()
                onSearchFocusRequested: root.searchFocusRequested()
            }
        }
    }
}

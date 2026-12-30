pragma ComponentBehavior: Bound
// shared-ui-guard: allow — split-pane Connectivity manager mirroring ContainersPane and DisplayEnergyPane

import QtQuick
import QtQuick.Layouts
import qs.components
import qs.services
import "../services/BluetoothModel.js" as BluetoothModel

Item {
    id: root

    required property var themeColors
    property bool active: false
    property string filterText: ""
    property string section: "bluetooth"
    property string selectedDevicePath: ""
    property string renamingPath: ""
    property string renameText: ""
    property string pendingForgetPath: ""
    property string authInputText: ""
    property bool manualScanPaused: false

    readonly property real preferredHeight: Math.max(520, mainColumn.implicitHeight + 24)

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cGreen: root.themeColors.green
    readonly property color cYellow: root.themeColors.yellow
    readonly property color cRed: root.themeColors.red
    readonly property color cCard: root.themeColors.adaptiveCardSurface
    readonly property color cCardHover: root.themeColors.adaptiveCardHoverSurface
    readonly property color cBorder: root.themeColors.adaptiveCardBorder

    readonly property string searchFilter: {
        const raw = String(root.filterText ?? "").trim()
        const match = raw.match(/^:(conectividade|connectivity|conexoes|conex|bluetooth|bt|rede|net)\s*(.*)$/i)
        return match ? String(match[2] ?? "").trim().toLowerCase() : ""
    }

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
    readonly property var allVisibleDevices: root.filteredConnected
        .concat(root.filteredPaired)
        .concat(root.filteredAvailable)

    readonly property var selectedDevice: {
        const list = root.allVisibleDevices
        if (list.length === 0)
            return null
        const found = list.find(function(d) { return String(d.path ?? "") === root.selectedDevicePath })
        return found ?? list[0]
    }

    readonly property var activePrompt: BluetoothState.activePrompt
    readonly property var powerOp: BluetoothState.activeAdapter
        ? BluetoothState.pendingOpFor(BluetoothState.activeAdapter.path)
        : null
    readonly property bool powerBusy: root.powerOp !== null && root.powerOp.kind === "power"
    readonly property bool discoverableBusy: root.powerOp !== null && root.powerOp.kind === "discoverable"

    readonly property string primaryHint: {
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

    readonly property string contextSummary: {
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

    onActiveChanged: {
        if (root.active) {
            root.manualScanPaused = false
            root.pendingForgetPath = ""
            root.renamingPath = ""
            BluetoothState.refresh()
            BluetoothState.setScanHolder("connectivity", root.section === "bluetooth" && BluetoothState.powered)
        } else {
            BluetoothState.setScanHolder("connectivity", false)
            root.pendingForgetPath = ""
            root.renamingPath = ""
        }
    }

    onSectionChanged: {
        BluetoothState.setScanHolder("connectivity", root.active && root.section === "bluetooth" && !root.manualScanPaused)
    }

    onActivePromptChanged: {
        root.authInputText = ""
    }

    Component.onDestruction: {
        BluetoothState.setScanHolder("connectivity", false)
    }

    function batteryColor(status) {
        if (status === "low")
            return root.cRed
        if (status === "medium")
            return root.cYellow
        return root.cGreen
    }

    function cycleSection() {
        root.toggleScan()
    }

    function toggleScan() {
        if (!BluetoothState.powered)
            return
        if (BluetoothState.scanOwnedByLume) {
            root.manualScanPaused = true
            BluetoothState.setScanHolder("connectivity", false)
        } else {
            root.manualScanPaused = false
            BluetoothState.setScanHolder("connectivity", true)
        }
    }

    function moveSelection(delta) {
        const list = root.allVisibleDevices
        if (list.length === 0)
            return
        root.pendingForgetPath = ""
        root.renamingPath = ""
        const curPath = String(root.selectedDevice?.path ?? "")
        const idx = list.findIndex(function(d) { return String(d.path ?? "") === curPath })
        const nextIdx = idx < 0 ? 0 : (idx + delta + list.length) % list.length
        root.selectedDevicePath = String(list[nextIdx].path ?? "")
    }

    function activatePrimary() {
        if (!BluetoothState.available)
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

    function beginRename(dev) {
        if (!dev)
            return
        root.pendingForgetPath = ""
        root.renamingPath = String(dev.path ?? "")
        root.renameText = BluetoothModel.displayName(dev)
    }

    function submitRename() {
        const trimmed = root.renameText.trim()
        if (root.renamingPath.length > 0 && trimmed.length > 0)
            BluetoothState.rename(root.renamingPath, trimmed)
        root.renamingPath = ""
        root.searchFocusRequested()
    }

    function promptDescription(prompt) {
        if (!prompt || !prompt.auth)
            return ""
        const kind = String(prompt.auth.kind ?? "")
        const devName = String(prompt.device_name || prompt.device_address || "Dispositivo")
        if (kind === "request_confirmation")
            return "Confirme se o código abaixo aparece em " + devName + ":"
        if (kind === "request_pin_code")
            return "Digite o código PIN exibido ou exigido por " + devName + ":"
        if (kind === "request_passkey")
            return "Digite a senha numérica (0–999999) de " + devName + ":"
        if (kind === "display_pin_code")
            return "Digite este PIN em " + devName + ":"
        if (kind === "display_passkey")
            return "Digite esta senha em " + devName + ":"
        if (kind === "request_authorization")
            return "Autorizar o pareamento com " + devName + "?"
        if (kind === "authorize_service")
            return "Autorizar serviço " + String(prompt.auth.uuid ?? "") + " em " + devName + "?"
        return "Confirmação solicitada por " + devName
    }

    function formatPasskey(val) {
        const s = String(val ?? "")
        return s.length >= 6 ? s : ("000000" + s).slice(-6)
    }

    ColumnLayout {
        id: mainColumn
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        spacing: root.themeColors.spacingTokens.md

        // Header + controls
        RowLayout {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.md

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                RowLayout {
                    spacing: root.themeColors.spacingTokens.sm

                    TablerIcon {
                        width: root.themeColors.iconTokens.lg
                        height: root.themeColors.iconTokens.lg
                        iconName: BluetoothState.powered ? "bluetooth" : "bluetooth-off"
                        iconColor: BluetoothState.powered ? root.cAccent : root.cSecondary
                    }

                    Text {
                        text: "Connectivity"
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.title
                        font.weight: Font.DemiBold
                    }

                    Rectangle {
                        height: 22
                        implicitWidth: sectionLabel.implicitWidth + 16
                        radius: root.themeColors.radiusSm
                        color: root.themeColors.withAlpha(root.cAccent, 0.16)
                        border.width: 1
                        border.color: root.themeColors.withAlpha(root.cAccent, 0.35)

                        Text {
                            id: sectionLabel
                            anchors.centerIn: parent
                            text: "Bluetooth"
                            color: root.cAccent
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }
                    }
                }

                Text {
                    text: root.contextSummary
                    color: root.cSecondary
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
            }

            // Discoverable toggle
            Rectangle {
                visible: BluetoothState.available && BluetoothState.powered
                height: 28
                implicitWidth: visRow.implicitWidth + 16
                radius: root.themeColors.radiusSm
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
                        text: BluetoothState.discoverable ? "Visível" : "Oculto"
                        color: BluetoothState.discoverable ? root.cAccent : root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.Medium
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                HoverHandler { id: visHover }
                TapHandler {
                    enabled: !root.discoverableBusy
                    onTapped: BluetoothState.setDiscoverable(!BluetoothState.discoverable)
                }
            }

            // Scan button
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
                TapHandler { onTapped: root.toggleScan() }
            }

            // Refresh icon
            PopupIconButton {
                width: 28
                height: 28
                visible: BluetoothState.bluezAvailable
                theme: root.themeColors
                tablerIcon: "bar-refresh"
                onClicked: BluetoothState.refresh()
            }

            // Power switch
            MaterialSwitch {
                theme: root.themeColors
                checked: BluetoothState.powered
                enabled: BluetoothState.available && !root.powerBusy
                accessibleLabel: "Bluetooth"
                onClicked: BluetoothState.setPowered(checked)
            }
        }

        // Adapter selector (only when multiple adapters exist)
        Flow {
            visible: BluetoothState.adapters.length > 1
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.xs

            Repeater {
                model: BluetoothState.adapters

                delegate: Rectangle {
                    id: adapterChip
                    required property var modelData
                    readonly property bool isCurrent: String(modelData.path ?? "") === BluetoothState.activeAdapterPath
                    height: 24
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
                        onTapped: BluetoothState.selectAdapter(String(adapterChip.modelData.path ?? ""))
                    }
                }
            }
        }

        // Inline pairing / authentication prompt
        Rectangle {
            visible: root.activePrompt !== null
            Layout.fillWidth: true
            implicitHeight: promptCol.implicitHeight + 20
            radius: root.themeColors.radiusMd
            color: root.themeColors.withAlpha(root.cAccent, 0.12)
            border.width: 1
            border.color: root.cAccent

            ColumnLayout {
                id: promptCol
                anchors.fill: parent
                anchors.margins: 10
                spacing: root.themeColors.spacingTokens.sm

                Text {
                    text: root.promptDescription(root.activePrompt)
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.body
                    font.weight: Font.Medium
                    wrapMode: Text.WordWrap
                    Layout.fillWidth: true
                }

                Text {
                    visible: root.activePrompt !== null && root.activePrompt.auth !== undefined
                        && (root.activePrompt.auth.kind === "request_confirmation"
                            || root.activePrompt.auth.kind === "display_passkey"
                            || root.activePrompt.auth.kind === "display_pin_code")
                    text: {
                        const auth = root.activePrompt?.auth
                        if (!auth) return ""
                        if (auth.kind === "display_pin_code")
                            return String(auth.pincode ?? "")
                        if (auth.kind === "display_passkey")
                            return root.formatPasskey(auth.passkey) + (Number(auth.entered ?? 0) > 0 ? "  (" + auth.entered + " digitados)" : "")
                        return root.formatPasskey(auth.passkey)
                    }
                    color: root.cAccent
                    font.family: root.themeColors.monoFontFamily
                    font.pixelSize: 22
                    font.weight: Font.Bold
                    font.letterSpacing: 3
                }

                Rectangle {
                    visible: root.activePrompt !== null && root.activePrompt.auth !== undefined
                        && (root.activePrompt.auth.kind === "request_pin_code"
                            || root.activePrompt.auth.kind === "request_passkey")
                    Layout.fillWidth: true
                    height: 32
                    radius: root.themeColors.radiusSm
                    color: root.cCard
                    border.width: 1
                    border.color: authInput.activeFocus ? root.cAccent : root.cBorder

                    TextInput {
                        id: authInput
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        verticalAlignment: TextInput.AlignVCenter
                        color: root.cForeground
                        font.family: root.themeColors.monoFontFamily
                        font.pixelSize: root.themeColors.typeTokens.body
                        text: root.authInputText
                        onTextChanged: root.authInputText = text
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: root.themeColors.spacingTokens.sm

                    Rectangle {
                        visible: root.activePrompt !== null && root.activePrompt.auth !== undefined
                            && root.activePrompt.auth.kind !== "display_pin_code"
                            && root.activePrompt.auth.kind !== "display_passkey"
                        height: 28
                        implicitWidth: acceptLabel.implicitWidth + 24
                        radius: root.themeColors.radiusSm
                        color: root.themeColors.withAlpha(root.cGreen, 0.22)
                        border.width: 1
                        border.color: root.cGreen

                        Text {
                            id: acceptLabel
                            anchors.centerIn: parent
                            text: "Confirmar"
                            color: root.cGreen
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }

                        TapHandler {
                            onTapped: {
                                const p = root.activePrompt
                                if (!p || !p.auth) return
                                const kind = String(p.auth.kind ?? "")
                                if (kind === "request_pin_code")
                                    BluetoothState.replyAuth(p.request_id, "pin_code", root.authInputText.trim())
                                else if (kind === "request_passkey")
                                    BluetoothState.replyAuth(p.request_id, "passkey", Math.max(0, Math.min(999999, parseInt(root.authInputText.trim(), 10) || 0)))
                                else
                                    BluetoothState.replyAuth(p.request_id, "accept")
                            }
                        }
                    }

                    Rectangle {
                        height: 28
                        implicitWidth: rejectLabel.implicitWidth + 24
                        radius: root.themeColors.radiusSm
                        color: root.themeColors.withAlpha(root.cRed, 0.16)
                        border.width: 1
                        border.color: root.cRed

                        Text {
                            id: rejectLabel
                            anchors.centerIn: parent
                            text: "Rejeitar"
                            color: root.cRed
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }

                        TapHandler {
                            onTapped: {
                                const p = root.activePrompt
                                if (p)
                                    BluetoothState.replyAuth(p.request_id, "reject")
                            }
                        }
                    }
                }
            }
        }

        // Error banner
        Rectangle {
            visible: BluetoothState.errorText.length > 0
            Layout.fillWidth: true
            implicitHeight: errRow.implicitHeight + 14
            radius: root.themeColors.radiusSm
            color: root.themeColors.withAlpha(root.cRed, 0.14)
            border.width: 1
            border.color: root.themeColors.withAlpha(root.cRed, 0.45)

            RowLayout {
                id: errRow
                anchors.fill: parent
                anchors.margins: 8
                spacing: root.themeColors.spacingTokens.sm

                Text {
                    text: BluetoothState.errorText
                    color: root.cRed
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    wrapMode: Text.WordWrap
                    Layout.fillWidth: true
                }

                Text {
                    text: "Fechar"
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    TapHandler { onTapped: BluetoothState.clearError() }
                }
            }
        }

        // Empty / disabled / unavailable states
        EmptyState {
            visible: !BluetoothState.available
            Layout.fillWidth: true
            Layout.preferredHeight: 160
            theme: root.themeColors
            tablerIcon: "bluetooth-off"
            title: BluetoothState.bluezAvailable ? "Nenhum adaptador Bluetooth encontrado" : "Serviço Bluetooth indisponível"
            subtitle: BluetoothState.bluezAvailable
                ? "Verifique se o adaptador está conectado ou desbloqueado (rfkill)."
                : "Verifique se o serviço bluetoothd (BlueZ) está ativo."
        }

        Rectangle {
            visible: BluetoothState.available && !BluetoothState.powered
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
                    text: "Bluetooth está desligado"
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
                        text: "Ligar Bluetooth"
                        color: root.cAccent
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    TapHandler { onTapped: BluetoothState.setPowered(true) }
                }
            }
        }

        // Main split-pane: device list + selected device details
        RowLayout {
            visible: BluetoothState.available && BluetoothState.powered
            Layout.fillWidth: true
            Layout.preferredHeight: 370
            spacing: root.themeColors.spacingTokens.md

            // Left: categorized device list
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 320
                radius: root.themeColors.radiusMd
                color: root.cCard
                border.width: 1
                border.color: root.cBorder
                clip: true

                Flickable {
                    id: deviceListFlick
                    anchors.fill: parent
                    anchors.margins: 8
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    contentWidth: width
                    contentHeight: listCol.implicitHeight

                    WheelKinetic { scrollTarget: deviceListFlick }

                    Column {
                        id: listCol
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.md

                        EmptyState {
                            visible: root.allVisibleDevices.length === 0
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

                        // Conectados
                        Column {
                            visible: root.filteredConnected.length > 0
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.xs

                            Text {
                                text: "CONECTADOS"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.5
                            }

                            Repeater {
                                model: root.filteredConnected

                                delegate: PopupListRow {
                                    id: cRow
                                    required property var modelData
                                    readonly property bool isSel: String(root.selectedDevice?.path ?? "") === String(cRow.modelData.path ?? "")
                                    readonly property var bat: BluetoothModel.batteryInfo(cRow.modelData)
                                    theme: root.themeColors
                                    rowHeight: 44
                                    active: cRow.isSel
                                    activeBorderColor: root.cAccent
                                    leadingTablerIcon: BluetoothModel.iconFor(cRow.modelData.category, cRow.modelData.icon, cRow.modelData.name)
                                    leadingIconColor: root.cAccent
                                    title: BluetoothModel.displayName(cRow.modelData)
                                    subtitle: cRow.bat ? "Conectado · " + cRow.bat.label : "Conectado"
                                    subtitleColor: cRow.bat && cRow.bat.status === "low" ? root.cRed : root.cAccent
                                    trailing: TablerIcon {
                                        visible: cRow.modelData.trusted === true
                                        width: root.themeColors.iconTokens.sm
                                        height: root.themeColors.iconTokens.sm
                                        iconName: "check"
                                        iconColor: root.cGreen
                                    }
                                    TapHandler {
                                        onTapped: {
                                            root.selectedDevicePath = String(cRow.modelData.path ?? "")
                                            root.pendingForgetPath = ""
                                            root.renamingPath = ""
                                        }
                                    }
                                }
                            }
                        }

                        // Conhecidos / Pareados
                        Column {
                            visible: root.filteredPaired.length > 0
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.xs

                            Text {
                                text: "CONHECIDOS"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.5
                            }

                            Repeater {
                                model: root.filteredPaired

                                delegate: PopupListRow {
                                    id: pRow
                                    required property var modelData
                                    readonly property bool isSel: String(root.selectedDevice?.path ?? "") === String(pRow.modelData.path ?? "")
                                    readonly property var op: BluetoothState.pendingOpFor(String(pRow.modelData.path ?? ""))
                                    theme: root.themeColors
                                    rowHeight: 42
                                    active: pRow.isSel
                                    activeBorderColor: root.cAccent
                                    leadingTablerIcon: BluetoothModel.iconFor(pRow.modelData.category, pRow.modelData.icon, pRow.modelData.name)
                                    leadingIconColor: root.cForeground
                                    title: BluetoothModel.displayName(pRow.modelData)
                                    subtitle: pRow.op
                                        ? BluetoothModel.opStatusLabel(pRow.op.kind)
                                        : (pRow.modelData.pairing ? "Pareando…" : (pRow.modelData.paired ? "Pareado" : "Conhecido"))
                                    subtitleColor: pRow.op || pRow.modelData.pairing ? root.cAccent : root.cSecondary
                                    TapHandler {
                                        onTapped: {
                                            root.selectedDevicePath = String(pRow.modelData.path ?? "")
                                            root.pendingForgetPath = ""
                                            root.renamingPath = ""
                                        }
                                    }
                                }
                            }
                        }

                        // Disponíveis
                        Column {
                            visible: root.filteredAvailable.length > 0
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.xs

                            Text {
                                text: "DISPONÍVEIS"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.5
                            }

                            Repeater {
                                model: root.filteredAvailable

                                delegate: PopupListRow {
                                    id: aRow
                                    required property var modelData
                                    readonly property bool isSel: String(root.selectedDevice?.path ?? "") === String(aRow.modelData.path ?? "")
                                    readonly property var op: BluetoothState.pendingOpFor(String(aRow.modelData.path ?? ""))
                                    theme: root.themeColors
                                    rowHeight: 40
                                    active: aRow.isSel
                                    activeBorderColor: root.cAccent
                                    leadingTablerIcon: BluetoothModel.iconFor(aRow.modelData.category, aRow.modelData.icon, aRow.modelData.name)
                                    leadingIconColor: root.cSecondary
                                    title: BluetoothModel.displayName(aRow.modelData)
                                    subtitle: aRow.op
                                        ? BluetoothModel.opStatusLabel(aRow.op.kind)
                                        : (aRow.modelData.rssi !== null && aRow.modelData.rssi !== undefined
                                           ? (BluetoothModel.categoryLabel(aRow.modelData.category) + " · " + aRow.modelData.rssi + " dBm")
                                           : BluetoothModel.categoryLabel(aRow.modelData.category))
                                    subtitleColor: aRow.op ? root.cAccent : root.cSecondary
                                    TapHandler {
                                        onTapped: {
                                            root.selectedDevicePath = String(aRow.modelData.path ?? "")
                                            root.pendingForgetPath = ""
                                            root.renamingPath = ""
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Right: selected device details & actions
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 300
                radius: root.themeColors.radiusMd
                color: root.cCard
                border.width: 1
                border.color: root.cBorder

                EmptyState {
                    visible: root.selectedDevice === null
                    anchors.centerIn: parent
                    width: parent.width - 24
                    theme: root.themeColors
                    tablerIcon: "bluetooth"
                    title: "Selecione um dispositivo"
                    subtitle: "Veja detalhes e ações rápidas aqui."
                }

                ColumnLayout {
                    id: detailCol
                    visible: root.selectedDevice !== null
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: root.themeColors.spacingTokens.md

                    readonly property var dev: root.selectedDevice
                    readonly property string devPath: String(detailCol.dev?.path ?? "")
                    readonly property var devOp: BluetoothState.pendingOpFor(detailCol.devPath)
                    readonly property var devBat: BluetoothModel.batteryInfo(detailCol.dev)
                    readonly property bool isRenaming: root.renamingPath === detailCol.devPath && detailCol.devPath.length > 0
                    readonly property bool isConfirmingForget: root.pendingForgetPath === detailCol.devPath && detailCol.devPath.length > 0

                    // Device header
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.sm

                        Rectangle {
                            width: 40
                            height: 40
                            radius: root.themeColors.radiusSm
                            color: detailCol.dev?.connected
                                ? root.themeColors.withAlpha(root.cAccent, 0.20)
                                : root.cCardHover

                            TablerIcon {
                                anchors.centerIn: parent
                                width: 22
                                height: 22
                                iconName: BluetoothModel.iconFor(detailCol.dev?.category, detailCol.dev?.icon, detailCol.dev?.name)
                                iconColor: detailCol.dev?.connected ? root.cAccent : root.cForeground
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2

                            Text {
                                text: BluetoothModel.displayName(detailCol.dev)
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.subtitle
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }

                            Text {
                                text: String(detailCol.dev?.address ?? "")
                                color: root.cSecondary
                                font.family: root.themeColors.monoFontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }
                    }

                    // Metadata badges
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
                                text: BluetoothModel.categoryLabel(detailCol.dev?.category)
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }

                        Rectangle {
                            visible: detailCol.devBat !== null
                            height: 22
                            implicitWidth: batText.implicitWidth + 14
                            radius: root.themeColors.radiusSm
                            color: root.themeColors.withAlpha(detailCol.devBat ? root.batteryColor(detailCol.devBat.status) : root.cGreen, 0.18)

                            Text {
                                id: batText
                                anchors.centerIn: parent
                                text: detailCol.devBat ? detailCol.devBat.label : ""
                                color: detailCol.devBat ? root.batteryColor(detailCol.devBat.status) : root.cGreen
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.Medium
                            }
                        }

                        Rectangle {
                            visible: detailCol.dev?.rssi !== null && detailCol.dev?.rssi !== undefined
                            height: 22
                            implicitWidth: rssiText.implicitWidth + 14
                            radius: root.themeColors.radiusSm
                            color: root.cCardHover

                            Text {
                                id: rssiText
                                anchors.centerIn: parent
                                text: "Sinal " + String(detailCol.dev?.rssi ?? "") + " dBm"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }

                        Rectangle {
                            visible: Boolean(detailCol.dev?.has_audio)
                            height: 22
                            implicitWidth: audioText.implicitWidth + 14
                            radius: root.themeColors.radiusSm
                            color: root.cCardHover

                            Text {
                                id: audioText
                                anchors.centerIn: parent
                                text: "Áudio"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }
                    }

                    // Primary operation button
                    Rectangle {
                        Layout.fillWidth: true
                        height: 34
                        radius: root.themeColors.radiusSm
                        opacity: detailCol.devOp && !detailCol.dev?.pairing ? 0.65 : 1.0
                        color: (detailCol.dev?.connected || detailCol.dev?.pairing)
                            ? root.themeColors.withAlpha(root.cRed, 0.18)
                            : root.themeColors.withAlpha(root.cAccent, 0.20)
                        border.width: 1
                        border.color: (detailCol.dev?.connected || detailCol.dev?.pairing) ? root.cRed : root.cAccent

                        Text {
                            anchors.centerIn: parent
                            text: detailCol.devOp
                                ? BluetoothModel.opStatusLabel(detailCol.devOp.kind)
                                : root.primaryHint
                            color: (detailCol.dev?.connected || detailCol.dev?.pairing) ? root.cRed : root.cAccent
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.body
                            font.weight: Font.DemiBold
                        }

                        TapHandler {
                            enabled: Boolean(detailCol.dev?.pairing) || detailCol.devOp === null
                            onTapped: root.activatePrimary()
                        }
                    }

                    // Explicit Trust toggle (never implied by pairing/connecting)
                    SettingToggleRow {
                        visible: Boolean(detailCol.dev?.paired || detailCol.dev?.connected || detailCol.dev?.trusted)
                        Layout.fillWidth: true
                        theme: root.themeColors
                        title: "Dispositivo confiável"
                        description: "Permite conexões automáticas iniciadas pelo dispositivo"
                        checked: Boolean(detailCol.dev?.trusted)
                        onToggleRequested: function(enabled) {
                            BluetoothState.setTrusted(detailCol.devPath, enabled)
                        }
                    }

                    // Rename inline
                    ColumnLayout {
                        visible: detailCol.dev !== null
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            visible: !detailCol.isRenaming
                            Layout.fillWidth: true
                            height: 30
                            radius: root.themeColors.radiusSm
                            color: renameHover.hovered ? root.cCardHover : "transparent"
                            border.width: 1
                            border.color: root.cBorder

                            Text {
                                anchors.centerIn: parent
                                text: "Renomear dispositivo"
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }

                            HoverHandler { id: renameHover }
                            TapHandler { onTapped: root.beginRename(detailCol.dev) }
                        }

                        RowLayout {
                            visible: detailCol.isRenaming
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
                                    id: renameInput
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
                                color: root.themeColors.withAlpha(root.cAccent, 0.22)
                                border.width: 1
                                border.color: root.cAccent

                                Text {
                                    id: saveRenameLabel
                                    anchors.centerIn: parent
                                    text: "Salvar"
                                    color: root.cAccent
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    font.weight: Font.DemiBold
                                }

                                TapHandler { onTapped: root.submitRename() }
                            }
                        }
                    }

                    Item { Layout.fillHeight: true }

                    // Forget device (always confirmed inline)
                    ColumnLayout {
                        visible: Boolean(detailCol.dev?.paired || detailCol.dev?.trusted || detailCol.dev?.connected)
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            visible: !detailCol.isConfirmingForget
                            Layout.fillWidth: true
                            height: 30
                            radius: root.themeColors.radiusSm
                            color: forgetHover.hovered ? root.themeColors.withAlpha(root.cRed, 0.16) : "transparent"
                            border.width: 1
                            border.color: root.themeColors.withAlpha(root.cRed, 0.40)

                            Text {
                                anchors.centerIn: parent
                                text: "Esquecer dispositivo"
                                color: root.cRed
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }

                            HoverHandler { id: forgetHover }
                            TapHandler {
                                onTapped: root.pendingForgetPath = detailCol.devPath
                            }
                        }

                        RowLayout {
                            visible: detailCol.isConfirmingForget
                            Layout.fillWidth: true
                            spacing: root.themeColors.spacingTokens.xs

                            Rectangle {
                                Layout.fillWidth: true
                                height: 30
                                radius: root.themeColors.radiusSm
                                color: root.themeColors.withAlpha(root.cRed, 0.24)
                                border.width: 1
                                border.color: root.cRed

                                Text {
                                    anchors.centerIn: parent
                                    text: "Confirmar remoção"
                                    color: root.cRed
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    font.weight: Font.DemiBold
                                }

                                TapHandler {
                                    onTapped: {
                                        BluetoothState.remove(detailCol.devPath)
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
                                    text: "Cancelar"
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
        }
    }
}

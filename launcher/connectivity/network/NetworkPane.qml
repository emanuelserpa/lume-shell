pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.components
import "../../../services/i18n/I18nLogic.js" as I18nLogic

Item {
    id: root

    required property var themeColors
    property string language: "pt_BR"
    function tr(key, params) { return I18nLogic.translate(root.language, key, params) }
    required property var networkState
    property bool active: false
    property string searchFilter: ""
    property string selectedKey: ""
    property string passwordInput: ""
    property bool showPassword: false
    property var passwordTarget: null
    readonly property bool passwordMode: root.passwordTarget !== null
    property string pendingForgetUuid: ""
    property bool showQr: false

    readonly property real preferredHeight: Math.max(460, bodyCol.implicitHeight + 16)

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cCard: root.themeColors.adaptiveCardSurface
    readonly property color cCardHover: root.themeColors.adaptiveCardHoverSurface
    readonly property color cBorder: root.themeColors.adaptiveCardBorder

    function matchesQuery(text) {
        const q = root.searchFilter
        if (q.length === 0)
            return true
        return String(text ?? "").toLowerCase().includes(q)
    }

    readonly property var wifiItems: {
        if (!root.networkState.wifiStateReady)
            return []
        const list = root.networkState.networks
        const out = []
        for (let i = 0; i < list.length; i++) {
            const net = list[i]
            if (!net)
                continue
            const ssid = String(net.ssid ?? "")
            if (ssid.length === 0)
                continue
            if (!root.matchesQuery(ssid))
                continue
            out.push({
                key: "wifi:" + ssid,
                kind: "wifi",
                ssid: ssid,
                signal: Number(net.signal ?? 0),
                security: String(net.security ?? ""),
                secure: Boolean(net.secure),
                active: root.networkState.activeType === "wifi" && ssid === root.networkState.activeSsid,
                saved: Boolean(net.saved),
                uuid: String(net.uuid ?? "")
            })
        }
        out.sort(function(a, b) {
            if (a.active !== b.active) return a.active ? -1 : 1
            if (a.saved !== b.saved) return a.saved ? -1 : 1
            if (a.signal !== b.signal) return b.signal - a.signal
            return a.ssid.toLowerCase().localeCompare(b.ssid.toLowerCase())
        })
        return out
    }

    readonly property var vpnItems: {
        const list = root.networkState.vpns
        const out = []
        for (let i = 0; i < list.length; i++) {
            const v = list[i]
            if (!v)
                continue
            const name = String(v.name ?? "")
            if (!root.matchesQuery(name))
                continue
            out.push({
                key: "vpn:" + String(v.uuid ?? name),
                kind: "vpn",
                name: name,
                uuid: String(v.uuid ?? ""),
                ctype: String(v.type ?? v.ctype ?? "VPN"),
                active: Boolean(v.active)
            })
        }
        return out
    }

    readonly property var ethernetItem: root.networkState.activeType === "ethernet"
        ? {
            key: "eth:" + root.networkState.activeDevice,
            kind: "ethernet",
            name: root.networkState.activeConnection.length > 0 ? root.networkState.activeConnection : "Ethernet",
            device: root.networkState.activeDevice,
            ip: root.networkState.activeIp,
            active: true
        }
        : null

    readonly property var selectableItems: {
        let items = []
        if (root.ethernetItem)
            items.push(root.ethernetItem)
        items = items.concat(root.wifiItems)
        items = items.concat(root.vpnItems)
        return items
    }

    readonly property var selectedItem: {
        const list = root.selectableItems
        if (list.length === 0)
            return null
        const found = list.find(function(it) { return it.key === root.selectedKey })
        return found ?? (root.selectedKey.length === 0 ? list[0] : null)
    }

    readonly property string primaryHint: {
        const item = root.selectedItem
        if (!item)
            return root.networkState.wifiEnabled ? "Buscar redes" : "Ligar Wi-Fi"
        if (item.kind === "ethernet")
            return "Desconectar"
        if (item.kind === "vpn")
            return item.active ? "Desconectar VPN" : "Conectar VPN"
        if (item.active)
            return "Desconectar"
        if (item.saved && item.uuid.length > 0)
            return "Conectar"
        if (!item.secure)
            return "Conectar"
        return root.passwordMode ? "Confirmar conexão" : "Conectar com senha"
    }

    signal searchFocusRequested()

    onActiveChanged: {
        root.networkState.setActiveHolder("connectivity-network", root.active)
        if (root.active) {
            root.pendingForgetUuid = ""
            root.cancelPassword()
            root.showQr = false
            root.networkState.refreshAll()
        } else {
            root.cancelPassword()
            root.showQr = false
        }
    }

    onSelectedKeyChanged: {
        root.pendingForgetUuid = ""
        root.cancelPassword()
    }

    onSelectedItemChanged: {
        if (root.passwordTarget && (!root.selectedItem
                || root.selectedItem.key !== root.passwordTarget.key
                || root.selectedItem.uuid !== root.passwordTarget.uuid
                || !root.selectedItem.secure || root.selectedItem.active))
            root.cancelPassword()
    }

    function cancelPassword() {
        root.passwordTarget = null
        root.passwordInput = ""
        root.showPassword = false
    }

    Component.onDestruction: {
        root.networkState.setActiveHolder("connectivity-network", false)
    }

    Connections {
        target: root.networkState
        function onPasswordConnectionSucceeded() {
            root.cancelPassword()
        }
        function onQrReady() {
            if (root.active)
                root.showQr = true
        }
    }

    function wifiIconFor(signal) {
        if (signal >= 60) return "bar-wifi"
        if (signal >= 40) return "bar-wifi-medium"
        if (signal >= 20) return "bar-wifi-low"
        return "bar-wifi-zero"
    }

    function moveSelection(delta) {
        const list = root.selectableItems
        if (list.length === 0)
            return
        const curKey = root.selectedItem ? root.selectedItem.key : ""
        const idx = list.findIndex(function(it) { return it.key === curKey })
        const nextIdx = idx < 0 ? 0 : (idx + delta + list.length) % list.length
        root.selectedKey = list[nextIdx].key
    }

    function activatePrimary() {
        if (!root.networkState.wifiStateReady || root.networkState.busy)
            return
        const item = root.selectedItem
        if (!item) {
            if (root.networkState.wifiEnabled)
                root.networkState.refreshScan()
            else
                root.networkState.setWifiEnabled(true)
            return
        }
        if (item.kind === "ethernet") {
            root.networkState.disconnectDevice(item.device, item.name)
            return
        }
        if (item.kind === "vpn") {
            root.networkState.setVpn(item.uuid, !item.active)
            return
        }
        if (item.active) {
            root.networkState.disconnectDevice(root.networkState.activeDevice, item.ssid)
            return
        }
        if (item.saved && item.uuid.length > 0) {
            root.networkState.connectSaved(item.uuid, item.ssid)
            return
        }
        if (!item.secure) {
            root.networkState.connectOpen(item.ssid)
            return
        }
        if (!root.passwordMode) {
            root.selectedKey = item.key
            root.passwordTarget = { key: item.key, ssid: item.ssid, uuid: item.uuid }
            root.passwordInput = ""
            root.showPassword = false
            Qt.callLater(function() {
                if (root.active && root.passwordTarget && root.passwordTarget.key === item.key)
                    passwordField.forceActiveFocus()
            })
            return
        }
        if (root.passwordTarget && root.passwordTarget.key === item.key
                && root.passwordTarget.uuid === item.uuid && root.passwordInput.length > 0) {
            if (root.networkState.connectPassword(root.passwordTarget.ssid,
                    root.passwordInput, root.passwordTarget.uuid)) {
                root.passwordInput = ""
                root.showPassword = false
            }
        }
    }

    ColumnLayout {
        id: bodyCol
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        spacing: root.themeColors.spacingTokens.md

        // Top controls
        RowLayout {
            Layout.fillWidth: true
            spacing: root.themeColors.spacingTokens.sm

            Item { Layout.fillWidth: true }

            Rectangle {
                visible: root.networkState.activeSsid.length > 0
                height: 28
                implicitWidth: qrBtnRow.implicitWidth + 16
                radius: root.themeColors.radiusSm
                color: root.showQr ? root.themeColors.withAlpha(root.cAccent, 0.20) : root.cCard
                border.width: 1
                border.color: root.showQr ? root.cAccent : root.cBorder

                Row {
                    id: qrBtnRow
                    anchors.centerIn: parent
                    spacing: root.themeColors.spacingTokens.xs

                    TablerIcon {
                        width: root.themeColors.iconTokens.smPlus
                        height: root.themeColors.iconTokens.smPlus
                        iconName: "network-qr"
                        iconColor: root.showQr ? root.cAccent : root.cForeground
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Text {
                        text: root.tr("netpane.qr_wifi")
                        color: root.showQr ? root.cAccent : root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.Medium
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                TapHandler {
                    onTapped: {
                        if (root.showQr)
                            root.showQr = false
                        else
                            root.networkState.requestQr()
                    }
                }
            }

            Rectangle {
                visible: root.networkState.wifiEnabled
                height: 28
                implicitWidth: scanRow.implicitWidth + 16
                radius: root.themeColors.radiusSm
                color: root.networkState.wifiScanLoading ? root.themeColors.withAlpha(root.cAccent, 0.20) : root.cCard
                border.width: 1
                border.color: root.networkState.wifiScanLoading ? root.cAccent : root.cBorder

                Row {
                    id: scanRow
                    anchors.centerIn: parent
                    spacing: root.themeColors.spacingTokens.xs

                    TablerIcon {
                        width: root.themeColors.iconTokens.smPlus
                        height: root.themeColors.iconTokens.smPlus
                        iconName: "bar-refresh"
                        iconColor: root.networkState.wifiScanLoading ? root.cAccent : root.cForeground
                        anchors.verticalCenter: parent.verticalCenter

                        RotationAnimation on rotation {
                            from: 0
                            to: 360
                            duration: 1200
                            loops: Animation.Infinite
                            running: root.themeColors.qmlAnimationsEnabled && root.active && root.networkState.wifiScanLoading
                        }
                    }

                    Text {
                        text: root.networkState.wifiScanLoading ? root.tr("network.scanning") : root.tr("network.scan_short")
                        color: root.networkState.wifiScanLoading ? root.cAccent : root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.Medium
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                TapHandler {
                    enabled: !root.networkState.wifiScanLoading
                    onTapped: root.networkState.refreshScan()
                }
            }

            PopupIconButton {
                width: 28
                height: 28
                theme: root.themeColors
                tablerIcon: "bar-settings"
                onClicked: root.networkState.openEditor()
            }

            MaterialSwitch {
                objectName: "network-wifi-switch"
                theme: root.themeColors
                checked: root.networkState.wifiEnabled
                enabled: root.networkState.wifiStateReady && !root.networkState.busy
                accessibleLabel: "Wi-Fi"
                onClicked: root.networkState.setWifiEnabled(checked)
            }
        }

        // Captive portal banner
        Rectangle {
            visible: root.networkState.portal
            Layout.fillWidth: true
            height: 36
            radius: root.themeColors.radiusSm
            color: root.themeColors.withAlpha(root.themeColors.yellow, 0.16)
            border.width: 1
            border.color: root.themeColors.yellow

            RowLayout {
                anchors.fill: parent
                anchors.margins: 8

                Text {
                    text: root.tr("netpane.portal")
                    color: root.themeColors.yellow
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    Layout.fillWidth: true
                }

                Text {
                    text: root.tr("common.open")
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                    TapHandler { onTapped: root.networkState.openPortal() }
                }
            }
        }

        // Error banner
        Rectangle {
            visible: networkErrorText.text.length > 0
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
                    id: networkErrorText
                    objectName: "network-error-text"
                    text: root.networkState.errorText || root.networkState.statusError || root.networkState.scanError
                    color: root.themeColors.red
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    wrapMode: Text.WordWrap
                    Layout.fillWidth: true
                }

                Text {
                    text: root.networkState.errorText.length > 0 ? root.tr("common.close") : root.tr("common.retry")
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    TapHandler {
                        onTapped: {
                            if (root.networkState.errorText.length > 0)
                                root.networkState.clearError()
                            else
                                root.networkState.refreshAll()
                        }
                    }
                }
            }
        }

        // Main split-pane
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 370
            spacing: root.themeColors.spacingTokens.md

            // Left: networks & VPN list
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
                            visible: root.selectableItems.length === 0
                            width: parent.width
                            height: 120
                            theme: root.themeColors
                            tablerIcon: root.networkState.wifiEnabled ? "bar-wifi" : "bar-wifi-zero"
                            objectName: "network-empty-state"
                            title: root.networkState.statusError.length > 0 ? root.tr("netpane.unavailable")
                                : !root.networkState.wifiStateReady ? root.tr("netpane.empty_loading_title")
                                : !root.networkState.wifiEnabled ? root.tr("netpane.empty_wifi_off_title")
                                : (root.networkState.wifiScanLoading ? root.tr("netpane.empty_scan_title") : root.tr("netpane.empty_none_title"))
                            subtitle: root.networkState.statusError.length > 0
                                ? root.tr("netpane.empty_error_sub")
                                : !root.networkState.wifiStateReady ? root.tr("netpane.empty_loading_sub")
                                : !root.networkState.wifiEnabled
                                ? root.tr("netpane.empty_wifi_off_sub")
                                : root.tr("netpane.empty_none_sub")
                        }

                        // Ethernet
                        Column {
                            visible: root.ethernetItem !== null
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.xs

                            Text {
                                text: root.tr("netpane.wired_section")
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.5
                            }

                            PopupListRow {
                                width: parent.width
                                theme: root.themeColors
                                rowHeight: 44
                                active: root.selectedItem?.key === root.ethernetItem?.key
                                activeBorderColor: root.cAccent
                                leadingTablerIcon: "bar-ethernet"
                                leadingIconColor: root.cAccent
                                title: root.ethernetItem ? root.ethernetItem.name : ""
                                subtitle: root.ethernetItem && root.ethernetItem.ip.length > 0
                                    ? root.tr("network.connected_ip", { ip: root.ethernetItem.ip })
                                    : root.tr("common.connected")
                                subtitleColor: root.cAccent
                                objectName: "network-ethernet-row"
                                interactionHandlers: TapHandler {
                                    onTapped: if (root.ethernetItem) root.selectedKey = root.ethernetItem.key
                                }
                            }
                        }

                        // Wi-Fi list
                        Column {
                            visible: root.wifiItems.length > 0
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.xs

                            Text {
                                text: root.tr("netpane.wifi_section")
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.5
                            }

                            Repeater {
                                model: root.wifiItems

                                delegate: PopupListRow {
                                    id: wRow
                                    required property var modelData
                                    width: parent.width
                                    theme: root.themeColors
                                    rowHeight: 42
                                    active: root.selectedItem?.key === wRow.modelData.key
                                    activeBorderColor: root.cAccent
                                    leadingTablerIcon: root.wifiIconFor(wRow.modelData.signal)
                                    leadingIconColor: wRow.modelData.active ? root.cAccent : root.cForeground
                                    title: wRow.modelData.ssid
                                    subtitle: (wRow.modelData.active ? "Conectado" : (wRow.modelData.saved ? "Salva" : (wRow.modelData.secure ? "Protegida" : "Aberta")))
                                        + " · " + wRow.modelData.signal + "%"
                                    subtitleColor: wRow.modelData.active ? root.cAccent : root.cSecondary
                                    trailing: TablerIcon {
                                        visible: wRow.modelData.secure
                                        width: root.themeColors.iconTokens.sm
                                        height: root.themeColors.iconTokens.sm
                                        iconName: "bar-lock"
                                        iconColor: wRow.modelData.active ? root.cAccent : root.cSecondary
                                    }
                                    objectName: "network-wifi-row-" + wRow.modelData.ssid
                                    interactionHandlers: TapHandler { onTapped: root.selectedKey = wRow.modelData.key }
                                }
                            }
                        }

                        // VPN list
                        Column {
                            visible: root.vpnItems.length > 0
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.xs

                            Text {
                                text: "VPN"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.5
                            }

                            Repeater {
                                model: root.vpnItems

                                delegate: PopupListRow {
                                    id: vRow
                                    required property var modelData
                                    width: parent.width
                                    theme: root.themeColors
                                    rowHeight: 42
                                    active: root.selectedItem?.key === vRow.modelData.key
                                    activeBorderColor: root.cAccent
                                    leadingTablerIcon: "bar-lock"
                                    leadingIconColor: vRow.modelData.active ? root.themeColors.green : root.cForeground
                                    title: vRow.modelData.name
                                    subtitle: vRow.modelData.active ? root.tr("netpane.vpn_active") : vRow.modelData.ctype
                                    subtitleColor: vRow.modelData.active ? root.themeColors.green : root.cSecondary
                                    objectName: "network-vpn-row-" + vRow.modelData.uuid
                                    interactionHandlers: TapHandler { onTapped: root.selectedKey = vRow.modelData.key }
                                }
                            }
                        }
                    }
                }
            }

            // Right: selected item details & actions
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 300
                radius: root.themeColors.radiusMd
                color: root.cCard
                border.width: 1
                border.color: root.cBorder

                // QR code view
                ColumnLayout {
                    visible: root.showQr && root.networkState.qrData !== null
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: root.themeColors.spacingTokens.sm

                    Text {
                        text: root.tr("netpane.share_wifi")
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.subtitle
                        font.weight: Font.DemiBold
                    }

                    Image {
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: 180
                        Layout.preferredHeight: 180
                        source: root.networkState.qrData && root.networkState.qrData.path
                            ? ("file://" + String(root.networkState.qrData.path) + "?g=" + root.networkState.qrGeneration)
                            : ""
                        cache: false
                        fillMode: Image.PreserveAspectFit
                    }

                    Text {
                        Layout.alignment: Qt.AlignHCenter
                        text: String(root.networkState.qrData?.ssid ?? "")
                        color: root.cAccent
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.body
                        font.weight: Font.Medium
                    }

                    Item { Layout.fillHeight: true }

                    Rectangle {
                        Layout.fillWidth: true
                        height: 30
                        radius: root.themeColors.radiusSm
                        color: root.cCardHover
                        border.width: 1
                        border.color: root.cBorder

                        Text {
                            anchors.centerIn: parent
                            text: root.tr("netpane.close_qr")
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                        }

                        TapHandler { onTapped: root.showQr = false }
                    }
                }

                EmptyState {
                    visible: !(root.showQr && root.networkState.qrData !== null) && root.selectedItem === null
                    anchors.centerIn: parent
                    width: parent.width - 24
                    theme: root.themeColors
                    tablerIcon: "bar-wifi"
                    title: root.tr("netpane.select_title")
                    subtitle: root.tr("netpane.select_subtitle")
                }

                ColumnLayout {
                    id: detailCol
                    visible: !(root.showQr && root.networkState.qrData !== null) && root.selectedItem !== null
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: root.themeColors.spacingTokens.md

                    readonly property var item: root.selectedItem
                    readonly property bool isWifi: item?.kind === "wifi"
                    readonly property bool isVpn: item?.kind === "vpn"
                    readonly property bool isEth: item?.kind === "ethernet"
                    readonly property bool isConfirmingForget: isWifi
                        && String(item?.uuid ?? "").length > 0
                        && root.pendingForgetUuid === String(item?.uuid ?? "")

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.sm

                        Rectangle {
                            width: 40
                            height: 40
                            radius: root.themeColors.radiusSm
                            color: detailCol.item?.active
                                ? root.themeColors.withAlpha(root.cAccent, 0.20)
                                : root.cCardHover

                            TablerIcon {
                                anchors.centerIn: parent
                                width: 22
                                height: 22
                                iconName: detailCol.isEth
                                    ? "bar-ethernet"
                                    : (detailCol.isVpn ? "bar-lock" : root.wifiIconFor(Number(detailCol.item?.signal ?? 0)))
                                iconColor: detailCol.item?.active ? root.cAccent : root.cForeground
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2

                            Text {
                                text: String(detailCol.isWifi ? detailCol.item?.ssid : (detailCol.item?.name ?? ""))
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.subtitle
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }

                            Text {
                                text: detailCol.item?.active
                                    ? (root.networkState.activeIp.length > 0 && !detailCol.isVpn ? "Conectado · " + root.networkState.activeIp : "Conectado")
                                    : (detailCol.isWifi && detailCol.item?.saved ? "Rede salva" : (detailCol.isVpn ? "VPN desconectada" : "Disponível"))
                                color: detailCol.item?.active ? root.cAccent : root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }
                    }

                    Flow {
                        visible: detailCol.isWifi
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            height: 22
                            implicitWidth: sigTxt.implicitWidth + 14
                            radius: root.themeColors.radiusSm
                            color: root.cCardHover

                            Text {
                                id: sigTxt
                                anchors.centerIn: parent
                                text: root.tr("netpane.signal", { pct: String(detailCol.item?.signal ?? 0) })
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }

                        Rectangle {
                            height: 22
                            implicitWidth: secTxt.implicitWidth + 14
                            radius: root.themeColors.radiusSm
                            color: root.cCardHover

                            Text {
                                id: secTxt
                                anchors.centerIn: parent
                                text: detailCol.item?.secure
                                    ? (String(detailCol.item?.security ?? "").length > 0 ? String(detailCol.item.security) : "Segura")
                                    : "Aberta"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }

                        Rectangle {
                            visible: Boolean(detailCol.item?.active) && root.networkState.activeFreq.length > 0
                            height: 22
                            implicitWidth: freqTxt.implicitWidth + 14
                            radius: root.themeColors.radiusSm
                            color: root.cCardHover

                            Text {
                                id: freqTxt
                                anchors.centerIn: parent
                                text: root.networkState.activeFreq
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }
                        }
                    }

                    // Inline password input for secured unsaved Wi-Fi
                    ColumnLayout {
                        visible: detailCol.isWifi && root.passwordMode && !detailCol.item?.active
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            Layout.fillWidth: true
                            height: 32
                            radius: root.themeColors.radiusSm
                            color: root.cCardHover
                            border.width: 1
                            border.color: root.cAccent

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                spacing: 4

                                TextInput {
                                    id: passwordField
                                    objectName: "network-password-input"
                                    Layout.fillWidth: true
                                    verticalAlignment: TextInput.AlignVCenter
                                    color: root.cForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    echoMode: root.showPassword ? TextInput.Normal : TextInput.Password
                                    text: root.passwordInput
                                    onTextChanged: root.passwordInput = text
                                    onAccepted: root.activatePrimary()
                                    Keys.onEscapePressed: {
                                        root.cancelPassword()
                                        root.searchFocusRequested()
                                    }
                                }

                                Text {
                                    text: root.showPassword ? root.tr("common.hide") : root.tr("common.view")
                                    color: root.cAccent
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    TapHandler { onTapped: root.showPassword = !root.showPassword }
                                }
                            }
                        }
                    }

                    // Primary button
                    Rectangle {
                        Layout.fillWidth: true
                        height: 34
                        radius: root.themeColors.radiusSm
                        opacity: root.networkState.busy ? 0.6 : 1.0
                        color: detailCol.item?.active
                            ? root.themeColors.withAlpha(root.themeColors.red, 0.18)
                            : root.themeColors.withAlpha(root.cAccent, 0.20)
                        border.width: 1
                        border.color: detailCol.item?.active ? root.themeColors.red : root.cAccent

                        Text {
                            anchors.centerIn: parent
                            text: root.networkState.busy ? root.tr("common.wait") : root.primaryHint
                            color: detailCol.item?.active ? root.themeColors.red : root.cAccent
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.body
                            font.weight: Font.DemiBold
                        }

                        TapHandler {
                            enabled: !root.networkState.busy
                            onTapped: root.activatePrimary()
                        }
                    }

                    Item { Layout.fillHeight: true }

                    // Forget saved Wi-Fi profile (2-step confirmation)
                    ColumnLayout {
                        visible: detailCol.isWifi && Boolean(detailCol.item?.saved) && String(detailCol.item?.uuid ?? "").length > 0
                        Layout.fillWidth: true
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            visible: !detailCol.isConfirmingForget
                            Layout.fillWidth: true
                            height: 30
                            radius: root.themeColors.radiusSm
                            color: forgetHover.hovered ? root.themeColors.withAlpha(root.themeColors.red, 0.16) : "transparent"
                            border.width: 1
                            border.color: root.themeColors.withAlpha(root.themeColors.red, 0.40)

                            Text {
                                anchors.centerIn: parent
                                text: root.tr("netpane.forget")
                                color: root.themeColors.red
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                            }

                            HoverHandler { id: forgetHover }
                            TapHandler {
                                onTapped: root.pendingForgetUuid = String(detailCol.item?.uuid ?? "")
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
                                color: root.themeColors.withAlpha(root.themeColors.red, 0.24)
                                border.width: 1
                                border.color: root.themeColors.red

                                Text {
                                    anchors.centerIn: parent
                                    text: root.tr("common.confirm_remove")
                                    color: root.themeColors.red
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    font.weight: Font.DemiBold
                                }

                                TapHandler {
                                    onTapped: {
                                        root.networkState.forgetConnection(String(detailCol.item?.uuid ?? ""), String(detailCol.item?.ssid ?? ""))
                                        root.pendingForgetUuid = ""
                                    }
                                }
                            }

                            Rectangle {
                                height: 30
                                implicitWidth: cancelForget.implicitWidth + 16
                                radius: root.themeColors.radiusSm
                                color: root.cCardHover
                                border.width: 1
                                border.color: root.cBorder

                                Text {
                                    id: cancelForget
                                    anchors.centerIn: parent
                                    text: root.tr("common.cancel")
                                    color: root.cForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                }

                                TapHandler { onTapped: root.pendingForgetUuid = "" }
                            }
                        }
                    }

                    // Advanced NM editor link
                    Rectangle {
                        Layout.fillWidth: true
                        height: 28
                        radius: root.themeColors.radiusSm
                        color: "transparent"
                        border.width: 1
                        border.color: root.cBorder

                        Text {
                            anchors.centerIn: parent
                            text: root.tr("netpane.advanced_editor")
                            color: root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                        }

                        TapHandler { onTapped: root.networkState.openEditor() }
                    }
                }
            }
        }
    }
}

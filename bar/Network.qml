import QtQuick
import Quickshell
import qs.components
import qs.services

Item {
    id: root

    required property var theme
    property bool plain: false
    property var launcherController: null

    implicitWidth: root.theme ? root.theme.barIndicatorSize : pill.implicitWidth
    implicitHeight: root.theme ? root.theme.pillHeight : 25

    property Item popupTarget: null
    property Item popupActivationTarget: null
    readonly property bool popupVisible: popup.visible

    readonly property string networkType: NetworkState.activeType
    readonly property string activeSsid: NetworkState.activeSsid
    readonly property bool wifiEnabled: NetworkState.wifiEnabled
    readonly property bool hasConnection: NetworkState.hasConnection
    readonly property bool vpnActive: NetworkState.vpnActive
    readonly property string activeVpnNames: NetworkState.activeVpnNames
    readonly property string wifiIcon: {
        if (!root.hasConnection) return "bar-wifi-zero"
        const sig = NetworkState.activeSignal
        if (sig >= 60) return "bar-wifi"
        if (sig >= 40) return "bar-wifi-medium"
        if (sig >= 20) return "bar-wifi-low"
        return "bar-wifi-zero"
    }

    function refreshState() {
        NetworkState.refreshState()
    }

    function refreshScan() {
        NetworkState.refreshScan()
    }

    function refreshPopup() {
        NetworkState.refreshAll()
    }

    function openPopup(targetItem) {
        root.popupActivationTarget = targetItem ?? null
        if (passwordDialog.visible)
            passwordDialog.visible = false
        if (!popup.visible) {
            popup.visible = true
            NetworkState.refreshAll()
        }
    }

    function togglePopup(targetItem) {
        if (popup.visible)
            popup.visible = false
        else
            root.openPopup(targetItem)
    }

    function openNetworkStudio() {
        popup.visible = false
        if (root.launcherController && typeof root.launcherController.openWithPrefix === "function")
            root.launcherController.openWithPrefix(":rede ")
        else
            Quickshell.execDetached(["quickshell", "ipc", "--path", Quickshell.shellDir, "call", "spotlight", "network"])
    }

    Connections {
        target: NetworkState
        function onQrReady(data) {
            if (popup.visible) {
                popup.qrData = data
                popup.showQr = true
            }
        }
        function onPasswordConnectionSucceeded() {
            passwordDialog.visible = false
        }
    }

    Pill {
        id: pill
        anchors.fill: parent
        theme: root.theme
        plain: root.plain
        text: ""
        tablerIcon: root.networkType === "ethernet" ? "bar-ethernet" : root.wifiIcon
        iconSize: root.theme.barIconSize
        fontPixelSize: root.theme.iconTokens.lg
        textColor: root.hasConnection || root.vpnActive
                   ? root.theme.surfaceForeground
                   : root.theme.surfaceVariantForeground
        iconColor: root.hasConnection || root.vpnActive
                   ? (root.theme.hasFunctionalAccents ? root.theme.networkAccent : root.theme.surfaceForeground)
                   : root.theme.surfaceVariantForeground
        highlighted: popup.visible

        tooltipText: {
            if (NetworkState.statusError.length > 0)
                return NetworkState.statusError
            if (!NetworkState.wifiStateReady)
                return I18n.t("bar.network.loading")
            const baseTooltip = root.networkType === "ethernet"
                                ? I18n.t("bar.network.ethernet_connected")
                                : (root.activeSsid.length > 0
                                   ? I18n.t("bar.network.wifi_connected", { ssid: root.activeSsid })
                                   : (root.wifiEnabled ? I18n.t("bar.network.wifi_available") : I18n.t("bar.network.wifi_off")))
            if (!root.vpnActive)
                return baseTooltip
            const vpnDesc = root.activeVpnNames.length > 0
                            ? I18n.t("bar.network.vpn_named", { name: root.activeVpnNames })
                            : I18n.t("bar.network.vpn_connected")
            return baseTooltip + " • " + vpnDesc
        }

        TablerIcon {
            visible: root.vpnActive
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: root.theme.spacingTokens.micro
            anchors.bottomMargin: root.theme.spacingTokens.micro
            width: root.theme.iconTokens.xs
            height: root.theme.iconTokens.xs
            iconName: "bar-lock"
            iconColor: root.theme.green
            z: 2
        }

        NetworkPopup {
            id: popup
            theme: root.theme
            target: root.popupActivationTarget
                    ? root.popupActivationTarget
                    : (root.popupTarget ? root.popupTarget : pill)
            networkData: NetworkState.popupData
            wifiStateReady: NetworkState.wifiStateReady
            wifiScanLoading: NetworkState.wifiScanLoading
            queryError: NetworkState.statusError || NetworkState.scanError
            errorText: NetworkState.errorText
            errorTarget: NetworkState.errorTarget
            busy: NetworkState.busy
            busyTarget: NetworkState.busyTarget

            onRefreshRequested: NetworkState.refreshAll()
            onWifiToggleRequested: function(enabled) { NetworkState.setWifiEnabled(enabled) }
            onDisconnectRequested: function(device) { NetworkState.disconnectDevice(device, NetworkState.activeSsid) }
            onConnectRequested: function(ssid, uuid, saved, secure) {
                if (saved && uuid.length > 0) {
                    NetworkState.connectSaved(uuid, ssid)
                } else if (!secure) {
                    NetworkState.connectOpen(ssid)
                } else {
                    popup.visible = false
                    Qt.callLater(function() { passwordDialog.openFor(ssid) })
                }
            }
            onPasswordPromptRequested: function(ssid, uuid) {
                popup.visible = false
                Qt.callLater(function() { passwordDialog.openFor(ssid, uuid) })
            }
            onQrRequested: NetworkState.requestQr()
            onCopyRequested: function(text) { NetworkState.copyText(text) }
            onOpenPortalRequested: NetworkState.openPortal()
            onVpnToggleRequested: function(uuid, enabled) { NetworkState.setVpn(uuid, enabled) }
            onSettingsRequested: root.openNetworkStudio()
            onVisibleChanged: {
                NetworkState.setActiveHolder("network-popup", visible)
                if (!visible)
                    root.popupActivationTarget = null
            }
        }

        NetworkPasswordDialog {
            id: passwordDialog
            theme: root.theme
            target: pill
            errorText: NetworkState.errorTarget === "wifi:" + ssid ? NetworkState.errorText : ""
            busy: NetworkState.busy && NetworkState.busyTarget === "wifi:" + ssid
            onConnectRequested: function(ssid, password) {
                NetworkState.connectPassword(ssid, password, passwordDialog.uuid)
            }
        }

        mouseArea.onClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton) {
                if (passwordDialog.visible) {
                    passwordDialog.visible = false
                    return
                }
                const opening = !popup.visible
                popup.visible = opening
                if (opening)
                    NetworkState.refreshAll()
            } else if (mouse.button === Qt.MiddleButton) {
                NetworkState.setWifiEnabled(!root.wifiEnabled)
            } else if (mouse.button === Qt.RightButton) {
                NetworkState.refreshAll()
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import "../../launcher/connectivity/network" as NetworkUi

TestCase {
    id: testCase
    name: "NetworkPane"
    when: windowShown
    width: 940
    height: 560
    visible: true

    readonly property var testTheme: ({
        surfaceForeground: "#eeeeee", surfaceVariantForeground: "#aaaaaa",
        foreground: "#eeeeee", offWhite: "#dddddd", primary: "#89b4fa",
        primaryForeground: "#111111", accent: "#89b4fa",
        adaptiveCardSurface: "#222222", adaptiveCardHoverSurface: "#333333",
        adaptiveCardBorder: "#444444", glassCardSurface: "#222222",
        glassHoverSurface: "#333333", glassActiveSurface: "#444444",
        glassBorderSubtle: "#444444", borderSubtle: "#444444", surfaceContainerHighest: "#333333", outline: "#aaaaaa",
        red: "#ff8888", green: "#88ff88", yellow: "#ffff88",
        radiusSm: 6, radiusMd: 10, radiusButton: 6,
        fontFamily: "Sans", nerdFontFamily: "Sans",
        qmlAnimationsEnabled: false, motionFast: 0, motionStandard: 0,
        motionPress: 0, motionPressScale: 1, motionEasing: Easing.Linear,
        spacingTokens: { micro: 2, xs: 4, sm: 6, md: 10 },
        iconTokens: { sm: 12, smPlus: 14, mdPlus: 16, lg: 20, hero: 32 },
        typeTokens: { meta: 10, caption: 11, body: 13, subtitle: 16 },
        popupInsets: { compact: 8 },
        withAlpha: function(color, alpha) { return color },
        stateLayer: function(color, state) { return "transparent" }
    })

    QtObject {
        id: backend
        property bool wifiStateReady: true
        property bool wifiEnabled: true
        property bool wifiScanLoading: false
        property bool busy: false
        property string errorText: ""
        property string statusError: ""
        property string scanError: ""
        property string activeType: "none"
        property string activeSsid: ""
        property string activeDevice: "wlan0"
        property string activeConnection: ""
        property string activeIp: ""
        property string activeFreq: ""
        property bool portal: false
        property var qrData: null
        property int qrGeneration: 0
        property var networks: []
        property var vpns: []
        property var calls: []
        signal passwordConnectionSucceeded(string ssid)
        signal qrReady(var data)
        function record(action, args) {
            calls = calls.concat([{ action: action, args: args }])
            return true
        }
        function setActiveHolder(holder, active) {}
        function refreshAll() {}
        function refreshScan() { return record("scan", []) }
        function connectPassword(ssid, password, uuid) { return record("password", [ssid, password, uuid]) }
        function connectSaved(uuid, ssid) { return record("saved", [uuid, ssid]) }
        function connectOpen(ssid) { return record("open", [ssid]) }
        function disconnectDevice(device, label) { return record("disconnect", [device, label]) }
        function setWifiEnabled(enabled) { return record("wifi", [enabled]) }
    }

    Item {
        anchors.fill: parent

        TextInput {
            id: search
            width: parent.width
            height: 30
            text: ":rede "
            Keys.onReturnPressed: panel.activatePrimary()
        }

        NetworkUi.NetworkPane {
            id: panel
            y: 32
            width: parent.width
            height: parent.height - y
            themeColors: testCase.testTheme
            networkState: backend
        }
    }

    function networks() {
        return [
            { ssid: "A", signal: 80, secure: true, saved: false, uuid: "", active: false },
            { ssid: "B", signal: 60, secure: true, saved: false, uuid: "", active: false }
        ]
    }

    function init() {
        panel.active = false
        panel.selectedKey = ""
        panel.searchFilter = ""
        backend.wifiStateReady = true
        backend.wifiEnabled = true
        backend.busy = false
        backend.errorText = ""
        backend.statusError = ""
        backend.scanError = ""
        backend.activeType = "none"
        backend.activeSsid = ""
        backend.activeDevice = "wlan0"
        backend.activeConnection = ""
        backend.activeIp = ""
        backend.networks = networks()
        backend.vpns = []
        backend.calls = []
        panel.active = true
        search.text = ":rede "
        search.forceActiveFocus()
        waitForRendering(panel)
    }

    function test_rowsSelectWifiVpnAndEthernet() {
        backend.vpns = [{ uuid: "vpn-id", name: "VPN", active: false }]
        backend.activeType = "ethernet"
        backend.activeConnection = "Wired"
        backend.activeDevice = "eth0"
        waitForRendering(panel)
        const names = ["network-wifi-row-B", "network-vpn-row-vpn-id", "network-ethernet-row"]
        const keys = ["wifi:B", "vpn:vpn-id", "eth:eth0"]
        for (let i = 0; i < names.length; ++i) {
            const row = findChild(panel, names[i])
            verify(row !== null)
            mouseClick(row, row.width / 2, row.height / 2)
            compare(panel.selectedKey, keys[i])
            waitForRendering(panel)
        }
    }

    function test_enterFocusesPasswordAndSubmitsOnlyToChosenNetwork() {
        panel.selectedKey = "wifi:A"
        keyClick(Qt.Key_Return)
        compare(panel.passwordMode, true)
        const password = findChild(panel, "network-password-input")
        verify(password !== null)
        tryCompare(password, "activeFocus", true)
        keyClick(Qt.Key_X)
        keyClick(Qt.Key_Y)
        compare(search.text, ":rede ")
        compare(panel.passwordInput, "xy")
        keyClick(Qt.Key_Return)
        compare(backend.calls.length, 1)
        compare(backend.calls[0].action, "password")
        compare(backend.calls[0].args[0], "A")
        compare(backend.calls[0].args[1], "xy")
        compare(panel.passwordInput, "")
        compare(password.text, "")
    }

    function test_disappearingTargetCancelsPassword_data() {
        return [{ tag: "scan", filter: false }, { tag: "filter", filter: true }]
    }

    function test_disappearingTargetCancelsPassword(data) {
        panel.selectedKey = "wifi:A"
        panel.activatePrimary()
        panel.passwordInput = "sample-password"
        if (data.filter)
            panel.searchFilter = "b"
        else
            backend.networks = [networks()[1]]
        compare(panel.selectedItem, null)
        compare(panel.passwordMode, false)
        compare(panel.passwordInput, "")
        panel.activatePrimary()
        verify(backend.calls.every(function(call) { return call.action !== "password" }))
    }

    function test_replacedProfileCancelsPasswordEvenWithSameSsid() {
        panel.selectedKey = "wifi:A"
        panel.activatePrimary()
        panel.passwordInput = "sample-password"
        backend.networks = [{ ssid: "A", signal: 80, secure: true, saved: true, uuid: "new-profile" }]
        compare(panel.passwordMode, false)
        compare(panel.passwordInput, "")
    }

    function test_staleScanCannotDisconnectCurrentConnection_data() {
        return [{ tag: "wifi", type: "wifi", ssid: "B", device: "wlan0" },
                { tag: "ethernet", type: "ethernet", ssid: "Wired", device: "eth0" }]
    }

    function test_staleScanCannotDisconnectCurrentConnection(data) {
        backend.networks = [{ ssid: "A", signal: 80, secure: true, saved: true,
                              uuid: "profile-A", active: true }]
        backend.activeType = data.type
        backend.activeSsid = data.ssid
        backend.activeDevice = data.device
        panel.selectedKey = "wifi:A"
        compare(panel.selectedItem.active, false)
        panel.activatePrimary()
        compare(backend.calls.length, 1)
        compare(backend.calls[0].action, "saved")
        compare(backend.calls[0].args[0], "profile-A")
    }

    function test_backendFailureIsNotPresentedAsRadioOff() {
        backend.statusError = "Não foi possível consultar o estado da rede."
        backend.wifiStateReady = false
        backend.wifiEnabled = false
        compare(panel.wifiItems.length, 0)
        const empty = findChild(panel, "network-empty-state")
        compare(empty.title, "Rede indisponível")
        const message = findChild(panel, "network-error-text")
        verify(message.visible)
        compare(message.text, backend.statusError)
        compare(findChild(panel, "network-wifi-switch").enabled, false)
        panel.activatePrimary()
        compare(backend.calls.length, 0)
        backend.statusError = ""
        backend.wifiStateReady = true
        backend.wifiEnabled = true
        compare(findChild(panel, "network-wifi-switch").enabled, true)
        verify(!message.visible)
    }

    function test_liveStatusAllowsDisconnectEvenWhenScanSaysInactive() {
        backend.activeType = "wifi"
        backend.activeSsid = "A"
        panel.selectedKey = "wifi:A"
        compare(panel.selectedItem.active, true)
        panel.activatePrimary()
        compare(backend.calls.length, 1)
        compare(backend.calls[0].action, "disconnect")
        compare(backend.calls[0].args[0], "wlan0")
    }

    function test_closeClearsPasswordAndPendingFocus() {
        panel.activatePrimary()
        panel.passwordInput = "sample-password"
        panel.active = false
        compare(panel.passwordMode, false)
        compare(panel.passwordInput, "")
        wait(0)
        verify(!findChild(panel, "network-password-input").activeFocus)
    }

    function test_emptyStateFollowsLanguage() {
        backend.networks = []
        backend.activeType = "none"
        backend.activeSsid = ""
        backend.statusError = ""
        const empty = findChild(panel, "network-empty-state")
        verify(empty !== null)

        panel.language = "en_US"
        backend.wifiStateReady = false
        compare(empty.title, "Loading network state…")
        compare(empty.subtitle, "Waiting for service response")

        backend.wifiStateReady = true
        backend.wifiEnabled = false
        compare(empty.title, "Wi-Fi is turned off")
        compare(empty.subtitle, "Turn on Wi-Fi or connect an Ethernet cable")

        backend.wifiEnabled = true
        backend.wifiScanLoading = true
        compare(empty.title, "Scanning for networks…")

        backend.wifiScanLoading = false
        compare(empty.title, "No networks found")
        compare(empty.subtitle, "Click Scan to refresh the list")

        panel.language = "pt_BR"
        compare(empty.title, "Nenhuma rede encontrada")
        compare(empty.subtitle, "Clique em Buscar para atualizar a lista")
    }
}

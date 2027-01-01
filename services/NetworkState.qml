pragma Singleton
pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import qs.components
import "CommandResult.js" as CommandResult
import "NetworkActionLogic.js" as NetworkActionLogic

Singleton {
    id: root

    property var activeHolders: ({})
    readonly property bool hasActiveHolders: Object.keys(root.activeHolders).length > 0

    property string pendingInput: ""
    property bool wifiScanLoading: false
    property string lastCompletedAction: ""
    property bool lastActionOk: false
    property var qrData: null
    property int qrGeneration: 0

    property alias errorText: actionFeedback.errorText
    property alias errorTarget: actionFeedback.errorTarget
    property alias busyTarget: actionFeedback.busyTarget
    property alias busy: actionFeedback.busy

    ActionFeedback { id: actionFeedback }

    readonly property var networkData: networkState.result.data
    readonly property bool wifiStateReady: networkState.generation > 0 && networkState.result.ok
    readonly property string statusError: networkState.generation > 0 && !networkState.result.ok
        ? "Não foi possível consultar o estado da rede." : ""
    readonly property string scanError: networkScan.generation > 0 && !networkScan.result.ok
        ? "Não foi possível buscar redes Wi-Fi." : ""
    readonly property bool wifiEnabled: Boolean(networkData.wifi_enabled)
    readonly property string activeSsid: String(networkData.active_ssid ?? "").trim()
    readonly property string activeConnection: String(networkData.active_connection ?? "")
    readonly property string activeDevice: String(networkData.active_device ?? "")
    readonly property string activeType: String(networkData.active_type ?? "none")
    readonly property string activeIp: String(networkData.active_ip ?? "")
    readonly property int activeSignal: Number(networkData.active_signal ?? 0)
    readonly property string activeFreq: String(networkData.active_freq ?? "")
    readonly property real rxBytes: Number(networkData.rx_bytes ?? 0)
    readonly property real txBytes: Number(networkData.tx_bytes ?? 0)
    readonly property bool portal: Boolean(networkData.portal)
    readonly property var networks: Array.isArray(networkScan.result.data?.networks)
        ? networkScan.result.data.networks
        : []
    readonly property var vpns: Array.isArray(networkData.vpns) ? networkData.vpns : []
    readonly property var activeVpns: root.vpns.filter(function(v) { return Boolean(v?.active) })
    readonly property bool vpnActive: root.activeVpns.length > 0
    readonly property string activeVpnNames: root.activeVpns
        .map(function(v) { return String(v?.name ?? "") })
        .filter(function(name) { return name.length > 0 })
        .join(", ")
    readonly property bool hasConnection: root.activeSsid.length > 0 || root.activeType === "ethernet"

    readonly property var popupData: ({
        text: networkData.text ?? "",
        tooltip: networkData.tooltip ?? "",
        wifi_enabled: root.wifiEnabled,
        active_ssid: root.activeSsid,
        active_connection: root.activeConnection,
        active_device: root.activeDevice,
        active_type: root.activeType,
        active_ip: root.activeIp,
        active_signal: root.activeSignal,
        active_freq: root.activeFreq,
        rx_bytes: root.rxBytes,
        tx_bytes: root.txBytes,
        portal: root.portal,
        networks: root.networks,
        vpns: root.vpns,
        status: root.statusError.length > 0 ? "error" : (networkData.status ?? "ok")
    })

    signal passwordConnectionSucceeded(string ssid)
    signal qrReady(var data)

    CommandJson {
        id: networkState
        objectName: "network-state-query"
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "network-status"]
        interval: root.hasActiveHolders ? 2000 : 8000
    }

    // Explicit-only Wi-Fi scan: never triggered automatically while idle.
    CommandJson {
        id: networkScan
        objectName: "network-scan-query"
        command: [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "network-status",
            "--scan"
        ]
        interval: 0
        autoStart: false
        onGenerationChanged: root.wifiScanLoading = false
    }

    function setActiveHolder(holderId, active) {
        const key = String(holderId ?? "").trim()
        if (key.length === 0)
            return
        const next = Object.assign({}, root.activeHolders)
        if (active)
            next[key] = true
        else
            delete next[key]
        root.activeHolders = next
    }

    function refreshState() {
        networkState.refresh()
    }

    function refreshScan() {
        root.wifiScanLoading = true
        networkScan.refresh()
    }

    function refreshAll() {
        root.refreshState()
        root.refreshScan()
    }

    function clearError() {
        actionFeedback.clearError()
    }

    function clearQr() {
        root.qrData = null
    }

    function runAction(args, quiet, target, input) {
        if (actionProc.running)
            return false
        root.pendingInput = input === undefined ? "" : String(input)
        actionFeedback.begin(target, quiet)
        actionProc.command = [
            "python3",
            Quickshell.shellDir + "/scripts/network-action.py"
        ].concat(args)
        actionProc.running = true
        return true
    }

    function setWifiEnabled(enabled) {
        return root.runAction([enabled ? "wifi-on" : "wifi-off"], false, "__wifi__")
    }

    function disconnectDevice(device, targetLabel) {
        return root.runAction(["disconnect", String(device ?? "")], false, "wifi:" + String(targetLabel ?? root.activeSsid))
    }

    function connectSaved(uuid, ssid) {
        return root.runAction(["connect-saved", String(uuid ?? "")], false, "wifi:" + String(ssid ?? ""))
    }

    function connectOpen(ssid) {
        return root.runAction(["connect-open", String(ssid ?? "")], false, "wifi:" + String(ssid ?? ""))
    }

    function connectPassword(ssid, password, uuid) {
        const cleanSsid = String(ssid ?? "")
        const cleanUuid = String(uuid ?? "")
        const args = cleanUuid.length > 0
            ? ["connect-password", cleanSsid, cleanUuid]
            : ["connect-password", cleanSsid]
        // Passwords always travel via stdin, never argv.
        return root.runAction(args, false, "wifi:" + cleanSsid, String(password ?? ""))
    }

    function forgetConnection(uuid, targetLabel) {
        return root.runAction(["forget", String(uuid ?? "")], false, "wifi:" + String(targetLabel ?? uuid))
    }

    function setVpn(uuid, enabled) {
        return root.runAction(
            NetworkActionLogic.vpnSetArguments(String(uuid ?? ""), Boolean(enabled)),
            false,
            "vpn:" + String(uuid ?? "")
        )
    }

    function requestQr() {
        return root.runAction(["wifi-qr"], false, "__qr__")
    }

    function copyText(text) {
        return root.runAction(["copy"], true, "", String(text ?? ""))
    }

    function openPortal() {
        return root.runAction(["open-portal"], true, "")
    }

    function openEditor() {
        return root.runAction(["editor"], true, "")
    }

    Process {
        id: actionProc
        stdinEnabled: true

        onStarted: {
            if (root.pendingInput.length > 0) {
                actionProc.write(root.pendingInput + "\n")
                root.pendingInput = ""
            }
        }

        stdout: StdioCollector {
            onStreamFinished: {
                const response = CommandResult.decode(this.text)
                const obj = response.data
                const act = String(obj?.action ?? "")
                root.lastCompletedAction = act
                root.lastActionOk = Boolean(response.ok)

                if (response.ok && act === "wifi-qr") {
                    root.qrData = obj
                    root.qrGeneration += 1
                    root.qrReady(obj)
                }

                if (response.ok && act === "connect-password")
                    root.passwordConnectionSucceeded(String(root.busyTarget ?? "").replace(/^wifi:/, ""))

                if (!response.ok)
                    actionFeedback.fail(String(response.error ?? "A operação de rede falhou."))
                else
                    actionFeedback.succeed()
            }
        }

        onRunningChanged: {
            if (!running) {
                root.pendingInput = ""
                actionFeedback.finish()
                refreshDelay.restart()
            }
        }
    }

    Timer {
        id: refreshDelay
        interval: 700
        repeat: false
        onTriggered: {
            root.refreshState()
            if (root.hasActiveHolders)
                root.refreshScan()
        }
    }
}

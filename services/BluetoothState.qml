pragma Singleton
pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import "BluetoothModel.js" as BluetoothModel

Singleton {
    id: root

    property var snapshot: ({
        version: 1,
        bluez_available: false,
        active_adapter_path: null,
        adapters: [],
        devices: [],
        pending_ops: [],
        active_prompt: null,
        scan_active: false,
        scan_owned_by_lume: false,
        scan_expires_at_ms: null,
        agent_registered: false,
        errors: []
    })
    property bool initialized: false
    property string errorText: ""
    property string errorTarget: ""
    property var scanHolders: ({})

    readonly property bool bluezAvailable: Boolean(snapshot?.bluez_available)
    readonly property var adapters: Array.isArray(snapshot?.adapters) ? snapshot.adapters : []
    readonly property string activeAdapterPath: String(snapshot?.active_adapter_path ?? "")
    readonly property var activeAdapter: {
        const path = root.activeAdapterPath
        if (path.length === 0)
            return root.adapters.length > 0 ? root.adapters[0] : null
        return root.adapters.find(function(a) { return String(a?.path ?? "") === path }) ?? null
    }
    readonly property bool available: root.bluezAvailable && root.activeAdapter !== null
    readonly property bool powered: Boolean(root.activeAdapter?.powered)
    readonly property bool discoverable: Boolean(root.activeAdapter?.discoverable)
    readonly property bool scanActive: Boolean(snapshot?.scan_active)
    readonly property bool scanOwnedByLume: Boolean(snapshot?.scan_owned_by_lume)
    readonly property bool agentRegistered: Boolean(snapshot?.agent_registered)
    readonly property var pendingOps: Array.isArray(snapshot?.pending_ops) ? snapshot.pending_ops : []
    readonly property var activePrompt: snapshot?.active_prompt ?? null
    readonly property var coreErrors: Array.isArray(snapshot?.errors) ? snapshot.errors : []

    readonly property var partitioned: BluetoothModel.partitionDevices(
        snapshot?.devices,
        root.activeAdapterPath
    )
    readonly property var connectedDevices: root.partitioned.connected
    readonly property var pairedDevices: root.partitioned.paired
    readonly property var availableDevices: root.partitioned.available
    readonly property int connectedCount: root.connectedDevices.length
    readonly property string tooltip: BluetoothModel.tooltipFor(
        root.bluezAvailable,
        root.activeAdapter,
        root.connectedDevices
    )

    readonly property bool hasScanHolders: Object.keys(root.scanHolders).length > 0
    property bool lastSentScan: false

    function pendingOpFor(targetPath) {
        return BluetoothModel.pendingOpForTarget(root.pendingOps, targetPath)
    }

    function clearError() {
        root.errorText = ""
        root.errorTarget = ""
    }

    function sendCommand(payload) {
        if (!serviceProc.running) {
            serviceProc.running = true
            return false
        }
        try {
            serviceProc.write(JSON.stringify(payload) + "\n")
            return true
        } catch (err) {
            root.errorText = "Falha ao enviar comando Bluetooth."
            root.errorTarget = ""
            return false
        }
    }

    function syncScanLease() {
        const want = root.hasScanHolders && root.powered && root.available
        if (want === root.lastSentScan)
            return
        if (root.sendCommand({ cmd: "scan", enabled: want }))
            root.lastSentScan = want
    }

    function setScanHolder(holderId, active) {
        const key = String(holderId ?? "").trim()
        if (key.length === 0)
            return
        const next = Object.assign({}, root.scanHolders)
        if (active)
            next[key] = true
        else
            delete next[key]
        root.scanHolders = next
        root.syncScanLease()
    }

    function setPowered(enabled) {
        root.clearError()
        if (!enabled)
            root.lastSentScan = false
        root.sendCommand({ cmd: "power", enabled: Boolean(enabled) })
    }

    function setDiscoverable(enabled) {
        root.clearError()
        root.sendCommand({ cmd: "discoverable", enabled: Boolean(enabled) })
    }

    function selectAdapter(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.lastSentScan = false
        root.sendCommand({ cmd: "select_adapter", path: target })
    }

    function connect(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "connect", path: target })
    }

    function disconnect(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "disconnect", path: target })
    }

    function pair(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "pair", path: target })
    }

    function cancelPair(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "cancel_pair", path: target })
    }

    function setTrusted(path, trusted) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "trust", path: target, trusted: Boolean(trusted) })
    }

    function rename(path, alias) {
        const target = String(path ?? "")
        const trimmed = String(alias ?? "").trim()
        if (target.length === 0 || trimmed.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "rename", path: target, alias: trimmed })
    }

    function remove(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "remove", path: target })
    }

    function replyAuth(requestId, action, value) {
        root.clearError()
        const reply = value === undefined ? { action: action } : { action: action, value: value }
        root.sendCommand({ cmd: "auth_reply", request_id: Number(requestId), reply: reply })
    }

    function refresh() {
        root.clearError()
        root.sendCommand({ cmd: "refresh" })
    }

    function handleLine(line) {
        const raw = String(line ?? "").trim()
        if (raw.length === 0)
            return
        let msg = null
        try {
            msg = JSON.parse(raw)
        } catch (err) {
            return
        }
        if (!msg || typeof msg !== "object")
            return
        if (msg.type === "snapshot" && msg.data && typeof msg.data === "object") {
            root.snapshot = msg.data
            root.initialized = true
            if (!root.powered && root.lastSentScan)
                root.lastSentScan = false
            const errs = Array.isArray(msg.data.errors) ? msg.data.errors : []
            if (errs.length > 0 && root.errorText.length === 0) {
                const latest = errs[errs.length - 1]
                root.errorText = String(latest?.detail ?? "A operação Bluetooth falhou.")
                root.errorTarget = String(latest?.target_path ?? "")
            }
            if (root.hasScanHolders && root.powered && root.available && !root.lastSentScan)
                root.syncScanLease()
        } else if (msg.type === "error") {
            root.errorText = String(msg.error ?? "A operação Bluetooth falhou.")
            root.errorTarget = String(msg.target_path ?? "")
        }
    }

    Process {
        id: serviceProc
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "bluetooth-service"]
        running: true
        stdinEnabled: true

        stdout: SplitParser {
            onRead: function(line) { root.handleLine(line) }
        }

        stderr: SplitParser {
            onRead: function(line) { console.warn("bluetooth_service:", line) }
        }

        onStarted: {
            root.lastSentScan = false
            if (root.hasScanHolders)
                root.syncScanLease()
        }

        onExited: function() {
            root.lastSentScan = false
            restartTimer.restart()
        }
    }

    Timer {
        id: restartTimer
        interval: 2000
        repeat: false
        onTriggered: {
            if (!serviceProc.running)
                serviceProc.running = true
        }
    }
}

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

    // Explicit lifecycle state separates backend health, BlueZ availability,
    // adapter presence, power state, and snapshot freshness.
    property string backendState: "starting" // "starting" | "ready" | "restarting" | "unavailable"
    property bool stale: true
    property int generation: 0
    property int restartAttempts: 0
    property int nextCommandId: 1
    property int authSubmittingRequestId: -1
    property string errorText: ""
    property string errorTarget: ""
    property string errorAction: ""
    property var scanHolders: ({})
    property bool scanErrorSuppressed: false
    property int scanInFlightCommandId: -1

    readonly property bool backendReady: root.backendState === "ready"
    readonly property bool initialized: root.backendState !== "starting"
    readonly property bool bluezAvailable: root.backendReady && Boolean(snapshot?.bluez_available)
    readonly property var adapters: Array.isArray(snapshot?.adapters) ? snapshot.adapters : []
    readonly property string activeAdapterPath: String(snapshot?.active_adapter_path ?? "")
    readonly property var activeAdapter: {
        const path = root.activeAdapterPath
        if (path.length === 0)
            return root.adapters.length > 0 ? root.adapters[0] : null
        return root.adapters.find(function(a) { return String(a?.path ?? "") === path }) ?? null
    }
    readonly property bool available: root.backendReady && root.bluezAvailable && root.activeAdapter !== null
    readonly property bool powered: root.available && Boolean(root.activeAdapter?.powered)
    readonly property bool discoverable: root.available && Boolean(root.activeAdapter?.discoverable)
    readonly property bool scanActive: root.available && Boolean(snapshot?.scan_active)
    readonly property bool scanOwnedByLume: root.available && Boolean(snapshot?.scan_owned_by_lume)
    readonly property bool agentRegistered: root.backendReady && Boolean(snapshot?.agent_registered)
    readonly property var pendingOps: root.stale ? [] : (Array.isArray(snapshot?.pending_ops) ? snapshot.pending_ops : [])
    readonly property var activePrompt: (root.backendReady && !root.stale) ? (snapshot?.active_prompt ?? null) : null
    readonly property var coreErrors: Array.isArray(snapshot?.errors) ? snapshot.errors : []

    readonly property var partitioned: BluetoothModel.partitionDevices(
        snapshot?.devices,
        root.activeAdapterPath
    )
    readonly property var connectedDevices: root.partitioned.connected
    readonly property var pairedDevices: root.partitioned.paired
    readonly property var availableDevices: root.partitioned.available
    readonly property var unnamedDevices: root.partitioned.unnamed
    readonly property int connectedCount: root.stale ? 0 : root.connectedDevices.length
    readonly property string tooltip: BluetoothModel.tooltipFor(
        root.backendReady,
        root.bluezAvailable,
        root.activeAdapter,
        root.connectedDevices
    )

    readonly property bool hasScanHolders: Object.keys(root.scanHolders).length > 0

    function pendingOpFor(targetPath) {
        return BluetoothModel.pendingOpForTarget(root.pendingOps, targetPath)
    }

    function setError(message, targetPath, action) {
        root.errorText = String(message ?? "A operação Bluetooth falhou.")
        root.errorTarget = String(targetPath ?? "")
        root.errorAction = String(action ?? "")
    }

    function clearError() {
        root.errorText = ""
        root.errorTarget = ""
        root.errorAction = ""
    }

    function invalidateForBackendLoss(nextState) {
        root.backendState = nextState
        root.stale = true
        root.authSubmittingRequestId = -1
        root.scanInFlightCommandId = -1
        // Drop transient prompts and operations so no stale UI remains operable.
        const copy = Object.assign({}, root.snapshot)
        copy.pending_ops = []
        copy.active_prompt = null
        copy.scan_active = false
        copy.scan_owned_by_lume = false
        root.snapshot = copy
    }

    function sendCommand(payload, targetPath) {
        const action = String(payload?.cmd ?? "")
        if (!serviceProc.running || !root.backendReady) {
            root.setError(
                root.backendState === "starting" || root.backendState === "restarting"
                    ? "Serviço Bluetooth reconectando; tente novamente em instantes."
                    : "Serviço Bluetooth indisponível.",
                targetPath,
                action
            )
            if (!serviceProc.running && !restartTimer.running)
                restartTimer.restart()
            return -1
        }
        const id = root.nextCommandId
        root.nextCommandId = id + 1
        const envelope = Object.assign({ id: id }, payload)
        try {
            serviceProc.write(JSON.stringify(envelope) + "\n")
            return id
        } catch (err) {
            root.setError("Falha ao enviar comando Bluetooth.", targetPath, action)
            return -1
        }
    }

    function reconcileScanLease() {
        if (!root.backendReady || root.stale || !root.available)
            return
        if (root.scanInFlightCommandId >= 0)
            return
        const want = root.hasScanHolders && root.powered
        if (want && root.scanErrorSuppressed)
            return
        if (want === root.scanOwnedByLume)
            return
        const cmdId = root.sendCommand({ cmd: "scan", enabled: want }, root.activeAdapterPath)
        if (cmdId >= 0)
            root.scanInFlightCommandId = cmdId
    }

    function setScanHolder(holderId, active) {
        const key = String(holderId ?? "").trim()
        if (key.length === 0)
            return
        const next = Object.assign({}, root.scanHolders)
        if (active) {
            next[key] = true
            root.scanErrorSuppressed = false
        } else {
            delete next[key]
        }
        root.scanHolders = next
        if (!active && !root.hasScanHolders)
            root.scanErrorSuppressed = false
        root.reconcileScanLease()
    }

    function setPowered(enabled) {
        root.clearError()
        if (enabled)
            root.scanErrorSuppressed = false
        root.sendCommand({ cmd: "power", enabled: Boolean(enabled) }, root.activeAdapterPath)
    }

    function setDiscoverable(enabled) {
        root.clearError()
        root.sendCommand({ cmd: "discoverable", enabled: Boolean(enabled) }, root.activeAdapterPath)
    }

    function selectAdapter(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.scanErrorSuppressed = false
        root.sendCommand({ cmd: "select_adapter", path: target }, target)
    }

    function connect(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "connect", path: target }, target)
    }

    function disconnect(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "disconnect", path: target }, target)
    }

    function pair(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "pair", path: target }, target)
    }

    function cancelPair(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "cancel_pair", path: target }, target)
    }

    function setTrusted(path, trusted) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "trust", path: target, trusted: Boolean(trusted) }, target)
    }

    function rename(path, alias) {
        const target = String(path ?? "")
        const trimmed = String(alias ?? "").trim()
        if (target.length === 0 || trimmed.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "rename", path: target, alias: trimmed }, target)
    }

    function remove(path) {
        const target = String(path ?? "")
        if (target.length === 0)
            return
        root.clearError()
        root.sendCommand({ cmd: "remove", path: target }, target)
    }

    function replyAuth(requestId, action, rawValue) {
        const prompt = root.activePrompt
        const reqId = Number(requestId)
        if (!prompt || Number(prompt.request_id) !== reqId) {
            root.setError("Esta solicitação de pareamento não está mais ativa.", "", "auth_reply")
            return false
        }
        if (root.authSubmittingRequestId === reqId)
            return false

        const act = String(action ?? "")
        let reply = { action: act }
        if (act === "pin_code") {
            const check = BluetoothModel.validateAuthInput("request_pin_code", rawValue)
            if (!check.valid) {
                root.setError(check.error, String(prompt.device_path ?? ""), "auth_reply")
                return false
            }
            reply = { action: "pin_code", value: check.value }
        } else if (act === "passkey") {
            const check = BluetoothModel.validateAuthInput("request_passkey", rawValue)
            if (!check.valid) {
                root.setError(check.error, String(prompt.device_path ?? ""), "auth_reply")
                return false
            }
            reply = { action: "passkey", value: check.value }
        }

        root.clearError()
        const cmdId = root.sendCommand(
            { cmd: "auth_reply", request_id: reqId, reply: reply },
            String(prompt.device_path ?? "")
        )
        if (cmdId >= 0) {
            root.authSubmittingRequestId = reqId
            return true
        }
        return false
    }

    function refresh() {
        root.clearError()
        root.sendCommand({ cmd: "refresh" }, "")
    }

    function handleLine(line) {
        const raw = String(line ?? "").trim()
        if (raw.length === 0)
            return
        let msg = null
        try {
            msg = JSON.parse(raw)
        } catch (err) {
            root.setError("Resposta inválida do serviço Bluetooth.", "", "protocol")
            return
        }
        if (!msg || typeof msg !== "object")
            return

        if (msg.type === "ack") {
            if (Number(msg.id) === root.scanInFlightCommandId)
                root.scanInFlightCommandId = -1
            if (String(msg.action ?? "") === "auth_reply")
                root.authSubmittingRequestId = -1
            return
        }

        if (msg.type === "error") {
            const action = String(msg.action ?? "")
            if (Number(msg.id) === root.scanInFlightCommandId || action === "scan") {
                root.scanInFlightCommandId = -1
                if (action === "scan")
                    root.scanErrorSuppressed = true
            }
            if (action === "auth_reply")
                root.authSubmittingRequestId = -1
            root.setError(
                msg.error ?? "A operação Bluetooth falhou.",
                msg.target_path ?? "",
                action
            )
            return
        }

        if (msg.type === "snapshot" && msg.data && typeof msg.data === "object") {
            const prevPromptId = Number(root.snapshot?.active_prompt?.request_id ?? -1)
            const nextPromptId = Number(msg.data?.active_prompt?.request_id ?? -1)
            if (prevPromptId !== nextPromptId)
                root.authSubmittingRequestId = -1

            root.snapshot = msg.data
            root.stale = false
            root.backendState = "ready"
            root.restartAttempts = 0

            if (!root.powered)
                root.scanErrorSuppressed = false

            const errs = Array.isArray(msg.data.errors) ? msg.data.errors : []
            if (errs.length > 0 && root.errorText.length === 0) {
                const latest = errs[errs.length - 1]
                root.setError(
                    latest?.detail ?? "A operação Bluetooth falhou.",
                    latest?.target_path ?? "",
                    ""
                )
            }
            root.reconcileScanLease()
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
            root.generation += 1
            root.scanInFlightCommandId = -1
            root.authSubmittingRequestId = -1
            if (root.backendState !== "ready")
                root.backendState = "starting"
        }

        onExited: function() {
            root.invalidateForBackendLoss("restarting")
            restartTimer.interval = BluetoothModel.nextRestartDelayMs(root.restartAttempts)
            root.restartAttempts = Math.min(root.restartAttempts + 1, 10)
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

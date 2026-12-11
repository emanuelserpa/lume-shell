import QtQuick
import Quickshell
import Quickshell.Io

// Shared queue for small, local settings-helper requests. Domain services own
// normalization and apply results only when the matching value is still current.
Item {
    id: root
    visible: false
    width: 0
    height: 0

    property var loadCommand: []
    property var value: null
    property var saveCommandFactory: null
    property var resetCommandFactory: null
    property var fallbackErrors: ({})
    property int debounceInterval: 180
    property int timeoutMs: 15000
    property int startupTimeoutMs: 2000
    property bool autoLoad: true
    property bool loaded: false
    property string error: ""
    readonly property bool busy: process.running

    property var _kindRevisions: ({})
    property var _loadRevisions: ({})
    property var _pendingSaves: ({})
    property var _pendingResets: ({})
    property bool _loadQueued: false
    property string _activeOperation: ""
    property string _activeKind: ""
    property var _activeCommand: []
    property var _activeSnapshot: null
    property int _activeRevision: 0
    property string _stdout: ""
    property string _stderr: ""
    property bool _started: false
    property bool _completed: false
    property bool _stdoutFinished: false
    property bool _stderrFinished: false
    property bool _exitPending: false
    property int _pendingExitCode: 0
    property int _startToken: 0

    signal operationFinished(string operation, string kind, var response,
                             var snapshot, int revision, bool success,
                             bool current, var changedKinds)

    function _clone(value) {
        if (value === undefined)
            return null
        if (value === null || typeof value !== "object")
            return value
        try {
            return JSON.parse(JSON.stringify(value))
        } catch (error) {
            console.warn("SettingsBinding: could not snapshot setting:", error)
            return value
        }
    }

    function load() {
        if (root.loaded || root._loadQueued)
            return
        if (root.loadCommand.length === 0) {
            root.loaded = true
            root._pump()
            return
        }
        root._loadRevisions = Object.assign({}, root._kindRevisions)
        root._loadQueued = true
        root._pump()
    }

    function scheduleSave(kind) {
        const key = String(kind ?? "default")
        const revision = Number(root._kindRevisions[key] ?? 0) + 1
        root._kindRevisions[key] = revision
        root._pendingSaves[key] = { snapshot: root._clone(root.value), revision: revision }
        saveDebounce.restart()
    }

    function reset(kind) {
        if (!root.resetCommandFactory)
            return
        const key = String(kind ?? "default")
        const revision = Number(root._kindRevisions[key] ?? 0) + 1
        root._kindRevisions[key] = revision
        delete root._pendingSaves[key]
        root._pendingResets[key] = { revision: revision }
        root._pump()
    }

    function _changedKinds() {
        const changed = []
        for (const kind of Object.keys(root._kindRevisions)) {
            if (Number(root._kindRevisions[kind]) > Number(root._loadRevisions[kind] ?? 0))
                changed.push(kind)
        }
        return changed
    }

    function _fallbackError(operation, kind) {
        const key = operation + ":" + kind
        return String(root.fallbackErrors[key]
                      ?? root.fallbackErrors[operation]
                      ?? "Falha ao atualizar as configurações.")
    }

    function _start(operation, kind, command, snapshot, revision) {
        const args = command === null || command === undefined ? [] : Array.from(command)
        if (args.length === 0) {
            if (operation === "load")
                root.loaded = true
            root.error = _fallbackError(operation, kind)
            root.operationFinished(operation, kind, null, snapshot, revision,
                                   false, false, [])
            root._pump()
            return
        }
        root._activeOperation = operation
        root._activeKind = kind
        root._activeCommand = args
        root._activeSnapshot = snapshot
        root._activeRevision = revision
        root._stdout = ""
        root._stderr = ""
        root._started = false
        root._completed = false
        root._stdoutFinished = false
        root._stderrFinished = false
        root._exitPending = false
        root._pendingExitCode = 0
        process.command = [Quickshell.shellDir + "/scripts/session-daemon.sh",
                           "run-bounded", String(root.timeoutMs), ...args]
        const token = ++root._startToken
        startFailureTimer.restart()
        Qt.callLater(function() {
            if (root._startToken === token && root._activeOperation !== ""
                    && !process.running)
                process.running = true
        })
    }

    function _pump() {
        if (root._activeOperation !== "" || process.running)
            return

        if (!root.loaded) {
            if (root._loadQueued) {
                root._loadQueued = false
                root._start("load", "", root.loadCommand, null, 0)
            }
            return
        }

        const resetKinds = Object.keys(root._pendingResets)
        if (resetKinds.length > 0) {
            const kind = resetKinds[0]
            const request = root._pendingResets[kind]
            delete root._pendingResets[kind]
            const command = root.resetCommandFactory(null, kind)
            root._start("reset", kind, command, null, request.revision)
            return
        }

        if (saveDebounce.running)
            return
        const saveKinds = Object.keys(root._pendingSaves)
        if (saveKinds.length === 0)
            return
        const kind = saveKinds[0]
        const request = root._pendingSaves[kind]
        delete root._pendingSaves[kind]
        const command = root.saveCommandFactory
            ? root.saveCommandFactory(request.snapshot, kind)
            : []
        root._start("save", kind, command, request.snapshot, request.revision)
    }

    function _finish(exitCode) {
        if (root._completed || root._activeOperation === "")
            return
        root._completed = true
        root._startToken++
        startFailureTimer.stop()

        let response = null
        try {
            response = JSON.parse(root._stdout.trim())
            if (!response || typeof response !== "object" || Array.isArray(response))
                throw new Error("response is not an object")
        } catch (error) {
            response = null
        }

        const operation = root._activeOperation
        const kind = root._activeKind
        const snapshot = root._activeSnapshot
        const revision = root._activeRevision
        const changedKinds = operation === "load" ? root._changedKinds() : []
        const current = operation === "load"
            ? changedKinds.length === 0
            : Number(root._kindRevisions[kind] ?? 0) === revision
        const success = exitCode === 0 && response !== null && response.ok === true

        if (operation === "load")
            root.loaded = true
        const errorMessage = String(response?.error ?? root._stderr.trim() ?? "")
        root.error = success ? "" : (errorMessage || _fallbackError(operation, kind))

        root._activeOperation = ""
        root._activeKind = ""
        root._activeCommand = []
        root._activeSnapshot = null
        root.operationFinished(operation, kind, response, snapshot, revision,
                               success, current, changedKinds)
        root._pump()
    }

    function _finishWhenReady() {
        if (root._exitPending && root._stdoutFinished && root._stderrFinished)
            root._finish(root._pendingExitCode)
    }

    function _startupFailed() {
        if (root._started || root._activeOperation === "" || root._completed)
            return
        // Ignore an exit event caused by stopping a process that never started.
        root._completed = true
        process.running = false
        root._completed = false
        root._stderr = "O processo auxiliar não iniciou."
        root._stdoutFinished = true
        root._stderrFinished = true
        root._finish(127)
    }

    Component.onCompleted: {
        if (root.autoLoad)
            root.load()
    }

    Timer {
        id: saveDebounce
        interval: root.debounceInterval
        repeat: false
        onTriggered: root._pump()
    }

    Timer {
        id: startFailureTimer
        interval: root.startupTimeoutMs
        repeat: false
        onTriggered: {
            if (!root._started)
                root._startupFailed()
        }
    }

    Process {
        id: process
        command: []
        onStarted: {
            root._started = true
            startFailureTimer.stop()
        }
        stdout: StdioCollector {
            onStreamFinished: {
                root._stdout = this.text
                root._stdoutFinished = true
                root._finishWhenReady()
            }
        }
        stderr: StdioCollector {
            onStreamFinished: {
                root._stderr = this.text
                root._stderrFinished = true
                root._finishWhenReady()
            }
        }
        onExited: function(exitCode, exitStatus) {
            root._pendingExitCode = exitCode
            root._exitPending = true
            root._finishWhenReady()
        }
    }
}

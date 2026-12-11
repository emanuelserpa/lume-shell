import QtQuick
import Quickshell
import Quickshell.Io
import "CommandActionResult.js" as CommandActionResult
import "../services/CommandProcessLifecycle.js" as CommandProcessLifecycle

Item {
    id: root
    property list<string> command: []
    property int interval: 600000
    property int timeoutMs: 60000
    property int startupTimeoutMs: 2000
    property bool autoStart: true
    property string text: ""
    property string tooltip: ""
    property string cssClass: ""
    property var payload: ({})
    property var result: ({ok: false, version: 1, data: ({}), error: "Aguardando resposta."})
    property int generation: 0
    property var processLifecycle: ({restartPending: false, startObserved: false})
    property string _stdout: ""
    property string _stderr: ""
    property bool _completionReported: false
    property bool _active: false
    property bool _stdoutFinished: false
    property bool _stderrFinished: false
    property bool _exitPending: false
    property int _pendingExitCode: 0
    readonly property bool running: root._active
    width: 0
    height: 0

    function refresh() {
        if (!proc.running && !root.processLifecycle.restartPending)
            root.startQuery()
    }

    function startQuery() {
        if (proc.running || root.processLifecycle.restartPending)
            return
        root._active = true
        CommandProcessLifecycle.requestStart(root.processLifecycle)
        root._stdout = ""
        root._stderr = ""
        root._completionReported = false
        root._stdoutFinished = false
        root._stderrFinished = false
        root._exitPending = false
        root._pendingExitCode = 0
        startFailureTimer.restart()
        proc.running = true
    }

    // Restartable query: drop an in-flight run and start over with the
    // current command. Used by debounced search-as-you-type.
    function restart() {
        if (root.processLifecycle.restartPending)
            return
        if (proc.running) {
            CommandProcessLifecycle.requestRestart(root.processLifecycle, true)
            startFailureTimer.stop()
            proc.running = false
        } else {
            root.startQuery()
        }
    }

    // Cancel a superseded query without allowing its late exit/collector
    // callbacks to publish stale data. Used when a debounced search is cleared.
    function cancel() {
        startFailureTimer.stop()
        root.processLifecycle.restartPending = false
        root.processLifecycle.startObserved = false
        root._completionReported = true
        root._active = false
        proc.running = false
    }

    function finishWhenReady() {
        if (root._exitPending && root._stdoutFinished && root._stderrFinished)
            root.complete(root._pendingExitCode)
    }

    function complete(exitCode) {
        if (root._completionReported)
            return
        root._completionReported = true
        startFailureTimer.stop()
        if (CommandProcessLifecycle.consumeRestart(root.processLifecycle)) {
            root.startQuery()
            return
        }
        root._active = false
        const outcome = CommandActionResult.complete(
            exitCode, root._stdout, root._stderr, "Falha ao consultar.")
        const normalized = outcome.result
        const obj = normalized.data
        root.result = normalized
        root.payload = obj
        root.generation++
        root.text = obj.text ?? ""
        root.tooltip = normalized.ok
                       ? (obj.tooltip ?? "")
                       : normalized.error
        root.cssClass = Array.isArray(obj.class) ? obj.class.join(" ") : (obj.class ?? "")
    }

    Component.onCompleted: {
        if (root.autoStart)
            refresh()
    }

    Timer {
        interval: root.interval
        repeat: true
        running: root.autoStart && root.interval > 0
        onTriggered: root.refresh()
    }

    Timer {
        id: startFailureTimer
        interval: root.startupTimeoutMs
        repeat: false
        onTriggered: {
            if (!root.processLifecycle.startObserved
                    && !root.processLifecycle.restartPending
                    && !root._completionReported) {
                root._stderr = "O processo auxiliar não iniciou."
                root._stdoutFinished = true
                root._stderrFinished = true
                root._pendingExitCode = 127
                root._exitPending = true
                proc.running = false
                root.finishWhenReady()
            }
        }
    }

    Process {
        id: proc
        command: root.command.length > 0
            ? [Quickshell.shellDir + "/scripts/session-daemon.sh", "run-bounded",
               String(root.timeoutMs), ...root.command]
            : []
        onStarted: {
            CommandProcessLifecycle.observeStart(root.processLifecycle)
            startFailureTimer.stop()
        }
        stdout: StdioCollector {
            onStreamFinished: {
                root._stdout = this.text
                root._stdoutFinished = true
                root.finishWhenReady()
            }
        }
        stderr: StdioCollector {
            onStreamFinished: {
                root._stderr = this.text
                root._stderrFinished = true
                root.finishWhenReady()
            }
        }
        onExited: function(exitCode, exitStatus) {
            root._pendingExitCode = exitCode
            root._exitPending = true
            root.finishWhenReady()
        }
    }
}

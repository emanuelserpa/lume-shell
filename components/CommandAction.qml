import QtQuick
import Quickshell
import Quickshell.Io
import "CommandActionResult.js" as CommandActionResult
import "../services/CommandProcessLifecycle.js" as CommandProcessLifecycle

// One-shot helper command with error plumbing and post-run refresh.
// Sibling of CommandJson (which polls status); use for set/apply actions.
Item {
    id: root
    property list<string> baseCommand: []
    // Opt in for short local actions. Zero keeps direct Process semantics for
    // commands that are interactive, streaming, or allowed to run for a while.
    property int timeoutMs: 0
    property int startupTimeoutMs: 2000
    property string fallbackError: "Falha ao executar."
    property string error: ""
    property var result: ({ok: false, version: 1, data: ({}), error: ""})
    property var refreshTarget: null
    property int refreshDelay: 350
    property string _stdout: ""
    property string _stderr: ""
    property bool _completionReported: false
    property bool _finishedReported: false
    property bool _active: false
    property bool _startupFailing: false
    property bool _stdoutFinished: false
    property bool _stderrFinished: false
    property bool _exitPending: false
    property int _pendingExitCode: 0
    property int _startToken: 0
    property var processLifecycle: ({restartPending: false, startObserved: false})
    readonly property bool busy: root._active
    signal succeeded()
    signal failed()
    signal finished()
    signal started()

    width: 0
    height: 0

    function run(args) {
        if (root._active)
            return
        root.error = ""
        root._stdout = ""
        root._stderr = ""
        root._completionReported = false
        root._finishedReported = false
        root._active = true
        root._startupFailing = false
        root._stdoutFinished = false
        root._stderrFinished = false
        root._exitPending = false
        root._pendingExitCode = 0
        CommandProcessLifecycle.requestStart(root.processLifecycle)
        const command = root.baseCommand.concat(args ?? [])
        proc.command = root.timeoutMs > 0
            ? [Quickshell.shellDir + "/scripts/session-daemon.sh", "run-bounded",
               String(root.timeoutMs), ...command]
            : command
        const token = ++root._startToken
        startFailureTimer.restart()
        Qt.callLater(function() {
            if (root._startToken === token && root._active && !proc.running)
                proc.running = true
        })
    }

    function complete(exitCode) {
        if (root._completionReported)
            return
        root._completionReported = true
        root._startToken++
        startFailureTimer.stop()
        const outcome = CommandActionResult.complete(
            exitCode, root._stdout, root._stderr, root.fallbackError)
        root.result = outcome.result
        root.error = outcome.error
        if (outcome.ok)
            root.succeeded()
        else
            root.failed()
        if (!root._finishedReported) {
            root._finishedReported = true
            root._active = false
            root.finished()
            if (root.refreshTarget)
                refreshTimer.restart()
        }
    }

    function finishWhenReady() {
        if (root._exitPending && root._stdoutFinished && root._stderrFinished)
            root.complete(root._pendingExitCode)
    }

    function failToStart() {
        if (!root._active || root.processLifecycle.startObserved
                || root.processLifecycle.restartPending || root._completionReported)
            return
        root._startupFailing = true
        root._stderr = "O processo auxiliar não iniciou."
        root._stdoutFinished = true
        root._stderrFinished = true
        root._exitPending = true
        root._pendingExitCode = 127
        proc.running = false
        root._startupFailing = false
        root.finishWhenReady()
    }

    Timer {
        id: refreshTimer
        interval: root.refreshDelay
        repeat: false
        onTriggered: {
            if (root.refreshTarget)
                root.refreshTarget.refresh()
        }
    }

    Timer {
        id: startFailureTimer
        interval: root.startupTimeoutMs
        repeat: false
        onTriggered: {
            root.failToStart()
        }
    }

    Process {
        id: proc
        command: []
        onStarted: {
            CommandProcessLifecycle.observeStart(root.processLifecycle)
            startFailureTimer.stop()
            root.started()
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
            if (root._startupFailing)
                return
            root._pendingExitCode = exitCode
            root._exitPending = true
            root.finishWhenReady()
        }
    }
}

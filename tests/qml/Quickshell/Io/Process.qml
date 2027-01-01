import QtQuick
import Quickshell

QtObject {
    id: root
    property list<string> command: []
    property bool running: false
    property bool stdinEnabled: false
    property StdioCollector stdout: StdioCollector {}
    property StdioCollector stderr: StdioCollector {}
    signal started()
    signal exited(int exitCode, int exitStatus)

    readonly property int fixtureIndex: command.indexOf("fixture")
    readonly property int workspaceSettingsIndex: command.indexOf("workspace-settings")
    readonly property int networkStatusIndex: command.indexOf("network-status")
    readonly property int glassSettingsIndex: command.indexOf("glass-settings")
    readonly property int shellBlurIndex: command.indexOf("shell-blur")

    onRunningChanged: {
        if (!running)
            return
        Quickshell.lastProcessCommand = root.command
        if (root.networkStatusIndex >= 0 && ProcessFixtureState.networkStartupFailure)
            return
        if (String(command[fixtureIndex + 3] ?? "") === "startup-fail")
            return
        root.started()
        responseTimer.restart()
    }

    property Timer responseTimer: Timer {
        interval: {
            if (root.glassSettingsIndex >= 0 || root.shellBlurIndex >= 0)
                return ProcessFixtureState.glassDelayMs
            if (root.workspaceSettingsIndex >= 0)
                return 100
            const operation = String(root.command[root.fixtureIndex + 3] ?? "load")
            if (operation === "timeout")
                return Math.max(1, Number(root.command[2] ?? 1))
            return Math.max(1, Number(root.command[root.fixtureIndex + 4] ?? 0) * 1000)
        }
        repeat: false
        onTriggered: {
            if (root.glassSettingsIndex >= 0 || root.shellBlurIndex >= 0) {
                let response
                if (root.glassSettingsIndex >= 0) {
                    const operation = root.command[root.glassSettingsIndex + 1]
                    ProcessFixtureState.glassCommands = ProcessFixtureState.glassCommands.concat([Array.from(root.command)])
                    if (operation === "set")
                        ProcessFixtureState.glassAlpha = Number(root.command[root.glassSettingsIndex + 2])
                    if (operation === "set-blur")
                        ProcessFixtureState.glassBlur = root.command[root.glassSettingsIndex + 2] === "1"
                    response = { ok: true, alpha: ProcessFixtureState.glassAlpha, blur: ProcessFixtureState.glassBlur }
                } else {
                    ProcessFixtureState.shellBlurCalls = ProcessFixtureState.shellBlurCalls.concat([root.command[root.shellBlurIndex + 1]])
                    response = ProcessFixtureState.shellBlurFailure
                        ? { ok: false, error: "Falha ao aplicar desfoque no SwayFX." } : { ok: true }
                }
                root.stdout.text = JSON.stringify(response)
                root.stderr.text = ""
                root.running = false
                root.exited(response.ok ? 0 : 1, 0)
                Qt.callLater(function() {
                    root.stdout.streamFinished()
                    root.stderr.streamFinished()
                })
                return
            }
            if (root.networkStatusIndex >= 0) {
                const scan = root.command.indexOf("--scan") >= 0
                const response = scan ? ProcessFixtureState.networkScanResponse : ProcessFixtureState.networkStatusResponse
                if (scan)
                    ProcessFixtureState.networkScanRequests++
                else
                    ProcessFixtureState.networkStatusRequests++
                root.stdout.text = typeof response === "string" ? response : JSON.stringify(response)
                root.stderr.text = ""
                root.running = false
                root.exited(response?.ok === false ? 1 : (scan ? 0 : ProcessFixtureState.networkStatusExitCode), 0)
                Qt.callLater(function() {
                    root.stdout.streamFinished()
                    root.stderr.streamFinished()
                })
                return
            }
            if (root.workspaceSettingsIndex >= 0) {
                const operation = String(root.command[root.workspaceSettingsIndex + 1] ?? "")
                let result
                if (operation === "get") {
                    result = {
                        ok: true,
                        order: [4, 3, 2, 1, 5, 6, 7, 8, 9, 10],
                        icons: { "1": "" },
                        numberMode: "plain",
                        barPosition: "right",
                        workspaceCount: 6,
                        occupiedOnly: false
                    }
                } else {
                    const snapshot = JSON.parse(String(root.command[root.workspaceSettingsIndex + 2] ?? "null"))
                    ProcessFixtureState.lastWorkspaceSave = snapshot
                    result = { ok: true }
                }
                root.stdout.text = JSON.stringify(result)
                root.stderr.text = ""
                root.running = false
                root.exited(0, 0)
                Qt.callLater(function() {
                    root.stdout.streamFinished()
                    root.stderr.streamFinished()
                })
                return
            }
            const operation = String(root.command[root.fixtureIndex + 3] ?? "load")
            const payload = JSON.parse(String(root.command[root.fixtureIndex + 5] ?? "null"))
            let result
            let exitCode = 0
            let error = ""
            if (operation === "fail") {
                result = { ok: false, error: "fixture save failed" }
                exitCode = 1
            } else if (operation === "malformed") {
                result = null
            } else if (operation === "timeout") {
                result = null
                exitCode = 124
                error = "command timed out"
            } else if (operation === "load") {
                result = { ok: true, value: "startup" }
            } else if (operation === "reset") {
                result = { ok: true, value: "default" }
            } else {
                result = { ok: true, saved: payload }
            }
            root.stdout.text = result === null ? "" : JSON.stringify(result)
            root.stderr.text = error
            // Simulate process exit preceding the final stream collector events.
            root.running = false
            root.exited(exitCode, 0)
            Qt.callLater(function() {
                root.stdout.streamFinished()
                root.stderr.streamFinished()
            })
        }
    }
}

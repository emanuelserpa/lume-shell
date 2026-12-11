import QtQuick

QtObject {
    id: root
    property list<string> command: []
    property bool running: false
    property StdioCollector stdout: StdioCollector {}
    property StdioCollector stderr: StdioCollector {}
    signal started()
    signal exited(int exitCode, int exitStatus)

    onRunningChanged: {
        if (running) {
            responseTimer.restart()
        }
    }

    property Timer responseTimer: Timer {
        interval: Math.max(1, Number(root.command[4] ?? 0) * 1000)
        repeat: false
        onTriggered: {
            const operation = String(root.command[3] ?? "load")
            const payload = JSON.parse(String(root.command[5] ?? "null"))
            let result
            let exitCode = 0
            if (operation === "fail") {
                result = { ok: false, error: "fixture save failed" }
                exitCode = 1
            } else if (operation === "load") {
                result = { ok: true, value: "startup" }
            } else if (operation === "reset") {
                result = { ok: true, value: "default" }
            } else {
                result = { ok: true, saved: payload }
            }
            root.started()
            root.stdout.text = JSON.stringify(result)
            root.stderr.text = ""
            root.stdout.streamFinished()
            root.stderr.streamFinished()
            root.running = false
            root.exited(exitCode, 0)
        }
    }
}

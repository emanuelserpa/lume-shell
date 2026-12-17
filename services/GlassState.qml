pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

Item {
    id: root
    visible: false
    width: 0
    height: 0

    property real alpha: 0.68
    property bool blurEnabled: true
    property string blurError: ""
    readonly property string error: blurError.length > 0 ? blurError : settings.error
    readonly property bool loaded: settings.loaded

    function setAlpha(value) {
        const normalized = Math.max(0.35, Math.min(0.90, Number(value)))
        root.alpha = Math.round(normalized * 100) / 100
        settings.scheduleSave("alpha")
    }

    function setBlurEnabled(enabled) {
        const next = Boolean(enabled)
        root.blurEnabled = next
        root.blurError = ""
        blurActionProc.command = [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "glass-settings",
            "set-blur",
            next ? "1" : "0"
        ]
        if (blurActionProc.running)
            blurActionProc.running = false
        blurActionProc.running = true
    }

    function syncCompositor() {
        if (blurActionProc.running)
            return
        blurActionProc.command = [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "glass-settings",
            "sync"
        ]
        blurActionProc.running = true
    }

    Process {
        id: blurActionProc
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const res = JSON.parse(this.text)
                    if (!res || !res.ok) {
                        root.blurError = String(res?.error || "Falha ao aplicar desfoque.")
                        return
                    }
                    root.blurError = ""
                    if (res.blur !== undefined)
                        root.blurEnabled = Boolean(res.blur)
                } catch (e) {
                    root.blurError = "Resposta inválida ao aplicar desfoque"
                }
            }
        }
    }

    SettingsBinding {
        id: settings
        loadCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "glass-settings", "get"]
        value: root.alpha
        debounceInterval: 250
        fallbackErrors: ({
            load: "Resposta inválida ao carregar aparência",
            "save:alpha": "Resposta inválida ao salvar aparência"
        })
        saveCommandFactory: function(snapshot) {
            return [Quickshell.shellDir + "/scripts/session-daemon.sh", "glass-settings", "set", String(snapshot)]
        }
        onOperationFinished: function(operation, kind, response, snapshot, revision,
                                      success, current, changedKinds) {
            if (operation !== "load" || !success)
                return
            if (!changedKinds.includes("alpha") && response.ok && Number.isFinite(Number(response.alpha)))
                root.alpha = Math.max(0.35, Math.min(0.90, Number(response.alpha)))
            if (response.ok && response.blur !== undefined)
                root.blurEnabled = Boolean(response.blur)
        }
    }
}

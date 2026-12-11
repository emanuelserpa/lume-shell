pragma Singleton
import QtQuick
import Quickshell

Item {
    id: root
    visible: false
    width: 0
    height: 0

    property real alpha: 0.68
    readonly property string error: settings.error
    readonly property bool loaded: settings.loaded

    function setAlpha(value) {
        const normalized = Math.max(0.35, Math.min(0.90, Number(value)))
        root.alpha = Math.round(normalized * 100) / 100
        settings.scheduleSave("alpha")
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
            if (operation !== "load" || !success || changedKinds.includes("alpha"))
                return
            if (response.ok && Number.isFinite(Number(response.alpha)))
                root.alpha = Math.max(0.35, Math.min(0.90, Number(response.alpha)))
        }
    }
}

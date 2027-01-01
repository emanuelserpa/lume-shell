pragma Singleton
import QtQuick
import Quickshell

Item {
    id: root
    visible: false
    width: 0
    height: 0

    property real alpha: 0.68
    property bool blurEnabled: true
    property bool _blurPending: false
    readonly property string blurError: swayBlurSettings.error
    readonly property string error: blurError.length > 0 ? blurError : settings.error
    readonly property bool swaySession: (Quickshell.env("SWAYSOCK") ?? "").length > 0
        || (Quickshell.env("XDG_CURRENT_DESKTOP") ?? "").toLowerCase()
            .split(":").some(name => name === "sway" || name === "swayfx")
    readonly property bool loaded: settings.loaded

    function setAlpha(value) {
        const normalized = Math.max(0.35, Math.min(0.90, Number(value)))
        root.alpha = Math.round(normalized * 100) / 100
        settings.scheduleSave("alpha")
    }

    function setBlurEnabled(enabled) {
        root.blurEnabled = Boolean(enabled)
        root._blurPending = true
        settings.scheduleSave("blur")
    }

    function syncCompositor() {
        // The initial load already synchronizes the persisted preference.
        if (settings.loaded)
            settings.scheduleSave("sync")
    }

    function applySwayBlur() {
        if (root.swaySession)
            swayBlurSettings.scheduleSave("blur")
    }

    SettingsBinding {
        id: settings
        objectName: "glass-settings-binding"
        loadCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "glass-settings", "sync"]
        value: ({ alpha: root.alpha, blur: root.blurEnabled })
        debounceInterval: 250
        fallbackErrors: ({
            load: "Resposta inválida ao carregar aparência",
            "save:alpha": "Resposta inválida ao salvar aparência",
            "save:blur": "Não foi possível salvar o desfoque.",
            "save:sync": "Não foi possível reaplicar o desfoque."
        })
        saveCommandFactory: function(snapshot, kind) {
            const command = [Quickshell.shellDir + "/scripts/session-daemon.sh", "glass-settings"]
            if (kind === "sync")
                return command.concat(["sync"])
            if (kind === "blur")
                return command.concat(["set-blur", snapshot.blur ? "1" : "0"])
            return command.concat(["set", String(snapshot.alpha)])
        }
        onOperationFinished: function(operation, kind, response, snapshot, revision,
                                      success, current, changedKinds) {
            if (operation === "save" && kind === "blur" && current)
                root._blurPending = false
            if (!success)
                return
            if (operation === "load") {
                if (!changedKinds.includes("alpha") && Number.isFinite(Number(response.alpha)))
                    root.alpha = Math.max(0.35, Math.min(0.90, Number(response.alpha)))
                if (!changedKinds.includes("blur") && response.blur !== undefined) {
                    root.blurEnabled = Boolean(response.blur)
                    root.applySwayBlur()
                }
            } else if ((kind === "blur" || kind === "sync") && current) {
                if (kind === "sync" && !root._blurPending && response.blur !== undefined)
                    root.blurEnabled = Boolean(response.blur)
                root.applySwayBlur()
            }
        }
    }

    SettingsBinding {
        id: swayBlurSettings
        objectName: "glass-compositor-binding"
        autoLoad: false
        loaded: true
        timeoutMs: 5000
        debounceInterval: 0
        value: root.blurEnabled
        fallbackErrors: ({ save: "Não foi possível aplicar o desfoque no SwayFX." })
        saveCommandFactory: function(snapshot) {
            return [Quickshell.shellDir + "/scripts/compositor-dispatch.sh",
                    "shell-blur", snapshot ? "on" : "off"]
        }
    }
}

pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

Item {
    id: root
    visible: false
    width: 0
    height: 0

    readonly property string defaultUiFont: "Adwaita Sans"
    readonly property string defaultMonoFont: "JetBrainsMono Nerd Font"
    readonly property real defaultScale: 1.0
    readonly property real minScale: 0.85
    readonly property real maxScale: 1.30
    readonly property var sizePresets: [
        { id: "compact", label: "Compacto", scale: 0.90 },
        { id: "default", label: "Padrão", scale: 1.00 },
        { id: "large", label: "Grande", scale: 1.15 },
        { id: "xlarge", label: "Extra", scale: 1.30 }
    ]

    property string uiFont: defaultUiFont
    property string monoFont: defaultMonoFont
    property real scale: defaultScale
    property var installedUiFonts: []
    property var installedMonoFonts: []
    property bool fontsLoaded: false
    property bool fontsLoading: listFontsProc.running
    property string listError: ""
    readonly property string error: listError.length > 0 ? listError : settings.error
    readonly property bool loaded: settings.loaded

    function normalizeFont(name, fallback) {
        const clean = String(name ?? "").trim()
        return clean.length > 0 ? clean : fallback
    }

    function normalizeScale(value) {
        const numeric = Number(value)
        if (!Number.isFinite(numeric))
            return root.defaultScale
        const clamped = Math.max(root.minScale, Math.min(root.maxScale, numeric))
        return Math.round(clamped * 100) / 100
    }

    function setUiFont(family) {
        const next = normalizeFont(family, root.defaultUiFont)
        if (root.uiFont === next)
            return
        root.uiFont = next
        settings.scheduleSave("fonts")
    }

    function setMonoFont(family) {
        const next = normalizeFont(family, root.defaultMonoFont)
        if (root.monoFont === next)
            return
        root.monoFont = next
        settings.scheduleSave("fonts")
    }

    function setScale(value) {
        const next = normalizeScale(value)
        if (Math.abs(root.scale - next) < 0.001)
            return
        root.scale = next
        settings.scheduleSave("fonts")
    }

    function resetAll() {
        root.uiFont = root.defaultUiFont
        root.monoFont = root.defaultMonoFont
        root.scale = root.defaultScale
        settings.reset("fonts")
    }

    function ensureInstalledFontsLoaded(force) {
        if (listFontsProc.running)
            return
        if (root.fontsLoaded && !force)
            return
        root.listError = ""
        listFontsProc.command = [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "font-settings",
            "list-fonts"
        ]
        listFontsProc.running = true
    }

    Process {
        id: listFontsProc
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const res = JSON.parse(this.text)
                    if (!res || !res.ok) {
                        root.listError = String(res?.error || "Falha ao listar fontes instaladas.")
                        return
                    }
                    root.listError = ""
                    root.installedUiFonts = Array.isArray(res.uiFonts) ? res.uiFonts.map(String) : []
                    root.installedMonoFonts = Array.isArray(res.monoFonts) ? res.monoFonts.map(String) : []
                    root.fontsLoaded = true
                } catch (e) {
                    root.listError = "Resposta inválida ao listar fontes"
                }
            }
        }
    }

    SettingsBinding {
        id: settings
        loadCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "font-settings", "get"]
        value: ({
            uiFont: root.uiFont,
            monoFont: root.monoFont,
            scale: root.scale
        })
        debounceInterval: 220
        fallbackErrors: ({
            load: "Resposta inválida ao carregar tipografia",
            "save:fonts": "Resposta inválida ao salvar tipografia",
            "reset:fonts": "Resposta inválida ao restaurar tipografia"
        })
        saveCommandFactory: function(snapshot) {
            return [
                Quickshell.shellDir + "/scripts/session-daemon.sh",
                "font-settings",
                "set",
                JSON.stringify(snapshot)
            ]
        }
        resetCommandFactory: function() {
            return [Quickshell.shellDir + "/scripts/session-daemon.sh", "font-settings", "reset"]
        }
        onOperationFinished: function(operation, kind, response, snapshot, revision,
                                      success, current, changedKinds) {
            if (!success || !response || !response.ok)
                return
            if (operation === "load" && changedKinds.includes("fonts"))
                return
            if (operation === "load" || (operation === "reset" && current)) {
                root.uiFont = root.normalizeFont(response.uiFont, root.defaultUiFont)
                root.monoFont = root.normalizeFont(response.monoFont, root.defaultMonoFont)
                root.scale = root.normalizeScale(response.scale)
            }
        }
    }
}

pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import "BarStyle.js" as BarStyle
import "BarLayout.js" as BarLayout

Item {
    id: root
    visible: false
    width: 0
    height: 0

    readonly property var modes: BarStyle.MODES
    property string surface: "islands"
    readonly property var styleSpec: BarStyle.spec(surface)

    property var layout: BarLayout.defaultLayout()
    readonly property bool isDefaultLayout: BarLayout.isDefaultLayout(layout)
    readonly property var barModules: BarLayout.MODULES
    readonly property var barZones: BarLayout.ZONES

    property string error: ""
    property bool loaded: false

    function specFor(mode) {
        return BarStyle.spec(mode)
    }

    function zoneModules(zone) {
        return root.layout[zone] ?? []
    }

    function moduleZone(moduleId) {
        return BarLayout.moduleZone(root.layout, moduleId)
    }

    function moduleMeta(moduleId) {
        return BarLayout.metaFor(moduleId)
    }

    function setSurface(value) {
        if (!BarStyle.isValidMode(value)) return
        root.surface = value
        if (root.loaded) saveDebounce.restart()
    }

    function _commitLayout(nextLayout) {
        root.layout = BarLayout.normalizeLayout(nextLayout)
        if (root.loaded) layoutSaveDebounce.restart()
    }

    function moveModule(moduleId, delta) {
        _commitLayout(BarLayout.moveModule(root.layout, moduleId, delta))
    }

    function moveModuleToZone(moduleId, zone) {
        _commitLayout(BarLayout.moveModuleToZone(root.layout, moduleId, zone))
    }

    function resetLayout() {
        layoutSaveDebounce.stop()
        root.layout = BarLayout.defaultLayout()
        if (root.loaded) resetLayoutProc.running = true
    }

    Timer {
        id: saveDebounce
        interval: 180
        repeat: false
        onTriggered: {
            if (saveProc.running) {
                restart()
                return
            }
            saveProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/bar-settings.py", "set", root.surface]
            saveProc.running = true
        }
    }

    Timer {
        id: layoutSaveDebounce
        interval: 180
        repeat: false
        onTriggered: {
            if (layoutSaveProc.running || resetLayoutProc.running) {
                restart()
                return
            }
            layoutSaveProc.command = [
                "python3", "-B", Quickshell.shellDir + "/scripts/bar-settings.py",
                "set-layout", JSON.stringify(root.layout)
            ]
            layoutSaveProc.running = true
        }
    }

    Process {
        id: loadProc
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/bar-settings.py", "get"]
        running: true
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (result.ok) {
                        if (BarStyle.isValidMode(result.surface))
                            root.surface = result.surface
                        if (result.layout)
                            root.layout = BarLayout.normalizeLayout(result.layout)
                    } else {
                        root.error = String(result.error ?? "Falha ao carregar preferência da barra")
                    }
                } catch (error) {
                    root.error = "Resposta inválida ao carregar preferência da barra"
                    console.warn("BarPreferenceState: invalid settings response:", error)
                }
                root.loaded = true
            }
        }
    }

    Process {
        id: saveProc
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    root.error = result.ok ? "" : String(result.error ?? "Falha ao salvar preferência da barra")
                } catch (error) {
                    root.error = "Resposta inválida ao salvar preferência da barra"
                    console.warn("BarPreferenceState: invalid save response:", error)
                }
            }
        }
    }

    Process {
        id: layoutSaveProc
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    root.error = result.ok ? "" : String(result.error ?? "Falha ao salvar layout da barra")
                } catch (error) {
                    root.error = "Resposta inválida ao salvar layout da barra"
                    console.warn("BarPreferenceState: invalid layout save response:", error)
                }
            }
        }
    }

    Process {
        id: resetLayoutProc
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/bar-settings.py", "reset-layout"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (result.ok && result.layout) {
                        root.layout = BarLayout.normalizeLayout(result.layout)
                        root.error = ""
                    } else if (!result.ok) {
                        root.error = String(result.error ?? "Falha ao restaurar layout da barra")
                    }
                } catch (error) {
                    root.error = "Resposta inválida ao restaurar layout da barra"
                    console.warn("BarPreferenceState: invalid layout reset response:", error)
                }
            }
        }
    }
}

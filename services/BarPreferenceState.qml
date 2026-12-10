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

    property var clock: BarLayout.defaultClock()
    readonly property bool isDefaultClock: BarLayout.isDefaultClock(clock)
    readonly property var dateFormats: BarLayout.DATE_FORMATS

    property string error: ""
    property bool loaded: false

    function specFor(mode) {
        return BarStyle.spec(mode)
    }

    function zoneModules(zone) {
        return root.layout[zone] ?? []
    }

    function isModuleHidden(moduleId) {
        return BarLayout.isModuleHidden(root.layout, moduleId)
    }

    function moduleZone(moduleId) {
        return BarLayout.moduleZone(root.layout, moduleId)
    }

    function moduleMeta(moduleId) {
        return BarLayout.metaFor(moduleId)
    }

    function clockTimePattern() {
        return BarLayout.clockTimePattern(root.clock)
    }

    function formatClockDate(date) {
        return BarLayout.formatClockDate(date, root.clock.dateFormat)
    }

    function formatClockFullDate(date) {
        return BarLayout.formatClockFullDate(date)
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

    function setModuleHidden(moduleId, hidden) {
        _commitLayout(BarLayout.setModuleHidden(root.layout, moduleId, hidden))
    }

    function resetLayout() {
        layoutSaveDebounce.stop()
        root.layout = BarLayout.defaultLayout()
        if (root.loaded) resetLayoutProc.running = true
    }

    function _commitClock(nextClock) {
        root.clock = BarLayout.normalizeClock(nextClock)
        if (root.loaded) clockSaveDebounce.restart()
    }

    function setClockOption(key, value) {
        const next = Object.assign({}, root.clock)
        next[key] = value
        _commitClock(next)
    }

    function resetClock() {
        clockSaveDebounce.stop()
        root.clock = BarLayout.defaultClock()
        if (root.loaded) resetClockProc.running = true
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
            saveProc.command = [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings", "set", root.surface]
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
                Quickshell.shellDir + "/scripts/session-daemon.sh",
                "bar-settings", "set-layout", JSON.stringify(root.layout)
            ]
            layoutSaveProc.running = true
        }
    }

    Timer {
        id: clockSaveDebounce
        interval: 180
        repeat: false
        onTriggered: {
            if (clockSaveProc.running || resetClockProc.running) {
                restart()
                return
            }
            clockSaveProc.command = [
                Quickshell.shellDir + "/scripts/session-daemon.sh",
                "bar-settings", "set-clock", JSON.stringify(root.clock)
            ]
            clockSaveProc.running = true
        }
    }

    Process {
        id: loadProc
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings", "get"]
        running: true
        onExited: root.loaded = true
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (result.ok) {
                        if (BarStyle.isValidMode(result.surface))
                            root.surface = result.surface
                        if (result.layout)
                            root.layout = BarLayout.normalizeLayout(result.layout)
                        if (result.clock)
                            root.clock = BarLayout.normalizeClock(result.clock)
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
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings", "reset-layout"]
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

    Process {
        id: clockSaveProc
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    root.error = result.ok ? "" : String(result.error ?? "Falha ao salvar relógio")
                } catch (error) {
                    root.error = "Resposta inválida ao salvar relógio"
                    console.warn("BarPreferenceState: invalid clock save response:", error)
                }
            }
        }
    }

    Process {
        id: resetClockProc
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings", "reset-clock"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (result.ok && result.clock) {
                        root.clock = BarLayout.normalizeClock(result.clock)
                        root.error = ""
                    } else if (!result.ok) {
                        root.error = String(result.error ?? "Falha ao restaurar relógio")
                    }
                } catch (error) {
                    root.error = "Resposta inválida ao restaurar relógio"
                    console.warn("BarPreferenceState: invalid clock reset response:", error)
                }
            }
        }
    }
}

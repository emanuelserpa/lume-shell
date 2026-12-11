pragma Singleton
import QtQuick
import Quickshell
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
        settings.scheduleSave("surface")
    }

    function _commitLayout(nextLayout) {
        root.layout = BarLayout.normalizeLayout(nextLayout)
        settings.scheduleSave("layout")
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
        root.layout = BarLayout.defaultLayout()
        settings.reset("layout")
    }

    function _commitClock(nextClock) {
        root.clock = BarLayout.normalizeClock(nextClock)
        settings.scheduleSave("clock")
    }

    function setClockOption(key, value) {
        const next = Object.assign({}, root.clock)
        next[key] = value
        _commitClock(next)
    }

    function resetClock() {
        root.clock = BarLayout.defaultClock()
        settings.reset("clock")
    }

    SettingsBinding {
        id: settings
        loadCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings", "get"]
        value: ({ surface: root.surface, layout: root.layout, clock: root.clock })
        debounceInterval: 180
        fallbackErrors: ({
            load: "Resposta inválida ao carregar preferência da barra",
            "save:surface": "Resposta inválida ao salvar preferência da barra",
            "save:layout": "Resposta inválida ao salvar layout da barra",
            "save:clock": "Resposta inválida ao salvar relógio",
            "reset:layout": "Resposta inválida ao restaurar layout da barra",
            "reset:clock": "Resposta inválida ao restaurar relógio"
        })
        saveCommandFactory: function(snapshot, kind) {
            const command = [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings"]
            if (kind === "surface")
                command.push("set", snapshot.surface)
            else if (kind === "layout")
                command.push("set-layout", JSON.stringify(snapshot.layout))
            else if (kind === "clock")
                command.push("set-clock", JSON.stringify(snapshot.clock))
            return command
        }
        resetCommandFactory: function(snapshot, kind) {
            return [Quickshell.shellDir + "/scripts/session-daemon.sh", "bar-settings",
                    kind === "layout" ? "reset-layout" : "reset-clock"]
        }
        onOperationFinished: function(operation, kind, response, snapshot, revision,
                                      success, current, changedKinds) {
            if (operation === "load" && success) {
                if (!changedKinds.includes("surface") && BarStyle.isValidMode(response.surface))
                    root.surface = response.surface
                if (!changedKinds.includes("layout") && response.layout)
                    root.layout = BarLayout.normalizeLayout(response.layout)
                if (!changedKinds.includes("clock") && response.clock)
                    root.clock = BarLayout.normalizeClock(response.clock)
            } else if (operation === "reset" && success && current) {
                if (kind === "layout" && response.layout)
                    root.layout = BarLayout.normalizeLayout(response.layout)
                if (kind === "clock" && response.clock)
                    root.clock = BarLayout.normalizeClock(response.clock)
            }
            if (operation === "load")
                root.loaded = true
            root.error = settings.error
        }
    }
}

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
    property int islandSpacing: BarLayout.DEFAULT_ISLAND_SPACING
    readonly property int minIslandSpacing: BarLayout.MIN_ISLAND_SPACING
    readonly property int maxIslandSpacing: BarLayout.MAX_ISLAND_SPACING
    readonly property bool isDefaultLayout: BarLayout.isDefaultLayout(layout)
        && islandSpacing === BarLayout.DEFAULT_ISLAND_SPACING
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

    function zoneIslands(zone) {
        return BarLayout.zoneIslands(root.layout, zone)
    }

    function zoneModules(zone) {
        return BarLayout.zoneFlatModules(root.layout, zone)
    }

    function isModuleHidden(moduleId) {
        return BarLayout.isModuleHidden(root.layout, moduleId)
    }

    function moduleLocation(moduleId) {
        return BarLayout.moduleLocation(root.layout, moduleId)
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
        return BarLayout.formatClockDate(date, root.clock.dateFormat, I18n.language)
    }

    function formatClockFullDate(date) {
        return BarLayout.formatClockFullDate(date, I18n.language)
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

    function addIsland(zone) {
        const res = BarLayout.addIsland(root.layout, zone)
        _commitLayout(res.layout)
        return res
    }

    function removeIsland(zone, islandIndex) {
        _commitLayout(BarLayout.removeIsland(root.layout, zone, islandIndex))
    }

    function moveIsland(zone, islandIndex, delta) {
        const res = BarLayout.moveIsland(root.layout, zone, islandIndex, delta)
        _commitLayout(res.layout)
        return res
    }

    function moveIslandToZone(zone, islandIndex, targetZone) {
        const res = BarLayout.moveIslandToZone(root.layout, zone, islandIndex, targetZone)
        _commitLayout(res.layout)
        return res
    }

    function moveModule(moduleId, delta) {
        _commitLayout(BarLayout.moveModule(root.layout, moduleId, delta))
    }

    function moveModuleToIsland(moduleId, zone, islandIndex) {
        _commitLayout(BarLayout.moveModuleToIsland(root.layout, moduleId, zone, islandIndex))
    }

    function moveModuleToZone(moduleId, zone) {
        _commitLayout(BarLayout.moveModuleToZone(root.layout, moduleId, zone))
    }

    function setModuleHidden(moduleId, hidden, targetZone, targetIslandIndex) {
        _commitLayout(BarLayout.setModuleHidden(root.layout, moduleId, hidden, targetZone, targetIslandIndex))
    }

    function setIslandSpacing(value) {
        root.islandSpacing = BarLayout.normalizeIslandSpacing(value)
        settings.scheduleSave("islandSpacing")
    }

    function resetLayout() {
        root.layout = BarLayout.defaultLayout()
        root.islandSpacing = BarLayout.DEFAULT_ISLAND_SPACING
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
        value: ({
            surface: root.surface,
            layout: root.layout,
            islandSpacing: root.islandSpacing,
            clock: root.clock
        })
        debounceInterval: 180
        fallbackErrors: ({
            load: "Resposta inválida ao carregar preferência da barra",
            "save:surface": "Resposta inválida ao salvar preferência da barra",
            "save:layout": "Resposta inválida ao salvar layout da barra",
            "save:islandSpacing": "Resposta inválida ao salvar espaçamento das ilhas",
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
            else if (kind === "islandSpacing")
                command.push("set-island-spacing", String(snapshot.islandSpacing))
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
                if (!changedKinds.includes("islandSpacing") && response.islandSpacing !== undefined)
                    root.islandSpacing = BarLayout.normalizeIslandSpacing(response.islandSpacing)
                if (!changedKinds.includes("clock") && response.clock)
                    root.clock = BarLayout.normalizeClock(response.clock)
            } else if (operation === "reset" && success && current) {
                if (kind === "layout") {
                    if (response.layout)
                        root.layout = BarLayout.normalizeLayout(response.layout)
                    if (response.islandSpacing !== undefined)
                        root.islandSpacing = BarLayout.normalizeIslandSpacing(response.islandSpacing)
                }
                if (kind === "clock" && response.clock)
                    root.clock = BarLayout.normalizeClock(response.clock)
            }
            if (operation === "load")
                root.loaded = true
            root.error = settings.error
        }
    }
}

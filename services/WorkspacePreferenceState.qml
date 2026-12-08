pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import "WorkspacePreferences.js" as WorkspacePrefs

Item {
    id: root
    visible: false
    width: 0
    height: 0

    property var config: WorkspacePrefs.defaultConfig()
    readonly property var order: config.order
    readonly property var icons: config.icons
    readonly property string numberMode: config.numberMode
    readonly property string barPosition: config.barPosition
    readonly property int workspaceCount: config.workspaceCount
    readonly property bool occupiedOnly: config.occupiedOnly
    readonly property var orderedVisibleIds: WorkspacePrefs.visibleIds(config)
    readonly property bool isDefaultOrder: WorkspacePrefs.isDefaultOrder(config.order)

    readonly property var iconPalette: WorkspacePrefs.ICON_PALETTE
    readonly property var barPositions: WorkspacePrefs.BAR_POSITIONS
    readonly property var numberModes: WorkspacePrefs.NUMBER_MODES

    property string error: ""
    property bool loaded: false

    function _commit(nextConfig) {
        root.config = WorkspacePrefs.normalizeConfig(nextConfig)
        if (root.loaded)
            saveDebounce.restart()
    }

    function customIconFor(workspaceId) {
        return String(root.config.icons[String(workspaceId)] ?? "")
    }

    function formatLabel(workspaceId, rawCompositorLabel) {
        return WorkspacePrefs.formatLabel(root.config, workspaceId, rawCompositorLabel)
    }

    function sortWorkspaces(workspaces, maxCount) {
        return WorkspacePrefs.sortWorkspacesByOrder(workspaces, root.config.order, maxCount)
    }

    function adjacentSlotId(slots, currentId, delta) {
        return WorkspacePrefs.adjacentSlotId(slots, currentId, delta)
    }

    function setIcon(workspaceId, value) {
        const id = Number(workspaceId)
        if (!Number.isInteger(id) || id < 1 || id > WorkspacePrefs.MAX_WORKSPACES)
            return
        const iconsCopy = Object.assign({}, root.config.icons)
        const text = String(value ?? "").trim()
        if (text.length > 0)
            iconsCopy[String(id)] = text.slice(0, 24)
        else
            delete iconsCopy[String(id)]
        _commit({
            order: root.config.order,
            icons: iconsCopy,
            numberMode: root.config.numberMode,
            barPosition: root.config.barPosition,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function setBarPosition(position) {
        if (!WorkspacePrefs.isValidBarPosition(position))
            return
        _commit({
            order: root.config.order,
            icons: root.config.icons,
            numberMode: root.config.numberMode,
            barPosition: position,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function setNumberMode(mode) {
        if (!WorkspacePrefs.isValidNumberMode(mode))
            return
        _commit({
            order: root.config.order,
            icons: root.config.icons,
            numberMode: mode,
            barPosition: root.config.barPosition,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function setWorkspaceCount(count) {
        const num = Number(count)
        if (!Number.isInteger(num))
            return
        _commit({
            order: root.config.order,
            icons: root.config.icons,
            numberMode: root.config.numberMode,
            barPosition: root.config.barPosition,
            workspaceCount: num,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function setOccupiedOnly(enabled) {
        _commit({
            order: root.config.order,
            icons: root.config.icons,
            numberMode: root.config.numberMode,
            barPosition: root.config.barPosition,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: Boolean(enabled)
        })
    }

    function moveWorkspace(workspaceId, delta) {
        const nextOrder = WorkspacePrefs.moveVisibleId(
            root.config.order,
            root.config.workspaceCount,
            workspaceId,
            delta
        )
        _commit({
            order: nextOrder,
            icons: root.config.icons,
            numberMode: root.config.numberMode,
            barPosition: root.config.barPosition,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function resetOrder() {
        _commit({
            order: WorkspacePrefs.DEFAULT_ORDER.slice(),
            icons: root.config.icons,
            numberMode: root.config.numberMode,
            barPosition: root.config.barPosition,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function applyLumeIconPreset() {
        _commit({
            order: root.config.order,
            icons: Object.assign({}, WorkspacePrefs.LUME_PRESET_ICONS),
            numberMode: root.config.numberMode === "icon_only" ? "icon_only" : "subscript",
            barPosition: root.config.barPosition,
            workspaceCount: root.config.workspaceCount,
            occupiedOnly: root.config.occupiedOnly
        })
    }

    function resetAll() {
        saveDebounce.stop()
        root.config = WorkspacePrefs.defaultConfig()
        resetProc.running = true
    }

    Timer {
        id: saveDebounce
        interval: 180
        repeat: false
        onTriggered: {
            if (saveProc.running || resetProc.running) {
                restart()
                return
            }
            saveProc.command = [
                "python3", "-B",
                Quickshell.shellDir + "/scripts/workspace-settings.py",
                "set", JSON.stringify(root.config)
            ]
            saveProc.running = true
        }
    }

    Process {
        id: loadProc
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/workspace-settings.py", "get"]
        running: true
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (result.ok) {
                        root.config = WorkspacePrefs.normalizeConfig(result)
                        root.error = ""
                    } else {
                        root.error = String(result.error ?? "Falha ao carregar workspaces")
                    }
                } catch (error) {
                    root.error = "Resposta inválida ao carregar workspaces"
                    console.warn("WorkspacePreferenceState: invalid settings response:", error)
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
                    root.error = result.ok ? "" : String(result.error ?? "Falha ao salvar workspaces")
                } catch (error) {
                    root.error = "Resposta inválida ao salvar workspaces"
                    console.warn("WorkspacePreferenceState: invalid save response:", error)
                }
            }
        }
    }

    Process {
        id: resetProc
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/workspace-settings.py", "reset"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (result.ok) {
                        root.config = WorkspacePrefs.normalizeConfig(result)
                        root.error = ""
                    } else {
                        root.error = String(result.error ?? "Falha ao restaurar workspaces")
                    }
                } catch (error) {
                    root.error = "Resposta inválida ao restaurar workspaces"
                    console.warn("WorkspacePreferenceState: invalid reset response:", error)
                }
            }
        }
    }
}

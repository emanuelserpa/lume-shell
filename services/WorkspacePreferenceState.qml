pragma Singleton
import QtQuick
import Quickshell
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
    property var _pendingConfigEdits: ({})
    property bool _pendingResetAll: false

    function _commit(nextConfig) {
        const previous = root.config
        const normalized = WorkspacePrefs.normalizeConfig(nextConfig)
        if (!root.loaded) {
            const edits = Object.assign({}, root._pendingConfigEdits)
            for (const key of Object.keys(normalized)) {
                if (JSON.stringify(previous[key]) !== JSON.stringify(normalized[key]))
                    edits[key] = normalized[key]
            }
            root._pendingConfigEdits = edits
            root.config = normalized
            return
        }
        root.config = normalized
        settings.scheduleSave("workspace")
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
        root.config = WorkspacePrefs.defaultConfig()
        if (!root.loaded) {
            root._pendingConfigEdits = ({})
            root._pendingResetAll = true
        } else {
            settings.reset("workspace")
        }
    }

    SettingsBinding {
        id: settings
        loadCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "workspace-settings", "get"]
        value: root.config
        fallbackErrors: ({
            "load": "Resposta inválida ao carregar workspaces",
            "save:workspace": "Resposta inválida ao salvar workspaces",
            "reset:workspace": "Resposta inválida ao restaurar workspaces"
        })
        saveCommandFactory: function(snapshot) {
            return [Quickshell.shellDir + "/scripts/session-daemon.sh", "workspace-settings", "set", JSON.stringify(snapshot)]
        }
        resetCommandFactory: function(snapshot, kind) {
            return [Quickshell.shellDir + "/scripts/session-daemon.sh", "workspace-settings", "reset"]
        }
        onOperationFinished: function(operation, kind, response, snapshot, revision,
                                      success, current, changedKinds) {
            if (operation === "load") {
                root.loaded = success
                if (success) {
                    if (root._pendingResetAll) {
                        const edits = root._pendingConfigEdits
                        root.config = WorkspacePrefs.mergeConfigEdits(
                            WorkspacePrefs.defaultConfig(), edits)
                        root._pendingResetAll = false
                        settings.reset("workspace")
                        if (Object.keys(edits).length > 0)
                            settings.scheduleSave("workspace")
                    } else {
                        root.config = WorkspacePrefs.mergeConfigEdits(
                            response, root._pendingConfigEdits)
                        if (Object.keys(root._pendingConfigEdits).length > 0)
                            settings.scheduleSave("workspace")
                    }
                    root._pendingConfigEdits = ({})
                }
            } else if (operation === "reset" && success && current)
                root.config = WorkspacePrefs.normalizeConfig(response)
            root.error = settings.error
        }
    }
}

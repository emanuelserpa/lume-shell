pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.WindowManager
import qs.services
import "../services/MangoWorkspace.js" as MangoWorkspace
import "../services/WorkspaceModel.js" as WorkspaceModel

Item {
    id: root
    required property var theme
    required property var screen
    property bool plain: false
    implicitWidth: row.implicitWidth
    implicitHeight: root.theme.barContentHeight

    property real wheelAccumulator: 0
    property bool wheelGestureLocked: false

    // Hyprland keeps its native model for occupancy and stable numeric IDs.
    // Other compositors share Quickshell's ext-workspace-v1 model.
    readonly property string compositor: CompositorState.sessionKind
    readonly property bool hyprlandActive: CompositorState.hyprlandNativeEnabled
    readonly property bool mangoActive:
        CompositorState.mangoCompatibilityEnabled && MangoState.available
    readonly property int hyprlandWorkspaceCount: WorkspacePreferenceState.workspaceCount
    readonly property var hyprlandWorkspaceSlots: WorkspacePreferenceState.orderedVisibleIds.map(
        function(id) { return { id: id } }
    )

    // qmllint disable unresolved-type
    readonly property var protocolWindowsets:
        WorkspacePreferenceState.sortWorkspaces(
            WorkspaceModel.visibleWindowsets(
                root.screen ? WindowManager.screenProjection(root.screen).windowsets : [],
                root.compositor === "mango"
            ),
            WorkspacePreferenceState.workspaceCount
        )
    // qmllint enable unresolved-type
    readonly property bool protocolWorkspacesAvailable: root.protocolWindowsets.length > 0

    readonly property var mangoVisibleWorkspaces:
        WorkspacePreferenceState.sortWorkspaces(
            MangoState.visibleTags(root.screen?.name ?? ""),
            WorkspacePreferenceState.workspaceCount
        )

    readonly property var visibleWorkspaces:
        root.hyprlandActive ? root.hyprlandWorkspaceSlots
        : root.protocolWorkspacesAvailable ? root.protocolWindowsets
        : root.mangoActive ? root.mangoVisibleWorkspaces : []

    Component.onCompleted: workspaceRefresh.start()

    function visibleHyprlandSlots() {
        const slots = []
        // qmllint disable unqualified
        const monitor = root.hyprlandActive && root.screen ? Hyprland.monitorFor(root.screen) : null
        const allWorkspaces = Hyprland.workspaces.values
        // qmllint enable unqualified
        const monitorName = String(monitor?.name ?? root.screen?.name ?? "")
        const activeMonitorWorkspace = monitor?.activeWorkspace ?? null

        for (let i = 0; i < root.hyprlandWorkspaceSlots.length; i++) {
            const slotId = Number(root.hyprlandWorkspaceSlots[i].id)
            let wsObj = null
            for (let j = 0; j < allWorkspaces.length; j++) {
                if (Number(allWorkspaces[j].id) === slotId) {
                    wsObj = allWorkspaces[j]
                    break
                }
            }
            const wsMon = String(wsObj?.monitor?.name ?? "")
            const belongs = !monitorName || !wsMon || wsMon === monitorName
            const isActive = activeMonitorWorkspace
                ? Number(activeMonitorWorkspace.id) === slotId
                : WorkspaceModel.isHyprlandWorkspaceActiveOnMonitor(wsObj, monitor)
            const isUrgent = Boolean(wsObj?.urgent)
            const shown = WorkspacePreferenceState.occupiedOnly
                ? belongs && (isActive || isUrgent || WorkspaceModel.hasHyprlandWindows(wsObj))
                : belongs
            if (shown)
                slots.push({ id: slotId, active: isActive })
        }
        return slots
    }

    function focusWorkspace(selector) {
        Quickshell.execDetached([
            Quickshell.shellDir + "/scripts/compositor-dispatch.sh",
            "workspace",
            String(selector)
        ])
    }

    Timer {
        id: wheelUnlock
        interval: 240
        repeat: false
        onTriggered: {
            root.wheelGestureLocked = false
            root.wheelAccumulator = 0
        }
    }

    // Hyprland's workspace objects can lag behind window events. Refresh after
    // occupancy changes so the bar promptly adds/removes occupied workspaces.
    Timer {
        id: workspaceRefresh
        interval: 50
        repeat: false
        // Quickshell.Hyprland singleton requires runtime plugin metadata in Qt 6.12+.
        // qmllint disable unqualified
        onTriggered: Hyprland.refreshWorkspaces()
        // qmllint enable unqualified
    }

    Connections {
        // qmllint disable unqualified
        target: root.hyprlandActive ? Hyprland : null
        // qmllint enable unqualified

        function onRawEvent(event) {
            if (event.name === "openwindow" || event.name === "closewindow"
                    || event.name === "movewindowv2")
                workspaceRefresh.restart()
        }
    }

    Row {
        id: row
        anchors.verticalCenter: parent.verticalCenter
        spacing: root.theme.spacingTokens.xsPlus

        Repeater {
            model: root.visibleWorkspaces

            delegate: Rectangle {
                id: workspaceDelegate
                required property var modelData
                required property int index
                readonly property var monitor:
                    // qmllint disable unqualified
                    root.hyprlandActive && root.screen ? Hyprland.monitorFor(root.screen) : null
                    // qmllint enable unqualified
                // Keep this as a QML property binding so Quickshell's
                // activeWorkspaceChanged signal invalidates the highlight.
                readonly property var activeMonitorWorkspace:
                    root.hyprlandActive ? monitor?.activeWorkspace ?? null : null
                readonly property int workspaceNumber:
                    root.hyprlandActive ? Number(modelData?.id ?? 0) : 0
                readonly property bool belongsToScreen: {
                    if (!root.hyprlandActive)
                        return true

                    const monitorName = String(monitor?.name ?? root.screen?.name ?? "")
                    const workspaceMonitor = String(ws?.monitor?.name ?? "")
                    return !monitorName || !workspaceMonitor || workspaceMonitor === monitorName
                }
                property var ws: {
                    if (!root.hyprlandActive)
                        return modelData

                    // qmllint disable unqualified
                    const workspaces = Hyprland.workspaces.values
                    // qmllint enable unqualified
                    for (let i = 0; i < workspaces.length; i++) {
                        if (Number(workspaces[i].id) === workspaceNumber)
                            return workspaces[i]
                    }
                    return null
                }
                property int workspaceIndex: index
                property bool active: root.hyprlandActive
                    ? (activeMonitorWorkspace
                        ? Number(activeMonitorWorkspace.id) === workspaceNumber
                        : WorkspaceModel.isHyprlandWorkspaceActiveOnMonitor(ws, monitor))
                    : ws !== null ? ws.active : false
                property bool urgent: ws !== null ? ws.urgent : false

                // Keep stable numeric IDs for every slot; allow switching between
                // occupied-only and fixed N slots from WorkspacePreferenceState.
                // Clicks dispatch the slot ID directly, independent of index.
                visible: root.hyprlandActive
                    ? (WorkspacePreferenceState.occupiedOnly
                        ? belongsToScreen && (active || urgent || WorkspaceModel.hasHyprlandWindows(ws))
                        : belongsToScreen)
                    : true

                width: Math.max(root.theme.barWorkspaceMinWidth,
                                label.implicitWidth + root.theme.barWorkspaceHorizontalPadding)
                height: root.theme.barStyleSpec.underlineActiveWorkspace
                        ? root.theme.pillHeight : root.theme.pillHeight - 2
                radius: root.theme.barItemRadius
                clip: true

                color: urgent ? root.theme.red
                              : active && !root.theme.barStyleSpec.underlineActiveWorkspace ? root.theme.workspaceAccent
                              : root.plain ? "transparent" : root.theme.pillBackground

                border.width: root.plain ? 0 : 1
                border.color: urgent ? root.theme.red
                            : active ? root.theme.workspaceAccent
                            : hover.containsMouse ? root.theme.pillBorderHover
                            : root.theme.pillBorder

                Rectangle {
                    visible: root.theme.barStyleSpec.underlineActiveWorkspace && parent.active && !parent.urgent
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: 2
                    color: root.theme.workspaceAccent
                }

                Behavior on color {
                    enabled: root.theme.qmlAnimationsEnabled
                    ColorAnimation { duration: root.theme.motionFast; easing.type: root.theme.motionEasing }
                }
                Behavior on border.color {
                    enabled: root.theme.qmlAnimationsEnabled
                    ColorAnimation { duration: root.theme.motionFast; easing.type: root.theme.motionEasing }
                }

                Rectangle {
                    anchors.fill: parent
                    radius: parent.radius
                    color: root.theme.stateLayer(
                        root.theme.surfaceForeground,
                        hover.pressed ? "pressed" : hover.containsMouse ? "hover" : "none"
                    )
                    Behavior on color {
                        enabled: root.theme.qmlAnimationsEnabled
                        ColorAnimation { duration: root.theme.motionFast; easing.type: root.theme.motionEasing }
                    }
                }

                Text {
                    id: label
                    readonly property int displayNumber: {
                        if (root.hyprlandActive)
                            return workspaceDelegate.workspaceNumber
                        return WorkspaceModel.numericWorkspaceNumber(
                            workspaceDelegate.ws,
                            {
                                protocol: root.protocolWorkspacesAvailable,
                                mango: root.mangoActive,
                                maximum: 10
                            }
                        )
                    }
                    readonly property string rawCompositorLabel: String(
                        workspaceDelegate.ws?.name ?? workspaceDelegate.ws?.id ?? (workspaceDelegate.workspaceIndex + 1)
                    )
                    anchors.fill: parent
                    anchors.topMargin: -1
                    anchors.bottomMargin: 1
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    renderType: Text.NativeRendering
                    text: displayNumber > 0
                        ? WorkspacePreferenceState.formatLabel(displayNumber, rawCompositorLabel)
                        : rawCompositorLabel
                    color: workspaceDelegate.urgent ? root.theme.backgroundOpaque
                         : workspaceDelegate.active ? (root.theme.barStyleSpec.underlineActiveWorkspace
                                            ? root.theme.workspaceAccent : root.theme.primaryForeground)
                         : hover.containsMouse ? root.theme.workspaceAccent
                         : (root.theme.isLight || root.theme.barStyleSpec.hasTopScrim
                            ? root.theme.surfaceForeground : root.theme.offWhite)
                    font.family: root.theme.barStyleSpec.monospaceClock
                                 ? root.theme.monoFontFamily : root.theme.nerdFontFamily
                    font.pixelSize: root.theme.iconTokens.mdPlus
                    font.weight: Font.DemiBold
                    font.hintingPreference: Font.PreferFullHinting
                }

                MouseArea {
                    id: hover
                    anchors.fill: parent
                    hoverEnabled: true

                    onClicked: {
                        // Hyprland uses fixed numeric slots, including when an
                        // empty workspace has no current workspace object.
                        if (root.hyprlandActive) {
                            root.focusWorkspace(String(parent.workspaceNumber))
                            return
                        }
                        // ext-workspace-v1 is the shared activation path for
                        // Mango, labwc, Sway, niri, and compatible compositors.
                        else if (root.protocolWorkspacesAvailable && parent.ws !== null
                                && parent.ws.canActivate !== false
                                && typeof parent.ws.activate === "function")
                            parent.ws.activate()
                        else if (root.mangoActive) {
                            const tag = WorkspaceModel.numericWorkspaceNumber(
                                parent.ws, { mango: true })
                            if (tag > 0)
                                MangoState.dispatchWorkspace(tag, root.screen?.name ?? "")
                        }
                        else
                            root.focusWorkspace(String(parent.ws?.name ?? parent.ws?.id ?? ""))
                    }
                }
            }
        }
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.NoButton
        onWheel: function(wheel) {
            wheel.accepted = true

            if (wheel.phase === Qt.ScrollBegin) {
                root.wheelAccumulator = 0
                root.wheelGestureLocked = false
            }

            if (wheel.phase === Qt.ScrollEnd) {
                root.wheelAccumulator = 0
                root.wheelGestureLocked = false
                return
            }

            if (root.wheelGestureLocked) {
                wheelUnlock.restart()
                return
            }

            const hasPixelDelta = wheel.pixelDelta.y !== 0
            const delta = hasPixelDelta
                          ? wheel.pixelDelta.y
                          : wheel.angleDelta.y
            const threshold = hasPixelDelta ? 42 : 120

            if (delta === 0)
                return

            root.wheelAccumulator += delta

            if (Math.abs(root.wheelAccumulator) < threshold)
                return

            if (root.hyprlandActive) {
                if (WorkspacePreferenceState.isDefaultOrder && WorkspacePreferenceState.occupiedOnly) {
                    // Keep Hyprland's relative dispatch semantics and native order.
                    root.focusWorkspace(root.wheelAccumulator > 0 ? "e-1" : "e+1")
                } else {
                    const slots = root.visibleHyprlandSlots()
                    const currentSlot = slots.find(function(slot) { return slot.active })
                    const nextId = WorkspacePreferenceState.adjacentSlotId(
                        slots,
                        currentSlot?.id ?? 0,
                        root.wheelAccumulator > 0 ? -1 : 1
                    )
                    if (nextId !== null)
                        root.focusWorkspace(String(nextId))
                }
            } else if (root.protocolWorkspacesAvailable) {
                const current = root.protocolWindowsets.find(w => w.active)
                const next = WorkspaceModel.adjacentWindowset(
                    root.protocolWindowsets,
                    current?.name ?? "",
                    root.wheelAccumulator > 0 ? -1 : 1
                )
                if (next?.canActivate)
                    next.activate()
            } else if (root.mangoActive) {
                const workspaces = MangoState.tagsForOutput(root.screen?.name ?? "")
                const active = workspaces.find(function(workspace) { return workspace.active })
                const next = MangoWorkspace.adjacentTag(
                    active?.number ?? 0,
                    root.wheelAccumulator > 0 ? -1 : 1,
                    workspaces.length
                )
                if (next !== null)
                    MangoState.dispatchWorkspace(next, root.screen?.name ?? "")
            }
            root.wheelAccumulator = 0
            root.wheelGestureLocked = true
            wheelUnlock.restart()
        }
    }
}

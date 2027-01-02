pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import "../services/i18n/I18nLogic.js" as I18nLogic

Column {
    id: root

    required property var themeColors
    property string language: "pt_BR"
    function tr(key, params) { return I18nLogic.translate(root.language, key, params) }
    required property var barState
    required property string kbZone
    property string selectedKind: "module" // "module" | "island"
    property string selectedModuleId: "clock"
    property string selectedZone: "center"
    property int selectedIslandIndex: 0

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cMuted: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cCardHover: root.themeColors.surfaceHover
    readonly property var selectedMeta: root.barState.moduleMeta(root.selectedModuleId)
    readonly property var selectedModuleLoc: root.barState.moduleLocation(root.selectedModuleId)
    readonly property string activeZone: root.selectedKind === "island"
        ? root.selectedZone
        : root.selectedModuleLoc.zone
    readonly property int activeIslandIndex: root.selectedKind === "island"
        ? root.selectedIslandIndex
        : root.selectedModuleLoc.islandIndex
    readonly property var activeZoneIslands: root.barState.zoneIslands(
        root.activeZone === "hidden" ? "right" : root.activeZone
    )
    readonly property bool selectedHidden: root.selectedKind === "module"
        && root.barState.isModuleHidden(root.selectedModuleId)
    readonly property var hiddenModules: root.barState.layout.hidden ?? []
    readonly property var clockCfg: root.barState.clock
    readonly property string liveClockPreview: {
        const now = new Date()
        const timeStr = Qt.formatDateTime(now, root.barState.clockTimePattern())
        if (!clockCfg.showDate)
            return timeStr
        const dateStr = root.barState.formatClockDate(now)
        return dateStr + " · " + timeStr
    }

    signal zoneSelected(string zone)

    width: parent ? parent.width : 0
    spacing: root.themeColors.spacingTokens.xl ?? 12

    function _zoneLabel(zone) {
        for (let i = 0; i < root.barState.barZones.length; i++) {
            if (root.barState.barZones[i].id === zone)
                return root.barState.barZones[i].label
        }
        return zone
    }

    function _syncSelection() {
        if (root.selectedKind === "island") {
            const list = root.barState.zoneIslands(root.selectedZone)
            if (list.length === 0) {
                const ordered = allOrderedIslands()
                if (ordered.length > 0) {
                    root.selectedZone = ordered[0].zone
                    root.selectedIslandIndex = ordered[0].islandIndex
                } else {
                    root.selectedIslandIndex = 0
                }
            } else if (root.selectedIslandIndex >= list.length) {
                root.selectedIslandIndex = list.length - 1
            } else if (root.selectedIslandIndex < 0) {
                root.selectedIslandIndex = 0
            }
        } else {
            const loc = root.barState.moduleLocation(root.selectedModuleId)
            if (loc.zone !== "hidden") {
                root.selectedZone = loc.zone
                root.selectedIslandIndex = Math.max(0, loc.islandIndex)
            }
        }
    }

    function allOrderedIds() {
        return [].concat(
            root.barState.zoneModules("left"),
            root.barState.zoneModules("center"),
            root.barState.zoneModules("right")
        )
    }

    function allOrderedIslands() {
        const zones = ["left", "center", "right"]
        const out = []
        for (let z = 0; z < zones.length; z++) {
            const list = root.barState.zoneIslands(zones[z])
            for (let i = 0; i < list.length; i++)
                out.push({ zone: zones[z], islandIndex: i, modules: list[i] })
        }
        return out
    }

    function selectModule(moduleId, zone, islandIndex) {
        root.selectedKind = "module"
        root.selectedModuleId = moduleId
        if (zone && zone !== "hidden")
            root.selectedZone = zone
        if (islandIndex !== undefined && islandIndex >= 0)
            root.selectedIslandIndex = islandIndex
        root.zoneSelected("barLayout")
    }

    function selectIsland(zone, islandIndex) {
        root.selectedKind = "island"
        root.selectedZone = zone
        root.selectedIslandIndex = Math.max(0, islandIndex)
        const list = root.barState.zoneIslands(zone)
        if (list[root.selectedIslandIndex] && list[root.selectedIslandIndex].length > 0)
            root.selectedModuleId = list[root.selectedIslandIndex][0]
        root.zoneSelected("barLayout")
    }

    function stepSelection(delta, reorder) {
        root._syncSelection()
        if (root.selectedKind === "island") {
            if (reorder) {
                const res = root.barState.moveIsland(root.selectedZone, root.selectedIslandIndex, delta)
                root.selectedZone = res.zone
                root.selectedIslandIndex = res.islandIndex
                root.zoneSelected("barLayout")
                return
            }
            const islands = root.allOrderedIslands()
            if (islands.length === 0)
                return
            let idx = islands.findIndex(function(item) {
                return item.zone === root.selectedZone && item.islandIndex === root.selectedIslandIndex
            })
            if (idx < 0)
                idx = 0
            idx = (idx + (delta < 0 ? -1 : 1) + islands.length) % islands.length
            root.selectIsland(islands[idx].zone, islands[idx].islandIndex)
            return
        }

        if (reorder && !root.selectedHidden) {
            root.barState.moveModule(root.selectedModuleId, delta)
            root._syncSelection()
            root.zoneSelected("barLayout")
            return
        }
        const ids = root.allOrderedIds()
        if (ids.length === 0)
            return
        let idx = ids.indexOf(root.selectedModuleId)
        if (idx < 0)
            idx = 0
        idx = (idx + (delta < 0 ? -1 : 1) + ids.length) % ids.length
        const loc = root.barState.moduleLocation(ids[idx])
        root.selectModule(ids[idx], loc.zone, loc.islandIndex)
    }

    function stepSelectedModule(delta, reorder) {
        stepSelection(delta, reorder)
    }

    function moveSelectedToZone(targetZone) {
        root._syncSelection()
        if (root.selectedKind === "island") {
            const res = root.barState.moveIslandToZone(root.selectedZone, root.selectedIslandIndex, targetZone)
            root.selectedZone = res.zone
            root.selectedIslandIndex = res.islandIndex
        } else {
            root.barState.moveModuleToZone(root.selectedModuleId, targetZone)
            root._syncSelection()
        }
        root.zoneSelected("barLayout")
    }

    function cycleSelectedZone() {
        const zones = ["left", "center", "right"]
        const current = root.activeZone === "hidden" ? "right" : root.activeZone
        const idx = zones.indexOf(current)
        const nextZone = zones[(idx + 1) % zones.length]
        root.moveSelectedToZone(nextZone)
    }

    function createIslandInActiveZone(moveCurrentModule) {
        const z = root.activeZone === "hidden" ? "right" : root.activeZone
        const res = root.barState.addIsland(z)
        if (moveCurrentModule && !root.selectedHidden && root.selectedKind === "module") {
            root.barState.moveModuleToIsland(root.selectedModuleId, res.zone, res.islandIndex)
            root.selectModule(root.selectedModuleId, res.zone, res.islandIndex)
        } else {
            root.selectIsland(res.zone, res.islandIndex)
        }
    }

    function deleteSelectedIsland() {
        const z = root.activeZone === "hidden" ? "right" : root.activeZone
        const idx = root.activeIslandIndex
        root.barState.removeIsland(z, idx)
        const remaining = root.barState.zoneIslands(z)
        if (remaining.length > 0) {
            root.selectIsland(z, Math.min(idx, remaining.length - 1))
        } else {
            const ordered = root.allOrderedIslands()
            if (ordered.length > 0)
                root.selectIsland(ordered[0].zone, ordered[0].islandIndex)
            else
                root.selectedKind = "island"
        }
    }

    function hideSelectedModule() {
        const target = root.selectedModuleId
        root.barState.setModuleHidden(target, true)
        const remaining = root.allOrderedIds()
        if (remaining.length > 0) {
            const loc = root.barState.moduleLocation(remaining[0])
            root.selectModule(remaining[0], loc.zone, loc.islandIndex)
        }
    }

    function adjustIslandSpacing(delta) {
        root.barState.setIslandSpacing(root.barState.islandSpacing + delta)
        root.zoneSelected("barLayout")
    }

    function chipText(moduleId) {
        if (moduleId === "clock")
            return Qt.formatDateTime(new Date(), root.barState.clockTimePattern())
        if (moduleId === "workspaces")
            return "󰖟 ₁ "
        return String(root.barState.moduleMeta(moduleId)?.glyph ?? "?")
    }

    Connections {
        target: root.barState
        function onLayoutChanged() { root._syncSelection() }
    }

    // 1. ILHAS E ITENS DA BARRA
    Rectangle {
        width: parent.width
        height: layoutCol.implicitHeight + 32
        radius: root.themeColors.radiusLg
        color: root.themeColors.adaptiveCardSurface
        border.width: root.kbZone === "barLayout" ? 2 : 1
        border.color: root.kbZone === "barLayout" ? root.cAccent : root.themeColors.adaptiveCardBorder

        Column {
            id: layoutCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 16
            spacing: root.themeColors.spacingTokens.md

            // Cabeçalho com seleção atual + restaurar padrão
            RowLayout {
                width: parent.width
                spacing: 6

                Text {
                    text: root.kbZone === "barLayout"
                          ? "ILHAS DA BARRA · SHIFT+◀▶ MOVER"
                          : "ILHAS DA BARRA"
                    color: root.kbZone === "barLayout" ? root.cAccent : root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.meta
                    font.weight: Font.Bold
                    font.letterSpacing: 0.6
                }

                Text {
                    text: root.selectedKind === "island"
                          ? ("·  Ilha " + (root.activeIslandIndex + 1) + " (" + root._zoneLabel(root.activeZone) + ")")
                          : ("·  " + String(root.selectedMeta?.label ?? root.selectedModuleId)
                             + (root.selectedHidden
                                ? " (Oculto)"
                                : " · Ilha " + (root.activeIslandIndex + 1) + " (" + root._zoneLabel(root.activeZone) + ")"))
                    color: root.cAccent
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                Rectangle {
                    visible: !root.barState.isDefaultLayout
                    width: resetLayoutTxt.implicitWidth + 14
                    height: 22
                    radius: 11
                    color: resetLayoutHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: activeFocus ? 2 : 1
                    border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                    activeFocusOnTab: visible
                    Keys.onReturnPressed: root.barState.resetLayout()
                    Keys.onEnterPressed: root.barState.resetLayout()
                    Keys.onSpacePressed: root.barState.resetLayout()
                    Text {
                        id: resetLayoutTxt
                        anchors.centerIn: parent
                        text: "Padrão"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: resetLayoutHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: root.barState.resetLayout() }
                }
            }

            // Mini-barra interativa ao vivo (Esquerda | Centro | Direita com múltiplas ilhas)
            Rectangle {
                width: parent.width
                height: 48
                radius: root.themeColors.radiusSm
                clip: true
                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.42)
                border.width: 1
                border.color: root.themeColors.glassBorderSubtle

                Flickable {
                    id: miniFlick
                    readonly property var spec: root.barState.styleSpec
                    readonly property int previewGap: Math.max(2, Math.round(root.barState.islandSpacing * 0.6))
                    anchors.fill: parent
                    anchors.margins: 5
                    clip: true
                    contentWidth: Math.max(width, miniRow.implicitWidth)
                    contentHeight: height
                    interactive: contentWidth > width
                    boundsBehavior: Flickable.StopAtBounds

                    Rectangle {
                        x: 0
                        y: 0
                        width: miniFlick.contentWidth
                        height: miniFlick.height
                        visible: miniFlick.spec.hasBarBackdrop
                        radius: miniFlick.spec.docked ? 2 : 10
                        color: miniFlick.spec.docked ? root.themeColors.backgroundOpaque : root.themeColors.surface
                        border.width: 1
                        border.color: root.themeColors.barIslandBorder
                    }

                    RowLayout {
                        id: miniRow
                        width: miniFlick.contentWidth
                        height: miniFlick.height
                        spacing: 6

                        Repeater {
                            model: ["left", "center", "right"]

                            delegate: Item {
                                id: zoneSlot
                                required property string modelData
                                required property int index
                                readonly property var islandsModel: root.barState.zoneIslands(modelData)

                                Layout.fillWidth: modelData === "center"
                                Layout.preferredWidth: modelData === "center"
                                    ? Math.max(zoneIslandsRow.implicitWidth, 16)
                                    : zoneIslandsRow.implicitWidth
                                Layout.minimumWidth: zoneIslandsRow.implicitWidth
                                Layout.fillHeight: true

                                Row {
                                    id: zoneIslandsRow
                                    anchors.verticalCenter: parent.verticalCenter
                                    anchors.left: zoneSlot.modelData === "left" ? parent.left : undefined
                                    anchors.horizontalCenter: zoneSlot.modelData === "center" ? parent.horizontalCenter : undefined
                                    anchors.right: zoneSlot.modelData === "right" ? parent.right : undefined
                                    spacing: miniFlick.spec.usesIslands ? miniFlick.previewGap : 4

                                    Repeater {
                                        model: zoneSlot.islandsModel
                                        delegate: Rectangle {
                                            id: islandCapsule
                                            required property var modelData
                                            required property int index
                                            readonly property bool isIslandSel: root.selectedKind === "island"
                                                && root.selectedZone === zoneSlot.modelData
                                                && root.selectedIslandIndex === index
                                            readonly property bool containsSelMod: root.selectedKind === "module"
                                                && !root.selectedHidden
                                                && root.activeZone === zoneSlot.modelData
                                                && root.activeIslandIndex === index
                                            readonly property bool isEmpty: modelData.length === 0

                                            width: isEmpty ? 30 : (islandChipRow.implicitWidth + 8)
                                            height: 30
                                            radius: miniFlick.spec.itemRadius > 0 ? 8 : 2
                                            color: isIslandSel
                                                   ? root.themeColors.withAlpha(root.cAccent, 0.18)
                                                   : (miniFlick.spec.usesIslands || isEmpty
                                                      ? root.themeColors.glassCardSurface
                                                      : "transparent")
                                            border.width: isIslandSel ? 1.5 : ((miniFlick.spec.usesIslands || isEmpty || containsSelMod) ? 1 : 0)
                                            border.color: isIslandSel || containsSelMod
                                                          ? root.cAccent
                                                          : root.themeColors.barIslandBorder

                                            TapHandler {
                                                onTapped: root.selectIsland(zoneSlot.modelData, islandCapsule.index)
                                            }

                                            Text {
                                                visible: islandCapsule.isEmpty
                                                anchors.centerIn: parent
                                                text: "I" + (islandCapsule.index + 1)
                                                color: islandCapsule.isIslandSel ? root.cAccent : root.cMuted
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 9
                                                font.weight: Font.DemiBold
                                            }

                                            Row {
                                                id: islandChipRow
                                                visible: !islandCapsule.isEmpty
                                                anchors.centerIn: parent
                                                spacing: 3
                                                Repeater {
                                                    model: islandCapsule.modelData
                                                    delegate: Rectangle {
                                                        id: modChip
                                                        required property string modelData
                                                        readonly property bool isSel: root.selectedKind === "module"
                                                            && modChip.modelData === root.selectedModuleId
                                                        width: Math.max(20, modChipLbl.implicitWidth + 8)
                                                        height: 22
                                                        radius: miniFlick.spec.itemRadius > 0 ? 5 : 1
                                                        color: isSel
                                                               ? root.cAccent
                                                               : (modHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                                        border.width: isSel ? 0 : 1
                                                        border.color: root.themeColors.pillBorder
                                                        Text {
                                                            id: modChipLbl
                                                            anchors.centerIn: parent
                                                            text: root.chipText(modChip.modelData)
                                                            color: modChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                                            font.family: root.themeColors.nerdFontFamily
                                                            font.pixelSize: 10
                                                            font.weight: Font.DemiBold
                                                        }
                                                        HoverHandler { id: modHov; cursorShape: Qt.PointingHandCursor }
                                                        TapHandler {
                                                            onTapped: root.selectModule(modChip.modelData, zoneSlot.modelData, islandCapsule.index)
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Linha 1: Alternar Módulo/Ilha + Reordenar [◀][▶] + Ações + Zonas
            Flow {
                width: parent.width
                spacing: 8

                // Alterna foco entre Módulo selecionado e sua Ilha
                Rectangle {
                    height: 26
                    width: kindRow.implicitWidth + 4
                    radius: 8
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

                    Row {
                        id: kindRow
                        anchors.centerIn: parent
                        spacing: 2
                        Repeater {
                            model: [
                                { id: "module", label: root.tr("bar_layout.module") },
                                { id: "island", label: root.tr("bar_layout.island") }
                            ]
                            delegate: Rectangle {
                                id: kindBtn
                                required property var modelData
                                readonly property bool selected: root.selectedKind === modelData.id
                                width: kindTxt.implicitWidth + 10
                                height: 22
                                radius: 6
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (kindHov.hovered ? root.cCardHover : "transparent")
                                border.width: activeFocus ? 2 : (selected ? 1 : 0)
                                border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                                activeFocusOnTab: true
                                Keys.onReturnPressed: {
                                    if (kindBtn.modelData.id === "island")
                                        root.selectIsland(root.activeZone === "hidden" ? "right" : root.activeZone, Math.max(0, root.activeIslandIndex))
                                    else
                                        root.selectModule(root.selectedModuleId, root.activeZone, root.activeIslandIndex)
                                }
                                Keys.onSpacePressed: {
                                    if (kindBtn.modelData.id === "island")
                                        root.selectIsland(root.activeZone === "hidden" ? "right" : root.activeZone, Math.max(0, root.activeIslandIndex))
                                    else
                                        root.selectModule(root.selectedModuleId, root.activeZone, root.activeIslandIndex)
                                }
                                Text {
                                    id: kindTxt
                                    anchors.centerIn: parent
                                    text: kindBtn.modelData.label
                                    color: kindBtn.selected ? root.cForeground : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: kindBtn.selected ? Font.DemiBold : Font.Medium
                                }
                                HoverHandler { id: kindHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        if (kindBtn.modelData.id === "island")
                                            root.selectIsland(root.activeZone === "hidden" ? "right" : root.activeZone, Math.max(0, root.activeIslandIndex))
                                        else
                                            root.selectModule(root.selectedModuleId, root.activeZone, root.activeIslandIndex)
                                    }
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    width: 28
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: modLeftHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: activeFocus ? 2 : 1
                    border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                    opacity: root.selectedHidden ? 0.4 : 1.0
                    activeFocusOnTab: !root.selectedHidden
                    Keys.onReturnPressed: if (!root.selectedHidden) root.stepSelection(-1, true)
                    Keys.onSpacePressed: if (!root.selectedHidden) root.stepSelection(-1, true)
                    Text {
                        anchors.centerIn: parent
                        text: "◀"
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: modLeftHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        enabled: !root.selectedHidden
                        onTapped: root.stepSelection(-1, true)
                    }
                }

                Rectangle {
                    width: 28
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: modRightHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: activeFocus ? 2 : 1
                    border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                    opacity: root.selectedHidden ? 0.4 : 1.0
                    activeFocusOnTab: !root.selectedHidden
                    Keys.onReturnPressed: if (!root.selectedHidden) root.stepSelection(1, true)
                    Keys.onSpacePressed: if (!root.selectedHidden) root.stepSelection(1, true)
                    Text {
                        anchors.centerIn: parent
                        text: "▶"
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: modRightHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        enabled: !root.selectedHidden
                        onTapped: root.stepSelection(1, true)
                    }
                }

                // Ocultar/Mostrar (modo módulo) ou Excluir ilha (modo ilha)
                Rectangle {
                    visible: root.selectedKind === "module"
                    width: hideBtnRow.implicitWidth + 14
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: hideHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: activeFocus ? 2 : 1
                    border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                    activeFocusOnTab: visible
                    Keys.onReturnPressed: {
                        root.zoneSelected("barLayout")
                        if (root.selectedHidden)
                            root.barState.setModuleHidden(root.selectedModuleId, false, root.selectedZone, root.selectedIslandIndex)
                        else
                            root.hideSelectedModule()
                    }
                    Keys.onSpacePressed: {
                        root.zoneSelected("barLayout")
                        if (root.selectedHidden)
                            root.barState.setModuleHidden(root.selectedModuleId, false, root.selectedZone, root.selectedIslandIndex)
                        else
                            root.hideSelectedModule()
                    }

                    Row {
                        id: hideBtnRow
                        anchors.centerIn: parent
                        spacing: 4
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.selectedHidden ? "󰈈" : "󰈉"
                            color: root.cSecondary
                            font.family: root.themeColors.nerdFontFamily
                            font.pixelSize: root.themeColors.iconTokens.sm
                        }
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.selectedHidden ? root.tr("common.show") : root.tr("common.hide")
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                    }
                    HoverHandler { id: hideHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        onTapped: {
                            root.zoneSelected("barLayout")
                            if (root.selectedHidden)
                                root.barState.setModuleHidden(root.selectedModuleId, false, root.selectedZone, root.selectedIslandIndex)
                            else
                                root.hideSelectedModule()
                        }
                    }
                }

                Rectangle {
                    visible: root.selectedKind === "island" && root.activeZoneIslands.length > 0
                    width: delIslandTxt.implicitWidth + 14
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: delIslandHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: activeFocus ? 2 : 1
                    border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                    activeFocusOnTab: visible
                    Keys.onReturnPressed: root.deleteSelectedIsland()
                    Keys.onSpacePressed: root.deleteSelectedIsland()
                    Text {
                        id: delIslandTxt
                        anchors.centerIn: parent
                        text: root.tr("bar_layout.delete_island")
                        color: root.themeColors.red
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: delIslandHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: root.deleteSelectedIsland() }
                }

                // Zona alvo (move módulo ou ilha inteira entre Esquerda | Centro | Direita)
                Rectangle {
                    height: 26
                    width: zonePillRow.implicitWidth + 4
                    radius: 8
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

                    Row {
                        id: zonePillRow
                        anchors.centerIn: parent
                        spacing: 2
                        Repeater {
                            model: root.barState.barZones
                            delegate: Rectangle {
                                id: zoneBtn
                                required property var modelData
                                readonly property bool selected: root.activeZone === modelData.id
                                width: zoneBtnTxt.implicitWidth + 10
                                height: 22
                                radius: 6
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (zoneHov.hovered ? root.cCardHover : "transparent")
                                border.width: activeFocus ? 2 : (selected ? 1 : 0)
                                border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                                activeFocusOnTab: true
                                Keys.onReturnPressed: root.moveSelectedToZone(zoneBtn.modelData.id)
                                Keys.onSpacePressed: root.moveSelectedToZone(zoneBtn.modelData.id)
                                Text {
                                    id: zoneBtnTxt
                                    anchors.centerIn: parent
                                    text: zoneBtn.modelData.label
                                    color: zoneBtn.selected ? root.cForeground : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: zoneBtn.selected ? Font.DemiBold : Font.Medium
                                }
                                HoverHandler { id: zoneHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.moveSelectedToZone(zoneBtn.modelData.id)
                                }
                            }
                        }
                    }
                }
            }

            // Linha 2: Ilhas da zona ativa (mover módulo entre ilhas ou selecionar/criar ilha) + Espaçamento
            RowLayout {
                width: parent.width
                spacing: 6

                Flow {
                    Layout.fillWidth: true
                    spacing: 4

                    Text {
                        height: 22
                        verticalAlignment: Text.AlignVCenter
                        text: root.selectedKind === "island"
                              ? "Ilhas (" + root._zoneLabel(root.activeZone) + "):"
                              : "Mover p/ ilha:"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }

                    Repeater {
                        model: root.activeZoneIslands
                        delegate: Rectangle {
                            id: targetIslandChip
                            required property var modelData
                            required property int index
                            readonly property bool isCurrent: !root.selectedHidden
                                && root.activeIslandIndex === index
                            width: targetIslandTxt.implicitWidth + 12
                            height: 22
                            radius: 11
                            color: isCurrent
                                   ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                   : (tIslandHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface)
                            border.width: activeFocus ? 2 : 1
                            border.color: (isCurrent || activeFocus) ? root.cAccent : root.themeColors.glassBorderSubtle
                            activeFocusOnTab: true
                            Keys.onReturnPressed: {
                                if (root.selectedKind === "island")
                                    root.selectIsland(root.activeZone, targetIslandChip.index)
                                else {
                                    root.barState.moveModuleToIsland(root.selectedModuleId, root.activeZone, targetIslandChip.index)
                                    root.selectModule(root.selectedModuleId, root.activeZone, targetIslandChip.index)
                                }
                            }
                            Keys.onSpacePressed: {
                                if (root.selectedKind === "island")
                                    root.selectIsland(root.activeZone, targetIslandChip.index)
                                else {
                                    root.barState.moveModuleToIsland(root.selectedModuleId, root.activeZone, targetIslandChip.index)
                                    root.selectModule(root.selectedModuleId, root.activeZone, targetIslandChip.index)
                                }
                            }

                            Text {
                                id: targetIslandTxt
                                anchors.centerIn: parent
                                text: root.tr("bar_layout.island_n", { num: targetIslandChip.index + 1, count: targetIslandChip.modelData.length })
                                color: targetIslandChip.isCurrent ? root.cForeground : root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                font.weight: targetIslandChip.isCurrent ? Font.DemiBold : Font.Normal
                            }
                            HoverHandler { id: tIslandHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    if (root.selectedKind === "island") {
                                        root.selectIsland(root.activeZone, targetIslandChip.index)
                                    } else {
                                        root.barState.moveModuleToIsland(root.selectedModuleId, root.activeZone, targetIslandChip.index)
                                        root.selectModule(root.selectedModuleId, root.activeZone, targetIslandChip.index)
                                    }
                                }
                            }
                        }
                    }

                    Rectangle {
                        width: newIslandTxt.implicitWidth + 12
                        height: 22
                        radius: 11
                        color: newIslandHov.hovered
                               ? root.themeColors.withAlpha(root.cAccent, 0.20)
                               : root.themeColors.glassCardSurface
                        border.width: activeFocus ? 2 : 1
                        border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                        activeFocusOnTab: true
                        Keys.onReturnPressed: root.createIslandInActiveZone(root.selectedKind === "module")
                        Keys.onSpacePressed: root.createIslandInActiveZone(root.selectedKind === "module")
                        Text {
                            id: newIslandTxt
                            anchors.centerIn: parent
                            text: root.tr("bar_layout.new_island")
                            color: root.cAccent
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            font.weight: Font.DemiBold
                        }
                        HoverHandler { id: newIslandHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: root.createIslandInActiveZone(root.selectedKind === "module")
                        }
                    }
                }

                // Controle de espaçamento entre ilhas
                Row {
                    spacing: 4
                    Layout.alignment: Qt.AlignVCenter

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.tr("bar_layout.spacing")
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }

                    Rectangle {
                        width: 22
                        height: 22
                        radius: 6
                        color: spMinusHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                        border.width: activeFocus ? 2 : 1
                        border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                        opacity: root.barState.islandSpacing > root.barState.minIslandSpacing ? 1.0 : 0.4
                        activeFocusOnTab: root.barState.islandSpacing > root.barState.minIslandSpacing
                        Keys.onReturnPressed: root.adjustIslandSpacing(-2)
                        Keys.onSpacePressed: root.adjustIslandSpacing(-2)
                        Text {
                            anchors.centerIn: parent
                            text: "−"
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                        HoverHandler { id: spMinusHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            enabled: root.barState.islandSpacing > root.barState.minIslandSpacing
                            onTapped: root.adjustIslandSpacing(-2)
                        }
                    }

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.barState.islandSpacing + "px"
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        font.weight: Font.DemiBold
                    }

                    Rectangle {
                        width: 22
                        height: 22
                        radius: 6
                        color: spPlusHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                        border.width: activeFocus ? 2 : 1
                        border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                        opacity: root.barState.islandSpacing < root.barState.maxIslandSpacing ? 1.0 : 0.4
                        activeFocusOnTab: root.barState.islandSpacing < root.barState.maxIslandSpacing
                        Keys.onReturnPressed: root.adjustIslandSpacing(2)
                        Keys.onSpacePressed: root.adjustIslandSpacing(2)
                        Text {
                            anchors.centerIn: parent
                            text: "+"
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                        HoverHandler { id: spPlusHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            enabled: root.barState.islandSpacing < root.barState.maxIslandSpacing
                            onTapped: root.adjustIslandSpacing(2)
                        }
                    }
                }
            }

            // Faixa de itens ocultos (clique para adicionar na ilha selecionada ou zona padrão)
            Flow {
                visible: root.hiddenModules.length > 0
                width: parent.width
                spacing: 4

                Text {
                    height: 22
                    verticalAlignment: Text.AlignVCenter
                    text: root.tr("bar_layout.hidden")
                    color: root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }

                Repeater {
                    model: root.hiddenModules
                    delegate: Rectangle {
                        id: hiddenChip
                        required property string modelData
                        readonly property var meta: root.barState.moduleMeta(modelData)
                        width: hiddenRow.implicitWidth + 12
                        height: 22
                        radius: 11
                        color: hiddenHov.hovered
                               ? root.themeColors.withAlpha(root.cAccent, 0.20)
                               : root.themeColors.glassCardSurface
                        border.width: activeFocus ? 2 : 1
                        border.color: activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle
                        activeFocusOnTab: true
                        Keys.onReturnPressed: {
                            const targetZ = root.selectedKind === "island" ? root.selectedZone : undefined
                            const targetI = root.selectedKind === "island" ? root.selectedIslandIndex : undefined
                            root.barState.setModuleHidden(hiddenChip.modelData, false, targetZ, targetI)
                            root.selectModule(hiddenChip.modelData, targetZ, targetI)
                        }
                        Keys.onSpacePressed: {
                            const targetZ = root.selectedKind === "island" ? root.selectedZone : undefined
                            const targetI = root.selectedKind === "island" ? root.selectedIslandIndex : undefined
                            root.barState.setModuleHidden(hiddenChip.modelData, false, targetZ, targetI)
                            root.selectModule(hiddenChip.modelData, targetZ, targetI)
                        }

                        Row {
                            id: hiddenRow
                            anchors.centerIn: parent
                            spacing: 4
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: "+"
                                color: root.cAccent
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                font.weight: Font.Bold
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: String(hiddenChip.meta?.label ?? hiddenChip.modelData)
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            }
                        }
                        HoverHandler { id: hiddenHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: {
                                const targetZ = root.selectedKind === "island" ? root.selectedZone : undefined
                                const targetI = root.selectedKind === "island" ? root.selectedIslandIndex : undefined
                                root.barState.setModuleHidden(hiddenChip.modelData, false, targetZ, targetI)
                                root.selectModule(hiddenChip.modelData, targetZ, targetI)
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. PERSONALIZAÇÃO DO RELÓGIO
    Rectangle {
        width: parent.width
        height: clockCol.implicitHeight + 32
        radius: root.themeColors.radiusLg
        color: root.themeColors.adaptiveCardSurface
        border.width: 1
        border.color: root.themeColors.adaptiveCardBorder

        Column {
            id: clockCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 16
            spacing: root.themeColors.spacingTokens.md

            RowLayout {
                width: parent.width
                spacing: 6

                Text {
                    text: root.tr("bar_layout.clock_section")
                    color: root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.meta
                    font.weight: Font.Bold
                    font.letterSpacing: 0.6
                }

                Text {
                    text: "·  " + root.liveClockPreview
                    color: root.cAccent
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    font.weight: Font.Medium
                    Layout.fillWidth: true
                }

                Rectangle {
                    visible: !root.barState.isDefaultClock
                    width: resetClockTxt.implicitWidth + 14
                    height: 22
                    radius: 11
                    color: resetClockHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    Text {
                        id: resetClockTxt
                        anchors.centerIn: parent
                        text: "Padrão"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: resetClockHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: root.barState.resetClock() }
                }
            }

            // Linha 1: 24h / 12h + Segundos + Ícones + Data
            Flow {
                width: parent.width
                spacing: 8

                Rectangle {
                    height: 26
                    width: fmt24Row.implicitWidth + 4
                    radius: 8
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

                    Row {
                        id: fmt24Row
                        anchors.centerIn: parent
                        spacing: 2
                        Repeater {
                            model: [
                                { id: true, label: "24h" },
                                { id: false, label: "12h" }
                            ]
                            delegate: Rectangle {
                                id: fmtChip
                                required property var modelData
                                readonly property bool selected: Boolean(root.clockCfg.format24h) === modelData.id
                                width: fmtChipTxt.implicitWidth + 12
                                height: 22
                                radius: 6
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (fmtHov.hovered ? root.cCardHover : "transparent")
                                border.width: selected ? 1 : 0
                                border.color: root.themeColors.glassBorderSubtle
                                Text {
                                    id: fmtChipTxt
                                    anchors.centerIn: parent
                                    text: fmtChip.modelData.label
                                    color: fmtChip.selected ? root.cForeground : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: fmtChip.selected ? Font.DemiBold : Font.Medium
                                }
                                HoverHandler { id: fmtHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.barState.setClockOption("format24h", fmtChip.modelData.id)
                                }
                            }
                        }
                    }
                }

                Repeater {
                    model: [
                        { key: "showSeconds", label: root.tr("bar_layout.seconds") },
                        { key: "showIcons", label: root.tr("bar_layout.icons") },
                        { key: "showDate", label: root.tr("bar_layout.date") }
                    ]
                    delegate: Rectangle {
                        id: clkToggle
                        required property var modelData
                        readonly property bool active: Boolean(root.clockCfg[modelData.key])
                        width: clkToggleTxt.implicitWidth + 16
                        height: 26
                        radius: 8
                        color: active
                               ? root.themeColors.withAlpha(root.cAccent, 0.22)
                               : (clkTogHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface)
                        border.width: 1
                        border.color: active ? root.cAccent : root.themeColors.glassBorderSubtle
                        Text {
                            id: clkToggleTxt
                            anchors.centerIn: parent
                            text: clkToggle.modelData.label
                            color: clkToggle.active ? root.cForeground : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            font.weight: clkToggle.active ? Font.DemiBold : Font.Medium
                        }
                        HoverHandler { id: clkTogHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: root.barState.setClockOption(clkToggle.modelData.key, !clkToggle.active)
                        }
                    }
                }
            }

            // Linha 2: Formato da data (quando Data estiver ativa)
            Flow {
                visible: Boolean(root.clockCfg.showDate)
                width: parent.width
                spacing: 8

                Text {
                    height: 26
                    verticalAlignment: Text.AlignVCenter
                    text: root.tr("bar_layout.date_label")
                    color: root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }

                Rectangle {
                    height: 26
                    width: dateFmtRow.implicitWidth + 4
                    radius: 8
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

                    Row {
                        id: dateFmtRow
                        anchors.centerIn: parent
                        spacing: 2
                        Repeater {
                            model: root.barState.dateFormats
                            delegate: Rectangle {
                                id: dateFmtChip
                                required property var modelData
                                readonly property bool selected: String(root.clockCfg.dateFormat) === modelData.id
                                width: dateFmtTxt.implicitWidth + 12
                                height: 22
                                radius: 6
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (dateFmtHov.hovered ? root.cCardHover : "transparent")
                                border.width: selected ? 1 : 0
                                border.color: root.themeColors.glassBorderSubtle
                                Text {
                                    id: dateFmtTxt
                                    anchors.centerIn: parent
                                    text: dateFmtChip.modelData.label
                                    color: dateFmtChip.selected ? root.cForeground : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: dateFmtChip.selected ? Font.DemiBold : Font.Medium
                                }
                                HoverHandler { id: dateFmtHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.barState.setClockOption("dateFormat", dateFmtChip.modelData.id)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.services

Column {
    id: root

    required property var themeColors
    required property string kbZone
    property int selectedWorkspaceId: 1
    property int wsIconIndex: 0
    property int hoveredIconIndex: -1
    property bool syncingInputText: false

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cMuted: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cCardHover: root.themeColors.surfaceHover
    readonly property int iconColumns: 10
    readonly property string selectedCustomIcon: WorkspacePreferenceState.customIconFor(root.selectedWorkspaceId)
    readonly property int selectedPositionIndex: WorkspacePreferenceState.orderedVisibleIds.indexOf(root.selectedWorkspaceId)
    readonly property bool iconInputFocused: customIconInput.activeFocus
    readonly property string activeGlyphHint: {
        const palette = WorkspacePreferenceState.iconPalette ?? []
        const hoverEntry = root.hoveredIconIndex >= 0 ? palette[root.hoveredIconIndex] : null
        if (hoverEntry)
            return hoverEntry.label + " · " + hoverEntry.glyph
        if (root.kbZone === "wsIcons") {
            const kbEntry = palette[root.wsIconIndex]
            if (kbEntry)
                return kbEntry.label + " · " + kbEntry.glyph
        }
        const activeMatch = palette.find(function(entry) { return entry.glyph === root.selectedCustomIcon })
        if (activeMatch)
            return activeMatch.label + " · " + activeMatch.glyph
        return "Clique em um símbolo ou digite um rótulo"
    }

    signal zoneSelected(string zone)
    signal customIconFocusReleased()

    spacing: root.themeColors.spacingTokens.sm

    onSelectedWorkspaceIdChanged: syncInputFromState()

    Connections {
        target: WorkspacePreferenceState
        function onConfigChanged() {
            const visible = WorkspacePreferenceState.orderedVisibleIds
            if (visible.indexOf(root.selectedWorkspaceId) < 0 && visible.length > 0)
                root.selectedWorkspaceId = visible[0]
            root.syncInputFromState()
        }
    }

    function syncInputFromState() {
        const value = WorkspacePreferenceState.customIconFor(root.selectedWorkspaceId)
        if (customIconInput.text === value)
            return
        root.syncingInputText = true
        customIconInput.text = value
        root.syncingInputText = false
    }

    function releaseIconInputFocus() {
        if (customIconInput.activeFocus)
            root.customIconFocusReleased()
    }

    function previewLabelFor(workspaceId) {
        return WorkspacePreferenceState.formatLabel(workspaceId, String(workspaceId))
    }

    function selectAdjacentSlot(delta, reorder) {
        const visible = WorkspacePreferenceState.orderedVisibleIds
        if (visible.length === 0)
            return
        if (reorder) {
            WorkspacePreferenceState.moveWorkspace(root.selectedWorkspaceId, delta)
            root.zoneSelected("wsSlots")
            return
        }
        const curIdx = visible.indexOf(root.selectedWorkspaceId)
        const idx = curIdx < 0 ? 0 : (curIdx + (delta < 0 ? -1 : 1) + visible.length) % visible.length
        root.selectedWorkspaceId = visible[idx]
        root.zoneSelected("wsSlots")
    }

    function cycleBarPosition(delta) {
        const positions = WorkspacePreferenceState.barPositions
        let idx = positions.findIndex(function(p) { return p.id === WorkspacePreferenceState.barPosition })
        if (idx < 0)
            idx = 0
        idx = (idx + (delta < 0 ? -1 : 1) + positions.length) % positions.length
        WorkspacePreferenceState.setBarPosition(positions[idx].id)
        root.zoneSelected("wsBarPos")
    }

    function moveIconCursor(dx, dy) {
        const palette = WorkspacePreferenceState.iconPalette
        if (palette.length === 0)
            return
        let idx = Math.max(0, Math.min(palette.length - 1, root.wsIconIndex))
        const cols = root.iconColumns
        if (dx !== 0)
            idx = (idx + dx + palette.length) % palette.length
        else if (dy !== 0) {
            const next = idx + dy * cols
            if (next >= 0 && next < palette.length)
                idx = next
        }
        root.wsIconIndex = idx
        root.zoneSelected("wsIcons")
    }

    function activateSelectedIcon() {
        const palette = WorkspacePreferenceState.iconPalette
        const entry = palette[root.wsIconIndex]
        if (!entry)
            return false
        WorkspacePreferenceState.setIcon(root.selectedWorkspaceId, entry.glyph)
        return true
    }

    // 1. INTERACTIVE LIVE BAR PREVIEW (clicável direto para escolher workspace + ver posição na barra)
    Rectangle {
        width: parent.width
        height: 58
        radius: root.themeColors.radiusMd
        clip: true
        color: root.themeColors.glassPanelSurface
        border.width: root.kbZone === "wsSlots" ? 2 : 1
        border.color: root.kbZone === "wsSlots" ? root.cAccent : root.themeColors.glassBorderSubtle

        Item {
            id: previewBarTrack
            readonly property var spec: BarPreferenceState.styleSpec
            anchors.fill: parent
            anchors.margins: 8

            Rectangle {
                anchors.fill: parent
                visible: previewBarTrack.spec.hasBarBackdrop
                radius: previewBarTrack.spec.docked ? 2 : 12
                color: previewBarTrack.spec.docked ? root.themeColors.backgroundOpaque : root.themeColors.surface
                border.width: 1
                border.color: root.themeColors.barIslandBorder
            }

            // Left cluster
            Row {
                anchors.left: parent.left
                anchors.leftMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4

                Rectangle {
                    width: 24
                    height: 26
                    radius: previewBarTrack.spec.itemRadius > 0 ? 7 : 2
                    color: root.themeColors.glassCardSurface
                    Text {
                        anchors.centerIn: parent
                        text: ""
                        color: root.cAccent
                        font.family: root.themeColors.nerdFontFamily
                        font.pixelSize: root.themeColors.iconTokens.sm
                    }
                }

                Rectangle {
                    visible: WorkspacePreferenceState.barPosition === "left"
                    width: previewLeftWsRow.implicitWidth + 10
                    height: 28
                    radius: previewBarTrack.spec.itemRadius > 0 ? 8 : 2
                    color: previewBarTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                    border.width: previewBarTrack.spec.usesIslands ? 1 : 0
                    border.color: root.themeColors.barIslandBorder

                    Row {
                        id: previewLeftWsRow
                        anchors.centerIn: parent
                        spacing: 3
                        Repeater {
                            model: WorkspacePreferenceState.orderedVisibleIds
                            delegate: Rectangle {
                                id: previewLeftChip
                                required property int modelData
                                readonly property bool isSel: modelData === root.selectedWorkspaceId
                                width: Math.max(22, previewLeftLbl.implicitWidth + 10)
                                height: 22
                                radius: previewBarTrack.spec.itemRadius > 0 ? 6 : 1
                                color: isSel
                                       ? root.cAccent
                                       : (leftChipHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                border.width: isSel ? 0 : 1
                                border.color: root.themeColors.pillBorder
                                Text {
                                    id: previewLeftLbl
                                    anchors.centerIn: parent
                                    text: root.previewLabelFor(previewLeftChip.modelData)
                                    color: previewLeftChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                    font.family: root.themeColors.nerdFontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: Font.DemiBold
                                }
                                HoverHandler { id: leftChipHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        root.selectedWorkspaceId = previewLeftChip.modelData
                                        root.zoneSelected("wsSlots")
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Center cluster
            Row {
                anchors.centerIn: parent
                spacing: 5

                Rectangle {
                    visible: WorkspacePreferenceState.barPosition === "center"
                    width: previewCenterWsRow.implicitWidth + 10
                    height: 28
                    radius: previewBarTrack.spec.itemRadius > 0 ? 8 : 2
                    color: previewBarTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                    border.width: previewBarTrack.spec.usesIslands ? 1 : 0
                    border.color: root.themeColors.barIslandBorder

                    Row {
                        id: previewCenterWsRow
                        anchors.centerIn: parent
                        spacing: 3
                        Repeater {
                            model: WorkspacePreferenceState.orderedVisibleIds
                            delegate: Rectangle {
                                id: previewCenterChip
                                required property int modelData
                                readonly property bool isSel: modelData === root.selectedWorkspaceId
                                width: Math.max(22, previewCenterLbl.implicitWidth + 10)
                                height: 22
                                radius: previewBarTrack.spec.itemRadius > 0 ? 6 : 1
                                color: isSel
                                       ? root.cAccent
                                       : (centerChipHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                border.width: isSel ? 0 : 1
                                border.color: root.themeColors.pillBorder
                                Text {
                                    id: previewCenterLbl
                                    anchors.centerIn: parent
                                    text: root.previewLabelFor(previewCenterChip.modelData)
                                    color: previewCenterChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                    font.family: root.themeColors.nerdFontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: Font.DemiBold
                                }
                                HoverHandler { id: centerChipHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        root.selectedWorkspaceId = previewCenterChip.modelData
                                        root.zoneSelected("wsSlots")
                                    }
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    width: 52
                    height: 26
                    radius: previewBarTrack.spec.itemRadius > 0 ? 7 : 2
                    color: previewBarTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                    Text {
                        anchors.centerIn: parent
                        text: "17:25"
                        color: root.cMuted
                        font.family: previewBarTrack.spec.monospaceClock ? root.themeColors.monoFontFamily : root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        font.weight: Font.Medium
                    }
                }
            }

            // Right cluster
            Row {
                anchors.right: parent.right
                anchors.rightMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4

                Rectangle {
                    visible: WorkspacePreferenceState.barPosition === "right"
                    width: previewRightWsRow.implicitWidth + 10
                    height: 28
                    radius: previewBarTrack.spec.itemRadius > 0 ? 8 : 2
                    color: previewBarTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                    border.width: previewBarTrack.spec.usesIslands ? 1 : 0
                    border.color: root.themeColors.barIslandBorder

                    Row {
                        id: previewRightWsRow
                        anchors.centerIn: parent
                        spacing: 3
                        Repeater {
                            model: WorkspacePreferenceState.orderedVisibleIds
                            delegate: Rectangle {
                                id: previewRightChip
                                required property int modelData
                                readonly property bool isSel: modelData === root.selectedWorkspaceId
                                width: Math.max(22, previewRightLbl.implicitWidth + 10)
                                height: 22
                                radius: previewBarTrack.spec.itemRadius > 0 ? 6 : 1
                                color: isSel
                                       ? root.cAccent
                                       : (rightChipHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                border.width: isSel ? 0 : 1
                                border.color: root.themeColors.pillBorder
                                Text {
                                    id: previewRightLbl
                                    anchors.centerIn: parent
                                    text: root.previewLabelFor(previewRightChip.modelData)
                                    color: previewRightChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                    font.family: root.themeColors.nerdFontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: Font.DemiBold
                                }
                                HoverHandler { id: rightChipHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        root.selectedWorkspaceId = previewRightChip.modelData
                                        root.zoneSelected("wsSlots")
                                    }
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    width: 36
                    height: 26
                    radius: previewBarTrack.spec.itemRadius > 0 ? 7 : 2
                    color: previewBarTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                    Text {
                        anchors.centerIn: parent
                        text: "󰖩 󰕾"
                        color: root.cMuted
                        font.family: root.themeColors.nerdFontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                }
            }
        }
    }

    // 2. INSET GROUPED: POSIÇÃO, EXIBIÇÃO, SLOTS & NUMERAÇÃO
    Rectangle {
        width: parent.width
        height: layoutGroupColumn.implicitHeight
        radius: root.themeColors.radiusMd
        color: root.themeColors.glassPanelSurface
        border.width: root.kbZone === "wsBarPos" ? 2 : 1
        border.color: root.kbZone === "wsBarPos" ? root.cAccent : root.themeColors.glassBorderSubtle

        Column {
            id: layoutGroupColumn
            width: parent.width

            // Linha 1: Posição na barra + Slots
            Item {
                width: parent.width
                height: 40

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 8

                    Text {
                        text: root.kbZone === "wsBarPos" ? "Posição na barra · ◀ ▶" : "Posição na barra"
                        color: root.kbZone === "wsBarPos" ? root.cAccent : root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightLabelFontSize
                        font.weight: Font.DemiBold
                    }

                    Rectangle {
                        height: 26
                        width: barPosRow.implicitWidth + 4
                        radius: 8
                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                        border.width: 1
                        border.color: root.themeColors.glassBorderSubtle

                        Row {
                            id: barPosRow
                            anchors.centerIn: parent
                            spacing: 2
                            Repeater {
                                model: WorkspacePreferenceState.barPositions
                                delegate: Rectangle {
                                    id: barPosChip
                                    required property var modelData
                                    readonly property bool selected: WorkspacePreferenceState.barPosition === modelData.id
                                    width: barPosTxt.implicitWidth + 14
                                    height: 22
                                    radius: 6
                                    color: selected
                                           ? root.themeColors.surfaceElevated
                                           : (barPosHov.hovered ? root.cCardHover : "transparent")
                                    border.width: selected ? 1 : 0
                                    border.color: root.kbZone === "wsBarPos" && selected
                                                  ? root.cAccent : root.themeColors.glassBorderSubtle
                                    Text {
                                        id: barPosTxt
                                        anchors.centerIn: parent
                                        text: barPosChip.modelData.label
                                        color: barPosChip.selected ? root.cForeground : root.cMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: barPosChip.selected ? Font.DemiBold : Font.Medium
                                    }
                                    HoverHandler { id: barPosHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.zoneSelected("wsBarPos")
                                            WorkspacePreferenceState.setBarPosition(barPosChip.modelData.id)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Text {
                        text: "Slots"
                        color: root.cSecondary
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }

                    Row {
                        spacing: 4
                        Rectangle {
                            width: 24
                            height: 24
                            radius: 6
                            color: countMinusHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                            border.width: 1
                            border.color: root.themeColors.glassBorderSubtle
                            opacity: WorkspacePreferenceState.workspaceCount > 1 ? 1.0 : 0.4
                            Text {
                                anchors.centerIn: parent
                                text: "−"
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightBodyFontSize
                                font.weight: Font.Bold
                            }
                            HoverHandler { id: countMinusHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                enabled: WorkspacePreferenceState.workspaceCount > 1
                                onTapped: WorkspacePreferenceState.setWorkspaceCount(WorkspacePreferenceState.workspaceCount - 1)
                            }
                        }

                        Text {
                            width: 22
                            anchors.verticalCenter: parent.verticalCenter
                            horizontalAlignment: Text.AlignHCenter
                            text: String(WorkspacePreferenceState.workspaceCount)
                            color: root.cForeground
                            font.family: root.themeColors.monoFontFamily
                            font.pixelSize: root.themeColors.spotlightLabelFontSize
                            font.weight: Font.Bold
                        }

                        Rectangle {
                            width: 24
                            height: 24
                            radius: 6
                            color: countPlusHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                            border.width: 1
                            border.color: root.themeColors.glassBorderSubtle
                            opacity: WorkspacePreferenceState.workspaceCount < 10 ? 1.0 : 0.4
                            Text {
                                anchors.centerIn: parent
                                text: "+"
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightBodyFontSize
                                font.weight: Font.Bold
                            }
                            HoverHandler { id: countPlusHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                enabled: WorkspacePreferenceState.workspaceCount < 10
                                onTapped: WorkspacePreferenceState.setWorkspaceCount(WorkspacePreferenceState.workspaceCount + 1)
                            }
                        }
                    }
                }
            }

            Rectangle {
                width: parent.width - 24
                anchors.horizontalCenter: parent.horizontalCenter
                height: 1
                color: root.themeColors.glassBorderSubtle
                opacity: 0.45
            }

            // Linha 2: Exibição + Numeração
            Item {
                width: parent.width
                height: 40

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 8

                    Rectangle {
                        height: 26
                        width: visModeRow.implicitWidth + 4
                        radius: 8
                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                        border.width: 1
                        border.color: root.themeColors.glassBorderSubtle

                        Row {
                            id: visModeRow
                            anchors.centerIn: parent
                            spacing: 2
                            Repeater {
                                model: [
                                    { id: true, label: "Em uso" },
                                    { id: false, label: "Fixos" }
                                ]
                                delegate: Rectangle {
                                    id: visChip
                                    required property var modelData
                                    readonly property bool selected: WorkspacePreferenceState.occupiedOnly === modelData.id
                                    width: visChipTxt.implicitWidth + 12
                                    height: 22
                                    radius: 6
                                    color: selected
                                           ? root.themeColors.surfaceElevated
                                           : (visHov.hovered ? root.cCardHover : "transparent")
                                    border.width: selected ? 1 : 0
                                    border.color: root.themeColors.glassBorderSubtle
                                    Text {
                                        id: visChipTxt
                                        anchors.centerIn: parent
                                        text: visChip.modelData.label
                                        color: visChip.selected ? root.cForeground : root.cMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: visChip.selected ? Font.DemiBold : Font.Medium
                                    }
                                    HoverHandler { id: visHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: WorkspacePreferenceState.setOccupiedOnly(visChip.modelData.id)
                                    }
                                }
                            }
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Rectangle {
                        height: 26
                        width: numModeRow.implicitWidth + 4
                        radius: 8
                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.48)
                        border.width: 1
                        border.color: root.themeColors.glassBorderSubtle

                        Row {
                            id: numModeRow
                            anchors.centerIn: parent
                            spacing: 2
                            Repeater {
                                model: WorkspacePreferenceState.numberModes
                                delegate: Rectangle {
                                    id: numChip
                                    required property var modelData
                                    readonly property bool selected: WorkspacePreferenceState.numberMode === modelData.id
                                    width: numChipTxt.implicitWidth + 10
                                    height: 22
                                    radius: 6
                                    color: selected
                                           ? root.themeColors.surfaceElevated
                                           : (numHov.hovered ? root.cCardHover : "transparent")
                                    border.width: selected ? 1 : 0
                                    border.color: root.themeColors.glassBorderSubtle
                                    Text {
                                        id: numChipTxt
                                        anchors.centerIn: parent
                                        text: numChip.modelData.label
                                        color: numChip.selected ? root.cForeground : root.cMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: numChip.selected ? Font.DemiBold : Font.Medium
                                    }
                                    HoverHandler { id: numHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: WorkspacePreferenceState.setNumberMode(numChip.modelData.id)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. EDITOR DO WORKSPACE SELECIONADO + GRADE LIMPA SÓ DE SÍMBOLOS (10x3)
    Rectangle {
        width: parent.width
        height: editorGroupColumn.implicitHeight + 20
        radius: root.themeColors.radiusMd
        color: root.themeColors.glassPanelSurface
        border.width: root.kbZone === "wsIcons" ? 2 : 1
        border.color: root.kbZone === "wsIcons" ? root.cAccent : root.themeColors.glassBorderSubtle

        Column {
            id: editorGroupColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 10
            spacing: 8

            // Header com contexto do workspace + ações globais discretas
            RowLayout {
                width: parent.width
                spacing: 6

                Text {
                    text: "Workspace " + root.selectedWorkspaceId + " · posição " + (root.selectedPositionIndex + 1)
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightLabelFontSize
                    font.weight: Font.DemiBold
                }

                Text {
                    text: "·  " + root.activeGlyphHint
                    color: root.hoveredIconIndex >= 0 || root.kbZone === "wsIcons" ? root.cAccent : root.cMuted
                    font.family: root.themeColors.nerdFontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                Rectangle {
                    width: presetTxt.implicitWidth + 14
                    height: 22
                    radius: 11
                    color: presetHov.hovered
                           ? root.themeColors.withAlpha(root.cAccent, 0.22)
                           : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    Text {
                        id: presetTxt
                        anchors.centerIn: parent
                        text: "Ícones Lume"
                        color: root.cAccent
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        font.weight: Font.DemiBold
                    }
                    HoverHandler { id: presetHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: WorkspacePreferenceState.applyLumeIconPreset() }
                }

                Rectangle {
                    width: resetAllTxt.implicitWidth + 14
                    height: 22
                    radius: 11
                    color: resetAllHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    Text {
                        id: resetAllTxt
                        anchors.centerIn: parent
                        text: "Restaurar"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: resetAllHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: WorkspacePreferenceState.resetAll() }
                }
            }

            // Barra de ordem + campo de ícone/rótulo personalizado
            RowLayout {
                width: parent.width
                spacing: 6

                Rectangle {
                    width: 28
                    height: 28
                    radius: root.themeColors.radiusSm
                    color: moveLeftHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    opacity: root.selectedPositionIndex > 0 ? 1.0 : 0.4
                    Text {
                        anchors.centerIn: parent
                        text: "◀"
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: moveLeftHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        enabled: root.selectedPositionIndex > 0
                        onTapped: {
                            root.zoneSelected("wsSlots")
                            WorkspacePreferenceState.moveWorkspace(root.selectedWorkspaceId, -1)
                        }
                    }
                }

                Rectangle {
                    width: 28
                    height: 28
                    radius: root.themeColors.radiusSm
                    color: moveRightHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    opacity: (root.selectedPositionIndex >= 0
                              && root.selectedPositionIndex < WorkspacePreferenceState.orderedVisibleIds.length - 1)
                             ? 1.0 : 0.4
                    Text {
                        anchors.centerIn: parent
                        text: "▶"
                        color: root.cForeground
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: moveRightHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        enabled: root.selectedPositionIndex >= 0
                                 && root.selectedPositionIndex < WorkspacePreferenceState.orderedVisibleIds.length - 1
                        onTapped: {
                            root.zoneSelected("wsSlots")
                            WorkspacePreferenceState.moveWorkspace(root.selectedWorkspaceId, 1)
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 28
                    radius: root.themeColors.radiusSm
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.60)
                    border.width: customIconInput.activeFocus ? 2 : 1
                    border.color: customIconInput.activeFocus ? root.cAccent : root.themeColors.glassBorderSubtle

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        spacing: 6

                        Text {
                            text: root.previewLabelFor(root.selectedWorkspaceId)
                            color: root.cAccent
                            font.family: root.themeColors.nerdFontFamily
                            font.pixelSize: root.themeColors.typeTokens.subtitle
                            font.weight: Font.Bold
                        }

                        TextInput {
                            id: customIconInput
                            Layout.fillWidth: true
                            verticalAlignment: TextInput.AlignVCenter
                            color: root.cForeground
                            font.family: root.themeColors.nerdFontFamily
                            font.pixelSize: root.themeColors.spotlightLabelFontSize
                            maximumLength: 24
                            selectByMouse: true
                            activeFocusOnTab: false
                            clip: true

                            Text {
                                anchors.fill: parent
                                verticalAlignment: Text.AlignVCenter
                                visible: customIconInput.text.length === 0 && !customIconInput.activeFocus
                                text: "Escolha um símbolo abaixo ou digite um texto..."
                                color: root.cMuted
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                elide: Text.ElideRight
                            }

                            onTextEdited: {
                                if (!root.syncingInputText)
                                    WorkspacePreferenceState.setIcon(root.selectedWorkspaceId, customIconInput.text)
                            }
                            Keys.onReturnPressed: root.releaseIconInputFocus()
                            Keys.onEnterPressed: root.releaseIconInputFocus()
                            Keys.onEscapePressed: root.releaseIconInputFocus()
                            Keys.onTabPressed: function(event) {
                                root.releaseIconInputFocus()
                                event.accepted = true
                            }
                        }

                        Text {
                            visible: root.selectedCustomIcon.length > 0
                            text: "Limpar"
                            color: clearSlotHov.hovered ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            HoverHandler { id: clearSlotHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: WorkspacePreferenceState.setIcon(root.selectedWorkspaceId, "")
                            }
                        }
                    }
                }

                Rectangle {
                    visible: !WorkspacePreferenceState.isDefaultOrder
                    width: resetOrderTxt.implicitWidth + 12
                    height: 28
                    radius: root.themeColors.radiusSm
                    color: resetOrderHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    Text {
                        id: resetOrderTxt
                        anchors.centerIn: parent
                        text: "Ordem 1–10"
                        color: root.cSecondary
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: resetOrderHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: WorkspacePreferenceState.resetOrder() }
                }
            }

            // Grade limpa só de símbolos (10 colunas x 3 linhas, estilo macOS Focus Icon Picker)
            Grid {
                id: iconGrid
                width: parent.width
                columns: root.iconColumns
                columnSpacing: 6
                rowSpacing: 6

                Repeater {
                    model: WorkspacePreferenceState.iconPalette
                    delegate: Rectangle {
                        id: iconTile
                        required property var modelData
                        required property int index
                        readonly property bool isCurrentGlyph: root.selectedCustomIcon === modelData.glyph
                        readonly property bool isKbFocused: root.kbZone === "wsIcons" && root.wsIconIndex === index

                        width: Math.floor((iconGrid.width - iconGrid.columnSpacing * (root.iconColumns - 1)) / root.iconColumns)
                        height: 32
                        radius: root.themeColors.radiusSm
                        color: isCurrentGlyph
                               ? root.themeColors.withAlpha(root.cAccent, 0.22)
                               : (isKbFocused || iconMouse.containsMouse ? root.cCardHover : root.themeColors.glassCardSurface)
                        border.width: isKbFocused ? 2 : (isCurrentGlyph ? 1 : 0)
                        border.color: root.cAccent

                        Text {
                            anchors.centerIn: parent
                            text: iconTile.modelData.glyph
                            color: iconTile.isCurrentGlyph ? root.cAccent : root.cForeground
                            font.family: root.themeColors.nerdFontFamily
                            font.pixelSize: root.themeColors.iconTokens.lg
                        }

                        MouseArea {
                            id: iconMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onEntered: root.hoveredIconIndex = iconTile.index
                            onExited: {
                                if (root.hoveredIconIndex === iconTile.index)
                                    root.hoveredIconIndex = -1
                            }
                            onClicked: {
                                root.wsIconIndex = iconTile.index
                                root.zoneSelected("wsIcons")
                                WorkspacePreferenceState.setIcon(root.selectedWorkspaceId, iconTile.modelData.glyph)
                            }
                        }
                    }
                }
            }
        }
    }
}

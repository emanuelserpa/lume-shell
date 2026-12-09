pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.services

Column {
    id: root

    required property var themeColors
    required property string kbZone
    property string selectedModuleId: "clock"

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cMuted: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cCardHover: root.themeColors.surfaceHover
    readonly property var selectedMeta: BarPreferenceState.moduleMeta(root.selectedModuleId)
    readonly property string selectedZone: BarPreferenceState.moduleZone(root.selectedModuleId)
    readonly property bool selectedHidden: BarPreferenceState.isModuleHidden(root.selectedModuleId)
    readonly property var hiddenModules: BarPreferenceState.layout.hidden ?? []
    readonly property var clockCfg: BarPreferenceState.clock
    readonly property string liveClockPreview: {
        const now = new Date()
        const timeStr = Qt.formatDateTime(now, BarPreferenceState.clockTimePattern())
        if (!clockCfg.showDate)
            return timeStr
        const dateStr = BarPreferenceState.formatClockDate(now)
        return dateStr + " · " + timeStr
    }

    signal zoneSelected(string zone)

    width: parent ? parent.width : 0
    spacing: root.themeColors.spacingTokens.md

    function allOrderedIds() {
        const l = BarPreferenceState.layout
        return [].concat(l.left ?? [], l.center ?? [], l.right ?? [])
    }

    function stepSelectedModule(delta, reorder) {
        if (reorder && !root.selectedHidden) {
            BarPreferenceState.moveModule(root.selectedModuleId, delta)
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
        root.selectedModuleId = ids[idx]
        root.zoneSelected("barLayout")
    }

    function cycleSelectedZone() {
        const zones = ["left", "center", "right"]
        const idx = zones.indexOf(root.selectedZone)
        const nextZone = zones[(idx + 1) % zones.length]
        BarPreferenceState.moveModuleToZone(root.selectedModuleId, nextZone)
    }

    function hideSelectedModule() {
        const target = root.selectedModuleId
        BarPreferenceState.setModuleHidden(target, true)
        const remaining = root.allOrderedIds()
        if (remaining.length > 0)
            root.selectedModuleId = remaining[0]
    }

    function chipText(moduleId) {
        if (moduleId === "clock")
            return Qt.formatDateTime(new Date(), BarPreferenceState.clockTimePattern())
        if (moduleId === "workspaces")
            return "󰖟 ₁ "
        return String(BarPreferenceState.moduleMeta(moduleId)?.glyph ?? "?")
    }

    // 1. ITENS DA BARRA: POSIÇÃO, ORDEM & OCULTAR / REEXIBIR
    Rectangle {
        width: parent.width
        height: layoutCol.implicitHeight + 24
        radius: root.themeColors.radiusLg
        color: root.themeColors.adaptiveCardSurface
        border.width: root.kbZone === "barLayout" ? 2 : 1
        border.color: root.kbZone === "barLayout" ? root.cAccent : root.themeColors.adaptiveCardBorder

        Column {
            id: layoutCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: root.themeColors.spacingTokens.sm

            // Cabeçalho com módulo selecionado + restaurar padrão
            RowLayout {
                width: parent.width
                spacing: 6

                Text {
                    text: root.kbZone === "barLayout"
                          ? "ITENS DA BARRA · SHIFT+◀▶ MOVER"
                          : "ITENS DA BARRA"
                    color: root.kbZone === "barLayout" ? root.cAccent : root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.meta
                    font.weight: Font.Bold
                    font.letterSpacing: 0.6
                }

                Text {
                    text: "·  " + String(root.selectedMeta?.label ?? root.selectedModuleId)
                    color: root.cAccent
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.caption
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                Rectangle {
                    visible: !BarPreferenceState.isDefaultLayout
                    width: resetLayoutTxt.implicitWidth + 14
                    height: 22
                    radius: 11
                    color: resetLayoutHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    Text {
                        id: resetLayoutTxt
                        anchors.centerIn: parent
                        text: "Padrão"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                    }
                    HoverHandler { id: resetLayoutHov; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: BarPreferenceState.resetLayout() }
                }
            }

            // Mini-barra interativa completa (Esquerda | Centro | Direita)
            Rectangle {
                width: parent.width
                height: 44
                radius: root.themeColors.radiusSm
                clip: true
                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.42)
                border.width: 1
                border.color: root.themeColors.glassBorderSubtle

                Item {
                    id: miniTrack
                    readonly property var spec: BarPreferenceState.styleSpec
                    anchors.fill: parent
                    anchors.margins: 5

                    Rectangle {
                        anchors.fill: parent
                        visible: miniTrack.spec.hasBarBackdrop
                        radius: miniTrack.spec.docked ? 2 : 10
                        color: miniTrack.spec.docked ? root.themeColors.backgroundOpaque : root.themeColors.surface
                        border.width: 1
                        border.color: root.themeColors.barIslandBorder
                    }

                    // Esquerda
                    Rectangle {
                        visible: (BarPreferenceState.layout.left ?? []).length > 0
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        width: leftChipRow.implicitWidth + 8
                        height: 28
                        radius: miniTrack.spec.itemRadius > 0 ? 8 : 2
                        color: miniTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                        border.width: miniTrack.spec.usesIslands ? 1 : 0
                        border.color: root.themeColors.barIslandBorder

                        Row {
                            id: leftChipRow
                            anchors.centerIn: parent
                            spacing: 3
                            Repeater {
                                model: BarPreferenceState.layout.left ?? []
                                delegate: Rectangle {
                                    id: leftChip
                                    required property string modelData
                                    readonly property bool isSel: modelData === root.selectedModuleId
                                    width: Math.max(20, leftChipLbl.implicitWidth + 8)
                                    height: 22
                                    radius: miniTrack.spec.itemRadius > 0 ? 5 : 1
                                    color: isSel
                                           ? root.cAccent
                                           : (leftModHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                    border.width: isSel ? 0 : 1
                                    border.color: root.themeColors.pillBorder
                                    Text {
                                        id: leftChipLbl
                                        anchors.centerIn: parent
                                        text: root.chipText(leftChip.modelData)
                                        color: leftChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                        font.family: root.themeColors.nerdFontFamily
                                        font.pixelSize: 10
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { id: leftModHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.selectedModuleId = leftChip.modelData
                                            root.zoneSelected("barLayout")
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Centro
                    Rectangle {
                        visible: (BarPreferenceState.layout.center ?? []).length > 0
                        anchors.centerIn: parent
                        width: centerChipRow.implicitWidth + 8
                        height: 28
                        radius: miniTrack.spec.itemRadius > 0 ? 8 : 2
                        color: miniTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                        border.width: miniTrack.spec.usesIslands ? 1 : 0
                        border.color: root.themeColors.barIslandBorder

                        Row {
                            id: centerChipRow
                            anchors.centerIn: parent
                            spacing: 3
                            Repeater {
                                model: BarPreferenceState.layout.center ?? []
                                delegate: Rectangle {
                                    id: centerChip
                                    required property string modelData
                                    readonly property bool isSel: modelData === root.selectedModuleId
                                    width: Math.max(20, centerChipLbl.implicitWidth + 8)
                                    height: 22
                                    radius: miniTrack.spec.itemRadius > 0 ? 5 : 1
                                    color: isSel
                                           ? root.cAccent
                                           : (centerModHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                    border.width: isSel ? 0 : 1
                                    border.color: root.themeColors.pillBorder
                                    Text {
                                        id: centerChipLbl
                                        anchors.centerIn: parent
                                        text: root.chipText(centerChip.modelData)
                                        color: centerChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                        font.family: root.themeColors.nerdFontFamily
                                        font.pixelSize: 10
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { id: centerModHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.selectedModuleId = centerChip.modelData
                                            root.zoneSelected("barLayout")
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Direita
                    Rectangle {
                        visible: (BarPreferenceState.layout.right ?? []).length > 0
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        width: rightChipRow.implicitWidth + 8
                        height: 28
                        radius: miniTrack.spec.itemRadius > 0 ? 8 : 2
                        color: miniTrack.spec.usesIslands ? root.themeColors.glassCardSurface : "transparent"
                        border.width: miniTrack.spec.usesIslands ? 1 : 0
                        border.color: root.themeColors.barIslandBorder

                        Row {
                            id: rightChipRow
                            anchors.centerIn: parent
                            spacing: 3
                            Repeater {
                                model: BarPreferenceState.layout.right ?? []
                                delegate: Rectangle {
                                    id: rightChip
                                    required property string modelData
                                    readonly property bool isSel: modelData === root.selectedModuleId
                                    width: Math.max(20, rightChipLbl.implicitWidth + 8)
                                    height: 22
                                    radius: miniTrack.spec.itemRadius > 0 ? 5 : 1
                                    color: isSel
                                           ? root.cAccent
                                           : (rightModHov.hovered ? root.cCardHover : root.themeColors.pillBackground)
                                    border.width: isSel ? 0 : 1
                                    border.color: root.themeColors.pillBorder
                                    Text {
                                        id: rightChipLbl
                                        anchors.centerIn: parent
                                        text: root.chipText(rightChip.modelData)
                                        color: rightChip.isSel ? root.themeColors.primaryForeground : root.cForeground
                                        font.family: root.themeColors.nerdFontFamily
                                        font.pixelSize: 10
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { id: rightModHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.selectedModuleId = rightChip.modelData
                                            root.zoneSelected("barLayout")
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Controles do item selecionado: [◀] [▶] + [Esquerda | Centro | Direita] + [Ocultar]
            RowLayout {
                width: parent.width
                spacing: 6

                Rectangle {
                    width: 28
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: modLeftHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    opacity: root.selectedHidden ? 0.4 : 1.0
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
                        onTapped: {
                            root.zoneSelected("barLayout")
                            BarPreferenceState.moveModule(root.selectedModuleId, -1)
                        }
                    }
                }

                Rectangle {
                    width: 28
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: modRightHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle
                    opacity: root.selectedHidden ? 0.4 : 1.0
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
                        onTapped: {
                            root.zoneSelected("barLayout")
                            BarPreferenceState.moveModule(root.selectedModuleId, 1)
                        }
                    }
                }

                Rectangle {
                    width: hideBtnRow.implicitWidth + 14
                    height: 26
                    radius: root.themeColors.radiusSm
                    color: hideHov.hovered ? root.cCardHover : root.themeColors.glassCardSurface
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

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
                            text: root.selectedHidden ? "Mostrar" : "Ocultar"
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
                                BarPreferenceState.setModuleHidden(root.selectedModuleId, false)
                            else
                                root.hideSelectedModule()
                        }
                    }
                }

                Item { Layout.fillWidth: true }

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
                            model: BarPreferenceState.barZones
                            delegate: Rectangle {
                                id: zoneBtn
                                required property var modelData
                                readonly property bool selected: root.selectedZone === modelData.id
                                width: zoneBtnTxt.implicitWidth + 12
                                height: 22
                                radius: 6
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (zoneHov.hovered ? root.cCardHover : "transparent")
                                border.width: selected ? 1 : 0
                                border.color: root.themeColors.glassBorderSubtle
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
                                    onTapped: {
                                        root.zoneSelected("barLayout")
                                        BarPreferenceState.moveModuleToZone(root.selectedModuleId, zoneBtn.modelData.id)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Faixa de itens ocultos (clique para reexibir na hora)
            Flow {
                visible: root.hiddenModules.length > 0
                width: parent.width
                spacing: 4

                Text {
                    height: 22
                    verticalAlignment: Text.AlignVCenter
                    text: "Ocultos:"
                    color: root.cMuted
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }

                Repeater {
                    model: root.hiddenModules
                    delegate: Rectangle {
                        id: hiddenChip
                        required property string modelData
                        readonly property var meta: BarPreferenceState.moduleMeta(modelData)
                        width: hiddenRow.implicitWidth + 12
                        height: 22
                        radius: 11
                        color: hiddenHov.hovered
                               ? root.themeColors.withAlpha(root.cAccent, 0.20)
                               : root.themeColors.glassCardSurface
                        border.width: 1
                        border.color: root.themeColors.glassBorderSubtle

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
                                BarPreferenceState.setModuleHidden(hiddenChip.modelData, false)
                                root.selectedModuleId = hiddenChip.modelData
                                root.zoneSelected("barLayout")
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
        height: clockCol.implicitHeight + 24
        radius: root.themeColors.radiusLg
        color: root.themeColors.adaptiveCardSurface
        border.width: 1
        border.color: root.themeColors.adaptiveCardBorder

        Column {
            id: clockCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: root.themeColors.spacingTokens.sm

            RowLayout {
                width: parent.width
                spacing: 6

                Text {
                    text: "RELÓGIO"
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
                    visible: !BarPreferenceState.isDefaultClock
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
                    TapHandler { onTapped: BarPreferenceState.resetClock() }
                }
            }

            // Linha 1: 24h / 12h + Segundos + Ícones + Data
            RowLayout {
                width: parent.width
                spacing: 6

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
                                    onTapped: BarPreferenceState.setClockOption("format24h", fmtChip.modelData.id)
                                }
                            }
                        }
                    }
                }

                Repeater {
                    model: [
                        { key: "showSeconds", label: "Segundos" },
                        { key: "showIcons", label: "Ícones" },
                        { key: "showDate", label: "Data" }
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
                            onTapped: BarPreferenceState.setClockOption(clkToggle.modelData.key, !clkToggle.active)
                        }
                    }
                }

                Item { Layout.fillWidth: true }
            }

            // Linha 2: Formato da data (quando Data estiver ativa)
            RowLayout {
                visible: Boolean(root.clockCfg.showDate)
                width: parent.width
                spacing: 6

                Text {
                    text: "Data:"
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
                            model: BarPreferenceState.dateFormats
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
                                    onTapped: BarPreferenceState.setClockOption("dateFormat", dateFmtChip.modelData.id)
                                }
                            }
                        }
                    }
                }

                Item { Layout.fillWidth: true }
            }
        }
    }
}

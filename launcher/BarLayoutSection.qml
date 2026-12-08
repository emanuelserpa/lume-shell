pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.services

Rectangle {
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

    signal zoneSelected(string zone)

    width: parent ? parent.width : 0
    height: layoutCol.implicitHeight + 18
    radius: root.themeColors.radiusMd
    color: root.themeColors.glassPanelSurface
    border.width: root.kbZone === "barLayout" ? 2 : 1
    border.color: root.kbZone === "barLayout" ? root.cAccent : root.themeColors.glassBorderSubtle

    function allOrderedIds() {
        const l = BarPreferenceState.layout
        return [].concat(l.left ?? [], l.center ?? [], l.right ?? [])
    }

    function stepSelectedModule(delta, reorder) {
        if (reorder) {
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

    function chipText(moduleId) {
        if (moduleId === "clock")
            return "17:35"
        if (moduleId === "workspaces")
            return "󰖟 ₁ "
        return String(BarPreferenceState.moduleMeta(moduleId)?.glyph ?? "?")
    }

    Column {
        id: layoutCol
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 9
        spacing: 8

        // Cabeçalho com módulo selecionado + restaurar padrão
        RowLayout {
            width: parent.width
            spacing: 6

            Text {
                text: root.kbZone === "barLayout"
                      ? "Itens da barra · Shift+◀▶ mover"
                      : "Itens da barra · clique para mover"
                color: root.kbZone === "barLayout" ? root.cAccent : root.cForeground
                font.family: root.themeColors.fontFamily
                font.pixelSize: root.themeColors.spotlightLabelFontSize
                font.weight: Font.DemiBold
            }

            Text {
                text: "·  " + String(root.selectedMeta?.label ?? root.selectedModuleId)
                color: root.cAccent
                font.family: root.themeColors.fontFamily
                font.pixelSize: root.themeColors.spotlightKeycapFontSize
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

        // Controles de posição do item selecionado: [◀] [▶] + [Esquerda | Centro | Direita]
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
                Text {
                    anchors.centerIn: parent
                    text: "◀"
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }
                HoverHandler { id: modLeftHov; cursorShape: Qt.PointingHandCursor }
                TapHandler {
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
                Text {
                    anchors.centerIn: parent
                    text: "▶"
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                }
                HoverHandler { id: modRightHov; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    onTapped: {
                        root.zoneSelected("barLayout")
                        BarPreferenceState.moveModule(root.selectedModuleId, 1)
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
                            width: zoneBtnTxt.implicitWidth + 14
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
    }
}

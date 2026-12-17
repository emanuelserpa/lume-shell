pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.controlcenter

// shared-ui-guard: allow — appearance controls combine swatches and opacity, not a popup list row.

Item {
    id: root
    required property var themeColors
    property string kbZone: "variant"
    property bool isChameleonActive: false
    property string currentTheme: ""
    property string currentThemeName: ""
    property var appearanceVariants: []
    property var wallpaperColors: []
    property string selectedSourceColor: "auto"
    property int colorIndex: 0
    property bool colorBusy: false
    property bool colorApplyBusy: false
    property bool glassExpanded: false
    property real glassAlpha: 0.68
    property bool glassBlurEnabled: true
    property bool labwcSession: false
    property string glassError: ""
    readonly property color cForeground: root.themeColors.foreground
    readonly property color cSecondary: root.themeColors.offWhite
    readonly property color cMuted: root.themeColors.textMuted
    readonly property color cAccent: root.themeColors.accent
    readonly property color cCardHover: root.themeColors.glassHoverSurface
    readonly property color cBorder: root.themeColors.borderSubtle
    signal variantRequested(int index, string themeId)
    signal colorRequested(int index, string sourceColor)
    signal glassDisclosureRequested()
    signal alphaRequested(real alpha)
    signal resetAlphaRequested()
    signal blurToggleRequested(bool enabled)
    implicitHeight: panelColumn.implicitHeight
    Column {
        id: panelColumn
        width: parent.width
        spacing: root.themeColors.spacingTokens.md

        // Variant, Chameleon source-color and glass controls.
        Rectangle {
            id: insetAppearanceGroup
            width: parent.width
            height: appearanceGroupColumn.implicitHeight + 24
            radius: root.themeColors.radiusLg
            color: root.themeColors.adaptiveCardSurface
            border.width: (root.kbZone === "variant" || root.kbZone === "colors" || root.kbZone === "glass") ? 2 : 1
            border.color: (root.kbZone === "variant" || root.kbZone === "colors" || root.kbZone === "glass")
                          ? root.cAccent : root.themeColors.adaptiveCardBorder

            Column {
                id: appearanceGroupColumn
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 12
                spacing: root.themeColors.spacingTokens.sm

                RowLayout {
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.sm

                    Text {
                        text: "APARÊNCIA & PALETA"
                        color: (root.kbZone === "variant" || root.kbZone === "colors") ? root.cAccent : root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                        font.weight: Font.Bold
                        font.letterSpacing: 0.6
                        Layout.fillWidth: true
                    }

                    Row {
                        visible: !root.isChameleonActive
                        spacing: 5
                        Repeater {
                            model: [
                                root.cAccent,
                                root.themeColors.green,
                                root.themeColors.yellow,
                                root.themeColors.pink,
                                root.themeColors.red
                            ]
                            delegate: Rectangle {
                                required property var modelData
                                width: 10
                                height: 10
                                radius: 5
                                color: modelData
                                border.width: 1
                                border.color: root.themeColors.withAlpha(root.cBorder, 0.45)
                            }
                        }
                    }
                }

                // Linha 1: Segmented Control (Escuro / Claro / OLED) + Tom
                RowLayout {
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.md

                    Row {
                        spacing: root.themeColors.spacingTokens.sm

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.appearanceVariants.length > 0
                                  ? "Estilo"
                                  : (root.currentThemeName)
                            color: root.kbZone === "variant" ? root.cAccent : root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.body
                            font.weight: Font.DemiBold
                        }

                        Rectangle {
                            visible: root.appearanceVariants.length > 0
                            anchors.verticalCenter: parent.verticalCenter
                            width: segmentedVariantsRow.implicitWidth + 6
                            height: 28
                            radius: 14
                            color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.42)
                            border.width: root.kbZone === "variant" ? 1 : 0
                            border.color: root.cAccent

                            Row {
                                id: segmentedVariantsRow
                                anchors.centerIn: parent
                                spacing: 2

                                Repeater {
                                    model: root.appearanceVariants
                                    delegate: Rectangle {
                                    id: segVariantBtn
                                    objectName: "appearance-variant-" + String(modelData.id)
                                        required property var modelData
                                        required property int index
                                        readonly property bool selected: root.currentTheme === modelData.id
                                        width: segVariantText.implicitWidth + 18
                                        height: 22
                                        radius: 11
                                        color: selected
                                               ? root.themeColors.surfaceElevated
                                               : (segVarHov.hovered ? root.cCardHover : "transparent")
                                        border.width: selected ? 1 : 0
                                        border.color: root.themeColors.glassBorderSubtle

                                        Text {
                                            id: segVariantText
                                            anchors.centerIn: parent
                                            text: segVariantBtn.modelData.label
                                            color: segVariantBtn.selected ? root.cForeground : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                            font.weight: segVariantBtn.selected ? Font.DemiBold : Font.Medium
                                        }

                                        HoverHandler { id: segVarHov; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: { root.variantRequested(segVariantBtn.index, segVariantBtn.modelData.id) }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Row {
                        visible: root.isChameleonActive
                        spacing: 8

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.colorBusy ? "Aplicando…" : "Tom"
                            color: root.kbZone === "colors" ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            font.weight: root.kbZone === "colors" ? Font.DemiBold : Font.Medium
                        }

                        Repeater {
                            model: ["auto"].concat(root.wallpaperColors)
                            delegate: Rectangle {
                                    id: accentDot
                                    objectName: "appearance-color-" + index
                                required property var modelData
                                required property int index
                                readonly property bool isAuto: index === 0
                                readonly property bool isSelected: root.selectedSourceColor === String(modelData)
                                readonly property bool isFocused: root.kbZone === "colors" && root.colorIndex === index

                                anchors.verticalCenter: parent.verticalCenter
                                width: isAuto ? autoDotText.implicitWidth + 16 : 20
                                height: 20
                                radius: 10
                                color: isAuto ? root.themeColors.surfaceElevated : String(modelData)
                                border.width: isSelected || isFocused ? 2 : 1
                                border.color: isSelected || isFocused ? root.cForeground : root.themeColors.adaptiveCardBorder
                                scale: dotHov.hovered || isFocused ? 1.12 : 1.0

                                Behavior on scale {
                                    enabled: root.themeColors.qmlAnimationsEnabled
                                    NumberAnimation { duration: root.themeColors.motionFast; easing.type: root.themeColors.motionEasing }
                                }

                                Text {
                                    id: autoDotText
                                    anchors.centerIn: parent
                                    visible: accentDot.isAuto
                                    text: "Auto"
                                    color: root.cForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: accentDot.isSelected ? Font.Bold : Font.Medium
                                }

                                Rectangle {
                                    visible: accentDot.isSelected && !accentDot.isAuto
                                    anchors.centerIn: parent
                                    width: 6
                                    height: 6
                                    radius: 3
                                    color: root.cForeground
                                }

                                HoverHandler { id: dotHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    enabled: !root.colorApplyBusy
                                    onTapped: { root.colorRequested(accentDot.index, String(accentDot.modelData)) }
                                }
                            }
                        }
                    }
                }

                // Divisor hairline interno
                Rectangle {
                    width: parent.width
                    height: 1
                    color: root.themeColors.adaptiveCardBorder
                    opacity: 0.75
                }

                // Disclosure recolhível para transparência (expande ao clicar ou navegar via Tab para glass)
                    Item {
                        objectName: "glass-disclosure"
                        width: parent.width
                    height: 26

                    Text {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        text: ((root.glassExpanded || root.kbZone === "glass") ? "▾ " : "▸ ") + "Transparência das superfícies"
                        color: root.kbZone === "glass" ? root.cAccent : root.cSecondary
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    Text {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.labwcSession
                              ? "Indisponível no labwc"
                              : (Math.round(root.glassAlpha * 100) + "% opacidade")
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                    }

                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: root.glassDisclosureRequested() }
                }

                Row {
                    visible: root.glassExpanded || root.kbZone === "glass"
                    width: parent.width
                    height: 36
                    spacing: root.themeColors.spacingTokens.md

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: "Vidro"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                    }

                            SliderRow {
                                id: glassSlider
                                objectName: "glass-alpha-slider"
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.max(120, parent.width - 170)
                        height: 34
                        theme: root.themeColors
                        showIcon: false
                        showValue: false
                        minimum: 0.35
                        maximum: 0.90
                        value: root.glassAlpha
                        accent: root.cAccent
                        available: !root.labwcSession
                        thumbAlwaysVisible: true
                        onValueRequested: function(value) { root.alphaRequested(value) }
                    }

                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                        text: "Fosco"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                    }

                    Text {
                        objectName: "glass-reset-alpha"
                        anchors.verticalCenter: parent.verticalCenter
                        text: "Padrão"
                        color: resetHover.hovered ? root.cAccent : root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta

                        HoverHandler { id: resetHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: root.resetAlphaRequested() }
                    }
                }

                RowLayout {
                    visible: (root.glassExpanded || root.kbZone === "glass") && !root.labwcSession
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.md

                    Column {
                        Layout.fillWidth: true
                        spacing: 2

                        Text {
                            text: "Desfoque do shell (Hyprland)"
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }

                        Text {
                            width: parent.width
                            text: "Aplica blur nas janelas e popups do shell via IPC"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            elide: Text.ElideRight
                        }
                    }

                    Rectangle {
                        id: blurTogglePill
                        objectName: "glass-blur-toggle"
                        width: blurToggleLabel.implicitWidth + 20
                        height: 26
                        radius: 13
                        color: root.glassBlurEnabled
                               ? root.themeColors.withAlpha(root.cAccent, 0.22)
                               : (blurHov.hovered ? root.cCardHover : root.themeColors.surfaceElevated)
                        border.width: 1
                        border.color: root.glassBlurEnabled ? root.cAccent : root.themeColors.adaptiveCardBorder

                        Text {
                            id: blurToggleLabel
                            anchors.centerIn: parent
                            text: root.glassBlurEnabled ? "Ativado" : "Desativado"
                            color: root.glassBlurEnabled ? root.cAccent : root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            font.weight: Font.DemiBold
                        }

                        HoverHandler { id: blurHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: root.blurToggleRequested(!root.glassBlurEnabled)
                        }
                    }
                }
            }
        }

        Text {
            visible: root.labwcSession || root.glassError.length > 0
            width: parent.width
            text: root.glassError.length > 0
                  ? root.glassError
                  : "O labwc mantém as superfícies mais opacas porque não aplica desfoque."
            color: root.glassError.length > 0 ? root.themeColors.red : root.cMuted
            font.family: root.themeColors.fontFamily
            font.pixelSize: root.themeColors.typeTokens.meta
            wrapMode: Text.Wrap
        }

    }
}

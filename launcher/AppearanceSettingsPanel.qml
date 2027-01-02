pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs.controlcenter
import qs.components
import "../services/i18n/I18nLogic.js" as I18nLogic

// shared-ui-guard: allow — appearance controls combine swatches and opacity, not a popup list row.

Item {
    id: root
    required property var themeColors
    property string language: "pt_BR"
    function tr(key, params) { return I18nLogic.translate(root.language, key, params) }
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
    property bool typographyExpanded: false
    property string uiFont: "Adwaita Sans"
    property string monoFont: "JetBrainsMono Nerd Font"
    property real fontScale: 1.0
    property var sizePresets: [
        { id: "compact", label: "Compacto", scale: 0.90 },
        { id: "default", label: "Padrão", scale: 1.00 },
        { id: "large", label: "Grande", scale: 1.15 },
        { id: "xlarge", label: "Extra", scale: 1.30 }
    ]
    property var installedUiFonts: []
    property var installedMonoFonts: []
    property bool fontsLoading: false
    property string fontError: ""
    property string languagePreference: "auto"
    property var languageOptions: [
        { id: "auto", label: "Automático" },
        { id: "pt_BR", label: "Português" },
        { id: "en_US", label: "English" }
    ]
    property string languageTitle: "Idioma / Language"
    property string languageSubtitle: "Aplica imediatamente em todas as superfícies migradas."
    property string languageError: ""
    property string activeFontPicker: ""
    readonly property bool fontInputFocused: uiFontSearchInput.activeFocus || monoFontSearchInput.activeFocus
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
    signal typographyDisclosureRequested()
    signal uiFontRequested(string family)
    signal monoFontRequested(string family)
    signal fontScaleRequested(real scale)
    signal resetTypographyRequested()
    signal fontInputFocusReleased()
    signal languageRequested(string preference)

    function filteredFonts(list, query, currentFamily) {
        const source = Array.isArray(list) ? list : []
        const seen = ({})
        const items = []
        const current = String(currentFamily ?? "").trim()
        if (current.length > 0) {
            seen[current.toLowerCase()] = true
            items.push(current)
        }
        for (let i = 0; i < source.length; i++) {
            const name = String(source[i] ?? "").trim()
            if (name.length === 0)
                continue
            const key = name.toLowerCase()
            if (!seen[key]) {
                seen[key] = true
                items.push(name)
            }
        }
        const needle = String(query ?? "").trim().toLowerCase()
        if (needle.length === 0)
            return items
        return items.filter(name => name.toLowerCase().includes(needle))
    }

    function releaseFontSearchFocus() {
        if (uiFontSearchInput.activeFocus || monoFontSearchInput.activeFocus)
            root.fontInputFocusReleased()
    }
    implicitHeight: panelColumn.implicitHeight
    Column {
        id: panelColumn
        width: parent.width
        spacing: root.themeColors.spacingTokens.xl

        // Variant, Chameleon source-color and glass controls.
        Rectangle {
            id: insetAppearanceGroup
            width: parent.width
            height: appearanceGroupColumn.implicitHeight + 30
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
                anchors.margins: 15
                spacing: root.themeColors.spacingTokens.md

                RowLayout {
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.sm

                    Text {
                        text: root.tr("appearance.header")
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
                            text: root.colorBusy ? root.tr("common.applying") : root.tr("appearance.tone")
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
                        text: ((root.glassExpanded || root.kbZone === "glass") ? "▾ " : "▸ ") + root.tr("appearance.glass_header")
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
                        text: root.tr("appearance.glass_min")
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
                        text: root.tr("appearance.glass_max")
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                    }

                    Text {
                        objectName: "glass-reset-alpha"
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.tr("common.default")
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
                            text: root.tr("appearance.blur_title")
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }

                        Text {
                            width: parent.width
                            text: root.tr("appearance.blur_subtitle")
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            elide: Text.ElideRight
                        }
                    }

                    MaterialSwitch {
                        objectName: "glass-blur-toggle"
                        theme: root.themeColors
                        checked: root.glassBlurEnabled
                        accessibleLabel: root.tr("appearance.blur_title")
                        onClicked: root.blurToggleRequested(checked)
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

        // Typography: UI font, monospace font, and global scale presets/slider.
        Rectangle {
            id: insetTypographyGroup
            objectName: "typography-card"
            width: parent.width
            height: typographyGroupColumn.implicitHeight + 30
            radius: root.themeColors.radiusLg
            color: root.themeColors.adaptiveCardSurface
            border.width: root.kbZone === "typography" ? 2 : 1
            border.color: root.kbZone === "typography"
                          ? root.cAccent : root.themeColors.adaptiveCardBorder

            Column {
                id: typographyGroupColumn
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 15
                spacing: root.themeColors.spacingTokens.md

                Item {
                    objectName: "typography-disclosure"
                    width: parent.width
                    height: 26

                    Text {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        text: ((root.typographyExpanded || root.kbZone === "typography") ? "▾ " : "▸ ") + root.tr("appearance.typography_header")
                        color: root.kbZone === "typography" ? root.cAccent : root.cSecondary
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    Text {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.uiFont + " · " + Math.round(root.fontScale * 100) + "%"
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                    }

                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: root.typographyDisclosureRequested() }
                }

                Column {
                    visible: root.typographyExpanded || root.kbZone === "typography"
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.sm

                    RowLayout {
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.sm

                        Text {
                            text: root.tr("appearance.text_size")
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                            Layout.fillWidth: true
                        }

                        Text {
                            objectName: "typography-reset"
                            text: root.tr("common.restore")
                            color: typoResetHov.hovered ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta

                            HoverHandler { id: typoResetHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    root.activeFontPicker = ""
                                    root.releaseFontSearchFocus()
                                    root.resetTypographyRequested()
                                }
                            }
                        }
                    }

                    Flow {
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.xs

                        Repeater {
                            model: root.sizePresets
                            delegate: Rectangle {
                                id: presetPill
                                objectName: "typography-preset-" + String(modelData.id)
                                required property var modelData
                                readonly property bool selected: Math.abs(root.fontScale - Number(modelData.scale)) < 0.015
                                width: presetLabel.implicitWidth + 16
                                height: 24
                                radius: 12
                                color: selected
                                       ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                       : (presetHov.hovered ? root.cCardHover : root.themeColors.surfaceElevated)
                                border.width: 1
                                border.color: selected ? root.cAccent : root.themeColors.adaptiveCardBorder

                                Text {
                                    id: presetLabel
                                    anchors.centerIn: parent
                                    text: presetPill.modelData.label + " " + Math.round(Number(presetPill.modelData.scale) * 100) + "%"
                                    color: presetPill.selected ? root.cAccent : root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    font.weight: presetPill.selected ? Font.DemiBold : Font.Medium
                                }

                                HoverHandler { id: presetHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.fontScaleRequested(Number(presetPill.modelData.scale))
                                }
                            }
                        }
                    }

                    Row {
                        width: parent.width
                        height: 36
                        spacing: root.themeColors.spacingTokens.sm

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "85%"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        SliderRow {
                            id: fontScaleSlider
                            objectName: "typography-scale-slider"
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.max(120, parent.width - 118)
                            height: 34
                            theme: root.themeColors
                            showIcon: false
                            showValue: false
                            minimum: 0.85
                            maximum: 1.30
                            value: root.fontScale
                            accent: root.cAccent
                            available: true
                            thumbAlwaysVisible: true
                            onValueRequested: function(value) { root.fontScaleRequested(value) }
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "130%"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 34
                            horizontalAlignment: Text.AlignRight
                            text: Math.round(root.fontScale * 100) + "%"
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            font.weight: Font.DemiBold
                        }
                    }

                    Rectangle {
                        width: parent.width
                        height: 1
                        color: root.themeColors.adaptiveCardBorder
                        opacity: 0.65
                    }

                    // UI Font selector
                    RowLayout {
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.sm

                        Column {
                            Layout.fillWidth: true
                            spacing: 1

                            Text {
                                text: root.tr("appearance.ui_font")
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                            }

                            Text {
                                text: root.uiFont
                                color: root.cMuted
                                font.family: root.uiFont
                                font.pixelSize: root.themeColors.typeTokens.meta
                                elide: Text.ElideRight
                                width: parent.width
                            }
                        }

                        Rectangle {
                            objectName: "typography-ui-font-toggle"
                            width: uiFontBtnText.implicitWidth + 18
                            height: 26
                            radius: 13
                            color: root.activeFontPicker === "ui"
                                   ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                   : (uiBtnHov.hovered ? root.cCardHover : root.themeColors.surfaceElevated)
                            border.width: 1
                            border.color: root.activeFontPicker === "ui" ? root.cAccent : root.themeColors.adaptiveCardBorder

                            Text {
                                id: uiFontBtnText
                                anchors.centerIn: parent
                                text: root.activeFontPicker === "ui" ? root.tr("common.close") : root.tr("appearance.choose")
                                color: root.activeFontPicker === "ui" ? root.cAccent : root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: Font.DemiBold
                            }

                            HoverHandler { id: uiBtnHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    if (root.activeFontPicker === "ui") {
                                        root.activeFontPicker = ""
                                        root.releaseFontSearchFocus()
                                    } else {
                                        root.activeFontPicker = "ui"
                                        Qt.callLater(function() { uiFontSearchInput.forceActiveFocus() })
                                    }
                                }
                            }
                        }
                    }

                    Column {
                        visible: root.activeFontPicker === "ui"
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            width: parent.width
                            height: 28
                            radius: 8
                            color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.55)
                            border.width: 1
                            border.color: uiFontSearchInput.activeFocus ? root.cAccent : root.themeColors.adaptiveCardBorder

                            TextInput {
                                id: uiFontSearchInput
                                objectName: "typography-ui-font-search"
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                verticalAlignment: TextInput.AlignVCenter
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                clip: true
                                selectByMouse: true
                                Keys.onEscapePressed: {
                                    root.activeFontPicker = ""
                                    root.fontInputFocusReleased()
                                }

                                Text {
                                    anchors.fill: parent
                                    verticalAlignment: Text.AlignVCenter
                                    text: root.fontsLoading ? root.tr("appearance.loading_fonts") : root.tr("appearance.filter_ui_fonts")
                                    color: root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    visible: parent.text.length === 0
                                }
                            }
                        }

                        ListView {
                            id: uiFontList
                            objectName: "typography-ui-font-list"
                            width: parent.width
                            height: Math.min(144, Math.max(32, count * 28))
                            clip: true
                            spacing: 2
                            model: root.filteredFonts(root.installedUiFonts, uiFontSearchInput.text, root.uiFont)
                            delegate: Rectangle {
                                id: uiFontRow
                                required property string modelData
                                readonly property bool selected: root.uiFont === modelData
                                width: uiFontList.width
                                height: 26
                                radius: 6
                                color: selected
                                       ? root.themeColors.withAlpha(root.cAccent, 0.20)
                                       : (uiRowHov.hovered ? root.cCardHover : "transparent")

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    spacing: 6

                                    Text {
                                        text: uiFontRow.modelData
                                        color: uiFontRow.selected ? root.cAccent : root.cForeground
                                        font.family: uiFontRow.modelData
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                        font.weight: uiFontRow.selected ? Font.DemiBold : Font.Normal
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }

                                    Text {
                                        visible: uiFontRow.selected
                                        text: root.tr("appearance.active_font")
                                        color: root.cAccent
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        font.weight: Font.Bold
                                    }
                                }

                                HoverHandler { id: uiRowHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.uiFontRequested(uiFontRow.modelData)
                                }
                            }
                        }
                    }

                    // Monospace Font selector
                    RowLayout {
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.sm

                        Column {
                            Layout.fillWidth: true
                            spacing: 1

                            Text {
                                text: root.tr("appearance.mono_font")
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: Font.DemiBold
                            }

                            Text {
                                text: root.monoFont
                                color: root.cMuted
                                font.family: root.monoFont
                                font.pixelSize: root.themeColors.typeTokens.meta
                                elide: Text.ElideRight
                                width: parent.width
                            }
                        }

                        Rectangle {
                            objectName: "typography-mono-font-toggle"
                            width: monoFontBtnText.implicitWidth + 18
                            height: 26
                            radius: 13
                            color: root.activeFontPicker === "mono"
                                   ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                   : (monoBtnHov.hovered ? root.cCardHover : root.themeColors.surfaceElevated)
                            border.width: 1
                            border.color: root.activeFontPicker === "mono" ? root.cAccent : root.themeColors.adaptiveCardBorder

                            Text {
                                id: monoFontBtnText
                                anchors.centerIn: parent
                                text: root.activeFontPicker === "mono" ? root.tr("common.close") : root.tr("appearance.choose")
                                color: root.activeFontPicker === "mono" ? root.cAccent : root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: Font.DemiBold
                            }

                            HoverHandler { id: monoBtnHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    if (root.activeFontPicker === "mono") {
                                        root.activeFontPicker = ""
                                        root.releaseFontSearchFocus()
                                    } else {
                                        root.activeFontPicker = "mono"
                                        Qt.callLater(function() { monoFontSearchInput.forceActiveFocus() })
                                    }
                                }
                            }
                        }
                    }

                    Column {
                        visible: root.activeFontPicker === "mono"
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.xs

                        Rectangle {
                            width: parent.width
                            height: 28
                            radius: 8
                            color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.55)
                            border.width: 1
                            border.color: monoFontSearchInput.activeFocus ? root.cAccent : root.themeColors.adaptiveCardBorder

                            TextInput {
                                id: monoFontSearchInput
                                objectName: "typography-mono-font-search"
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                verticalAlignment: TextInput.AlignVCenter
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                clip: true
                                selectByMouse: true
                                Keys.onEscapePressed: {
                                    root.activeFontPicker = ""
                                    root.fontInputFocusReleased()
                                }

                                Text {
                                    anchors.fill: parent
                                    verticalAlignment: Text.AlignVCenter
                                    text: root.fontsLoading ? root.tr("appearance.loading_fonts") : root.tr("appearance.filter_mono_fonts")
                                    color: root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    visible: parent.text.length === 0
                                }
                            }
                        }

                        ListView {
                            id: monoFontList
                            objectName: "typography-mono-font-list"
                            width: parent.width
                            height: Math.min(144, Math.max(32, count * 28))
                            clip: true
                            spacing: 2
                            model: root.filteredFonts(root.installedMonoFonts, monoFontSearchInput.text, root.monoFont)
                            delegate: Rectangle {
                                id: monoFontRow
                                required property string modelData
                                readonly property bool selected: root.monoFont === modelData
                                width: monoFontList.width
                                height: 26
                                radius: 6
                                color: selected
                                       ? root.themeColors.withAlpha(root.cAccent, 0.20)
                                       : (monoRowHov.hovered ? root.cCardHover : "transparent")

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    spacing: 6

                                    Text {
                                        text: monoFontRow.modelData
                                        color: monoFontRow.selected ? root.cAccent : root.cForeground
                                        font.family: monoFontRow.modelData
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                        font.weight: monoFontRow.selected ? Font.DemiBold : Font.Normal
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }

                                    Text {
                                        visible: monoFontRow.selected
                                        text: root.tr("appearance.active_font")
                                        color: root.cAccent
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        font.weight: Font.Bold
                                    }
                                }

                                HoverHandler { id: monoRowHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.monoFontRequested(monoFontRow.modelData)
                                }
                            }
                        }
                    }

                    Rectangle {
                        width: parent.width
                        height: typoPreviewCol.implicitHeight + 14
                        radius: 8
                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.36)
                        border.width: 1
                        border.color: root.themeColors.adaptiveCardBorder

                        Column {
                            id: typoPreviewCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.margins: 8
                            spacing: 2

                            Text {
                                width: parent.width
                                text: root.tr("appearance.preview_ui")
                                color: root.cForeground
                                font.family: root.uiFont
                                font.pixelSize: root.themeColors.typeTokens.body
                                elide: Text.ElideRight
                            }

                            Text {
                                width: parent.width
                                text: "Mono: 16:05 · CPU 14% · ~/lume-shell"
                                color: root.cSecondary
                                font.family: root.monoFont
                                font.pixelSize: root.themeColors.typeTokens.meta
                                elide: Text.ElideRight
                            }
                        }
                    }

                    Text {
                        visible: root.fontError.length > 0
                        width: parent.width
                        text: root.fontError
                        color: root.themeColors.red
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                        wrapMode: Text.Wrap
                    }
                }
            }
        }

        // Interface language (Auto / Português / English)
        Rectangle {
            objectName: "language-card"
            width: parent.width
            height: languageColumn.implicitHeight + 30
            radius: root.themeColors.radiusLg
            color: root.themeColors.adaptiveCardSurface
            border.width: root.kbZone === "language" ? 2 : 1
            border.color: root.kbZone === "language"
                ? root.cAccent
                : root.themeColors.adaptiveCardBorder

            Column {
                id: languageColumn
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 15
                spacing: root.themeColors.spacingTokens.md

                Column {
                    width: parent.width
                    spacing: 2

                    Text {
                        text: root.languageTitle
                        color: root.kbZone === "language" ? root.cAccent : root.cSecondary
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.caption
                        font.weight: Font.DemiBold
                    }

                    Text {
                        width: parent.width
                        text: root.languageSubtitle
                        color: root.cMuted
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                        wrapMode: Text.Wrap
                    }
                }

                RowLayout {
                    width: parent.width
                    spacing: root.themeColors.spacingTokens.xs

                    Repeater {
                        model: root.languageOptions

                        delegate: Rectangle {
                            id: langOption
                            required property var modelData
                            readonly property bool selected: root.languagePreference === String(modelData.id)

                            objectName: "language-option-" + String(modelData.id)
                            Layout.fillWidth: true
                            Layout.preferredHeight: 30
                            radius: root.themeColors.radiusLg
                            color: selected
                                ? root.cAccent
                                : (langHover.hovered ? root.cCardHover : root.themeColors.surfaceElevated)
                            border.width: 1
                            border.color: selected ? root.cAccent : root.themeColors.glassBorderSubtle

                            Text {
                                anchors.centerIn: parent
                                text: String(langOption.modelData.label)
                                color: langOption.selected ? root.themeColors.primaryForeground : root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: langOption.selected ? Font.Bold : Font.Medium
                                elide: Text.ElideRight
                            }

                            HoverHandler { id: langHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: root.languageRequested(String(langOption.modelData.id)) }
                        }
                    }
                }

                Text {
                    visible: root.languageError.length > 0
                    width: parent.width
                    text: root.languageError
                    color: root.themeColors.red
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.meta
                    wrapMode: Text.Wrap
                }
            }
        }

    }
}

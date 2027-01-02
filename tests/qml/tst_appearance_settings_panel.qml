import QtQuick
import QtQuick.Window
import QtTest
import "../../launcher" as Launcher

TestCase {
    id: testCase
    name: "AppearanceSettingsPanel"
    when: windowShown

    property int requestedVariantIndex: -1
    property string requestedVariantId: ""
    property int requestedColorIndex: -1
    property string requestedColor: ""
    property real requestedAlpha: -1
    property int disclosureRequests: 0
    property int resetAlphaRequests: 0
    property var blurToggleRequests: []
    property int typographyDisclosureRequests: 0
    property real requestedFontScale: -1
    property string requestedUiFont: ""
    property string requestedMonoFont: ""
    property int resetTypographyRequests: 0
    property var languageRequests: []

    readonly property var testTheme: ({
        accent: "#89b4fa",
        primary: "#89b4fa",
        primaryForeground: "#1e1e2e",
        outline: "#585b70",
        motionStandard: 0,
        stateLayer: function(color, state) { return "transparent" },
        foreground: "#cdd6f4",
        offWhite: "#bac2de",
        textMuted: "#a6adc8",
        glassHoverSurface: "#45475a",
        borderSubtle: "#585b70",
        radiusLg: 12,
        adaptiveCardSurface: "#313244",
        adaptiveCardBorder: "#45475a",
        backgroundOpaque: "#1e1e2e",
        surfaceElevated: "#45475a",
        glassBorderSubtle: "#585b70",
        qmlAnimationsEnabled: false,
        motionFast: 120,
        motionEasing: Easing.OutCubic,
        spacingTokens: ({xs: 4, sm: 6, md: 10, xl: 20}),
        typeTokens: ({meta: 9, body: 12, caption: 10}),
        fontFamily: "Sans",
        nerdFontFamily: "Sans",
        softControlHeight: 34,
        sliderTokens: ({trackHeight: 4, thumbSize: 12}),
        sliderTrack: "#45475a",
        surfaceContainerHighest: "#585b70",
        surfaceForeground: "#cdd6f4",
        dashboardLabelFontSize: 9,
        grey: "#6c7086",
        iconTokens: ({xl: 18, lgPlus: 22}),
        spotlightKeycapFontSize: 10,
        green: "#a6e3a1",
        yellow: "#f9e2af",
        pink: "#f5c2e7",
        red: "#f38ba8",
        labwcSession: false,
        withAlpha: function(color, alpha) { return color }
    })

    Window {
        id: testWindow
        width: 520
        height: 560
        visible: true

        Launcher.AppearanceSettingsPanel {
            id: panel
            width: 500
            themeColors: testCase.testTheme
            kbZone: "variant"
            isChameleonActive: true
            currentTheme: "chameleon"
            currentThemeName: "Chameleon"
            appearanceVariants: [
                { id: "chameleon", label: "Escuro" },
                { id: "chameleon-light", label: "Claro" }
            ]
            wallpaperColors: ["#f2cdcd"]
            selectedSourceColor: "auto"
            onVariantRequested: function(index, themeId) {
                testCase.requestedVariantIndex = index
                testCase.requestedVariantId = themeId
            }
            onColorRequested: function(index, sourceColor) {
                testCase.requestedColorIndex = index
                testCase.requestedColor = sourceColor
            }
            onGlassDisclosureRequested: testCase.disclosureRequests++
            onAlphaRequested: function(alpha) { testCase.requestedAlpha = alpha }
            onResetAlphaRequested: testCase.resetAlphaRequests++
            onBlurToggleRequested: function(enabled) { testCase.blurToggleRequests.push(enabled) }
            installedUiFonts: ["Adwaita Sans", "Aptos", "Noto Sans"]
            installedMonoFonts: ["JetBrainsMono Nerd Font", "Adwaita Mono"]
            onTypographyDisclosureRequested: testCase.typographyDisclosureRequests++
            onFontScaleRequested: function(scale) { testCase.requestedFontScale = scale }
            onUiFontRequested: function(family) { testCase.requestedUiFont = family }
            onMonoFontRequested: function(family) { testCase.requestedMonoFont = family }
            onResetTypographyRequested: testCase.resetTypographyRequests++
            onLanguageRequested: function(preference) { testCase.languageRequests.push(preference) }
        }
    }

    function test_variantSelectionUsesNarrowSignal() {
        const button = findChild(panel, "appearance-variant-chameleon-light")
        verify(button !== null)
        mouseClick(button, button.width / 2, button.height / 2)
        compare(requestedVariantIndex, 1)
        compare(requestedVariantId, "chameleon-light")
    }

    function test_wallpaperColorAndGlassControlsEmitRequests() {
        const color = findChild(panel, "appearance-color-1")
        verify(color !== null)
        panel.colorBusy = true
        verify(color.enabled)
        mouseClick(color, color.width / 2, color.height / 2)
        compare(requestedColorIndex, 1)
        compare(requestedColor, "#f2cdcd")

        const disclosure = findChild(panel, "glass-disclosure")
        verify(disclosure !== null)
        mouseClick(disclosure, disclosure.width / 2, disclosure.height / 2)
        compare(disclosureRequests, 1)
    }

    function test_glassSliderAndResetEmitRequests() {
        panel.glassExpanded = true
        wait(20)
        const slider = findChild(panel, "glass-alpha-slider")
        verify(slider !== null)
        slider.stepDelta(true)
        verify(requestedAlpha > 0.7 && requestedAlpha < 0.9)

        const reset = findChild(panel, "glass-reset-alpha")
        verify(reset !== null)
        mouseClick(reset, reset.width / 2, reset.height / 2)
        compare(resetAlphaRequests, 1)

        const blurToggle = findChild(panel, "glass-blur-toggle")
        verify(blurToggle !== null)
        mouseClick(blurToggle, blurToggle.width / 2, blurToggle.height / 2)
        compare(blurToggleRequests, [false])
    }

    function test_blurSwitchEnablesAndStaysUnavailableOnLabwc() {
        panel.glassExpanded = true
        panel.glassBlurEnabled = false
        testCase.blurToggleRequests = []
        waitForRendering(panel)
        const toggle = findChild(panel, "glass-blur-toggle")
        verify(toggle.visible)
        compare(toggle.checked, false)
        mouseClick(toggle, toggle.width / 2, toggle.height / 2)
        compare(testCase.blurToggleRequests, [true])
        panel.labwcSession = true
        verify(!toggle.visible)
        panel.labwcSession = false
        panel.glassBlurEnabled = true
        testCase.blurToggleRequests = []
    }

    function test_typographyControlsAndFilter() {
        const typoDisclosure = findChild(panel, "typography-disclosure")
        verify(typoDisclosure !== null)
        mouseClick(typoDisclosure, typoDisclosure.width / 2, typoDisclosure.height / 2)
        compare(typographyDisclosureRequests, 1)

        panel.typographyExpanded = true
        wait(20)

        const largePreset = findChild(panel, "typography-preset-large")
        verify(largePreset !== null)
        mouseClick(largePreset, largePreset.width / 2, largePreset.height / 2)
        compare(requestedFontScale, 1.15)

        const scaleSlider = findChild(panel, "typography-scale-slider")
        verify(scaleSlider !== null)
        scaleSlider.stepDelta(true)
        verify(requestedFontScale > 1.0 && requestedFontScale <= 1.30)

        const filtered = panel.filteredFonts(["Noto Sans", "Aptos", "Adwaita Sans"], "apt", "Adwaita Sans")
        compare(filtered, ["Aptos"])
        const unfiltered = panel.filteredFonts(["Noto Sans", "Adwaita Sans"], "", "Adwaita Sans")
        compare(unfiltered, ["Adwaita Sans", "Noto Sans"])

        const resetTypo = findChild(panel, "typography-reset")
        verify(resetTypo !== null)
        mouseClick(resetTypo, resetTypo.width / 2, resetTypo.height / 2)
        compare(resetTypographyRequests, 1)
    }

    function test_languageSelector() {
        panel.languagePreference = "auto"
        const autoOpt = findChild(panel, "language-option-auto")
        const ptOpt = findChild(panel, "language-option-pt_BR")
        const enOpt = findChild(panel, "language-option-en_US")
        verify(autoOpt !== null && ptOpt !== null && enOpt !== null)
        verify(autoOpt.selected && !ptOpt.selected && !enOpt.selected)

        mouseClick(enOpt, enOpt.width / 2, enOpt.height / 2)
        mouseClick(ptOpt, ptOpt.width / 2, ptOpt.height / 2)
        compare(testCase.languageRequests, ["en_US", "pt_BR"])

        panel.languagePreference = "en_US"
        verify(!autoOpt.selected && !ptOpt.selected && enOpt.selected)

        panel.language = "en_US"
        compare(panel.tr("appearance.active_font"), "Active")
        panel.language = "pt_BR"
        compare(panel.tr("appearance.active_font"), "Ativa")
    }
}

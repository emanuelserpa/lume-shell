import QtQuick
import QtQuick.Window
import QtTest
import "../../launcher" as Launcher
import BarPreferenceStateUnderTest 1.0 as BarStateModule

TestCase {
    id: testCase
    name: "BarLayoutSection"
    when: windowShown

    readonly property var testTheme: ({
        accent: "#89b4fa",
        primary: "#89b4fa",
        primaryForeground: "#1e1e2e",
        foreground: "#cdd6f4",
        surfaceForeground: "#cdd6f4",
        surfaceVariantForeground: "#a6adc8",
        surfaceHover: "#45475a",
        surfaceElevated: "#45475a",
        surface: "#313244",
        backgroundOpaque: "#1e1e2e",
        adaptiveCardSurface: "#313244",
        adaptiveCardBorder: "#45475a",
        glassCardSurface: "#313244",
        glassBorderSubtle: "#585b70",
        barIslandBorder: "#585b70",
        pillBackground: "#313244",
        pillBorder: "#585b70",
        red: "#f38ba8",
        fontFamily: "Sans",
        nerdFontFamily: "Sans",
        spotlightKeycapFontSize: 10,
        spacingTokens: ({ xs: 4, sm: 6, md: 10 }),
        typeTokens: ({ meta: 9, body: 12, caption: 10 }),
        iconTokens: ({ sm: 10, xl: 18 }),
        radiusSm: 8,
        radiusLg: 12,
        withAlpha: function(color, alpha) { return color }
    })

    Window {
        id: testWindow
        width: 560
        height: 460
        visible: true

        Launcher.BarLayoutSection {
            id: section
            width: 520
            themeColors: testCase.testTheme
            barState: BarStateModule.BarPreferenceState
            kbZone: "barLayout"
        }
    }

    function init() {
        BarStateModule.BarPreferenceState.resetLayout()
        BarStateModule.BarPreferenceState.resetClock()
    }

    function test_islandEditorCreateMoveSpacingDeleteAndReset() {
        const barState = BarStateModule.BarPreferenceState

        // 1. Split/create an empty island in center and move "clock" into it via island selection.
        section.selectModule("clock", "center", 0)
        section.createIslandInActiveZone(true)
        compare(barState.zoneIslands("center"), [["weather"], ["clock"]])
        verify(!barState.isDefaultLayout)

        // 2. Switch to island mode, reorder intact island, then move it to left.
        section.selectIsland("center", 1)
        section.stepSelection(-1, true)
        compare(barState.zoneIslands("center"), [["clock"], ["weather"]])
        section.moveSelectedToZone("left")
        compare(barState.zoneIslands("left"), [["start", "workspaces"], ["clock"]])

        // 3. Delete selected island moves its module to hidden, preserving other islands.
        section.deleteSelectedIsland()
        verify(barState.isModuleHidden("clock"))
        compare(barState.zoneIslands("left"), [["start", "workspaces"]])

        // 4. Adjust island spacing within clamped range.
        section.adjustIslandSpacing(4)
        compare(barState.islandSpacing, 10)
        section.adjustIslandSpacing(50)
        compare(barState.islandSpacing, 24)

        // 5. Reset restores default nested islands and spacing.
        barState.resetLayout()
        verify(barState.isDefaultLayout)
        compare(barState.islandSpacing, 6)
        compare(barState.zoneIslands("center"), [["weather", "clock"]])
    }

    function test_keyboardZoneCyclingAndRestoreIntoSelectedIsland() {
        const barState = BarStateModule.BarPreferenceState

        // Create a fresh island on the right and restore a hidden module straight into it.
        section.selectModule("weather", "center", 0)
        section.hideSelectedModule()
        verify(barState.isModuleHidden("weather"))

        section.selectIsland("right", 0)
        section.createIslandInActiveZone(false)
        compare(section.selectedKind, "island")
        const newIdx = section.selectedIslandIndex
        barState.setModuleHidden("weather", false, "right", newIdx)
        verify(!barState.isModuleHidden("weather"))
        compare(barState.zoneIslands("right")[newIdx], ["weather"])

        // Cycling zone in island mode moves the whole island cleanly without splitting modules.
        section.selectIsland("right", newIdx)
        section.cycleSelectedZone()
        compare(section.selectedZone, "left")
        compare(barState.zoneIslands("left")[barState.zoneIslands("left").length - 1], ["weather"])
    }
}

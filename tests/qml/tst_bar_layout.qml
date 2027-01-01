import QtQuick
import QtTest
import "../../services/BarLayout.js" as BarLayout

TestCase {
    name: "BarLayout"

    function test_defaultsAndNormalizationMigrateFlatAndPreserveNested() {
        const def = BarLayout.defaultLayout()
        verify(BarLayout.isDefaultLayout(def))
        compare(def.left, [["start", "workspaces"]])
        compare(def.center, [["weather", "clock"]])
        compare(def.right[0], ["media"])
        compare(def.right[1], ["status"])

        // Legacy flat layout migrates cleanly while isolating standalone media/status.
        const dirty = BarLayout.normalizeLayout({
            left: ["clock", "clock", "unknown", "start"],
            center: ["media"],
            right: []
        })
        compare(dirty.left, [["clock", "start", "workspaces"]])
        compare(dirty.center, [["media"], ["weather"]])
        verify(BarLayout.zoneFlatModules(dirty, "right").indexOf("battery") >= 0)
        verify(BarLayout.zoneFlatModules(dirty, "right").indexOf("clock") < 0)
        verify(!BarLayout.isDefaultLayout(dirty))

        // Nested multi-island layout preserves explicit empty islands without losing modules.
        const nested = BarLayout.normalizeLayout({
            left: [["start"], ["workspaces"], []],
            center: [["weather", "clock"]],
            right: [["network", "bluetooth"], ["battery", "audio"], ["notifications"]],
            hidden: []
        })
        compare(nested.left, [["start"], ["workspaces"], []])
        compare(nested.right[0], ["network", "bluetooth"])
        compare(nested.right[1], ["battery", "audio"])
    }

    function test_islandCreateDeleteReorderAndZoneMoves() {
        let layout = BarLayout.defaultLayout()

        // Create an empty island in center and move "clock" into it.
        const added = BarLayout.addIsland(layout, "center")
        layout = added.layout
        compare(layout.center, [["weather", "clock"], []])

        layout = BarLayout.moveModuleToIsland(layout, "clock", "center", added.islandIndex)
        compare(layout.center, [["weather"], ["clock"]])

        // Reorder entire island intact within center, then across zones into right.
        let moved = BarLayout.moveIsland(layout, "center", 0, 1)
        layout = moved.layout
        compare(moved.zone, "center")
        compare(moved.islandIndex, 1)
        compare(layout.center, [["clock"], ["weather"]])

        // Move populated island directly to left intact.
        moved = BarLayout.moveIslandToZone(layout, "center", 1, "left")
        layout = moved.layout
        compare(moved.zone, "left")
        compare(layout.left, [["start", "workspaces"], ["weather"]])
        compare(layout.center, [["clock"]])

        // Deleting a populated island preserves modules in hidden.
        layout = BarLayout.removeIsland(layout, "left", 1)
        compare(layout.left, [["start", "workspaces"]])
        verify(BarLayout.isModuleHidden(layout, "weather"))
    }

    function test_moveModuleAcrossIslandsAndZones() {
        let layout = BarLayout.defaultLayout()

        // Move "workspaces" forward at boundary of left -> enters start of center's first island.
        layout = BarLayout.moveModule(layout, "workspaces", 1)
        compare(BarLayout.moduleZone(layout, "workspaces"), "center")
        compare(layout.center[0][0], "workspaces")

        // Move "workspaces" backward at index 0 of center -> returns to end of left's last island.
        layout = BarLayout.moveModule(layout, "workspaces", -1)
        compare(BarLayout.moduleZone(layout, "workspaces"), "left")
        compare(layout.left, [["start", "workspaces"]])

        // Stepping across sibling islands inside the same zone.
        layout = BarLayout.normalizeLayout({
            left: [["start"], ["workspaces"]],
            center: [["weather", "clock"]],
            right: [],
            hidden: []
        })
        layout = BarLayout.moveModule(layout, "workspaces", -1)
        compare(layout.left, [["start", "workspaces"], []])

        // Direct teleport between zones.
        layout = BarLayout.moveModuleToZone(layout, "clock", "right")
        compare(BarLayout.moduleZone(layout, "clock"), "right")
        compare(layout.center, [["weather"]])
        const lastRight = layout.right[layout.right.length - 1]
        compare(lastRight[lastRight.length - 1], "clock")
    }

    function test_zoneSegmentsFilterEmptyIslandsAndMigrateLegacyFlat() {
        const legacySegments = BarLayout.zoneSegments(["media", "status", "tray", "network", "audio"])
        compare(legacySegments.length, 3)
        compare(legacySegments[0].moduleIds, ["media"])
        compare(legacySegments[1].moduleIds, ["status"])
        compare(legacySegments[2].moduleIds, ["tray", "network", "audio"])

        // Empty user-created islands do not emit visible render segments.
        const nestedSegments = BarLayout.zoneSegments([["start"], [], ["workspaces"], ["unknown"]])
        compare(nestedSegments.length, 2)
        compare(nestedSegments[0].moduleIds, ["start"])
        compare(nestedSegments[1].moduleIds, ["workspaces"])
    }

    function test_islandSpacingNormalization() {
        compare(BarLayout.normalizeIslandSpacing(undefined), 6)
        compare(BarLayout.normalizeIslandSpacing("bad"), 6)
        compare(BarLayout.normalizeIslandSpacing(-5), 0)
        compare(BarLayout.normalizeIslandSpacing(12.4), 12)
        compare(BarLayout.normalizeIslandSpacing(99), 24)
    }

    function test_hideAndRestoreModules() {
        let layout = BarLayout.defaultLayout()
        verify(!BarLayout.isModuleHidden(layout, "weather"))

        layout = BarLayout.setModuleHidden(layout, "weather", true)
        verify(BarLayout.isModuleHidden(layout, "weather"))
        compare(BarLayout.moduleZone(layout, "weather"), "hidden")
        verify(BarLayout.zoneFlatModules(layout, "center").indexOf("weather") < 0)
        verify(!BarLayout.isDefaultLayout(layout))

        layout = BarLayout.setModuleHidden(layout, "weather", false)
        verify(!BarLayout.isModuleHidden(layout, "weather"))
        compare(BarLayout.moduleZone(layout, "weather"), "center")
    }

    function test_zoneGeometryPreventsOverlapOnNarrowAndMultiMonitorWidths() {
        // Wide monitor: center sits cleanly at screen midpoint.
        const wide = BarLayout.computeZoneGeometry(1920, 0, 8, 14, 8, 220, 0, 180, 520)
        compare(wide.leftAllocW, 220)
        compare(wide.centerAllocW, 180)
        compare(wide.rightAllocW, 520)
        compare(wide.centerX, (1920 - 180) / 2)

        // Asymmetric narrow monitor (e.g. second display 1024px with wide right islands): center shifts cleanly without overlap.
        const narrowAsym = BarLayout.computeZoneGeometry(1024, 0, 8, 14, 8, 160, 0, 180, 520)
        verify(narrowAsym.centerX >= narrowAsym.leftEnd + 8)
        verify(narrowAsym.centerX + narrowAsym.centerAllocW + 8 <= narrowAsym.rightStart)

        // Ultra-narrow display where natural total exceeds bar width: allocations clamp with zero overlap.
        const ultraNarrow = BarLayout.computeZoneGeometry(640, 4, 6, 14, 8, 280, 0, 200, 420)
        verify(ultraNarrow.leftEnd + 6 <= ultraNarrow.centerX)
        verify(ultraNarrow.centerX + ultraNarrow.centerAllocW + 6 <= ultraNarrow.rightStart)
    }

    function test_clockDefaultsNormalizationAndTimePatterns() {
        const defClock = BarLayout.defaultClock()
        verify(BarLayout.isDefaultClock(defClock))
        compare(BarLayout.clockTimePattern(defClock), "HH:mm")

        const custom = BarLayout.normalizeClock({
            format24h: false,
            showSeconds: true,
            showDate: false,
            dateFormat: "invalid-format",
            showIcons: false
        })
        verify(!custom.format24h)
        verify(custom.showSeconds)
        verify(!custom.showDate)
        compare(custom.dateFormat, "dd/MM")
        verify(!custom.showIcons)
        compare(BarLayout.clockTimePattern(custom), "h:mm:ss ap")

        const wednesday = new Date(2026, 11, 9)
        compare(BarLayout.formatClockDate(wednesday, "dd/MM"), "09/12")
        compare(BarLayout.formatClockDate(wednesday, "ddd dd/MM"), "qua 09/12")
        compare(BarLayout.formatClockDate(wednesday, "dd MMM"), "09 dez")
        compare(BarLayout.formatClockDate(wednesday, "ddd, dd MMM"), "qua, 09 dez")
        compare(BarLayout.formatClockFullDate(wednesday), "quarta-feira, 9 de dezembro de 2026")
        compare(BarLayout.formatClockDate(wednesday, "ddd dd/MM", "en_US"), "Wed 09/12")
        compare(BarLayout.formatClockDate(wednesday, "dd MMM", "en_US"), "09 Dec")
        compare(BarLayout.formatClockDate(wednesday, "ddd, dd MMM", "en_US"), "Wed, 09 Dec")
        compare(BarLayout.formatClockFullDate(wednesday, "en_US"), "Wednesday, December 9, 2026")
    }
}

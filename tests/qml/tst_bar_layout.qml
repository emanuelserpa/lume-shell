import QtQuick
import QtTest
import "../../services/BarLayout.js" as BarLayout

TestCase {
    name: "BarLayout"

    function test_defaultsAndNormalizationPreventDuplicatesAndLoss() {
        const def = BarLayout.defaultLayout()
        verify(BarLayout.isDefaultLayout(def))
        compare(def.left, ["start", "workspaces"])
        compare(def.center, ["weather", "clock"])

        const dirty = BarLayout.normalizeLayout({
            left: ["clock", "clock", "unknown", "start"],
            center: ["media"],
            right: []
        })
        compare(dirty.left, ["clock", "start", "workspaces"])
        compare(dirty.center, ["media", "weather"])
        verify(dirty.right.indexOf("battery") >= 0)
        verify(dirty.right.indexOf("clock") < 0)
        verify(!BarLayout.isDefaultLayout(dirty))
    }

    function test_moveModuleAcrossZonesAndWithinZone() {
        let layout = BarLayout.defaultLayout()

        // Move "workspaces" forward at boundary of left -> enters start of center
        layout = BarLayout.moveModule(layout, "workspaces", 1)
        compare(BarLayout.moduleZone(layout, "workspaces"), "center")
        compare(layout.center[0], "workspaces")

        // Move "workspaces" backward at index 0 of center -> returns to end of left
        layout = BarLayout.moveModule(layout, "workspaces", -1)
        compare(BarLayout.moduleZone(layout, "workspaces"), "left")
        compare(layout.left, ["start", "workspaces"])

        // Direct teleport between zones
        layout = BarLayout.moveModuleToZone(layout, "clock", "right")
        compare(BarLayout.moduleZone(layout, "clock"), "right")
        compare(layout.center, ["weather"])
        compare(layout.right[layout.right.length - 1], "clock")
    }

    function test_zoneSegmentsIsolateMediaAndStatusIslands() {
        const segments = BarLayout.zoneSegments(["media", "status", "tray", "network", "audio"])
        compare(segments.length, 3)
        compare(segments[0].standalone, true)
        compare(segments[0].moduleIds, ["media"])
        compare(segments[1].standalone, true)
        compare(segments[1].moduleIds, ["status"])
        compare(segments[2].standalone, false)
        compare(segments[2].moduleIds, ["tray", "network", "audio"])
    }

    function test_hideAndRestoreModules() {
        let layout = BarLayout.defaultLayout()
        verify(!BarLayout.isModuleHidden(layout, "weather"))

        layout = BarLayout.setModuleHidden(layout, "weather", true)
        verify(BarLayout.isModuleHidden(layout, "weather"))
        compare(BarLayout.moduleZone(layout, "weather"), "hidden")
        verify(layout.center.indexOf("weather") < 0)
        verify(!BarLayout.isDefaultLayout(layout))

        layout = BarLayout.setModuleHidden(layout, "weather", false)
        verify(!BarLayout.isModuleHidden(layout, "weather"))
        compare(BarLayout.moduleZone(layout, "weather"), "center")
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
    }
}

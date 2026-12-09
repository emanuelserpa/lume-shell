import QtQuick
import QtTest
import "../../services/BarStyle.js" as BarStyle

TestCase {
    name: "BarStyle"

    function test_validatesKnownModesAndNormalizesUnknown() {
        verify(BarStyle.isValidMode("islands"))
        verify(BarStyle.isValidMode("continuous"))
        verify(BarStyle.isValidMode("omarchy"))
        verify(BarStyle.isValidMode("transparent"))
        verify(BarStyle.isValidMode("flat"))
        verify(!BarStyle.isValidMode("floating-weird"))

        compare(BarStyle.normalizeMode("omarchy"), "omarchy")
        compare(BarStyle.normalizeMode("invalid"), "islands")
    }

    function test_omarchyIsCompactDockedAndMonospace() {
        const s = BarStyle.spec("omarchy")
        compare(s.id, "omarchy")
        compare(s.barHeight, 30)
        compare(s.panelInset, 0)
        compare(s.cornerRadius, 0)
        compare(s.itemRadius, 0)
        verify(s.docked)
        verify(s.hasBarBackdrop)
        verify(!s.usesIslands)
        verify(s.monospaceClock)
        verify(s.bottomHairlineOnly)
        verify(s.underlineActiveWorkspace)
    }

    function test_transparentAndFlatSpecs() {
        const t = BarStyle.spec("transparent")
        verify(!t.hasBarBackdrop)
        verify(t.hasTopScrim)
        verify(!t.usesIslands)
        compare(t.panelInset, 3)

        const f = BarStyle.spec("flat")
        verify(f.hasBarBackdrop)
        verify(!f.hasTopScrim)
        verify(!f.docked)
        compare(f.cornerRadius, 4)
        compare(f.itemRadius, 4)
    }
}

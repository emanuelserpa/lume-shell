import QtQuick
import QtTest
import "../../services/CommandResult.js" as CommandResult
import "../../services/ThemeRequest.js" as ThemeRequest

TestCase {
    id: testCase
    name: "ThemeStateAndCommandContracts"

    QtObject {
        id: mockPaletteNoFunctional
        readonly property color accent: "#89b4fa"
        readonly property color pink: "#f5c2e7"
        readonly property color primary: "#89b4fa"
        readonly property color offWhite: "#bac2de"
        readonly property color green: "#a6e3a1"
        readonly property var functionalAccents: ({})
        readonly property bool hasFunctionalAccents: Object.keys(functionalAccents).length > 0
        readonly property color navigationAccent: functionalAccents.navigation ?? accent
        readonly property color workspaceAccent: functionalAccents.workspace ?? accent
        readonly property color mediaAccent: functionalAccents.media ?? pink
        readonly property color notificationAccent: functionalAccents.notifications ?? primary
        readonly property color clockAccent: functionalAccents.clock ?? accent
        readonly property color weatherAccent: functionalAccents.weather ?? offWhite
        readonly property color powerAccent: functionalAccents.power ?? green
        readonly property color networkAccent: functionalAccents.network ?? primary
        readonly property color updateAccent: functionalAccents.update ?? primary
    }

    QtObject {
        id: mockPaletteLumeOriginal
        readonly property color accent: "#36d9e7"
        readonly property color pink: "#ff6b9d"
        readonly property color primary: "#36d9e7"
        readonly property color offWhite: "#8996af"
        readonly property color green: "#8ce99a"
        readonly property var functionalAccents: ({
            navigation: "#36d9e7",
            workspace: "#36d9e7",
            media: "#bd93f9",
            notifications: "#ff6b9d",
            clock: "#ffc857",
            weather: "#ffc857",
            power: "#8ce99a",
            network: "#6c9eff",
            update: "#ff8a65"
        })
        readonly property bool hasFunctionalAccents: Object.keys(functionalAccents).length > 0
        readonly property color navigationAccent: functionalAccents.navigation ?? accent
        readonly property color workspaceAccent: functionalAccents.workspace ?? accent
        readonly property color mediaAccent: functionalAccents.media ?? pink
        readonly property color notificationAccent: functionalAccents.notifications ?? primary
        readonly property color clockAccent: functionalAccents.clock ?? accent
        readonly property color weatherAccent: functionalAccents.weather ?? offWhite
        readonly property color powerAccent: functionalAccents.power ?? green
        readonly property color networkAccent: functionalAccents.network ?? primary
        readonly property color updateAccent: functionalAccents.update ?? primary
    }

    function test_adapterEnableFailurePreservesPreferenceAndSurfacesError() {
        const payload = JSON.stringify({
            ok: false,
            error: "Preferência salva, porém a sincronização de 'hyprlock' falhou (conflict).",
            preferenceSaved: true,
            syncAttempted: true,
            synced: false,
            adapter: "hyprlock",
            enabled: true,
            status: "conflict",
            current: "lume-original",
            integrations: [
                {
                    id: "hyprlock",
                    enabled: true,
                    inSync: false,
                    status: "conflict",
                    consentState: "confirmed",
                    error: "Destino pertence a terceiros."
                }
            ]
        })
        const res = CommandResult.decode(payload)
        verify(!res.ok)
        verify(res.data.preferenceSaved)
        verify(res.data.syncAttempted)
        verify(!res.data.synced)
        verify(res.data.enabled)
        compare(res.data.status, "conflict")
        verify(res.error.length > 0)
        compare(res.data.integrations.length, 1)
        verify(res.data.integrations[0].enabled)
        compare(res.data.integrations[0].status, "conflict")
    }

    function test_restoreConflictAndDiagnosticFailure() {
        const conflictJson = JSON.stringify({
            ok: false,
            error: "Arquivo modificado pelo usuário; preservado sem remoção.",
            adapter: "ghostty",
            status: "conflict",
            restore: {
                ok: false,
                status: "conflict",
                warnings: ["Destino externo preservado."],
                conflicts: ["/home/u/.config/ghostty/config"]
            }
        })
        const r = CommandResult.decode(conflictJson)
        verify(!r.ok)
        compare(r.data.status, "conflict")
        compare(r.data.restore.warnings.length, 1)
        compare(r.data.restore.conflicts.length, 1)

        const diagBad = CommandResult.decode("{invalid json from diagnose")
        verify(!diagBad.ok)
        verify(diagBad.error.length > 0)
    }

    function test_activeCommunityThemeRemovalFallbackPayload() {
        const removalJson = JSON.stringify({
            ok: true,
            error: null,
            current: "lume-original",
            removed: "custom-one",
            removedVariantIds: ["custom-one-dark"],
            fallbackApplied: true,
            user_themes: [],
            catalog: { themes: [{ id: "lume-original" }], families: [] }
        })
        const r = CommandResult.decode(removalJson)
        verify(r.ok)
        verify(r.data.fallbackApplied)
        compare(r.data.current, "lume-original")
        compare(r.data.removedVariantIds[0], "custom-one-dark")
        compare(r.data.user_themes.length, 0)
        compare(r.data.catalog.themes.length, 1)
    }

    function test_delayedAndStaleAdapterRequestRevisions() {
        const state = ThemeRequest.create()
        ThemeRequest.request(state, "gtk3:enable")
        compare(ThemeRequest.take(state), "gtk3:enable")
        const staleRev = state.revision

        ThemeRequest.request(state, "gtk3:disable")
        compare(ThemeRequest.take(state), "gtk3:disable")
        const latestRev = state.revision

        verify(!ThemeRequest.isCurrent(state, staleRev))
        verify(ThemeRequest.isCurrent(state, latestRev))
    }

    function test_functionalAccentFallbackPreservesNonFunctionalThemes() {
        verify(!mockPaletteNoFunctional.hasFunctionalAccents)
        compare(mockPaletteNoFunctional.navigationAccent, mockPaletteNoFunctional.accent)
        compare(mockPaletteNoFunctional.mediaAccent, mockPaletteNoFunctional.pink)
        compare(mockPaletteNoFunctional.notificationAccent, mockPaletteNoFunctional.primary)
        compare(mockPaletteNoFunctional.powerAccent, mockPaletteNoFunctional.green)

        verify(mockPaletteLumeOriginal.hasFunctionalAccents)
        compare(mockPaletteLumeOriginal.mediaAccent, Qt.color("#bd93f9"))
        compare(mockPaletteLumeOriginal.notificationAccent, Qt.color("#ff6b9d"))
        compare(mockPaletteLumeOriginal.clockAccent, Qt.color("#ffc857"))
        compare(mockPaletteLumeOriginal.networkAccent, Qt.color("#6c9eff"))
        compare(mockPaletteLumeOriginal.updateAccent, Qt.color("#ff8a65"))
    }
}

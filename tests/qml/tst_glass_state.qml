import QtQuick
import QtTest
import Quickshell
import Quickshell.Io
import GlassStateUnderTest 1.0

TestCase {
    id: testCase
    name: "GlassState"
    property var storage
    property var compositor

    function settled() {
        return !testCase.storage.busy && !testCase.compositor.busy
    }

    function initTestCase() {
        Quickshell.environment = { XDG_CURRENT_DESKTOP: "swayfx", SWAYSOCK: "/fake-sway" }
        ProcessFixtureState.glassBlur = false
        storage = findChild(GlassState, "glass-settings-binding")
        compositor = findChild(GlassState, "glass-compositor-binding")
        verify(storage !== null && compositor !== null)
        tryCompare(GlassState, "loaded", true)
        tryCompare(GlassState, "blurEnabled", false)
        tryVerify(function() { return ProcessFixtureState.shellBlurCalls.includes("off") })
        tryVerify(testCase.settled)
    }

    function init() {
        Quickshell.environment = { XDG_CURRENT_DESKTOP: "swayfx", SWAYSOCK: "/fake-sway" }
        ProcessFixtureState.glassDelayMs = 30
        ProcessFixtureState.shellBlurFailure = false
        GlassState.setAlpha(0.68)
        GlassState.setBlurEnabled(true)
        tryCompare(ProcessFixtureState, "glassBlur", true)
        tryCompare(ProcessFixtureState, "glassAlpha", 0.68)
        tryVerify(function() { return ProcessFixtureState.shellBlurCalls.slice(-1)[0] === "on" })
        tryVerify(testCase.settled)
        ProcessFixtureState.glassCommands = []
        ProcessFixtureState.shellBlurCalls = []
    }

    function test_disablePersistsAndAlphaSavePreservesIt() {
        GlassState.setBlurEnabled(false)
        tryCompare(ProcessFixtureState, "glassBlur", false)
        tryVerify(function() { return ProcessFixtureState.shellBlurCalls.slice(-1)[0] === "off" })
        GlassState.setAlpha(0.82)
        tryCompare(ProcessFixtureState, "glassAlpha", 0.82)
        tryVerify(testCase.settled)
        compare(ProcessFixtureState.glassBlur, false)
        compare(GlassState.blurEnabled, false)
        compare(GlassState.error, "")
    }

    function test_rapidChangesKeepLatestBlurAndAlpha() {
        ProcessFixtureState.glassDelayMs = 160
        GlassState.setBlurEnabled(false)
        tryVerify(function() { return testCase.storage.busy })
        GlassState.setBlurEnabled(true)
        GlassState.setBlurEnabled(false)
        GlassState.setAlpha(0.76)
        tryCompare(ProcessFixtureState, "glassBlur", false)
        tryCompare(ProcessFixtureState, "glassAlpha", 0.76)
        tryVerify(testCase.settled)
        compare(ProcessFixtureState.shellBlurCalls.slice(-1)[0], "off")
        compare(GlassState.blurEnabled, false)
    }

    function test_compositorFailureIsVisibleAndSyncRetriesSavedChoice() {
        ProcessFixtureState.shellBlurFailure = true
        GlassState.setBlurEnabled(false)
        tryVerify(function() { return GlassState.error.includes("SwayFX") })
        compare(ProcessFixtureState.glassBlur, false)
        ProcessFixtureState.shellBlurFailure = false
        GlassState.syncCompositor()
        tryVerify(function() { return GlassState.error.length === 0 })
        tryVerify(testCase.settled)
        compare(ProcessFixtureState.shellBlurCalls.slice(-1)[0], "off")
    }

    function test_hyprlandKeepsNativeBackendWithoutSwayIpc() {
        Quickshell.environment = { XDG_CURRENT_DESKTOP: "Hyprland" }
        verify(!GlassState.swaySession)
        GlassState.setBlurEnabled(false)
        tryCompare(ProcessFixtureState, "glassBlur", false)
        tryVerify(testCase.settled)
        compare(ProcessFixtureState.shellBlurCalls.length, 0)
        verify(ProcessFixtureState.glassCommands.some(function(command) { return command.includes("set-blur") }))
    }

    function test_syncRestoresExternallySavedPreference() {
        ProcessFixtureState.glassBlur = false
        GlassState.syncCompositor()
        tryCompare(GlassState, "blurEnabled", false)
        tryVerify(function() { return ProcessFixtureState.shellBlurCalls.slice(-1)[0] === "off" })
        tryVerify(testCase.settled)
    }

    function test_syncCannotReplacePendingUserToggle() {
        GlassState.syncCompositor()
        GlassState.setBlurEnabled(false)
        GlassState.syncCompositor()
        tryCompare(ProcessFixtureState, "glassBlur", false)
        tryVerify(function() { return ProcessFixtureState.shellBlurCalls.slice(-1)[0] === "off" })
        tryVerify(testCase.settled)
        compare(GlassState.blurEnabled, false)
    }
}

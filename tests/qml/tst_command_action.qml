import QtQuick
import QtTest
import Quickshell
import CommandActionUnderTest 1.0

TestCase {
    id: testCase
    name: "CommandActionExecution"
    property int refreshCount: 0

    QtObject {
        id: refreshTarget
        function refresh() { testCase.refreshCount++ }
    }

    Component {
        id: actionComponent
        CommandAction {
            baseCommand: ["fixture", "settings", "run"]
        }
    }

    function test_boundedActionUsesSessionRunnerAndPreservesJsonResult() {
        refreshCount = 0
        const action = actionComponent.createObject(testCase, {
            timeoutMs: 5000, refreshTarget: refreshTarget, refreshDelay: 20
        })
        let signals = []
        action.succeeded.connect(function() { signals.push("succeeded") })
        action.failed.connect(function() { signals.push("failed") })
        action.finished.connect(function() { signals.push("finished") })
        action.run(["save", "0", JSON.stringify({ value: 9 })])
        tryVerify(function() { return signals.includes("finished") }, 3000)
        compare(Quickshell.lastProcessCommand[0], "/test-shell/scripts/session-daemon.sh")
        compare(Quickshell.lastProcessCommand[1], "run-bounded")
        compare(Quickshell.lastProcessCommand[2], "5000")
        verify(action.result.ok)
        compare(action.result.data.saved.value, 9)
        compare(signals, ["succeeded", "finished"])
        verify(!action.busy)
        tryVerify(function() { return refreshCount === 1 }, 1000)
        action.destroy()
    }

    function test_zeroTimeoutKeepsExistingDirectExecution() {
        const action = actionComponent.createObject(testCase)
        let completed = false
        action.finished.connect(function() { completed = true })
        action.run(["save", "0", JSON.stringify({ value: 2 })])
        tryVerify(function() { return completed }, 3000)
        compare(Quickshell.lastProcessCommand[0], "fixture")
        verify(action.result.ok)
        compare(action.result.data.saved.value, 2)
        action.destroy()
    }

    function test_boundedActionPropagatesHelperFailure() {
        refreshCount = 0
        const action = actionComponent.createObject(testCase, {
            timeoutMs: 5000, refreshTarget: refreshTarget, refreshDelay: 20
        })
        let signals = []
        action.failed.connect(function() { signals.push("failed") })
        action.succeeded.connect(function() { signals.push("succeeded") })
        action.finished.connect(function() { signals.push("finished") })
        action.run(["fail", "0", "null"])
        tryVerify(function() { return signals.includes("finished") }, 3000)
        compare(action.error, "fixture save failed")
        compare(signals, ["failed", "finished"])
        verify(!action.busy)
        tryVerify(function() { return refreshCount === 1 }, 1000)
        action.destroy()
    }

    function test_processStartupFailureCompletesAndClearsBusy() {
        refreshCount = 0
        const action = actionComponent.createObject(testCase, {
            startupTimeoutMs: 40, refreshTarget: refreshTarget, refreshDelay: 20
        })
        let failures = 0
        let finishes = 0
        action.failed.connect(function() { failures++ })
        action.finished.connect(function() { finishes++ })
        action.run(["startup-fail", "0", "null"])
        tryVerify(function() { return finishes === 1 }, 1000)
        compare(failures, 1)
        compare(action.error, "O processo auxiliar não iniciou.")
        verify(!action.busy)
        wait(40)
        compare(finishes, 1)
        tryVerify(function() { return refreshCount === 1 }, 1000)
        action.destroy()
    }

    function test_boundedTimeoutPropagatesErrorAndFinishesOnce() {
        refreshCount = 0
        const action = actionComponent.createObject(testCase, {
            timeoutMs: 40, refreshTarget: refreshTarget, refreshDelay: 20
        })
        let failures = 0
        let finishes = 0
        action.failed.connect(function() { failures++ })
        action.finished.connect(function() { finishes++ })
        action.run(["timeout", "0", "null"])
        tryVerify(function() { return finishes === 1 }, 1000)
        compare(failures, 1)
        compare(action.error, "command timed out")
        verify(!action.busy)
        tryVerify(function() { return refreshCount === 1 }, 1000)
        action.destroy()
    }
}

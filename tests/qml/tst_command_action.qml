import QtQuick
import QtTest
import Quickshell
import CommandActionUnderTest 1.0

TestCase {
    id: testCase
    name: "CommandActionExecution"

    Component {
        id: actionComponent
        CommandAction {
            baseCommand: ["fixture", "settings", "run"]
        }
    }

    function test_boundedActionUsesSessionRunnerAndPreservesJsonResult() {
        const action = actionComponent.createObject(testCase, { timeoutMs: 5000 })
        let completed = false
        action.succeeded.connect(function() { completed = true })
        action.run(["save", "0", JSON.stringify({ value: 9 })])
        tryVerify(function() { return completed }, 3000)
        compare(Quickshell.lastProcessCommand[0], "/test-shell/scripts/session-daemon.sh")
        compare(Quickshell.lastProcessCommand[1], "run-bounded")
        compare(Quickshell.lastProcessCommand[2], "5000")
        verify(action.result.ok)
        compare(action.result.data.saved.value, 9)
        action.destroy()
    }

    function test_zeroTimeoutKeepsExistingDirectExecution() {
        const action = actionComponent.createObject(testCase)
        let completed = false
        action.succeeded.connect(function() { completed = true })
        action.run(["save", "0", JSON.stringify({ value: 2 })])
        tryVerify(function() { return completed }, 3000)
        compare(Quickshell.lastProcessCommand[0], "fixture")
        verify(action.result.ok)
        compare(action.result.data.saved.value, 2)
        action.destroy()
    }

    function test_boundedActionPropagatesHelperFailure() {
        const action = actionComponent.createObject(testCase, { timeoutMs: 5000 })
        let failed = false
        action.failed.connect(function() { failed = true })
        action.run(["fail", "0", "null"])
        tryVerify(function() { return failed }, 3000)
        compare(action.error, "fixture save failed")
        action.destroy()
    }
}

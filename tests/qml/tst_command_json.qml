import QtQuick
import QtTest
import Quickshell
import CommandJsonUnderTest 1.0

TestCase {
    id: testCase
    name: "CommandJsonExecution"

    Component {
        id: queryComponent
        CommandJson {
            autoStart: false
            timeoutMs: 500
            command: ["fixture", "settings", "run", "load", "0", "null"]
        }
    }

    Component {
        id: startupFailureComponent
        CommandJson {
            autoStart: false
            startupTimeoutMs: 40
            command: ["fixture", "settings", "run", "startup-fail", "0", "null"]
        }
    }

    function test_boundedQueryDecodesResultAndExposesBusyState() {
        const query = queryComponent.createObject(testCase)
        verify(query !== null)
        verify(!query.running)
        query.refresh()
        verify(query.running)
        tryVerify(function() { return query.generation === 1 }, 2000)
        verify(!query.running)
        verify(query.result.ok)
        compare(query.result.data.value, "startup")
        compare(Quickshell.lastProcessCommand[1], "run-bounded")
        query.destroy()
    }

    function test_cancelSuppressesLateResultAndRestoresIdleState() {
        const query = queryComponent.createObject(testCase, {
            command: ["fixture", "settings", "run", "timeout", "0", "null"]
        })
        verify(query !== null)
        query.refresh()
        verify(query.running)
        query.cancel()
        verify(!query.running)
        wait(550)
        compare(query.generation, 0)
        verify(!query.running)
        query.destroy()
    }

    function test_processStartupFailureCompletesAndClearsBusyState() {
        const query = startupFailureComponent.createObject(testCase)
        verify(query !== null)
        query.refresh()
        tryVerify(function() { return query.generation === 1 }, 1000)
        verify(!query.running)
        verify(!query.result.ok)
        compare(query.result.error, "O processo auxiliar não iniciou.")
        query.destroy()
    }
}

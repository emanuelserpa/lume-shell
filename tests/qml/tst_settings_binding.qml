import QtQuick
import QtTest
import SettingsBindingUnderTest 1.0 as BindingModule

TestCase {
    id: testCase
    name: "SettingsBinding"
    when: windowShown
    width: 320
    height: 120

    Item { id: testWindow; anchors.fill: parent }

    function command(operation, delay, payload) {
        return ["fixture", "settings", "run", operation, String(delay), JSON.stringify(payload ?? null)]
    }

    function createBinding(configuration) {
        return bindingComponent.createObject(testWindow, configuration)
    }

    Component {
        id: bindingComponent
        BindingModule.SettingsBinding {
            autoLoad: false
            debounceInterval: 40
            loadCommand: []
        }
    }

    function test_startupLoadDecodesJson() {
        const binding = createBinding({ loadCommand: command("load", 0, null) })
        verify(binding !== null)
        let loadedValue = null
        binding.operationFinished.connect(function(operation, kind, response, snapshot,
                                                  revision, success) {
            if (operation === "load" && success)
                loadedValue = response.value
        })
        binding.load()
        tryVerify(function() { return binding.loaded }, 3000)
        compare(loadedValue, "startup")
        compare(binding.error, "")
        binding.destroy()
    }

    function test_failedSaveSurfacesError() {
        const binding = createBinding({
            value: "before",
            fallbackErrors: ({ "save:value": "save response invalid" }),
            saveCommandFactory: function() { return command("fail", 0, null) }
        })
        binding.load()
        binding.scheduleSave("value")
        tryVerify(function() { return binding.error.length > 0 }, 3000)
        compare(binding.error, "fixture save failed")
        binding.destroy()
    }

    function test_rapidEditsCoalesceToLatestSnapshot() {
        const binding = createBinding({
            value: "first",
            saveCommandFactory: function(snapshot) { return command("save", 0, snapshot) }
        })
        let saved = null
        binding.operationFinished.connect(function(operation, kind, response, snapshot,
                                                  revision, success) {
            if (operation === "save" && success)
                saved = response.saved
        })
        binding.load()
        binding.value = "second"
        binding.scheduleSave("value")
        binding.value = "latest"
        binding.scheduleSave("value")
        tryVerify(function() { return saved !== null }, 3000)
        compare(saved, "latest")
        binding.destroy()
    }

    function test_concurrentEditsQueueNewestSave() {
        const binding = createBinding({
            value: "first",
            debounceInterval: 30,
            saveCommandFactory: function(snapshot) { return command("save", 0.15, snapshot) }
        })
        let saves = []
        binding.operationFinished.connect(function(operation, kind, response, snapshot,
                                                  revision, success) {
            if (operation === "save" && success)
                saves.push(response.saved)
        })
        binding.load()
        binding.scheduleSave("value")
        tryVerify(function() { return binding.busy }, 1000)
        binding.value = "newer"
        binding.scheduleSave("value")
        tryVerify(function() { return saves.length === 2 }, 3000)
        compare(saves[0], "first")
        compare(saves[1], "newer")
        binding.destroy()
    }

    function test_resetDuringOperationDoesNotOverwriteNewEdit() {
        const binding = createBinding({
            value: "initial",
            debounceInterval: 30,
            saveCommandFactory: function(snapshot) { return command("save", 0, snapshot) },
            resetCommandFactory: function() { return command("reset", 0.15, null) }
        })
        let staleReset = false
        let saved = null
        binding.operationFinished.connect(function(operation, kind, response, snapshot,
                                                  revision, success, current) {
            if (operation === "reset")
                staleReset = !current
            if (operation === "save" && success)
                saved = response.saved
        })
        binding.load()
        binding.reset("value")
        tryVerify(function() { return binding.busy }, 1000)
        binding.value = "edited while resetting"
        binding.scheduleSave("value")
        tryVerify(function() { return saved !== null }, 3000)
        verify(staleReset)
        compare(saved, "edited while resetting")
        compare(binding.value, "edited while resetting")
        binding.destroy()
    }
}

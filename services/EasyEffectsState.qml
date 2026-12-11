pragma Singleton
import QtQuick
import Quickshell
import qs.components

Item {
    id: root
    visible: false
    width: 0
    height: 0
    property bool available: false
    property bool bypassed: false
    property bool busy: false
    property bool popupOpen: false
    property string outputPreset: ""
    property string inputPreset: ""
    property var outputPresets: []
    property var inputPresets: []
    property string error: ""

    function refresh() { statusState.refresh() }
    function applyStatus(result) {
        if (!result) return
        if (!result.ok) {
            root.available = false
            root.error = String(result.error ?? "EasyEffects indisponível.")
            return
        }
        const data = result.data ?? ({})
        root.available = Boolean(data.available)
        root.bypassed = Boolean(data.bypassed)
        root.outputPreset = String(data.output_preset ?? "")
        root.inputPreset = String(data.input_preset ?? "")
        root.outputPresets = Array.isArray(data.output_presets) ? data.output_presets : []
        root.inputPresets = Array.isArray(data.input_presets) ? data.input_presets : []
        root.error = ""
    }
    function runAction(args) {
        if (actionProc.busy || root.busy) return
        root.busy = true
        root.error = ""
        actionProc.run(args)
    }
    function setBypassed(value) { runAction(["bypass", value ? "on" : "off"]) }
    function loadPreset(pipeline, name) { runAction(["preset", pipeline, name]) }
    function openWindow() { runAction(["open"]) }

    CommandJson {
        id: statusState
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/easyeffects-control.py", "status"]
        interval: root.popupOpen ? 15000 : 0
        autoStart: false
        onResultChanged: root.applyStatus(statusState.result)
    }
    CommandAction {
        id: actionProc
        baseCommand: ["python3", "-B", Quickshell.shellDir + "/scripts/easyeffects-control.py"]
        timeoutMs: 5000
        refreshTarget: statusState
        refreshDelay: 400
        onFailed: root.error = actionProc.error
        onFinished: root.busy = false
    }
}

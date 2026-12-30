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
    property bool eqEnabled: false
    property bool busy: false
    property bool popupOpen: false
    property string active: ""
    property string activeLabel: ""
    property string lastPreset: ""
    property var presets: []
    property string error: ""

    function refresh() { statusState.refresh() }

    function applyStatus(result) {
        if (!result) return
        if (!result.ok) {
            root.available = false
            root.error = String(result.error ?? "EQ nativo do PipeWire indisponível.")
            return
        }
        const data = result.data ?? ({})
        root.available = Boolean(data.available)
        root.eqEnabled = Boolean(data.enabled)
        root.active = String(data.active ?? "")
        root.activeLabel = String(data.active_label ?? "")
        root.lastPreset = String(data.last_preset ?? "")
        root.presets = Array.isArray(data.presets) ? data.presets : []
        root.error = ""
    }

    function runAction(args) {
        if (actionProc.busy || root.busy) return
        root.busy = true
        root.error = ""
        actionProc.run(args)
    }

    function setEnabled(value) {
        if (!value) {
            runAction(["off"])
            return
        }
        const target = root.active || root.lastPreset || (root.presets.length > 0 ? String(root.presets[0].id || "") : "")
        if (!target) return
        runAction(["set", target])
    }

    function selectPreset(presetId) {
        const id = String(presetId ?? "").trim()
        if (!id) return
        runAction(["set", id])
    }

    function cyclePreset(direction) {
        if (!root.presets || root.presets.length === 0) return
        const currentId = root.active || root.lastPreset
        let index = -1
        for (let i = 0; i < root.presets.length; i++) {
            if (String(root.presets[i].id || "") === currentId) {
                index = i
                break
            }
        }
        if (index < 0) index = 0
        else index = (index + direction + root.presets.length) % root.presets.length
        selectPreset(root.presets[index].id)
    }

    CommandJson {
        id: statusState
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/pipewire-eq.py", "status"]
        interval: root.popupOpen ? 15000 : 0
        autoStart: false
        onResultChanged: root.applyStatus(statusState.result)
    }

    CommandAction {
        id: actionProc
        baseCommand: ["python3", "-B", Quickshell.shellDir + "/scripts/pipewire-eq.py"]
        timeoutMs: 8000
        refreshTarget: statusState
        refreshDelay: 350
        onFailed: root.error = actionProc.error
        onFinished: root.busy = false
    }
}

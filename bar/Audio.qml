import QtQuick
import Quickshell
import Quickshell.Services.Pipewire
import qs.components
import "../services/SliderLogic.js" as SliderLogic
import qs.services

Item {
    id: root
    required property var theme
    property bool plain: false
    property bool interactive: true
    property bool allowExternalSettings: true

    // PipeWire can add/remove several nodes in one event-loop turn when an
    // audio route changes. Defer rebuilding QML Repeater models until that
    // update has settled, so delegates are not regenerated while PwNodes are
    // being unbound.
    property var nodeValues: Pipewire.nodes.values
    property var outputs: []
    property var inputs: []
    property var streams: []

    implicitWidth: volumePill.implicitWidth
    implicitHeight: root.theme ? root.theme.pillHeight : 25
    property Item popupTarget: null

    readonly property var sink: Pipewire.defaultAudioSink
    readonly property var source: Pipewire.defaultAudioSource
    property var _wheelAccum: ({ angle: 0, pixel: 0 })
    property var _boostBarrier: ({ barrierTicks: 0, lastTickMs: 0 })

    function stepVolumeByWheel(angleDeltaY, pixelDeltaY) {
        if (!root.sink?.audio || root.sink.audio.muted) return
        const consumed = SliderLogic.consumeWheelDelta(root._wheelAccum, angleDeltaY, pixelDeltaY)
        root._wheelAccum = consumed.state
        let current = root.sink.audio.volume
        for (let i = 0; i < consumed.steps.length; i++) {
            const res = SliderLogic.stepWithDetent(
                root._boostBarrier, current, consumed.steps[i], 0.02, 0, 1.5, 1.0, Date.now())
            root._boostBarrier = res.state
            current = res.value
        }
        root.sink.audio.volume = current
    }

    function openPopup() {
        audioPopup.visible = true
    }

    function haystack(node) {
        return (
            String(node?.name ?? "") + " " +
            String(node?.description ?? "") + " " +
            String(node?.nickname ?? "")
        ).toLowerCase()
    }

    function isVirtualOutput(node) {
        const name = String(node?.name ?? "").toLowerCase()
        if (name.startsWith("effect_input.eq_") || name.includes("spotifast.soloist"))
            return true
        const s = haystack(node)
        return s.includes("easy effects")
            || s.includes("easyeffects")
            || s.includes("auto_null")
            || s.includes("null sink")
            || s.includes("null-sink")
            || s.includes("combined")
            || s.includes("combine sink")
            || s.includes("virtual sink")
            || s.includes("virtual-sink")
            || s.includes("loopback")
    }

    function isVirtualInput(node) {
        const s = haystack(node)
        return s.includes("monitor")
            || s.includes("easy effects")
            || s.includes("easyeffects")
            || s.includes("loopback")
            || s.includes("virtual")
    }

    function activeFirst(nodes, activeNode) {
        const result = []
        if (activeNode && nodes.includes(activeNode)) result.push(activeNode)
        for (let i = 0; i < nodes.length; i++) {
            if (nodes[i] !== activeNode) result.push(nodes[i])
        }
        return result
    }

    function availableOutputs(nodes) {
        const result = []
        for (let i = 0; i < nodes.length; i++) {
            const node = nodes[i]
            if (!node || !node.audio || !node.isSink || node.isStream) continue
            if (isVirtualOutput(node)) continue
            result.push(node)
        }
        return result
    }

    function availableInputs(nodes) {
        const result = []
        for (let i = 0; i < nodes.length; i++) {
            const node = nodes[i]
            if (!node || !node.audio || node.isSink || node.isStream) continue
            if (isVirtualInput(node)) continue
            result.push(node)
        }
        return result
    }

    function availableStreams(nodes) {
        const result = []
        for (let i = 0; i < nodes.length; i++) {
            const node = nodes[i]
            if (!node || !node.audio || !node.isStream) continue
            const mediaClass = String(node.type || "")
            if (!node.isSink && !mediaClass.includes("Output") && !mediaClass.includes("Stream/Output/Audio"))
                continue
            const name = String(node.name || "")
            const lowerName = name.toLowerCase()
            if (lowerName.includes("quickshell") || lowerName.includes("lume-shell")
                    || lowerName.includes("speaker_tuning")
                    || lowerName.startsWith("effect_output.eq_"))
                continue
            result.push(node)
        }
        return result
    }

    function effectiveActiveNode(activeNode, nodes) {
        if (!activeNode) return null
        if (nodes.includes(activeNode)) return activeNode
        const rawName = String(activeNode.name || "").toLowerCase()
        const targetToken = rawName === "effect_input.eq_thinkpad_speakers"
            ? "hifi__speaker__sink"
            : (rawName.startsWith("effect_input.eq_") ? "hifi__headphones__sink" : "")
        if (!targetToken) return activeNode
        for (let i = 0; i < nodes.length; i++) {
            const candidate = String(nodes[i]?.name || "").toLowerCase()
            if (candidate.includes(targetToken)) return nodes[i]
        }
        return activeNode
    }

    function refreshModels() {
        const nodes = root.nodeValues || []
        const outs = availableOutputs(nodes)
        root.outputs = activeFirst(outs, effectiveActiveNode(root.sink, outs))
        root.inputs = activeFirst(availableInputs(nodes), root.source)
        root.streams = availableStreams(nodes)
    }

    onNodeValuesChanged: modelRefresh.restart()
    onSinkChanged: modelRefresh.restart()
    onSourceChanged: modelRefresh.restart()

    Timer {
        id: modelRefresh
        interval: 0
        repeat: false
        onTriggered: root.refreshModels()
    }

    Component.onCompleted: modelRefresh.start()

    readonly property var trackedNodes: outputs.concat(inputs).concat(streams)

    PwObjectTracker {
        objects: [root.sink, root.source]
    }

    PwObjectTracker {
        objects: root.trackedNodes
    }

    Pill {
        id: volumePill
        anchors.fill: parent
        theme: root.theme
        plain: root.plain
        text: ""
        tablerIcon: !root.sink?.audio || root.sink.audio.muted ? "bar-volume-off"
                    : root.sink.audio.volume <= 0 ? "bar-volume-zero"
                    : root.sink.audio.volume < 0.5 ? "bar-volume-low" : "bar-volume"
        iconSize: root.theme.barIconSize
        fontPixelSize: root.theme.iconTokens.xl
        textColor: root.sink?.audio?.muted ? root.theme.red : root.theme.surfaceForeground
        iconColor: root.sink?.audio?.muted
                   ? root.theme.red
                   : (root.theme.hasFunctionalAccents ? root.theme.mediaAccent : root.theme.surfaceForeground)
        mouseArea.enabled: root.interactive
        tooltipText: {
            if (!root.sink?.audio) return I18n.t("bar.audio.unavailable")
            const rawName = String(root.sink.name || "").toLowerCase()
            const name = rawName === "effect_input.eq_thinkpad_speakers"
                ? I18n.t("bar.audio.speakers")
                : (rawName.startsWith("effect_input.eq_")
                    ? I18n.t("bar.audio.headphones")
                    : (root.sink.description || root.sink.nickname || root.sink.name || I18n.t("bar.audio.output")))
            const volume = Math.round(root.sink.audio.volume * 100)
            return root.sink.audio.muted
                ? name + " · " + I18n.t("bar.audio.muted")
                : name + " · " + volume + "%"
        }

        mouseArea.onClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton) {
                audioPopup.visible = !audioPopup.visible
            } else if (mouse.button === Qt.RightButton && root.sink?.audio) {
                root.sink.audio.muted = !root.sink.audio.muted
            }
        }

        mouseArea.onWheel: function(wheel) {
            wheel.accepted = true
            root.stepVolumeByWheel(wheel.angleDelta.y, wheel.pixelDelta.y)
        }
    }

    AudioPopup {
        id: audioPopup
        theme: root.theme
        target: root.popupTarget ? root.popupTarget : volumePill
        sink: root.sink
        source: root.source
        outputs: root.outputs
        inputs: root.inputs
        streams: root.streams
        settingsAvailable: root.allowExternalSettings

        onSettingsRequested: {
            if (root.allowExternalSettings)
                Quickshell.execDetached(["pwvucontrol"])
        }
    }
}

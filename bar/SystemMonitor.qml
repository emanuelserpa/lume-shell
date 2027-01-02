pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Effects
import Quickshell
import qs.components
import qs.services
import "../services/CpuRunnerLogic.js" as RunnerLogic

Pill {
    id: root

    property Item popupTarget: null
    plain: true
    function openPopup() { detailsPopup.visible = true }

    readonly property bool useStreamTelemetry:
        IdlePowerState.active && IdlePowerState.usagePayload !== null
    readonly property var usage:
        useStreamTelemetry ? IdlePowerState.usagePayload : usageState.result.data
    readonly property var cpu: usage.cpu ?? ({})
    readonly property var memory: usage.memory ?? ({})
    readonly property var sensors: sensorState.result.data ?? ({})
    readonly property var temperatureData: sensors.temperature ?? ({})
    readonly property var fanData: sensors.fan ?? ({})
    property double previousTotal: 0
    property double previousIdle: 0
    property int catFrame: 0
    readonly property int cpuPercent: {
        const usageOk = useStreamTelemetry || usageState.result.ok
        if (!usageOk || cpu.percent === null || cpu.percent === undefined)
            return -1
        return Math.max(0, Math.min(100, Math.round(Number(cpu.percent))))
    }
    readonly property string catMode: RunnerLogic.modeFor(root.cpuPercent)
    readonly property bool catMoving: root.catMode !== "idle"
    readonly property int catIntervalMs: RunnerLogic.intervalMs(root.cpuPercent)
    readonly property string cpuText: cpuPercent >= 0 ? cpuPercent + "%" : "--"
    readonly property color cpuUsageColor: cpuPercent >= 90 ? root.theme.red
                                           : cpuPercent >= 70 ? root.theme.yellow
                                           : root.theme.surfaceForeground
    readonly property string cpuUsageLabel: cpuPercent >= 90 ? I18n.t("bar.cpu.high")
                                             : cpuPercent >= 70 ? I18n.t("bar.cpu.elevated")
                                             : I18n.t("bar.cpu.normal")
    readonly property int cpuFrequencyMhz: Number(cpu.frequency_mhz) || 0

    tablerIcon: ""
    iconSize: root.theme.barIconSize
    implicitWidth: catRunnerBox.width + 10
    textColor: root.theme.surfaceForeground
    iconColor: cpuPercent >= 0 ? root.cpuUsageColor : root.theme.surfaceVariantForeground
    text: ""
    highlighted: detailsPopup.visible
    tooltipText: cpuPercent >= 0
        ? I18n.t("bar.cpu.tooltip", { level: root.cpuUsageLabel, value: root.cpuText })
        : I18n.t("bar.cpu.unavailable")

    onCatModeChanged: catFrame = 0

    readonly property var catFrames: [
        "bar-cat-idle",
        "bar-cat-walk-0", "bar-cat-walk-1", "bar-cat-walk-2", "bar-cat-walk-3",
        "bar-cat-walk-4", "bar-cat-walk-5", "bar-cat-walk-6", "bar-cat-walk-7",
        "bar-cat-run-0", "bar-cat-run-1", "bar-cat-run-2", "bar-cat-run-3",
        "bar-cat-run-4", "bar-cat-run-5"
    ]
    readonly property string activeCatFrameName: RunnerLogic.frameIconName(root.cpuPercent, root.catFrame)
    readonly property int activeCatFrameIndex: Math.max(0, root.catFrames.indexOf(root.activeCatFrameName))

    Item {
        id: catRunnerBox
        z: 1
        anchors.centerIn: parent
        height: root.iconSize + 1
        width: Math.round(height * 24 / 22)

        // Keep every cat SVG pre-loaded with matching mipmap settings so ticks
        // only swap the texture reference instead of re-decoding SVGs.
        Repeater {
            id: catFrameRepeater
            model: root.catFrames

            delegate: Image {
                required property string modelData
                anchors.fill: parent
                visible: false
                source: Qt.resolvedUrl("../assets/tabler/" + modelData + ".svg")
                sourceSize.width: Math.max(24, Math.round(catRunnerBox.width * 2))
                sourceSize.height: Math.max(24, Math.round(catRunnerBox.height * 2))
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                smooth: true
                mipmap: true
            }
        }

        MultiEffect {
            anchors.fill: parent
            source: catFrameRepeater.itemAt(root.activeCatFrameIndex)
            visible: source !== null
            colorization: 1.0
            colorizationColor: root.iconColor
        }
    }

    Timer {
        id: catRunnerTimer
        interval: Math.max(65, root.catIntervalMs)
        repeat: true
        running: root.catMoving && root.theme.qmlAnimationsEnabled
        onTriggered: root.catFrame = RunnerLogic.nextFrame(root.catFrame, root.cpuPercent)
    }

    mouseArea.onClicked: function(mouse) {
        if (mouse.button === Qt.LeftButton)
            detailsPopup.visible = !detailsPopup.visible
    }

    SystemMonitorPopup {
        id: detailsPopup
        theme: root.theme
        target: root.popupTarget ? root.popupTarget : root
        cpuPercent: root.cpuPercent
        memoryUsedMb: Number(root.memory.used_mb) || 0
        memoryTotalMb: Number(root.memory.total_mb) || 0
        memoryPercent: Number(root.memory.percent) || 0
        cpuFrequencyMhz: root.cpuFrequencyMhz
        temperature: Number(root.temperatureData.temp_c) || 0
        fanRpm: Number(root.fanData.rpm) || 0
        fanSensor: String(root.fanData.sensor ?? "unavailable")
        fanPwmPercent: Number(root.fanData.pwm_percent) || 0
    }

    CommandJson {
        id: sensorState
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "sensors"]
        autoStart: detailsPopup.visible
        interval: detailsPopup.visible ? 3000 : 0
    }

    Connections {
        target: detailsPopup
        function onVisibleChanged() {
            if (detailsPopup.visible) {
                sensorState.refresh()
                if (!root.useStreamTelemetry)
                    usageState.refresh()
            }
        }
    }

    CommandJson {
        id: usageState
        command: [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "usage",
            String(root.previousTotal),
            String(root.previousIdle)
        ]
        autoStart: !root.useStreamTelemetry
        interval: root.useStreamTelemetry ? 0 : (detailsPopup.visible ? 1500 : 2000)

        onResultChanged: {
            if (!usageState.result.ok)
                return
            const cpuData = usageState.result.data.cpu ?? ({})
            const total = Number(cpuData.total_ticks)
            const idle = Number(cpuData.idle_ticks)
            if (Number.isFinite(total) && Number.isFinite(idle)) {
                root.previousTotal = total
                root.previousIdle = idle
            }
        }
    }
}

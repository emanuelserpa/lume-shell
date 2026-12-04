pragma ComponentBehavior: Bound

import QtQuick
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
    readonly property string cpuUsageLabel: cpuPercent >= 90 ? "alto"
                                             : cpuPercent >= 70 ? "elevado"
                                             : "normal"
    readonly property int cpuFrequencyMhz: Number(cpu.frequency_mhz) || 0

    tablerIcon: ""
    iconSize: root.theme.barIconSize
    implicitWidth: catRunnerBox.width + 10
    textColor: root.theme.surfaceForeground
    iconColor: cpuPercent >= 0 ? root.cpuUsageColor : root.theme.surfaceVariantForeground
    text: ""
    highlighted: detailsPopup.visible
    tooltipText: cpuPercent >= 0
        ? "Uso da CPU " + root.cpuUsageLabel + ": " + root.cpuText
        : "Uso da CPU indisponível"

    onCatModeChanged: catFrame = 0

    Item {
        id: catRunnerBox
        z: 1
        anchors.centerIn: parent
        height: root.iconSize + 1
        width: Math.round(height * 24 / 22)

        TablerIcon {
            anchors.fill: parent
            visible: root.catMode === "idle"
            iconName: "bar-cat-idle"
            iconColor: root.iconColor
        }

        Repeater {
            model: RunnerLogic.WALK_FRAME_COUNT

            delegate: TablerIcon {
                required property int index
                anchors.fill: parent
                visible: root.catMode === "walk" && root.catFrame === index
                iconName: "bar-cat-walk-" + String(index)
                iconColor: root.iconColor
            }
        }

        Repeater {
            model: RunnerLogic.RUN_FRAME_COUNT

            delegate: TablerIcon {
                required property int index
                anchors.fill: parent
                visible: root.catMode === "run" && root.catFrame === index
                iconName: "bar-cat-run-" + String(index)
                iconColor: root.iconColor
            }
        }
    }

    Timer {
        id: catRunnerTimer
        interval: Math.max(16, root.catIntervalMs)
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

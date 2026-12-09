pragma ComponentBehavior: Bound
pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Mpris
import Quickshell.Services.Notifications
import Quickshell.Services.UPower
import Quickshell.Wayland
import "IdlePowerPolicy.js" as IdlePowerPolicy

Item {
    id: root
    visible: false
    width: 0
    height: 0

    property bool active: false
    property var config: IdlePowerPolicy.normalizeConfig(null)
    property bool hasPowerSnapshot: false
    property bool onAcPower: true
    property bool lidClosed: false
    property bool externalDrm: false
    property bool screenSaverInhibited: false
    property bool dimmedByIdle: false
    property bool dpmsOffByIdle: false
    property var usagePayload: null
    property string lastOomNoticeKey: ""
    property real lastOomNoticeAtMs: 0

    readonly property var displayBattery: UPower.displayDevice
    readonly property bool upowerPlugged:
        displayBattery?.state === UPowerDeviceState.Charging
        || displayBattery?.state === UPowerDeviceState.FullyCharged
        || displayBattery?.state === UPowerDeviceState.PendingCharge
    readonly property bool isPluggedIn:
        IdlePowerPolicy.isPluggedPower(root.hasPowerSnapshot, root.onAcPower, root.upowerPlugged)
    readonly property bool effectiveInhibited:
        IdlePowerPolicy.effectiveInhibited(IdleState.inhibited, root.screenSaverInhibited)
    readonly property bool timersEnabled:
        root.active && Boolean(root.config.enabled) && !root.effectiveInhibited

    function start() {
        root.active = true
        idleConfigFile.reload()
    }

    function applyConfigText(rawText) {
        root.config = IdlePowerPolicy.parseConfigText(rawText)
    }

    function saveConfig(nextConfig) {
        const normalized = IdlePowerPolicy.normalizeConfig(nextConfig)
        root.config = normalized
        if (idleConfigSaveProc.running)
            return
        idleConfigSaveProc.command = [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "idle-config-set",
            normalized.enabled ? "1" : "0",
            String(normalized.dimSeconds),
            String(normalized.dimPercent),
            String(normalized.lockSeconds),
            String(normalized.dpmsSeconds),
            String(normalized.suspendBatterySeconds)
        ]
        idleConfigSaveProc.running = true
    }

    function pauseMprisPlayers() {
        // qmllint disable missing-property
        const players = Mpris.players.values
        // qmllint enable missing-property
        for (let i = 0; i < players.length; i++) {
            const player = players[i]
            if (player && player.canPause && player.playbackState === MprisPlaybackState.Playing)
                player.pause()
        }
    }

    function lockSession() {
        root.pauseMprisPlayers()
        Quickshell.execDetached([
            "bash", Quickshell.shellDir + "/scripts/session-action.sh", "lock"
        ])
    }

    function setDpms(on) {
        Quickshell.execDetached([
            "bash", Quickshell.shellDir + "/scripts/compositor-dispatch.sh", "dpms", on ? "on" : "off"
        ])
    }

    function handleDaemonLine(line) {
        const evt = IdlePowerPolicy.parseDaemonEvent(line)
        if (!evt)
            return

        if (evt.type === "ready" || evt.type === "power") {
            root.hasPowerSnapshot = true
            root.onAcPower = Boolean(evt.on_ac)
            root.lidClosed = Boolean(evt.lid_closed)
            root.externalDrm = Boolean(evt.external_drm)
        } else if (evt.type === "usage") {
            root.usagePayload = ({
                cpu: evt.cpu ?? ({}),
                memory: evt.memory ?? ({})
            })
        } else if (evt.type === "screensaver_inhibit") {
            root.screenSaverInhibited = Boolean(evt.active)
        } else if (evt.type === "sleep") {
            if (evt.preparing) {
                root.pauseMprisPlayers()
            } else {
                root.dpmsOffByIdle = false
                if (root.dimmedByIdle) {
                    root.dimmedByIdle = false
                    Quickshell.execDetached([
                        Quickshell.shellDir + "/scripts/session-daemon.sh", "brightness-action", "restore"
                    ])
                }
            }
        } else if (evt.type === "session_unlock") {
            root.dpmsOffByIdle = false
            root.setDpms(true)
        } else if (evt.type === "oom_kill") {
            const notice = IdlePowerPolicy.formatOomKillNotice(evt)
            if (!notice) return
            const nowMs = Date.now()
            if (IdlePowerPolicy.isDuplicateOomKill(
                    root.lastOomNoticeKey, root.lastOomNoticeAtMs, notice.dedupKey, nowMs))
                return
            root.lastOomNoticeKey = notice.dedupKey
            root.lastOomNoticeAtMs = nowMs
            NotificationState.postInternalNotification({
                appName: notice.appName,
                appIcon: notice.appIcon,
                summary: notice.summary,
                body: notice.body,
                urgency: NotificationUrgency.Critical,
                replaceKey: "oom-kill:" + notice.dedupKey
            })
        }
    }

    FileView {
        id: idleConfigFile
        path: ShellPaths.configFile("idle-power.json")
        watchChanges: true
        printErrors: false
        onLoaded: root.applyConfigText(idleConfigFile.text())
        onFileChanged: {
            idleConfigFile.reload()
            root.applyConfigText(idleConfigFile.text())
        }
    }

    Process {
        id: idleConfigSaveProc
    }

    Process {
        id: sessionDaemonProc
        running: root.active
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "daemon"]

        stdout: SplitParser {
            onRead: line => root.handleDaemonLine(line)
        }

        onExited: function(exitCode) {
            if (root.active && exitCode !== 0)
                daemonRestartTimer.restart()
        }
    }

    Timer {
        id: daemonRestartTimer
        interval: 2000
        repeat: false
        onTriggered: {
            if (root.active && !sessionDaemonProc.running)
                sessionDaemonProc.running = true
        }
    }

    IdleMonitor {
        id: dimMonitor
        enabled: root.timersEnabled && Number(root.config.dimSeconds) > 0
        timeout: Math.max(1, Number(root.config.dimSeconds))
        respectInhibitors: true

        onIsIdleChanged: {
            if (dimMonitor.isIdle) {
                root.dimmedByIdle = true
                Quickshell.execDetached([
                    Quickshell.shellDir + "/scripts/session-daemon.sh", "brightness-action",
                    "dim", String(root.config.dimPercent)
                ])
            } else if (root.dimmedByIdle) {
                root.dimmedByIdle = false
                Quickshell.execDetached([
                    Quickshell.shellDir + "/scripts/session-daemon.sh", "brightness-action", "restore"
                ])
            }
        }
    }

    IdleMonitor {
        id: lockMonitor
        enabled: root.timersEnabled && Number(root.config.lockSeconds) > 0
        timeout: Math.max(1, Number(root.config.lockSeconds))
        respectInhibitors: true

        onIsIdleChanged: {
            if (lockMonitor.isIdle)
                root.lockSession()
        }
    }

    IdleMonitor {
        id: dpmsMonitor
        enabled: root.timersEnabled && Number(root.config.dpmsSeconds) > 0
        timeout: Math.max(1, Number(root.config.dpmsSeconds))
        respectInhibitors: true

        onIsIdleChanged: {
            if (dpmsMonitor.isIdle) {
                root.dpmsOffByIdle = true
                root.setDpms(false)
            } else if (root.dpmsOffByIdle) {
                root.dpmsOffByIdle = false
                root.setDpms(true)
            }
        }
    }

    IdleMonitor {
        id: suspendMonitor
        enabled: root.timersEnabled && Number(root.config.suspendBatterySeconds) > 0
        timeout: Math.max(1, Number(root.config.suspendBatterySeconds))
        respectInhibitors: true

        onIsIdleChanged: {
            if (suspendMonitor.isIdle
                    && IdlePowerPolicy.shouldSuspendOnIdle(root.config, root.isPluggedIn)) {
                Quickshell.execDetached([
                    "bash", Quickshell.shellDir + "/scripts/session-action.sh", "suspend"
                ])
            }
        }
    }
}

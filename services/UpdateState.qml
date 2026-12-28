pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import qs.components

// Single source of truth for system-update counts. The bar pill and its popup
// consume this state so each backend is queried once per interval.
Item {
    id: root
    visible: false
    width: 0
    height: 0

    property bool updateRunning: false
    property string updateMessage: ""
    property string updateResult: ""
    property bool updateSucceeded: false
    property int updateStage: 0
    property int updateStageCount: 0
    property int updateProgress: -1
    property string activeBackend: "all"
    property bool receivedFinalStatus: false
    property double lastRefreshAt: 0
    property int refreshCooldownMs: 900000
    property bool rebootRequired: false
    property string runningKernel: ""

    function startUpdate(backend) {
        if (root.updateRunning) return false
        root.activeBackend = String(backend || "all")
        root.updateRunning = true
        root.updateMessage = "Preparando atualização…"
        root.updateResult = ""
        root.updateSucceeded = false
        root.updateStage = 0
        root.updateStageCount = 0
        root.updateProgress = -1
        root.receivedFinalStatus = false
        updateProcess.running = true
        return true
    }

    function restoreLastResult() {
        if (!savedResult.running)
            savedResult.refresh()
        if (!postStatusCheck.running)
            postStatusCheck.refresh()
    }

    function openInTerminal(mode) {
        const target = String(mode || "all")
        if (terminalUpdateAction.running) return false
        terminalUpdateAction.command = [
            "python3", "-B", Quickshell.shellDir + "/scripts/update-notify.py",
            "open-terminal", target
        ]
        terminalUpdateAction.running = true
        return true
    }

    function refreshIfStale(maxAgeMs) {
        const cooldown = maxAgeMs !== undefined ? Number(maxAgeMs) : root.refreshCooldownMs
        const now = Date.now()
        if (root.lastRefreshAt > 0 && (now - root.lastRefreshAt) < cooldown)
            return false
        root.refreshUpdates()
        return true
    }

    function scheduleDiscoveryNotification() {
        root.lastRefreshAt = Date.now()
        if (root.updateRunning) return
        notifyDebounce.restart()
    }

    function sendDiscoverySnapshot() {
        if (root.updateRunning || notifySnapshotAction.running) return
        if (archUpdates.running || aurUpdates.running || flatpakUpdates.running
                || brewUpdates.running || appImageUpdates.running) {
            notifyDebounce.restart()
            return
        }
        const payload = JSON.stringify({
            repo: root.repoData ?? ({}),
            aur: root.aurData ?? ({}),
            flatpak: root.flatpakData ?? ({}),
            brew: root.brewData ?? ({}),
            appimage: root.appImageData ?? ({})
        })
        notifySnapshotAction.command = [
            "python3", "-B", Quickshell.shellDir + "/scripts/update-notify.py",
            "check-and-notify", "-"
        ]
        notifySnapshotAction._pendingPayload = payload
        notifySnapshotAction.running = true
    }

    Component.onCompleted: root.restoreLastResult()

    function receiveUpdateStatus(line) {
        try {
            const status = JSON.parse(String(line).trim())
            if (status.type === "stage") {
                root.updateStage = Number(status.step ?? 0)
                root.updateStageCount = Number(status.total ?? 0)
                root.updateProgress = -1
                const text = String(status.text ?? "Atualizando…")
                root.updateMessage = root.updateStageCount > 1
                    ? root.updateStage + "/" + root.updateStageCount + " · " + text
                    : text
            } else if (status.type === "progress") {
                root.updateProgress = Math.max(0, Math.min(100, Number(status.percent ?? 0)))
                const item = Number(status.item ?? 0)
                const items = Number(status.items ?? 0)
                const backend = String(status.backend ?? "flatpak")
                const verb = String(status.text ?? "").trim()
                if (backend === "arch") {
                    const label = root.activeBackend === "repo" ? "Repo"
                        : (root.activeBackend === "aur" ? "AUR" : "Repo/AUR")
                    root.updateMessage = label + " · " + item + "/" + items
                        + " · " + root.updateProgress + "%"
                        + (verb.length > 0 ? " · " + verb : "")
                } else {
                    root.updateMessage = "Flatpak · " + item + "/" + items
                        + " · " + root.updateProgress + "%"
                }
            } else if (status.type === "done") {
                root.receivedFinalStatus = true
                root.updateRunning = false
                root.updateProgress = -1
                root.updateResult = String(status.text ?? "Atualização concluída.")
                root.updateSucceeded = Boolean(status.ok)
                if (status.reboot_required !== undefined)
                    root.rebootRequired = Boolean(status.reboot_required)
                root.updateMessage = root.updateResult
                root.refreshUpdates()
            }
        } catch (error) {
            console.warn("UpdateState: resposta de atualização inválida:", error)
        }
    }

    CommandJson {
        id: archUpdates
        command: ["sh", "-c", Quickshell.shellDir + "/scripts/arch-updates.sh"]
        interval: 3600000
        onGenerationChanged: root.scheduleDiscoveryNotification()
    }

    Process {
        id: updateProcess
        command: ["bash", Quickshell.shellDir + "/scripts/system-update.sh", root.activeBackend]
        running: false

        stdout: SplitParser {
            onRead: function(line) { root.receiveUpdateStatus(line) }
        }

        onExited: function(exitCode, exitStatus) {
            if (root.receivedFinalStatus) return
            root.updateRunning = false
            root.updateResult = exitCode === 0
                ? "Atualização concluída."
                : "A atualização terminou com erro (" + exitCode + ")."
            root.updateSucceeded = exitCode === 0
            root.updateMessage = root.updateResult
            root.refreshUpdates()
        }
    }

    CommandJson {
        id: savedResult
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/update-log.py", "status"]
        interval: 0
        autoStart: false
        onGenerationChanged: {
            const response = savedResult.result
            const data = response.data ?? ({})
            if (!response.ok) {
                console.warn("UpdateState: não foi possível restaurar o último resultado:", response.error)
            } else if (data.has_status && !root.updateRunning) {
                root.updateResult = String(data.text ?? "")
                root.updateSucceeded = Boolean(data.succeeded)
                root.updateMessage = root.updateResult
            }
        }
    }

    CommandJson {
        id: postStatusCheck
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/update-notify.py", "post-status"]
        interval: 0
        autoStart: false
        onGenerationChanged: {
            const response = postStatusCheck.result
            const data = response.data ?? ({})
            if (response.ok) {
                root.rebootRequired = Boolean(data.reboot_required)
                root.runningKernel = String(data.running_kernel ?? "")
            }
        }
    }

    Timer {
        id: notifyDebounce
        interval: 2500
        repeat: false
        onTriggered: root.sendDiscoverySnapshot()
    }

    Process {
        id: notifySnapshotAction
        property string _pendingPayload: ""
        stdinEnabled: true
        running: false
        onStarted: {
            if (notifySnapshotAction._pendingPayload.length > 0) {
                notifySnapshotAction.write(notifySnapshotAction._pendingPayload + "\n")
                notifySnapshotAction._pendingPayload = ""
            }
            notifySnapshotAction.stdinEnabled = false
        }
        onExited: function(exitCode) {
            notifySnapshotAction.stdinEnabled = true
            if (exitCode !== 0)
                console.warn("UpdateState: update-notify check-and-notify falhou (" + exitCode + ")")
        }
    }

    Process {
        id: terminalUpdateAction
        running: false
    }

    CommandJson {
        id: aurUpdates
        command: ["sh", "-c", Quickshell.shellDir + "/scripts/aur-updates.sh"]
        interval: 3600000
        onGenerationChanged: root.scheduleDiscoveryNotification()
    }

    CommandJson {
        id: flatpakUpdates
        command: ["sh", "-c", Quickshell.shellDir + "/scripts/flatpak-updates.sh"]
        interval: 3600000
        onGenerationChanged: root.scheduleDiscoveryNotification()
    }

    CommandJson {
        id: brewUpdates
        command: ["sh", "-c", Quickshell.shellDir + "/scripts/brew-updates.sh"]
        interval: 3600000
        onGenerationChanged: root.scheduleDiscoveryNotification()
    }

    CommandJson {
        id: appImageUpdates
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/gearlever-updates.py"]
        interval: 3600000
        onGenerationChanged: root.scheduleDiscoveryNotification()
    }

    readonly property int archCount: Number(archUpdates.result.data.count ?? 0)
    readonly property int aurCount: Number(aurUpdates.result.data.count ?? 0)
    readonly property int flatpakCount: Number(flatpakUpdates.result.data.count ?? 0)
    readonly property int brewCount: Number(brewUpdates.result.data.count ?? 0)
    readonly property int appImageCount: Number(appImageUpdates.result.data.count ?? 0)
    readonly property int totalUpdates: archCount + aurCount + flatpakCount + brewCount + appImageCount

    readonly property var repoData: archUpdates.result.data
    readonly property var aurData: aurUpdates.result.data
    readonly property var flatpakData: flatpakUpdates.result.data
    readonly property var brewData: brewUpdates.result.data
    readonly property var appImageData: appImageUpdates.result.data

    function refreshUpdates() {
        root.lastRefreshAt = Date.now()
        archUpdates.refresh()
        aurUpdates.refresh()
        flatpakUpdates.refresh()
        brewUpdates.refresh()
        appImageUpdates.refresh()
        postStatusCheck.refresh()
    }
}

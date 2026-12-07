pragma Singleton
import QtQuick
import Quickshell
import qs.components

// Shared wallpaper gallery state (wallpaper-action.py backend).
// Consumed by the launcher ThemePreviewPane and the settings window;
// delegate-coupled flows (preview queue, folder picker UI) stay local.
Item {
    id: root
    visible: false
    width: 0
    height: 0

    property var wpItems: []
    property string activeWallpaper: ""
    property bool isWorking: false
    property string statusMessage: ""
    property string actionError: ""
    property string pendingKind: ""

    property var onlineItems: []
    property bool onlineLoading: false
    property string onlineSource: "wallhaven"
    property string onlineQuery: ""
    property string onlineError: ""
    property int onlinePage: 1
    property string onlineDownloadDir: ""
    property string onlineLastFilename: ""

    signal actionDone(bool ok, string kind)
    signal galleryChanged()
    signal onlineChanged()

    function refreshGallery() {
        listState.refresh()
    }

    function applyWallpaper(path) {
        runKind("apply", ["apply", String(path ?? "")])
    }

    function pickWallpaper() {
        runKind("pick", ["pick"])
    }

    function randomWallpaper() {
        runKind("random", ["random"])
    }

    function fetchOnline(source, query, page) {
        const nextSource = String(source ?? root.onlineSource ?? "wallhaven").toLowerCase()
        const nextQuery = String(query ?? "")
        const nextPage = Math.max(1, Number(page ?? 1))
        root.onlineSource = nextSource
        root.onlineQuery = nextQuery
        root.onlinePage = nextPage
        root.onlineError = ""
        root.onlineLoading = true
        onlineListState.command = [
            "python3", "-B", Quickshell.shellDir + "/scripts/wallpaper-action.py",
            "online-list", nextSource, nextQuery, String(nextPage)
        ]
        onlineListState.refresh()
    }

    function applyOnline(url, filename) {
        root.onlineLastFilename = String(filename ?? "")
        runKind("online-apply", ["online-apply", String(url ?? ""), root.onlineLastFilename])
    }

    function saveOnline(url, filename) {
        root.onlineLastFilename = String(filename ?? "")
        runKind("online-save", ["online-save", String(url ?? ""), root.onlineLastFilename])
    }

    function runKind(kind, args) {
        if (root.isWorking)
            return
        root.isWorking = true
        root.statusMessage = "Processando..."
        root.actionError = ""
        root.pendingKind = kind
        runAction.run(args)
    }

    function clearStatus() {
        root.statusMessage = ""
    }

    Timer {
        id: statusTimer
        interval: 3500
        repeat: false
        onTriggered: root.clearStatus()
    }

    CommandJson {
        id: listState
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/wallpaper-action.py", "list"]
        interval: 0
        autoStart: false
        onResultChanged: {
            const res = listState.result
            if (res.ok && Array.isArray(res.data.items)) {
                root.wpItems = res.data.items
                const cur = root.wpItems.find(function(item) { return item.current })
                if (cur && cur.path)
                    root.activeWallpaper = String(cur.path)
            } else if (!res.ok) {
                root.actionError = String(res.error ?? "")
            }
            root.galleryChanged()
        }
    }

    CommandAction {
        id: runAction
        baseCommand: ["python3", "-B", Quickshell.shellDir + "/scripts/wallpaper-action.py"]
        onSucceeded: {
            const data = runAction.result.data ?? ({})
            if (root.pendingKind !== "online-save" && data.wallpaper)
                root.activeWallpaper = String(data.wallpaper)
            if (root.pendingKind === "online-apply" || root.pendingKind === "online-save") {
                const downloadedName = String(data.filename ?? root.onlineLastFilename ?? "")
                if (downloadedName.length > 0 && Array.isArray(root.onlineItems)) {
                    root.onlineItems = root.onlineItems.map(function(item) {
                        if (String(item.filename ?? "") !== downloadedName)
                            return item
                        return Object.assign({}, item, { downloaded: true, localPath: String(data.wallpaper ?? item.localPath ?? "") })
                    })
                    root.onlineChanged()
                }
            }
            root.isWorking = false
            root.statusMessage = ""
            root.refreshGallery()
            root.actionDone(true, root.pendingKind)
        }
        onFailed: {
            root.actionError = runAction.error
            root.statusMessage = runAction.error
            root.isWorking = false
            statusTimer.restart()
            root.actionDone(false, root.pendingKind)
        }
    }

    CommandJson {
        id: onlineListState
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/wallpaper-action.py", "online-list", "wallhaven", "", "1"]
        interval: 0
        autoStart: false
        onResultChanged: {
            const res = onlineListState.result
            root.onlineLoading = false
            if (res.ok && Array.isArray(res.data.items)) {
                root.onlineItems = res.data.items
                root.onlineDownloadDir = String(res.data.downloadDir ?? "")
                root.onlineError = ""
            } else if (!res.ok) {
                root.onlineError = String(res.error ?? "Falha ao carregar wallpapers online")
            }
            root.onlineChanged()
        }
    }
}

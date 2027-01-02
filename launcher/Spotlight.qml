pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Wayland
import Quickshell.Io
import qs
import qs.bar
import qs.components
import qs.services
import "AppIconResolver.js" as AppIconResolver
import "../services/CommandResult.js" as CommandResult
import "SpotlightModeLogic.js" as ModeLogic
import "AppCategoryLogic.js" as AppCategoryLogic

// qmllint disable uncreatable-type
// qmllint disable import
PanelWindow {
    // The compositor plugin provides the concrete PanelWindow implementation.
    // qmllint enable uncreatable-type
    id: root

    // labwc only transfers keyboard focus to layer surfaces with explicit
    // exclusive interactivity; PanelWindow.focusable alone is not enough.
    WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive

    anchors {
        top: true
        bottom: true
        left: true
        right: true
    }

    color: "transparent"
    surfaceFormat.opaque: false
    exclusionMode: ExclusionMode.Ignore
    exclusiveZone: 0
    focusable: true
    visible: false
    property bool closingAnimation: false
    aboveWindows: true
    // Its imported Quickshell metadata references an internal PostReloadHook
    // type that the installed tooling does not export.
    // qmllint enable import

    Theme { id: palette }

    SessionActionsPopup {
        id: sessionConfirmation
        theme: palette
        target: card
        ownerActive: root.visible
        confirmationOnly: true
        onActionRequested: function(action) {
            root.closeLauncher()
            Quickshell.execDetached([Quickshell.shellDir + "/scripts/session-action.sh", action])
        }
        onVisibleChanged: {
            if (!visible && root.visible)
                searchInput.forceActiveFocus()
        }
    }

    DownloadPanel {
        id: downloadPanel
        theme: palette
        target: card
        ownerActive: root.visible
        onDoneRequested: root.closeLauncher()
        onPanelDismissed: {
            if (root.visible)
                searchInput.forceActiveFocus()
        }
    }
    readonly property color launcherForeground: palette.surfaceForeground
    readonly property color launcherSecondary: palette.surfaceVariantForeground
    readonly property color launcherMuted: palette.surfaceVariantForeground
    readonly property color launcherBackground: palette.background
    readonly property color launcherSurface: palette.surface
    readonly property color launcherSurfaceHover: palette.surfaceHover
    readonly property color launcherPrimary: palette.primary
    readonly property color launcherBlue: palette.blue
    readonly property color launcherGreen: palette.green
    readonly property color launcherPink: palette.pink
    readonly property color launcherOrange: palette.orange
    readonly property color launcherYellow: palette.yellow
    readonly property color launcherRed: palette.red
    readonly property color launcherCyan: palette.cyan

    property string query: searchInput.text
    property bool appBrowserMode: false
    property string appBrowserCategory: "all"
    property bool categoryMenuOpen: false
    property bool modeMenuOpen: false
    property bool systemInfoOpen: false
    property int modeMenuIndex: 0
    readonly property var modeOptions: [
        { prefix: "@", label: I18n.t("spotlight.mode.files") },
        { prefix: "#", label: I18n.t("spotlight.mode.clipboard") },
        { prefix: "~", label: I18n.t("spotlight.mode.windows") },
        { prefix: ":", label: I18n.t("spotlight.mode.actions") },
        { prefix: ";", label: I18n.t("spotlight.mode.emojis") },
        { prefix: "!", label: I18n.t("spotlight.mode.kill") },
        { prefix: ">", label: I18n.t("common.terminal") },
        { prefix: "=", label: I18n.t("spotlight.mode.calc") }
    ]
    readonly property string appBrowserCategoryLabel: {
        const category = AppCategoryLogic.categories.find(item => item.id === root.appBrowserCategory)
        return category?.label ?? I18n.t("spotlight.mode.all_categories")
    }
    // Open-latency budget guard (validate.sh warns past 150ms).
    property double openRequestedAt: 0
    // Raycast-style emoji grid cursor (emojiMode only).
    property int emojiIndex: 0
    readonly property int emojiColumns: 8
    readonly property int maxVisibleRows: root.actionMode ? 8 : 6
    readonly property int listDesiredHeight: {
        if (root.results.length === 0)
            return 70
        const minBase = Math.min(root.results.length, root.maxVisibleRows) * 49 + 13
        const actual = root.results.length <= root.maxVisibleRows && resultList.contentHeight > 0
                       ? Math.ceil(resultList.contentHeight) + palette.spacingTokens.smPlus + palette.spacingTokens.sm
                       : minBase
        return Math.min(
            Math.max(minBase, actual),
            root.height - centerAnchor.anchors.topMargin - 126
        )
    }
    readonly property int appBrowserHeight: Math.min(
        520,
        Math.max(180, root.height - Math.max(82, Math.round(root.height * 0.13)) - 16)
    )
    // Etapa 1 Raycast: barra inferior contextual (com digitação, no modo tema ou no clipboard; vazio na raiz mostra os modos).
    readonly property bool actionBarVisible: !root.modeMenuOpen
        && (root.actionPanelOpen
            || (root.query.trim().length > 0 && root.selectedResult !== null)
            || root.studioMode)
    // Etapa 2 Raycast: painel de ações.
    property bool actionPanelOpen: false
    property int actionIndex: 0
    property string panelBaseQuery: ""
    readonly property string actionBarPrimary: {
        if (root.displayEnergyMode)
            return displayEnergyPane.studioSection === "display" ? I18n.t("spotlight.hint.switch_display") : I18n.t("spotlight.hint.switch_energy")
        if (root.containersMode)
            return containersPane.primaryHint
        if (root.connectivityMode)
            return connectivityPane.primaryHint
        if (root.themeMode) {
            return themePane.kbZone === "studioTab" ? I18n.t("spotlight.hint.switch_tab")
                : themePane.kbZone === "galleryTab" ? I18n.t("spotlight.hint.toggle_source")
                : themePane.kbZone === "onlineFilter" ? I18n.t("spotlight.hint.filter_source")
                : themePane.kbZone === "onlineSearch" ? I18n.t("spotlight.hint.search_keyword")
                : themePane.kbZone === "catalog" ? I18n.t("spotlight.hint.apply_theme")
                : themePane.kbZone === "barStyle" ? I18n.t("spotlight.hint.apply_bar_style")
                : themePane.kbZone === "variant" ? I18n.t("spotlight.hint.apply_variant")
                : themePane.kbZone === "colors" ? I18n.t("spotlight.hint.apply_color")
                : themePane.kbZone === "glass" ? I18n.t("spotlight.hint.reset_glass")
                : themePane.kbZone === "barLayout" ? I18n.t("spotlight.hint.move_module")
                : themePane.kbZone === "wsSlots" ? I18n.t("spotlight.hint.select_move")
                : themePane.kbZone === "wsIcons" ? I18n.t("spotlight.hint.apply_icon")
                : I18n.t("spotlight.hint.apply_wallpaper")
        }
        const a = actionRegistry.primaryAction(root.selectedResult)
        return a ? String(a.title ?? "") : ""
    }
    readonly property string themeStudioActionText: {
        if (themePane.kbZone === "studioTab")
            return I18n.t("spotlight.hint.switch_tab")
        if (themePane.kbZone === "galleryTab")
            return I18n.t("spotlight.hint.toggle_source")
        if (themePane.kbZone === "onlineFilter")
            return I18n.t("spotlight.hint.filter_source")
        if (themePane.kbZone === "onlineSearch")
            return I18n.t("spotlight.hint.search_keyword")
        if (themePane.kbZone === "gallery")
            return I18n.t("spotlight.hint.apply_wallpaper")
        if (themePane.kbZone === "barStyle")
            return I18n.t("spotlight.hint.apply_bar_style")
        if (themePane.kbZone === "variant")
            return I18n.t("spotlight.hint.apply_style")
        if (themePane.kbZone === "colors")
            return I18n.t("spotlight.hint.apply_tone")
        if (themePane.kbZone === "glass")
            return I18n.t("spotlight.hint.reset_glass")
        if (themePane.kbZone === "barLayout")
            return I18n.t("spotlight.hint.toggle_zone")
        if (themePane.kbZone === "wsSlots")
            return I18n.t("spotlight.hint.select_move")
        if (themePane.kbZone === "wsIcons")
            return I18n.t("spotlight.hint.apply_icon")
        return I18n.t("spotlight.hint.apply_palette")
    }
    readonly property string actionBarSecondary: {
        if (root.studioMode)
            return ""
        const a = actionRegistry.secondaryAction(root.selectedResult)
        if (!a)
            return ""
        if (root.clipboardMode && clipboard.copiedFeedback && String(a.id ?? "") === "copy")
            return I18n.t("spotlight.copied")
        return String(a.title ?? "")
    }
    property int selectedIndex: {
        if (results.length === 0)
            return -1
        if (root.emojiMode)
            return Math.min(Math.max(0, root.emojiIndex), results.length - 1)
        if (root.selectedResultKey.length > 0) {
            const keyedIndex = results.findIndex(item => String(item.id ?? "") === root.selectedResultKey)
            if (keyedIndex >= 0)
                return keyedIndex
        }
        return Math.min(Math.max(0, resultList.currentIndex), results.length - 1)
    }
    readonly property var selectedResult: (selectedIndex >= 0 && selectedIndex < results.length)
                                         ? results[selectedIndex]
                                         : null
    readonly property bool resultHasActionPanel: root.selectedResult !== null
        && root.selectedResult.kind !== "hint"
        && root.selectedResult.kind !== "config_category"

    readonly property string queryMode: ModeLogic.modeForQuery(query)
    readonly property bool commandMode: queryMode === "command"
    readonly property bool calcMode: queryMode === "calculation"
    readonly property bool fileMode: queryMode === "files"
    readonly property bool clipboardMode: queryMode === "clipboard"
    readonly property bool actionMode: queryMode === "actions" || root.studioMode
    readonly property bool themeMode: queryMode === "themes"
    readonly property bool displayEnergyMode: queryMode === "display-energy"
    readonly property bool containersMode: queryMode === "containers"
    readonly property bool connectivityMode: queryMode === "connectivity"
    readonly property bool studioMode: root.themeMode || root.displayEnergyMode || root.containersMode || root.connectivityMode
    readonly property bool emojiMode: queryMode === "emoji"
    readonly property bool killMode: queryMode === "kill"
    readonly property bool windowMode: queryMode === "windows"

    property var appUsage: ({})
    property string selectedResultKey: ""
    property bool suppressHighlightAnimation: false

    ListModel {
        id: resultsListModel
    }

    readonly property var appBrowserApplications: {
        const entries = []
        try {
            for (const entry of [...DesktopEntries.applications.values]) {
                if (!entry || !entry.name || entry.noDisplay) continue
                if (!hasAppIcon(entry)) continue
                entries.push(entry)
            }
        } catch (error) {}
        return entries
    }
    readonly property var results: root.appBrowserMode
                                    ? resultModel.normalizeAll(appBrowserResults(), "apps", actionRegistry)
                                    : queryRouter.results

    // IPC entry points for compositors without GlobalShortcut support
    // (e.g. labwc keybinds call `quickshell ipc call spotlight <fn>`).
    IpcHandler {
        target: "spotlight"

        function toggle(): void { root.toggleLauncher() }        function open(): void { root.openLauncher() }
        function clipboard(): void { root.openWithPrefix("#") }
        function actions(): void { root.openWithPrefix(":") }
        function theme(): void { root.openWithPrefix(":tema ") }
        function config(): void { root.openWithPrefix(":tema ") }
        function bar(): void { root.openWithPrefix(":barra ") }
        function workspaces(): void { root.openWithPrefix(":barra ") }
        function displayEnergy(): void { root.openWithPrefix(":tela ") }
        function energy(): void { root.openWithPrefix(":energia ") }
        function connectivity(): void { root.openWithPrefix(":conectividade ") }
        function bluetooth(): void { root.openWithPrefix(":bluetooth ") }
        function network(): void { root.openWithPrefix(":rede ") }
        function emoji(): void { root.openWithPrefix(";") }
        function kill(): void { root.openWithPrefix("!") }
        function windows(): void { root.openWithPrefix("~") }
        function search(q: string): void {
            root.openLauncher()
            searchInput.text = q
        }
    }

    SpotlightActions {
        id: actionCatalog
        palette: palette
    }

    // Etapa 0 Raycast: catálogo declarativo de ações (sem executar nada).
    SpotlightActionCatalog {
        id: actionRegistry
    }

    SpotlightActionExecutor {
        id: actionExecutor
        catalog: actionRegistry
        clipboardService: clipboard
        resultItems: root.results

        onCloseRequested: root.closeLauncher()
        onSystemInfoPopupRequested: {
            root.systemInfoOpen = true
            systemInfoCommand.refresh()
        }
        onNavigateRequested: function(prefix) {
            searchInput.text = prefix
            root.resetSelection()
            Qt.callLater(function() {
                searchInput.forceActiveFocus()
                searchInput.cursorPosition = searchInput.text.length
            })
        }
        onSessionConfirmationRequested: function(action) {
            sessionConfirmation.openConfirmation(action)
        }
        onDownloadPanelRequested: function(url, mode) {
            downloadPanel.openDownload(url, mode)
        }
        onUsageBumpRequested: function(appName) {
            usageBumpProc.command = [
                Quickshell.shellDir + "/scripts/session-daemon.sh",
                "launcher",
                "bump",
                appName
            ]
            if (!usageBumpProc.running)
                usageBumpProc.running = true
        }
        onActivateRequested: function(index) { root.activate(index) }
    }

    SpotlightSearch {
        id: search
    }

    SpotlightResult {
        id: resultModel
    }

    SpotlightSearchController {
        id: searchController
        searchLogic: search
        normalizer: resultModel
        actions: actionRegistry
        commandsCatalog: actionCatalog
    }

    SpotlightQueryRouter {
        id: queryRouter
        query: root.query
        searchLogic: search
        clipboard: clipboard
        downloadState: DownloadState
        modes: modes
        actionCatalog: actionCatalog
        searchController: searchController
        applicationEntries: DesktopEntries.applications.values
        appUsage: root.appUsage
        normalizer: resultModel
        actionRegistry: actionRegistry
    }

    SpotlightClipboard {
        id: clipboard
        active: root.clipboardMode
        visibleResults: root.results
        onImageEditSucceeded: root.closeLauncher()
    }

    SpotlightModes {
        id: modes
    }

    Connections {
        target: clipboard

        function onRestoreSucceeded() {
            if (clipboard.stayOpenOnce) {
                clipboard.stayOpenOnce = false
                clipboard.showCopiedFeedback()
                return
            }
            if (root.visible && root.clipboardMode)
                root.closeLauncher()
        }

        function onImageOpenSucceeded() {
            if (root.visible && root.clipboardMode)
                root.closeLauncher()
        }

    }


    function deleteCurrentClipboardItem() {
        if (!root.clipboardMode)
            return

        const currentIdx = root.selectedIndex
        const item = root.selectedResult
        if (!item || item.kind !== "clipboard"
                || item.payload.clipId === undefined || item.payload.clipId === null)
            return

        const nextItem = (currentIdx + 1 < root.results.length)
            ? root.results[currentIdx + 1]
            : (currentIdx > 0 ? root.results[currentIdx - 1] : null)
        root.selectedResultKey = nextItem ? String(nextItem.id ?? "") : ""

        clipboard.removeItem(String(item.payload.clipId), String(item.payload.clipSignature ?? ""))
    }

    function selectResultAt(index) {
        if (root.results.length === 0) {
            root.selectedResultKey = ""
            resultList.currentIndex = -1
            return
        }

        const safeIndex = Math.min(Math.max(0, index), root.results.length - 1)
        root.selectedResultKey = String(root.results[safeIndex]?.id ?? "")
        resultList.currentIndex = safeIndex
    }

    function resetSelection() {
        root.selectedResultKey = ""
        resultList.currentIndex = root.results.length > 0 ? 0 : -1
        if (root.results.length > 0)
            resultList.positionViewAtIndex(0, ListView.Beginning)
    }

    function buildModelKeys(items) {
        const counts = Object.create(null)
        const keys = []
        for (let i = 0; i < items.length; ++i) {
            const base = String(items[i]?.id ?? i)
            const seen = counts[base] ?? 0
            counts[base] = seen + 1
            keys.push(seen === 0 ? base : (base + "#" + seen))
        }
        return keys
    }

    function syncResultsModel() {
        const items = root.results
        if (!items || items.length === 0) {
            resultsListModel.clear()
            if (!root.emojiMode) {
                root.selectedResultKey = ""
                resultList.currentIndex = -1
            }
            return
        }

        const desired = root.buildModelKeys(items)
        const desiredSet = Object.create(null)
        for (let i = 0; i < desired.length; ++i)
            desiredSet[desired[i]] = true

        let overlap = 0
        for (let i = 0; i < resultsListModel.count; ++i) {
            if (desiredSet[String(resultsListModel.get(i).rowKey ?? "")])
                overlap += 1
        }

        if (!root.clipboardMode || resultsListModel.count === 0 || overlap === 0) {
            root.suppressHighlightAnimation = true
            resultsListModel.clear()
            for (let i = 0; i < desired.length; ++i)
                resultsListModel.append({ rowKey: desired[i] })
            Qt.callLater(function() {
                root.suppressHighlightAnimation = false
            })
        } else {
            const seenKeys = Object.create(null)
            for (let i = resultsListModel.count - 1; i >= 0; --i) {
                const key = String(resultsListModel.get(i).rowKey ?? "")
                if (!desiredSet[key] || seenKeys[key]) {
                    resultsListModel.remove(i)
                } else {
                    seenKeys[key] = true
                }
            }
            for (let i = 0; i < desired.length; ++i) {
                if (i < resultsListModel.count
                        && String(resultsListModel.get(i).rowKey ?? "") === desired[i])
                    continue
                let found = -1
                for (let j = i + 1; j < resultsListModel.count; ++j) {
                    if (String(resultsListModel.get(j).rowKey ?? "") === desired[i]) {
                        found = j
                        break
                    }
                }
                if (found >= 0)
                    resultsListModel.move(found, i, 1)
                else
                    resultsListModel.insert(i, { rowKey: desired[i] })
            }
            while (resultsListModel.count > desired.length)
                resultsListModel.remove(resultsListModel.count - 1)
        }

        root.restoreSelectionAfterResultsChange()
    }

    function restoreSelectionAfterResultsChange() {
        if (root.emojiMode)
            return
        if (root.results.length === 0) {
            root.selectedResultKey = ""
            resultList.currentIndex = -1
            return
        }

        const previousKey = root.selectedResultKey
        const matchingIndex = previousKey.length > 0
            ? root.results.findIndex(item => String(item.id ?? "") === previousKey)
            : -1
        if (matchingIndex >= 0) {
            if (resultList.currentIndex !== matchingIndex)
                resultList.currentIndex = matchingIndex
            return
        }

        const safeIndex = Math.min(Math.max(0, resultList.currentIndex), root.results.length - 1)
        resultList.currentIndex = safeIndex
        root.selectedResultKey = String(root.results[safeIndex]?.id ?? "")
    }

    function closeLauncher() {
        if (root.systemInfoOpen || !root.visible || root.closingAnimation)
            return
        root.closingAnimation = true
        closeAnimationTimer.start()
        root.appBrowserMode = false
        root.appBrowserCategory = "all"
        root.categoryMenuOpen = false
        root.modeMenuOpen = false
        root.actionPanelOpen = false
        root.actionIndex = 0
        searchInput.text = ""
        root.resetSelection()
    }

    function openLauncher() {
        closeAnimationTimer.stop()
        root.closingAnimation = false
        root.openRequestedAt = Date.now()
        root.visible = true
        root.appBrowserMode = false
        root.appBrowserCategory = "all"
        root.categoryMenuOpen = false
        root.modeMenuOpen = false
        root.actionPanelOpen = false
        root.actionIndex = 0
        searchInput.text = ""
        root.resetSelection()
        modes.refreshWindows()
        Qt.callLater(function() {
            searchInput.forceActiveFocus()
        })
    }

    function toggleLauncher() {
        if (root.visible)
            closeLauncher()
        else
            openLauncher()
    }

    function hasAppIcon(entry) {
        try {
            return AppIconResolver.resolve(
                       entry?.icon,
                       Quickshell.iconPath(String(entry?.icon ?? ""), true)).length > 0
        } catch (error) {
            return true
        }
    }

    function appBrowserResults() {
        const query = String(root.query ?? "").trim()
        const values = []
        for (const entry of root.appBrowserApplications) {
            if (!AppCategoryLogic.matchesCategory(entry, root.appBrowserCategory))
                continue

            const score = query.length > 0 ? search.scoreEntry(entry, query, root.appUsage) : 0
            if (query.length > 0 && score <= 0)
                continue

            const category = AppCategoryLogic.categories.find(
                item => item.id === AppCategoryLogic.bucketOf(entry))
            values.push({
                kind: "app",
                title: String(entry.name ?? ""),
                subtitle: String(entry.genericName ?? entry.comment ?? "").trim(),
                icon: entry.icon,
                entry: entry,
                score: score,
                section: "Aplicativo",
                category: category?.label ?? "Outros"
            })
        }

        values.sort((left, right) => {
            if (query.length > 0 && right.score !== left.score)
                return right.score - left.score
            return left.title.localeCompare(right.title)
        })
        return values
    }

    function openAppsBrowser() {
        root.openRequestedAt = Date.now()
        if (!root.appBrowserMode)
            root.appBrowserCategory = "all"
        root.appBrowserMode = true
        root.categoryMenuOpen = true
        root.modeMenuOpen = false
        root.actionPanelOpen = false
        root.visible = true
        root.resetSelection()
        Qt.callLater(function() { searchInput.forceActiveFocus() })
    }

    function returnToUniversalSearch() {
        const selected = root.selectedResult
        const selectedAppKey = String(
            selected?.entry?.id ?? selected?.entry?.name ?? selected?.title ?? ""
        )
        root.appBrowserMode = false
        root.appBrowserCategory = "all"
        root.categoryMenuOpen = false
        root.modeMenuOpen = false
        Qt.callLater(function() {
            const matchingIndex = root.results.findIndex(item => String(
                item.entry?.id ?? item.entry?.name ?? item.title ?? ""
            ) === selectedAppKey)
            if (matchingIndex >= 0)
                root.selectResultAt(matchingIndex)
        })
    }

    // Scroll the selection into view on the next tick, after delegates
    // applied their (possibly expanded) heights. Direct calls race layout
    // and leave tall rows half-hidden.
    function settleSelection() {
        Qt.callLater(function() {
            resultList.positionViewAtIndex(resultList.currentIndex, ListView.Contain)
        })
    }

    function openWithPrefix(prefix) {
        root.openRequestedAt = Date.now()
        root.appBrowserMode = false
        root.appBrowserCategory = "all"
        root.categoryMenuOpen = false
        root.modeMenuOpen = false
        root.actionPanelOpen = false
        const text = prefix.endsWith(" ") ? prefix : (prefix + " ")
        searchInput.text = text
        root.resetSelection()
        // Set the mode before mapping the window so the first frame never
        // computes and lays out universal-search results that will be discarded.
        root.visible = true

        if (prefix.trim() === ";")
            modes.searchEmoji(prefix.endsWith(" ") ? prefix : (prefix + " "))
        else if (prefix.trim() === "!" || prefix.trim() === "~")
            modes.refreshWindows()
        else if (prefix.trim() === "#") {
            if (!clipboard.snapshotRunning)
                clipboard.refresh()
        }

        Qt.callLater(function() {
            searchInput.forceActiveFocus()
            searchInput.cursorPosition = searchInput.text.length
        })
    }

    function isLauncherShortcutOverride(event, fromSearchInput) {
        const ctrl = Boolean(event.modifiers & Qt.ControlModifier)
        const shift = Boolean(event.modifiers & Qt.ShiftModifier)
        if (ctrl && (event.key === Qt.Key_K
                     || event.key === Qt.Key_Slash
                     || event.key === Qt.Key_Return
                     || event.key === Qt.Key_Enter))
            return true
        if (root.themeMode) {
            const hasFilterText = String(searchInput.text ?? "").replace(/^:\w*\s*/, "").trim().length > 0
            if (event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab || event.key === Qt.Key_F6
                    || event.key === Qt.Key_Up || event.key === Qt.Key_Down
                    || event.key === Qt.Key_PageUp || event.key === Qt.Key_PageDown)
                return true
            if ((event.key === Qt.Key_Left || event.key === Qt.Key_Right)
                    && (!hasFilterText
                        || (searchInput.cursorPosition === searchInput.text.length
                            && searchInput.selectedText.length === 0)))
                return true
        }
        if (event.key === Qt.Key_Escape)
            return true
        if (root.clipboardMode && shift && (event.key === Qt.Key_Delete || event.key === Qt.Key_Back))
            return true
        if (root.clipboardMode && event.key === Qt.Key_Delete
                && (!fromSearchInput
                    || (searchInput.cursorPosition >= searchInput.text.length
                        && searchInput.selectedText.length === 0)))
            return true
        return false
    }

    function handleLauncherKey(event, fromSearchInput) {
        const hasMainModifier = Boolean(
            event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier | Qt.MetaModifier)
        )
        if (event.key === Qt.Key_Slash
                && (event.modifiers & Qt.ControlModifier)) {
            root.modeMenuOpen = !root.modeMenuOpen
            if (root.modeMenuOpen) {
                root.modeMenuIndex = 0
                root.categoryMenuOpen = false
                root.actionPanelOpen = false
            }
            event.accepted = true
        } else if (root.modeMenuOpen
                   && (event.key === Qt.Key_Up || event.key === Qt.Key_Down)) {
            const direction = event.key === Qt.Key_Down ? 1 : -1
            const count = root.modeOptions.length
            root.modeMenuIndex = (root.modeMenuIndex + direction + count) % count
            event.accepted = true
        } else if (root.modeMenuOpen
                   && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
            const selectedMode = root.modeOptions[root.modeMenuIndex]
            if (selectedMode)
                root.openWithPrefix(selectedMode.prefix)
            event.accepted = true
        } else if (root.modeMenuOpen && event.key === Qt.Key_Escape) {
            root.modeMenuOpen = false
            event.accepted = true
        } else if (root.categoryMenuOpen
                && event.key === Qt.Key_K
                && (event.modifiers & Qt.ControlModifier)
                && root.resultHasActionPanel) {
            root.categoryMenuOpen = false
            root.modeMenuOpen = false
            root.actionPanelOpen = true
            root.actionIndex = 0
            root.panelBaseQuery = searchInput.text
            event.accepted = true
        } else if (root.categoryMenuOpen
                && (event.key === Qt.Key_Up || event.key === Qt.Key_Down)) {
            categorySidebar.moveSelection(event.key === Qt.Key_Down ? 1 : -1)
            event.accepted = true
        } else if (root.categoryMenuOpen
                   && (event.key === Qt.Key_Right
                       || event.key === Qt.Key_Return
                       || event.key === Qt.Key_Enter)) {
            root.categoryMenuOpen = false
            event.accepted = true
        } else if (root.categoryMenuOpen && event.key === Qt.Key_Escape) {
            root.categoryMenuOpen = false
            event.accepted = true
        } else if (event.key === Qt.Key_Left
                   && !hasMainModifier
                   && !root.actionPanelOpen && !root.categoryMenuOpen
                   && !root.commandMode && !root.calcMode && !root.fileMode
                   && !root.clipboardMode && !root.actionMode && !root.emojiMode
                   && !root.killMode && !root.windowMode && !root.studioMode
                   && (!fromSearchInput
                       || (searchInput.cursorPosition === 0
                           && searchInput.selectedText.length === 0))) {
            root.openAppsBrowser()
            event.accepted = true
        } else if ((event.key === Qt.Key_F6 || event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) && root.themeMode) {
            themePane.toggleKbZone(event.key === Qt.Key_Backtab || !!(event.modifiers & Qt.ShiftModifier))
            event.accepted = true
        } else if ((event.key === Qt.Key_F6 || event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) && root.displayEnergyMode) {
            displayEnergyPane.cycleSection()
            event.accepted = true
        } else if ((event.key === Qt.Key_F6 || event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) && root.containersMode) {
            containersPane.cycleView()
            event.accepted = true
        } else if ((event.key === Qt.Key_F6 || event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) && root.connectivityMode) {
            connectivityPane.cycleSection()
            event.accepted = true
        } else if (event.key === Qt.Key_K
                   && (event.modifiers & Qt.ControlModifier)
                   && root.resultHasActionPanel
                   && !root.studioMode) {
            root.modeMenuOpen = false
            root.actionPanelOpen = !root.actionPanelOpen
            root.actionIndex = 0
            if (root.actionPanelOpen)
                root.panelBaseQuery = searchInput.text
            event.accepted = true
        } else if (event.key === Qt.Key_Right
                   && !hasMainModifier
                   && !root.actionPanelOpen
                   && root.resultHasActionPanel
                   && !root.studioMode && !root.emojiMode
                   && (!fromSearchInput
                       || (searchInput.cursorPosition === searchInput.text.length
                           && searchInput.selectedText.length === 0))) {
            root.modeMenuOpen = false
            root.actionPanelOpen = true
            root.actionIndex = 0
            root.panelBaseQuery = searchInput.text
            event.accepted = true
        } else if (root.actionPanelOpen
                   && event.key === Qt.Key_Left
                   && !hasMainModifier) {
            root.actionPanelOpen = false
            event.accepted = true
        } else if (root.actionPanelOpen && event.key === Qt.Key_Escape) {
            root.actionPanelOpen = false
            event.accepted = true
        } else if (event.key === Qt.Key_Escape && root.appBrowserMode) {
            root.returnToUniversalSearch()
            event.accepted = true
        } else if (root.actionPanelOpen
                   && (event.key === Qt.Key_Down || event.key === Qt.Key_Up)) {
            const direction = event.key === Qt.Key_Down ? 1 : -1
            root.actionIndex = actionPanel.panelMove(direction)
            event.accepted = true
        } else if (root.actionPanelOpen
                   && (event.modifiers & Qt.ControlModifier)
                   && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
            if (actionExecutor.runSecondary(root.selectedResult)) {
                root.actionPanelOpen = false
                event.accepted = true
            }
        } else if (root.actionPanelOpen
                   && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
            const spec = actionPanel.actionAt(root.actionIndex)
            if (spec && actionExecutor.runActionById(spec.id, root.selectedResult, root.selectedIndex)) {
                root.actionPanelOpen = false
                event.accepted = true
            }
        } else if (root.emojiMode
                   && (event.key === Qt.Key_Left || event.key === Qt.Key_Right
                       || event.key === Qt.Key_Up || event.key === Qt.Key_Down)) {
            if (root.results.length > 0) {
                const len = root.results.length
                const cur = Math.min(Math.max(0, root.emojiIndex), len - 1)
                const column = cur % root.emojiColumns
                let next = cur

                if (event.key === Qt.Key_Left && column > 0)
                    next = cur - 1
                else if (event.key === Qt.Key_Right
                         && column < root.emojiColumns - 1 && cur + 1 < len)
                    next = cur + 1
                else if (event.key === Qt.Key_Up && cur >= root.emojiColumns)
                    next = cur - root.emojiColumns
                else if (event.key === Qt.Key_Down && cur + root.emojiColumns < len)
                    next = cur + root.emojiColumns

                root.emojiIndex = next
            }
            event.accepted = true
        } else if (root.themeMode && (event.key === Qt.Key_Right || event.key === Qt.Key_Left)) {
            if (themePane.kbZone === "studioTab")
                themePane.switchStudioSection("", event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "galleryTab")
                themePane.toggleGalleryTab()
            else if (themePane.kbZone === "onlineFilter")
                themePane.onlineFilterMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "barStyle")
                themePane.barStyleMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "glass")
                themePane.glassMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "typography")
                themePane.typographyScaleMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "language")
                themePane.languageMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "colors")
                themePane.colorMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "variant")
                themePane.variantMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "actions")
                themePane.colorActionMove(event.key === Qt.Key_Right ? 1 : -1)
            else if (themePane.kbZone === "barLayout")
                themePane.barLayoutMove(event.key === Qt.Key_Right ? 1 : -1, Boolean(event.modifiers & Qt.ShiftModifier))
            else if (themePane.kbZone === "wsSlots")
                themePane.wsSlotMove(event.key === Qt.Key_Right ? 1 : -1, Boolean(event.modifiers & Qt.ShiftModifier))
            else if (themePane.kbZone === "wsIcons")
                themePane.wsIconMove(event.key === Qt.Key_Right ? 1 : -1, 0)
            else if (themePane.kbZone === "catalog")
                themePane.catMove(event.key === Qt.Key_Right ? 1 : -1, 0)
            else
                themePane.wpMoveGrid(event.key === Qt.Key_Right ? 1 : -1, 0)
            event.accepted = true
        } else if (event.key === Qt.Key_Down) {
            if (root.themeMode) {
                if (themePane.kbZone === "studioTab")
                    themePane.enterStudioTab()
                else if (themePane.kbZone === "galleryTab" || themePane.kbZone === "onlineFilter" || themePane.kbZone === "onlineSearch")
                    themePane.kbZone = "gallery"
                else if (themePane.kbZone === "barStyle")
                    themePane.barStyleMove(1)
                else if (themePane.kbZone === "glass")
                    themePane.glassMove(1)
                else if (themePane.kbZone === "typography")
                    themePane.typographyScaleMove(1)
                else if (themePane.kbZone === "language")
                    themePane.languageMove(1)
                else if (themePane.kbZone === "colors")
                    themePane.colorMove(1)
                else if (themePane.kbZone === "variant")
                    themePane.variantMove(1)
                else if (themePane.kbZone === "actions")
                    themePane.colorActionMove(1)
                else if (themePane.kbZone === "barLayout")
                    themePane.barLayoutMove(1, Boolean(event.modifiers & Qt.ShiftModifier))
                else if (themePane.kbZone === "wsSlots")
                    themePane.wsSlotMove(1, Boolean(event.modifiers & Qt.ShiftModifier))
                else if (themePane.kbZone === "wsIcons")
                    themePane.wsIconMove(0, 1)
                else if (themePane.kbZone === "catalog")
                    themePane.catMove(0, 1)
                else
                    themePane.wpMoveGrid(0, 1)
            } else if (root.containersMode) {
                containersPane.moveSelection(1)
            } else if (root.connectivityMode) {
                connectivityPane.moveSelection(1)
            } else if (root.results.length > 0) {
                const current = root.selectedIndex >= 0
                    ? root.selectedIndex : resultList.currentIndex
                root.selectResultAt(
                    (current + 1) % root.results.length)
                root.settleSelection()
            }
            event.accepted = true
        } else if (event.key === Qt.Key_Up) {
            if (root.themeMode) {
                if (themePane.kbZone === "studioTab")
                    themePane.switchStudioSection("", -1)
                else if (themePane.kbZone === "galleryTab")
                    themePane.toggleGalleryTab()
                else if (themePane.kbZone === "onlineFilter")
                    themePane.onlineFilterMove(-1)
                else if (themePane.kbZone === "barStyle")
                    themePane.barStyleMove(-1)
                else if (themePane.kbZone === "glass")
                    themePane.glassMove(-1)
                else if (themePane.kbZone === "typography")
                    themePane.typographyScaleMove(-1)
                else if (themePane.kbZone === "language")
                    themePane.languageMove(-1)
                else if (themePane.kbZone === "colors")
                    themePane.colorMove(-1)
                else if (themePane.kbZone === "variant")
                    themePane.variantMove(-1)
                else if (themePane.kbZone === "actions")
                    themePane.colorActionMove(-1)
                else if (themePane.kbZone === "barLayout")
                    themePane.barLayoutMove(-1, Boolean(event.modifiers & Qt.ShiftModifier))
                else if (themePane.kbZone === "wsSlots")
                    themePane.wsSlotMove(-1, Boolean(event.modifiers & Qt.ShiftModifier))
                else if (themePane.kbZone === "wsIcons")
                    themePane.wsIconMove(0, -1)
                else if (themePane.kbZone === "catalog")
                    themePane.catMove(0, -1)
                else
                    themePane.wpMoveGrid(0, -1)
            } else if (root.containersMode) {
                containersPane.moveSelection(-1)
            } else if (root.connectivityMode) {
                connectivityPane.moveSelection(-1)
            } else if (root.results.length > 0) {
                const current = root.selectedIndex >= 0
                    ? root.selectedIndex : resultList.currentIndex
                root.selectResultAt(
                    (current - 1 + root.results.length)
                    % root.results.length)
                root.settleSelection()
            }
            event.accepted = true
        } else if (event.key === Qt.Key_PageDown) {
            if (root.themeMode) {
                themePane.onlinePageMove(1)
            } else if (root.results.length > 0) {
                const current = root.selectedIndex >= 0
                    ? root.selectedIndex : resultList.currentIndex
                root.selectResultAt(
                    Math.min(root.results.length - 1, current + 6))
                root.settleSelection()
            }
            event.accepted = true
        } else if (event.key === Qt.Key_PageUp) {
            if (root.themeMode) {
                themePane.onlinePageMove(-1)
            } else if (root.results.length > 0) {
                const current = root.selectedIndex >= 0
                    ? root.selectedIndex : resultList.currentIndex
                root.selectResultAt(
                    Math.max(0, current - 6))
                root.settleSelection()
            }
            event.accepted = true
        } else if ((event.key === Qt.Key_Delete || event.key === Qt.Key_Back)
                   && (event.modifiers & Qt.ShiftModifier)) {
            if (root.clipboardMode) {
                root.deleteCurrentClipboardItem()
                event.accepted = true
            }
        } else if (event.key === Qt.Key_Delete
                   && root.clipboardMode
                   && (!fromSearchInput
                       || (searchInput.cursorPosition >= searchInput.text.length
                           && searchInput.selectedText.length === 0))) {
            root.deleteCurrentClipboardItem()
            event.accepted = true
        } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                   && (event.modifiers & Qt.ControlModifier)) {
            if (root.themeMode && themePane.saveOnlineSelected()) {
                event.accepted = true
            } else if (actionExecutor.runSecondary(root.selectedResult)) {
                event.accepted = true
            }
        } else if (event.key === Qt.Key_Return
                   || event.key === Qt.Key_Enter) {
            if (root.emojiMode && root.results.length > 0) {
                root.emojiIndex = Math.min(Math.max(0, root.emojiIndex), root.results.length - 1)
                root.activate(root.emojiIndex)
                event.accepted = true
            } else if (root.themeMode) {
                let done = true
                if (["studioTab", "galleryTab", "onlineFilter", "barStyle", "colors", "variant", "actions", "glass", "typography", "barLayout", "wsSlots", "wsIcons"].includes(themePane.kbZone))
                    themePane.activatePaletteControl()
                else if (themePane.kbZone === "catalog")
                    done = themePane.catActivateSelected()
                else
                    done = themePane.wpActivateSelected()
                if (!done)
                    root.activate(root.selectedIndex)
                event.accepted = true
            } else if (root.displayEnergyMode) {
                displayEnergyPane.cycleSection()
                event.accepted = true
            } else if (root.containersMode) {
                containersPane.activatePrimary()
                event.accepted = true
            } else if (root.connectivityMode) {
                connectivityPane.activatePrimary()
                event.accepted = true
            } else {
                root.activate(root.selectedIndex)
                event.accepted = true
            }
        } else if (
            event.key === Qt.Key_C
            && (event.modifiers & Qt.ControlModifier)
            && root.calcMode
        ) {
            const value = searchInput.selectedText.length > 0
                          ? searchInput.selectedText
                          : searchInput.text.replace(/^=/, "").trim()

            if (value.length > 0)
                Quickshell.execDetached(["wl-copy", value])

            event.accepted = true
        } else if (fromSearchInput
                   && event.key === Qt.Key_Backspace
                   && ModeLogic.parentActionPrefix(searchInput.text, true) !== null) {
            searchInput.text = ModeLogic.parentActionPrefix(searchInput.text, true)
            searchInput.cursorPosition = searchInput.text.length
            event.accepted = true
        } else if (event.key === Qt.Key_Escape) {
            if (root.themeMode && themePane.colorMode)
                themePane.cancelColorPreview()
            else if (ModeLogic.parentActionPrefix(root.query, false) !== null) {
                searchInput.text = ModeLogic.parentActionPrefix(root.query, false)
                root.resetSelection()
                searchInput.forceActiveFocus()
                searchInput.cursorPosition = searchInput.text.length
            } else
                root.closeLauncher()
            event.accepted = true
        }
    }

    function activate(index) {
        if (index < 0 || index >= results.length)
            return
        actionExecutor.activate(results[index])
    }

    Process {
        id: usageLoadProc
        command: [
            Quickshell.shellDir + "/scripts/session-daemon.sh",
            "launcher",
            "usage"
        ]

        stdout: StdioCollector {
            onStreamFinished: {
                const response = CommandResult.decode(this.text)
                root.appUsage = response.ok ? (response.data.usage ?? ({})) : ({})
            }
        }
    }

    Process {
        id: usageBumpProc
        stdout: StdioCollector {
            onStreamFinished: {
                const response = CommandResult.decode(this.text)
                if (response.ok)
                    root.appUsage = response.data.usage ?? root.appUsage
            }
        }
    }


    Component.onCompleted: {
        if (!usageLoadProc.running)
            usageLoadProc.running = true
        root.syncResultsModel()
    }

    onVisibleChanged: {
        if (visible) {
            root.resetSelection()

            if (root.openRequestedAt > 0) {
                console.log("Spotlight open latency: "
                    + Math.max(0, Math.round(Date.now() - root.openRequestedAt)) + "ms")
                root.openRequestedAt = 0
            }
            Qt.callLater(function() {
                searchInput.forceActiveFocus()
            })
            focusRetry.attempts = 0
            focusRetry.start()
        } else {
            focusRetry.stop()
            root.closingAnimation = false
        }
    }

    onResultsChanged: root.syncResultsModel()

    Timer {
        id: closeAnimationTimer
        interval: palette.qmlAnimationsEnabled ? palette.motionPopupExit : 0
        onTriggered: root.visible = false
    }

    onSelectedResultChanged: {
        root.actionIndex = 0
    }

    // Compositors without GlobalShortcut activation (e.g. labwc, driven via
    // `quickshell ipc call spotlight …`) may map the layer surface before
    // transferring keyboard focus, so a single Qt.callLater request can land
    // while the window is still inactive. Retry briefly until the input
    // actually holds active focus, then stop. No-op on Hyprland, where the
    // first request already succeeds.
    Timer {
        id: focusRetry
        interval: 60
        repeat: true
        property int attempts: 0
        onTriggered: {
            if (!root.visible || searchInput.activeFocus) {
                attempts = 0
                stop()
                return
            }
            if (++attempts > 8) {
                attempts = 0
                stop()
                return
            }
            searchInput.forceActiveFocus()
        }
    }

    // qmllint disable unresolved-type
    GlobalShortcut {
        // qmllint enable unresolved-type
        appid: "quickshell"
        name: "spotlight"
        description: "Toggle Quickshell Spotlight launcher"
        onPressed: root.toggleLauncher()
    }

    // qmllint disable unresolved-type
    GlobalShortcut {
        // qmllint enable unresolved-type
        appid: "quickshell"
        name: "spotlight-emoji"
        description: "Open Spotlight emoji picker"
        onPressed: root.openWithPrefix(";")
    }

    // qmllint disable unresolved-type
    GlobalShortcut {
        // qmllint enable unresolved-type
        appid: "quickshell"
        name: "spotlight-kill"
        description: "Open Spotlight window killer"
        onPressed: root.openWithPrefix("!")
    }

    // qmllint disable unresolved-type
    GlobalShortcut {
        // qmllint enable unresolved-type
        appid: "quickshell"
        name: "spotlight-actions"
        description: "Open Spotlight actions"
        onPressed: root.openWithPrefix(":")
    }

    // qmllint disable unresolved-type
    GlobalShortcut {
        // qmllint enable unresolved-type
        appid: "quickshell"
        name: "spotlight-clipboard"
        description: "Open Spotlight clipboard history"
        onPressed: root.openWithPrefix("#")
    }

    // qmllint disable unresolved-type
    GlobalShortcut {
        // qmllint enable unresolved-type
        appid: "quickshell"
        name: "spotlight-windows"
        description: "Open Spotlight window switcher"
        onPressed: root.openWithPrefix("~")
    }

    Rectangle {
        anchors.fill: parent
        color: "transparent"

        MouseArea {
            anchors.fill: parent
            onClicked: {
                if (!root.systemInfoOpen)
                    root.closeLauncher()
            }
        }
    }

    Item {
        id: systemInfoAnchor
        width: 1
        height: 1
        anchors.centerIn: parent
    }

    CommandJson {
        id: systemInfoCommand
        interval: 0
        autoStart: false
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/system-info.py"]
    }

    SystemInfoPopup {
        id: systemInfoPopup
        theme: palette
        target: systemInfoAnchor
        commandResult: systemInfoCommand.result
        opened: root.systemInfoOpen && root.visible
        onCloseRequested: {
            root.systemInfoOpen = false
            Qt.callLater(function() { searchInput.forceActiveFocus() })
        }
    }

    Item {
        id: centerAnchor
        width: root.studioMode ? Math.min(1180, parent.width - 48)
               : root.emojiMode && root.actionPanelOpen && root.resultHasActionPanel ? 1000
               : (root.clipboardMode || (root.actionPanelOpen && root.resultHasActionPanel)) ? 820
               : (root.emojiMode ? 600 : 560)
        height: card.height

        Behavior on width {
            enabled: palette.qmlAnimationsEnabled
            NumberAnimation { duration: palette.motionFast; easing.type: palette.motionEasing }
        }

        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        anchors.topMargin: root.studioMode
                           ? Math.max(52, Math.round(parent.height * 0.055))
                           : Math.max(82, Math.round(parent.height * 0.13))

        Rectangle {
            id: glow
            anchors.fill: card
            anchors.margins: -5
            radius: palette.radiusPopup
            color: palette.withAlpha(palette.primary, 0.038)
            border.width: 1
            border.color: palette.withAlpha(palette.primary, 0.055)
            opacity: root.visible && !root.closingAnimation ? 1 : 0
            scale: root.visible && !root.closingAnimation ? 1 : palette.motionPopupScale
            Behavior on opacity { enabled: palette.qmlAnimationsEnabled; NumberAnimation { duration: palette.motionPopupExit; easing.type: Easing.InOutSine } }
            Behavior on scale { enabled: palette.qmlAnimationsEnabled; NumberAnimation { duration: palette.motionPopupExit; easing.type: palette.motionEasing } }
        }

        Rectangle {
            id: card
            width: parent.width
            height: root.emojiMode && root.actionPanelOpen
                    ? Math.max(480, 117 + Math.max(1, Math.ceil(Math.min(root.results.length, 40) / root.emojiColumns)) * 70)
                    : root.emojiMode
                    ? (117 + Math.max(1, Math.ceil(Math.min(root.results.length, 40) / root.emojiColumns)) * 70)
                    : root.themeMode ? Math.min(Math.max(460, themePane.preferredHeight + 104), root.height - centerAnchor.anchors.topMargin - 32)
                    : root.displayEnergyMode ? Math.min(Math.max(320, displayEnergyPane.preferredHeight + 114), root.height - centerAnchor.anchors.topMargin - 32)
                    : root.containersMode ? Math.min(Math.max(540, containersPane.preferredHeight + 104), root.height - centerAnchor.anchors.topMargin - 32)
                    : root.connectivityMode ? Math.min(Math.max(500, connectivityPane.preferredHeight + 104), root.height - centerAnchor.anchors.topMargin - 32)
                    : root.clipboardMode ? 500
                    : root.appBrowserMode ? root.appBrowserHeight
                    : (root.actionPanelOpen && root.resultHasActionPanel) ? 480
                    : (94 + root.listDesiredHeight)

            Behavior on height {
                // Super+A opens a fixed actions mode. Avoid making the
                // launcher feel delayed while its first results are laid out.
                enabled: palette.qmlAnimationsEnabled && !root.actionMode
                NumberAnimation { duration: palette.motionFast; easing.type: palette.motionEasing }
            }

            radius: palette.radiusPopup
            color: root.launcherBackground
            border.width: 1
            border.color: palette.borderPopup
            clip: true
            opacity: root.visible && !root.closingAnimation ? 1 : 0
            scale: root.visible && !root.closingAnimation ? 1 : palette.motionPopupScale
            transformOrigin: Item.Center

            Behavior on opacity { enabled: palette.qmlAnimationsEnabled; NumberAnimation { duration: root.closingAnimation ? palette.motionPopupExit : palette.motionPopup; easing.type: palette.motionTransientFadeEasing } }
            Behavior on scale { enabled: palette.qmlAnimationsEnabled; NumberAnimation { duration: root.closingAnimation ? palette.motionPopupExit : palette.motionPopup; easing.type: palette.motionEasing } }

            Keys.onShortcutOverride: function(event) {
                if (root.isLauncherShortcutOverride(event, false))
                    event.accepted = true
            }

            Keys.onTabPressed: function(event) {
                if (root.themeMode) {
                    themePane.toggleKbZone(false)
                    event.accepted = true
                } else if (root.displayEnergyMode) {
                    displayEnergyPane.cycleSection()
                    event.accepted = true
                } else if (root.containersMode) {
                    containersPane.cycleView()
                    event.accepted = true
                }
            }

            Keys.onBacktabPressed: function(event) {
                if (root.themeMode) {
                    themePane.toggleKbZone(true)
                    event.accepted = true
                } else if (root.displayEnergyMode) {
                    displayEnergyPane.cycleSection()
                    event.accepted = true
                } else if (root.containersMode) {
                    containersPane.cycleView()
                    event.accepted = true
                }
            }

            Keys.onPressed: function(event) {
                root.handleLauncherKey(event, false)
            }

            MouseArea {
                anchors.fill: parent
                onClicked: function(mouse) {
                    mouse.accepted = true
                    searchInput.forceActiveFocus()
                }
            }

            Column {
                anchors.fill: parent
                spacing: 0

                Item {
                    width: parent.width
                    height: 58

                    Row {
                        anchors.fill: parent
                        anchors.leftMargin: palette.spacingTokens.hero
                        anchors.rightMargin: palette.spacingTokens.xxxl
                        spacing: palette.spacingTokens.xxlPlus

                        Item {
                            width: 24
                            height: 24
                            anchors.verticalCenter: parent.verticalCenter

                            readonly property string headerTablerIcon: {
                                if (root.appBrowserMode) return "layout-grid"
                                if (root.themeMode) return "palette"
                                if (root.displayEnergyMode) return "bolt"
                                if (root.containersMode) return "package"
                                if (root.connectivityMode) return "bluetooth"
                                if (root.commandMode) return "bar-terminal"
                                if (root.calcMode) return "calculator"
                                if (root.fileMode) return "bar-file"
                                if (root.clipboardMode) return "clipboard"
                                if (root.emojiMode) return "mood-smile"
                                if (root.killMode) return "close"
                                if (root.windowMode) return "device-desktop"
                                if (root.actionMode) return "bar-settings"
                                return "search"
                            }

                            TablerIcon {
                                id: headerTablerIconItem
                                width: 20
                                height: 20
                                anchors.centerIn: parent
                                iconName: parent.headerTablerIcon
                                iconColor: root.killMode ? palette.error : root.launcherPrimary
                            }
                        }

                        SearchField {
                            id: searchInput
                            theme: palette
                            placeholderText: root.appBrowserMode ? I18n.t("spotlight.search_apps") : I18n.t("common.search")
                            placeholderColor: root.launcherMuted

                            width: Math.max(
                                100,
                                parent.width - 24 - modePill.width - powerQuickBtn.width
                                    - (clipboardCapturePill.visible ? clipboardCapturePill.width + parent.spacing : 0)
                                    - 3 * parent.spacing
                            )
                            height: parent.height
                            verticalAlignment: TextInput.AlignVCenter

                            color: root.launcherForeground
                            selectionColor: palette.withAlpha(palette.primary, 0.38)
                            selectedTextColor: palette.surfaceForeground

                            font.family: palette.fontFamily
                            font.pixelSize: palette.spotlightQueryFontSize
                            font.weight: Font.Medium

                            clip: true

                            onTextChanged: {
                                root.resetSelection()
                                if (root.modeMenuOpen)
                                    root.modeMenuOpen = false

                                if (root.appBrowserMode && /^[@#;!~=>:]/.test(root.query.trim())) {
                                    root.appBrowserMode = false
                                    root.appBrowserCategory = "all"
                                    root.categoryMenuOpen = false
                                    root.actionPanelOpen = false
                                }

                                if (root.fileMode)
                                    modes.searchFiles(root.query)

                                if (root.clipboardMode) {
                                    if (!clipboard.loaded
                                            && !clipboard.snapshotRunning)
                                        clipboard.refresh()
                                    else
                                        clipboard.scheduleThumbnails()
                                }

                                if (root.emojiMode)
                                    modes.searchEmoji(root.query)

                                if (root.killMode || root.windowMode)
                                    modes.refreshWindows()

                                if (root.actionPanelOpen)
                                    root.actionIndex = 0
                            }

                            Keys.onShortcutOverride: function(event) {
                                if (root.isLauncherShortcutOverride(event, true))
                                    event.accepted = true
                            }

                            Keys.onTabPressed: function(event) {
                                if (root.themeMode) {
                                    themePane.toggleKbZone(false)
                                    event.accepted = true
                                } else if (root.displayEnergyMode) {
                                    displayEnergyPane.cycleSection()
                                    event.accepted = true
                                } else if (root.containersMode) {
                                    containersPane.cycleView()
                                    event.accepted = true
                                } else if (root.connectivityMode) {
                                    connectivityPane.cycleSection()
                                    event.accepted = true
                                }
                            }

                            Keys.onBacktabPressed: function(event) {
                                if (root.themeMode) {
                                    themePane.toggleKbZone(true)
                                    event.accepted = true
                                } else if (root.displayEnergyMode) {
                                    displayEnergyPane.cycleSection()
                                    event.accepted = true
                                } else if (root.containersMode) {
                                    containersPane.cycleView()
                                    event.accepted = true
                                } else if (root.connectivityMode) {
                                    connectivityPane.cycleSection()
                                    event.accepted = true
                                }
                            }

                            Keys.onPressed: function(event) {
                                root.handleLauncherKey(event, true)
                            }
                        }

    Rectangle {
                            id: modePill
                            anchors.verticalCenter: parent.verticalCenter
                            // Keep the mode label and gear aligned across modes.
                            // Without a minimum width, short labels like "Apps"
                            // pull the gear left compared with "Configurações".
                            width: Math.max(modeText.implicitWidth + 10, 72)
                            height: 20
                            radius: palette.radiusSm

                            readonly property bool activeCategory: root.appBrowserMode
                                && root.appBrowserCategory !== "all"
                            color: activeCategory
                                   ? palette.primaryContainer
                                   : (modeHover.hovered ? palette.glassHoverSurface : "transparent")
                            border.width: activeCategory ? 1 : 0
                            border.color: palette.outlineVariant

                            HoverHandler {
                                id: modeHover
                                cursorShape: modePill.activeCategory ? Qt.PointingHandCursor : Qt.ArrowCursor
                            }

                            TapHandler {
                                enabled: modePill.activeCategory
                                onTapped: {
                                    root.appBrowserCategory = "all"
                                    root.resetSelection()
                                }
                            }

                            Text {
                                id: modeText
                                anchors.centerIn: parent
                                text: {
                                    if (root.appBrowserMode)
                                        return modePill.activeCategory
                                            ? root.appBrowserCategoryLabel + " ×"
                                            : I18n.t("spotlight.mode.apps")
                                    if (root.commandMode) return I18n.t("spotlight.mode.command")
                                    if (root.calcMode) return I18n.t("spotlight.mode.calc_short")
                                    if (root.fileMode) return I18n.t("spotlight.mode.files")
                                    if (root.clipboardMode) return I18n.t("spotlight.mode.clipboard")
                                    if (root.actionMode) return queryRouter.getActionModeTitle(root.query)
                                    if (root.emojiMode) return I18n.t("spotlight.mode.emoji")
                                    if (root.killMode) return I18n.t("spotlight.mode.kill")
                                    if (root.windowMode) return I18n.t("spotlight.mode.windows")
                                    return root.query.trim().length > 0 ? I18n.t("spotlight.mode.all") : I18n.t("spotlight.mode.apps")
                                }
                                color: modePill.activeCategory
                                       ? palette.primaryContainerForeground
                                       : root.launcherMuted
                                font.family: palette.fontFamily
                                font.pixelSize: palette.spotlightLabelFontSize
                                font.weight: Font.DemiBold
                            }
                        }

                        Rectangle {
                            id: clipboardCapturePill
                            visible: root.clipboardMode && clipboard.capturePauseKnown
                            anchors.verticalCenter: parent.verticalCenter
                            height: 24
                            width: visible ? capturePillRow.implicitWidth + 16 : 0
                            radius: palette.radiusButton
                            readonly property bool hasError: clipboard.captureControlError.length > 0
                            readonly property color pillTextColor: hasError
                                ? palette.error
                                : (clipboard.capturePaused
                                   ? palette.yellow
                                   : (capturePillHover.hovered
                                      ? palette.primary
                                      : root.launcherSecondary))
                            color: hasError
                                   ? palette.errorContainer
                                   : (clipboard.capturePaused
                                      ? palette.withAlpha(palette.yellow, capturePillHover.hovered ? 0.24 : 0.16)
                                      : (capturePillHover.hovered
                                         ? palette.glassHoverSurface
                                         : palette.glassCardSurface))
                            border.width: 1
                            border.color: hasError
                                          ? palette.error
                                          : (clipboard.capturePaused
                                             ? palette.withAlpha(palette.yellow, 0.55)
                                             : palette.pillBorder)

                            HoverHandler {
                                id: capturePillHover
                                cursorShape: clipboard.captureControlRunning
                                             ? Qt.ArrowCursor : Qt.PointingHandCursor
                            }

                            TapHandler {
                                enabled: !clipboard.captureControlRunning
                                onTapped: {
                                    const desired = clipboard.captureControlError.length > 0
                                        ? clipboard.capturePaused : !clipboard.capturePaused
                                    clipboard.setCapturePaused(desired)
                                    searchInput.forceActiveFocus()
                                }
                            }

                            Row {
                                id: capturePillRow
                                anchors.centerIn: parent
                                spacing: palette.spacingTokens.xs

                                TablerIcon {
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 12
                                    height: 12
                                    visible: !clipboard.captureControlRunning && !clipboardCapturePill.hasError
                                    iconName: clipboard.capturePaused ? "bar-play" : "bar-pause"
                                    iconColor: clipboardCapturePill.pillTextColor
                                }

                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: clipboard.captureControlRunning
                                          ? I18n.t("spotlight.clipboard_capture_saving")
                                          : (clipboardCapturePill.hasError
                                             ? I18n.t("spotlight.clipboard_capture_error")
                                             : (clipboard.capturePaused ? I18n.t("spotlight.clipboard_capture_paused") : I18n.t("spotlight.clipboard_capture_pause")))
                                    color: clipboardCapturePill.pillTextColor
                                    font.family: palette.fontFamily
                                    font.pixelSize: palette.spotlightLabelFontSize
                                    font.weight: Font.DemiBold
                                }
                            }
                        }

                        Rectangle {
                            id: powerQuickBtn
                            anchors.verticalCenter: parent.verticalCenter
                            width: 24
                            height: 24
                            radius: palette.radiusButton

                            color: root.actionMode
                                   ? palette.glassActiveSurface
                                   : (powerHover.hovered
                                      ? palette.glassHoverSurface
                                      : palette.glassCardSurface)
                            border.width: 1
                            border.color: root.actionMode ? palette.outlineVariant : palette.pillBorder

                            HoverHandler {
                                id: powerHover
                                cursorShape: Qt.PointingHandCursor
                            }

                            TapHandler {
                                onTapped: {
                                    if (root.actionMode) {
                                        searchInput.text = ""
                                    } else {
                                        root.openWithPrefix(":")
                                    }
                                }
                            }

                            TablerIcon {
                                anchors.centerIn: parent
                                width: 15
                                height: 15
                                iconName: "bar-settings"
                                iconColor: root.actionMode ? palette.primaryContainerForeground : root.launcherPrimary
                            }
                        }
                    }
                }

                Rectangle {
                    width: parent.width - 28
                    height: 1
                    anchors.horizontalCenter: parent.horizontalCenter
                    color: palette.outlineVariant
                }

                Rectangle {
                    id: capturePausedBanner
                    visible: root.clipboardMode && clipboard.capturePauseKnown && clipboard.capturePaused
                    width: parent.width
                    height: visible ? 32 : 0
                    color: palette.withAlpha(palette.yellow, 0.10)

                    Row {
                        anchors.left: parent.left
                        anchors.right: resumeBannerBtn.left
                        anchors.leftMargin: palette.spacingTokens.hero
                        anchors.rightMargin: palette.spacingTokens.md
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: palette.spacingTokens.sm

                        TablerIcon {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 14
                            height: 14
                            iconName: "bar-pause"
                            iconColor: palette.yellow
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.max(0, parent.width - 22)
                            text: I18n.t("spotlight.capture_paused")
                            color: palette.surfaceForeground
                            font.family: palette.fontFamily
                            font.pixelSize: palette.spotlightBodyFontSize
                            font.weight: Font.Medium
                            elide: Text.ElideRight
                        }
                    }

                    Rectangle {
                        id: resumeBannerBtn
                        anchors.right: parent.right
                        anchors.rightMargin: palette.spacingTokens.xxxl
                        anchors.verticalCenter: parent.verticalCenter
                        height: 22
                        width: resumeBannerLabel.implicitWidth + 16
                        radius: palette.radiusButton
                        color: palette.withAlpha(palette.yellow, resumeBannerHover.hovered ? 0.28 : 0.18)
                        border.width: 1
                        border.color: palette.withAlpha(palette.yellow, 0.55)

                        HoverHandler {
                            id: resumeBannerHover
                            cursorShape: clipboard.captureControlRunning
                                         ? Qt.ArrowCursor : Qt.PointingHandCursor
                        }

                        TapHandler {
                            enabled: !clipboard.captureControlRunning
                            onTapped: {
                                clipboard.setCapturePaused(false)
                                searchInput.forceActiveFocus()
                            }
                        }

                        Text {
                            id: resumeBannerLabel
                            anchors.centerIn: parent
                            text: clipboard.captureControlRunning ? "Salvando…" : "Retomar"
                            color: palette.yellow
                            font.family: palette.fontFamily
                            font.pixelSize: palette.spotlightLabelFontSize
                            font.weight: Font.DemiBold
                        }
                    }

                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: 14
                        anchors.rightMargin: 14
                        height: 1
                        color: palette.outlineVariant
                    }
                }

                Item {
                    id: contentArea
                    width: parent.width
                    height: card.height - 94 - (capturePausedBanner.visible ? capturePausedBanner.height : 0)

                    // LEFT PANE: List of results (hidden in theme mode;
                    // keyboard nav still works through the model)
                    Item {
                        id: listContainer
                        visible: !root.studioMode
                        width: root.clipboardMode ? 380
                               : (root.actionPanelOpen && root.resultHasActionPanel)
                                 ? (root.emojiMode ? 600 : 380)
                               : (root.studioMode ? 0 : parent.width)
                        anchors.left: parent.left
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom

                            AppCategorySidebar {
                                id: categorySidebar
                                visible: root.categoryMenuOpen
                                x: 8
                                y: 8
                                width: 148
                                height: parent.height - 12
                                theme: palette
                                applications: root.appBrowserApplications
                                selectedCategory: root.appBrowserCategory
                                onCategorySelected: function(categoryId) {
                                    root.appBrowserCategory = categoryId
                                    root.categoryMenuOpen = false
                                    root.resetSelection()
                                }
                                onCategoryHighlighted: function(categoryId) {
                                    root.appBrowserCategory = categoryId
                                    root.resetSelection()
                                }
                            }

                            Rectangle {
                                visible: root.categoryMenuOpen
                                x: 158
                                y: 8
                                width: 1
                                height: parent.height - 16
                                color: palette.outlineVariant
                            }

                        EmptyState {
                            anchors.centerIn: resultList
                            visible: root.results.length === 0
                            theme: palette
                            title: I18n.t("spotlight.no_results")
                            titleColor: root.launcherSecondary
                            titleSize: palette.spotlightBodyFontSize
                        }

                        ListView {
                            id: resultList
                            visible: !root.emojiMode || root.results.length === 0 || root.results[0].kind !== "emoji"

                            anchors.fill: parent
                            anchors.leftMargin: root.categoryMenuOpen ? 166 : 8
                            anchors.rightMargin: (root.clipboardMode || root.studioMode || (root.actionPanelOpen && root.resultHasActionPanel)) ? 4 : 8
                            anchors.topMargin: palette.spacingTokens.smPlus
                            anchors.bottomMargin: palette.spacingTokens.sm

                            model: resultsListModel
                            currentIndex: 0

                            WheelKinetic { scrollTarget: resultList }

                            clip: true
                            spacing: palette.spacingTokens.tiny
                            keyNavigationWraps: true
                            interactive: contentHeight > height

                            highlightMoveDuration: root.suppressHighlightAnimation ? 0 : 90
                            highlightResizeDuration: root.suppressHighlightAnimation ? 0 : 90

                            highlight: Rectangle {
                                radius: palette.radiusMd
                                color: root.selectedResult?.kind === "kill"
                                       || root.selectedResult?.kind === "close_window"
                                       ? palette.errorContainer
                                       : palette.primaryContainer
                                border.width: 0
                            }

                            delegate: LauncherItemDelegate {
                                themeColors: palette
                                resultsSource: root.results
                                clipboardThumbs: clipboard.thumbs
                                showProvider: !root.fileMode && !root.clipboardMode
                                              && !root.commandMode
                                              && !root.calcMode && !root.emojiMode
                                              && !root.killMode && !root.windowMode
                                              && (root.actionMode || root.query.trim().length > 0)
                                currentIndex: resultList.currentIndex
                                launcherForeground: root.launcherForeground
                                launcherSecondary: root.launcherSecondary
                                launcherMuted: root.launcherMuted
                                onActivated: function(idx) {
                                    if (root.clipboardMode) {
                                        if (root.selectedIndex === idx) {
                                            root.activate(idx)
                                        } else {
                                            root.selectResultAt(idx)
                                            root.settleSelection()
                                        }
                                    } else {
                                        root.selectResultAt(idx)
                                        // Keep the newly expanded row fully visible.
                                        root.settleSelection()
                                        root.activate(idx)
                                    }
                                }
                            }
                        }

                        // Raycast-style emoji grid (emojiMode only).
                        Flow {
                            id: emojiGrid
                            visible: root.emojiMode && root.results.length > 0 && root.results[0].kind === "emoji"
                            anchors.fill: parent
                            anchors.leftMargin: palette.spacingTokens.xxl
                            anchors.rightMargin: palette.spacingTokens.xxl
                            anchors.topMargin: palette.spacingTokens.lg
                            anchors.bottomMargin: palette.spacingTokens.sm
                            spacing: palette.spacingTokens.sm

                            Repeater {
                                model: root.results

                                delegate: Rectangle {
                                    id: emojiResultDelegate
                                    required property var modelData
                                    required property int index
                                    width: (emojiGrid.width - ((root.emojiColumns - 1) * emojiGrid.spacing)) / root.emojiColumns
                                    height: 64
                                    radius: palette.radiusLg
                                    color: index === root.emojiIndex
                                           ? palette.primaryContainer
                                           : (emojiHov.containsMouse
                                              ? palette.stateLayer(palette.surfaceForeground, "hover")
                                              : "transparent")
                                    border.width: index === root.emojiIndex ? 1 : 0
                                    border.color: palette.outlineVariant

                                    Text {
                                        anchors.centerIn: parent
                                        text: emojiResultDelegate.modelData.payload.emoji ?? ""
                                        font.family: palette.emojiFontFamily
                                        font.pixelSize: palette.spotlightIconTokens.emoji
                                        color: palette.surfaceForeground
                                    }

                                    MouseArea {
                                        id: emojiHov
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onContainsMouseChanged: {
                                            if (containsMouse)
                                                root.emojiIndex = emojiResultDelegate.index
                                        }
                                        onClicked: {
                                            root.emojiIndex = emojiResultDelegate.index
                                            root.activate(emojiResultDelegate.index)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // DIVIDER: Visible in clipboard mode & action panel mode
                    Rectangle {
                        id: clipboardDivider
                        visible: root.clipboardMode || (root.actionPanelOpen && root.resultHasActionPanel && !root.studioMode)
                        width: 1
                        anchors.left: root.studioMode ? parent.left : listContainer.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.topMargin: palette.spacingTokens.xs
                        anchors.bottomMargin: palette.spacingTokens.xs
                        color: palette.outlineVariant
                    }

                    // RIGHT PANE: Live Preview (Raycast/Alfred style)
                    ClipboardPreview {
                        id: previewPane
                        language: I18n.language
                        visible: root.clipboardMode && !root.actionPanelOpen
                        anchors.left: clipboardDivider.right
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: palette.spacingTokens.xl
                        anchors.rightMargin: palette.spacingTokens.xl
                        anchors.topMargin: palette.spacingTokens.sm
                        anchors.bottomMargin: palette.spacingTokens.sm
                        themeColors: palette
                        result: root.selectedResult
                        store: clipboard
                        active: root.clipboardMode
                        onDeleteRequested: root.deleteCurrentClipboardItem()
                        onOpenImageRequested: {
                            if (result && result.kind === "clipboard")
                                clipboard.openImage(
                                    String(result.payload.clipId ?? ""),
                                    String(result.payload.clipSignature ?? "")
                                )
                        }
                        onEditImageRequested: {
                            const item = root.selectedResult
                            if (item && item.kind === "clipboard") {
                                clipboard.editImage(
                                    String(item.payload.clipId ?? ""),
                                    String(item.payload.clipSignature ?? "")
                                )
                            }
                        }
                        onPasteRequested: {
                            if (root.selectedIndex >= 0)
                                root.activate(root.selectedIndex)
                        }
                    }

                    // RIGHT PANE: Live Theme & Wallpaper Preview (Material You)
                    ThemePreviewPane {
                        id: themePane
                        visible: root.themeMode
                        anchors.left: clipboardDivider.right
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: palette.spacingTokens.hero
                        anchors.rightMargin: palette.spacingTokens.hero
                        anchors.topMargin: palette.spacingTokens.lg
                        anchors.bottomMargin: palette.spacingTokens.lg
                        themeColors: palette
                        selectedItem: root.selectedResult
                        active: root.themeMode && root.visible
                        filterText: root.query
                        onFolderPickerRequested: root.visible = false
                        onFolderPickerFinished: {
                            root.visible = true
                            searchInput.forceActiveFocus()
                        }
                        onOnlineKeywordFocusReleased: {
                            searchInput.forceActiveFocus()
                            searchInput.cursorPosition = searchInput.text.length
                        }
                        onWallpaperSelectionRequested: searchInput.forceActiveFocus()
                    }

                    // RIGHT PANE: Display & Opt-in Energy Studio
                    DisplayEnergyPane {
                        id: displayEnergyPane
                        visible: root.displayEnergyMode
                        anchors.left: clipboardDivider.right
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: palette.spacingTokens.hero
                        anchors.rightMargin: palette.spacingTokens.hero
                        anchors.topMargin: palette.spacingTokens.lg
                        anchors.bottomMargin: palette.spacingTokens.lg
                        themeColors: palette
                        active: root.displayEnergyMode && root.visible
                        filterText: root.query
                    }

                    // RIGHT PANE: Distrobox & Container Manager Studio
                    ContainersPane {
                        id: containersPane
                        visible: root.containersMode
                        anchors.left: clipboardDivider.right
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: palette.spacingTokens.hero
                        anchors.rightMargin: palette.spacingTokens.hero
                        anchors.topMargin: palette.spacingTokens.lg
                        anchors.bottomMargin: palette.spacingTokens.lg
                        themeColors: palette
                        active: root.containersMode && root.visible
                        filterText: root.query
                        onTerminalLaunchRequested: root.closeLauncher()
                        onSearchFocusRequested: {
                            searchInput.forceActiveFocus()
                            searchInput.cursorPosition = searchInput.text.length
                        }
                    }

                    // RIGHT PANE: Connectivity Manager Studio
                    ConnectivityPane {
                        id: connectivityPane
                        visible: root.connectivityMode
                        anchors.left: clipboardDivider.right
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: palette.spacingTokens.hero
                        anchors.rightMargin: palette.spacingTokens.hero
                        anchors.topMargin: palette.spacingTokens.lg
                        anchors.bottomMargin: palette.spacingTokens.lg
                        themeColors: palette
                        active: root.connectivityMode && root.visible
                        filterText: root.query
                        onSearchFocusRequested: {
                            searchInput.forceActiveFocus()
                            searchInput.cursorPosition = searchInput.text.length
                        }
                    }

                    // RIGHT PANE: Detalhes & Ações Contextuais (Raycast Detail & Actions, Ctrl+K)
                    SpotlightActionPanel {
                        id: actionPanel
                        language: I18n.language
                        visible: root.actionPanelOpen && root.resultHasActionPanel && !root.studioMode
                        anchors.left: clipboardDivider.right
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.leftMargin: palette.spacingTokens.xxl
                        anchors.rightMargin: palette.spacingTokens.xxl
                        anchors.topMargin: palette.spacingTokens.md
                        anchors.bottomMargin: palette.spacingTokens.md
                        themeColors: palette
                        categoryLabel: root.selectedResult?.kind === "app"
                                       ? String(root.selectedResult.category ?? "")
                                       : ""
                        actions: actionRegistry.actionsFor(root.selectedResult)
                        currentIndex: root.actionIndex
                        targetItem: root.selectedResult
                        filterText: {
                            const base = root.panelBaseQuery
                            const q = searchInput.text
                            return (base.length > 0 && q.startsWith(base)) ? q.slice(base.length) : ""
                        }
                        onActionChosen: function(actionId) {
                            if (actionExecutor.runActionById(actionId, root.selectedResult, root.selectedIndex))
                                root.actionPanelOpen = false
                        }
                    }
                }

                Rectangle {
                    width: parent.width - 28
                    height: 1
                    anchors.horizontalCenter: parent.horizontalCenter
                    color: palette.outlineVariant
                }

                SpotlightActionBar {
                    id: actionBar
                    themeColors: palette
                    language: I18n.language
                    modeOptions: root.modeOptions
                    primaryText: root.actionBarVisible
                                 ? (root.themeMode ? root.themeStudioActionText : root.actionBarPrimary)
                                 : (root.selectedResult !== null ? I18n.t("common.open") : "")
                    secondaryText: root.actionBarVisible ? root.actionBarSecondary : ""
                    contextText: {
                        if (root.displayEnergyMode) {
                            return NightLightState.nightLightEnabled
                                ? ("Luz noturna " + NightLightState.currentTemp + "K · F6/Tab troca aba")
                                : "Tela & Energia · Automações opcionais (Tab troca aba)"
                        }
                        if (root.containersMode)
                            return containersPane.contextSummary
                        if (root.connectivityMode)
                            return connectivityPane.contextSummary
                        if (root.themeMode) {
                            const name = palette.palette?.name ?? palette.currentTheme
                            return "󰔎 " + name + " · " + WallpaperState.wpItems.length + " papéis de parede"
                        }
                        if (!root.selectedResult) return ""
                        const r = root.selectedResult
                        if (r.kind === "clipboard") return "Área de transferência · " + root.results.length + (root.results.length === 1 ? " item" : " itens")
                        if (r.kind === "config_category") return "Categorias"
                        if (root.actionMode && !root.studioMode) {
                            const route = ModeLogic.actionRoute(root.query)
                            if (route)
                                return route.title
                        }
                        if (r.kind === "system" || r.kind === "screen_recording_stop") return "Ações do sistema"
                        if (r.kind === "app") return AppCategoryLogic.contextLabel(r.category)
                        if (r.kind === "window") return "Janelas"
                        if (r.kind === "file") return "Arquivos"
                        if (r.kind === "command") return "Terminal"
                        if (r.kind === "calc") return "Calculadora"
                        if (r.kind === "emoji") {
                            const em = r.payload?.emoji ?? r.icon ?? ""
                            return em ? (em + " Emoji") : "Emojis"
                        }
                        return r.section ?? ""
                    }
                    hasActions: root.actionBarVisible && root.resultHasActionPanel
                                && !root.actionPanelOpen && !root.studioMode
                    arrowActions: root.clipboardMode
                    hasSelection: root.selectedResult !== null
                    showCategories: !root.actionBarVisible
                        && !root.commandMode && !root.calcMode
                        && !root.fileMode && !root.clipboardMode && !root.actionMode
                        && !root.emojiMode && !root.killMode && !root.windowMode
                    showModes: !root.actionBarVisible
                    categoryMenuOpen: root.categoryMenuOpen
                    modeMenuOpen: root.modeMenuOpen
                    modeMenuIndex: root.modeMenuIndex
                    onPrimaryClicked: {
                        if (root.displayEnergyMode) {
                            displayEnergyPane.cycleSection()
                            return
                        }
                        if (root.containersMode) {
                            containersPane.activatePrimary()
                            return
                        }
                        if (root.connectivityMode) {
                            connectivityPane.activatePrimary()
                            return
                        }
                        if (root.themeMode) {
                            themePane.activateStudioPrimary()
                            return
                        }
                        root.activate(root.selectedIndex)
                    }
                    onSecondaryClicked: actionExecutor.runSecondary(root.selectedResult)
                    onActionsClicked: {
                        if (!root.resultHasActionPanel)
                            return
                        root.categoryMenuOpen = false
                        root.modeMenuOpen = false
                        root.actionPanelOpen = !root.actionPanelOpen
                        root.actionIndex = 0
                        if (root.actionPanelOpen)
                            root.panelBaseQuery = searchInput.text
                    }
                    onCategoryClicked: {
                        root.actionPanelOpen = false
                        root.modeMenuOpen = false
                        if (root.appBrowserMode)
                            root.categoryMenuOpen = !root.categoryMenuOpen
                        else
                            root.openAppsBrowser()
                    }
                    onModesClicked: {
                        root.modeMenuOpen = !root.modeMenuOpen
                        if (root.modeMenuOpen) {
                            root.modeMenuIndex = 0
                            root.categoryMenuOpen = false
                            root.actionPanelOpen = false
                        }
                    }
                    onModeSelected: function(prefix) {
                        root.modeMenuOpen = false
                        if (prefix.length > 0)
                            root.openWithPrefix(prefix)
                        else if (root.selectedResult !== null)
                            root.activate(root.selectedIndex)
                    }
                }
            }
        }
    }

    // Keep the launcher and its backdrop inert while the system panel is open.
    // The separately anchored PopupWindow remains above this click shield.
    Item {
        anchors.fill: parent
        visible: root.systemInfoOpen
        z: 1000

        MouseArea {
            anchors.fill: parent
            onClicked: function(mouse) { mouse.accepted = true }
        }
    }
}

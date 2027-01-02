pragma ComponentBehavior: Bound
// shared-ui-guard: allow — bespoke split-pane container manager mirroring DisplayEnergyPane and ThemePreviewPane

import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.components
import qs.services

Item {
    id: root

    required property var themeColors
    property bool active: false
    property string filterText: ""
    property string studioView: "overview" // "overview" | "exports" | "create"
    property string selectedContainerName: ""
    property string cloneSourceName: ""
    property string pendingRemoveName: ""
    property string createName: ""
    property string createImage: "quay.io/toolbx/arch-toolbox:latest"
    property bool createInit: true
    property bool createNvidia: false
    property bool createNoEntry: false
    property string binaryInputText: ""
    property bool copiedImageFeedback: false
    property bool autoInstallAttempted: false

    readonly property real preferredHeight: Math.max(540, mainColumn.implicitHeight + 24)

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cGreen: root.themeColors.green
    readonly property color cYellow: root.themeColors.yellow
    readonly property color cRed: root.themeColors.red
    readonly property color cCard: root.themeColors.adaptiveCardSurface
    readonly property color cCardHover: root.themeColors.adaptiveCardHoverSurface
    readonly property color cBorder: root.themeColors.adaptiveCardBorder

    readonly property var statusData: statusQuery.result?.data ?? ({})
    readonly property bool runtimeAvailable: Boolean(statusData.available)
    readonly property string runtimeName: String(statusData.runtime ?? "none")
    readonly property string runtimeVersion: String(statusData.runtimeVersion ?? "")
    readonly property var distroboxInfo: statusData.distrobox ?? ({})
    readonly property bool distroboxAvailable: Boolean(distroboxInfo.available)
    readonly property string distroboxSource: String(distroboxInfo.source ?? "none")
    readonly property string distroboxPath: String(distroboxInfo.path ?? "")
    readonly property string distroboxVersion: String(distroboxInfo.version ?? "")
    readonly property var allContainers: Array.isArray(statusData.containers) ? statusData.containers : []
    readonly property var downloadedImages: Array.isArray(statusData.downloadedImages) ? statusData.downloadedImages : []
    readonly property var recommendedDistros: Array.isArray(statusData.recommendedDistros) ? statusData.recommendedDistros : []
    readonly property var compatibleImages: Array.isArray(statusData.compatibleImages) ? statusData.compatibleImages : []

    readonly property var matchingCompatImages: {
        const list = root.compatibleImages
        if (list.length === 0)
            return []
        const raw = root.createImage.trim().toLowerCase()
        const repoToken = raw.includes(":") ? raw.split(":")[0] : raw
        const lastSegment = repoToken.includes("/") ? repoToken.split("/").pop() : repoToken
        const baseKey = String(lastSegment ?? "").replace(/-toolbox$/, "")
        const matches = list.filter(function(item) {
            const lower = String(item ?? "").toLowerCase()
            if (raw.length === 0)
                return true
            return lower.includes(raw) || (baseKey.length > 0 && lower.includes(baseKey))
        })
        return matches.slice(0, 8)
    }

    readonly property string searchFilter: {
        const raw = String(root.filterText ?? "").trim()
        const match = raw.match(/^:(containers|container|box|distrobox)\s*(.*)$/i)
        return match ? String(match[2] ?? "").trim().toLowerCase() : ""
    }

    readonly property var filteredContainers: {
        const q = root.searchFilter
        if (q.length === 0)
            return root.allContainers
        return root.allContainers.filter(function(item) {
            const name = String(item?.name ?? "").toLowerCase()
            const image = String(item?.image ?? "").toLowerCase()
            const distroLabel = String(item?.distro?.label ?? "").toLowerCase()
            const state = String(item?.state ?? "").toLowerCase()
            return name.includes(q) || image.includes(q) || distroLabel.includes(q) || state.includes(q)
        })
    }

    readonly property var selectedContainer: {
        const list = root.filteredContainers
        if (list.length === 0)
            return null
        const found = list.find(function(item) { return String(item?.name ?? "") === root.selectedContainerName })
        return found ?? list[0]
    }

    readonly property string activeName: String(root.selectedContainer?.name ?? "")

    readonly property bool hasAnyDistroboxContainer: root.allContainers.some(function(c) {
        return Boolean(c?.isDistrobox)
    })

    readonly property var exportsData: exportsQuery.result?.data ?? ({})
    readonly property var exportApps: Array.isArray(exportsData.apps) ? exportsData.apps : []
    readonly property var exportBinaries: Array.isArray(exportsData.binaries) ? exportsData.binaries : []

    readonly property string activeError: {
        if (lifecycleAction.error.length > 0) return lifecycleAction.error
        if (exportAction.error.length > 0) return exportAction.error
        if (bundleAction.error.length > 0) return bundleAction.error
        if (compatAction.error.length > 0) return compatAction.error
        if (statusQuery.result && statusQuery.result.ok === false && String(statusQuery.result.error ?? "").length > 0)
            return String(statusQuery.result.error)
        if (root.studioView === "exports" && exportsQuery.result && exportsQuery.result.ok === false && String(exportsQuery.result.error ?? "").length > 0)
            return String(exportsQuery.result.error)
        return ""
    }

    readonly property bool anyBusy: lifecycleAction.busy || exportAction.busy || bundleAction.busy || compatAction.busy
        || (root.studioView === "exports" && exportsQuery.running)

    readonly property string primaryHint: {
        if (root.studioView === "create")
            return root.cloneSourceName.length > 0 ? "Clonar no terminal" : "Criar no terminal"
        if (root.studioView === "exports")
            return "Tab volta · Esc retorna"
        if (root.selectedContainer)
            return "Abrir shell · Tab alternar"
        return "Tab alternar para Criar"
    }

    readonly property string contextSummary: {
        const n = root.allContainers.length
        const runningCount = root.allContainers.filter(function(c) { return Boolean(c?.running) }).length
        const rt = root.runtimeAvailable ? root.runtimeName : "sem runtime"
        const dbx = root.distroboxAvailable
            ? ("distrobox " + (root.distroboxVersion.length > 0 ? root.distroboxVersion : root.distroboxSource))
            : "distrobox ausente"
        return rt + " · " + runningCount + "/" + n + " ativos · " + dbx + " · Tab troca aba"
    }

    signal terminalLaunchRequested()
    signal searchFocusRequested()

    function cycleView() {
        root.pendingRemoveName = ""
        if (root.studioView === "overview")
            root.studioView = "create"
        else
            root.studioView = "overview"
    }

    function moveSelection(delta) {
        const list = root.filteredContainers
        if (list.length === 0)
            return
        root.pendingRemoveName = ""
        const curIdx = list.findIndex(function(item) { return String(item?.name ?? "") === root.activeName })
        const nextIdx = curIdx < 0 ? 0 : (curIdx + delta + list.length) % list.length
        root.selectedContainerName = String(list[nextIdx]?.name ?? "")
        if (root.studioView === "exports")
            exportsQuery.refresh()
    }

    function activatePrimary() {
        if (root.studioView === "create") {
            root.launchCreateOrClone()
            return
        }
        if (root.selectedContainer)
            root.launchContainerShell(root.selectedContainer)
        else
            root.studioView = "create"
    }

    function validName(name) {
        return /^[a-zA-Z0-9][a-zA-Z0-9_.-]*$/.test(String(name ?? ""))
    }

    function isImageDownloaded(image) {
        const img = String(image ?? "")
        return root.downloadedImages.some(function(item) { return String(item) === img })
    }

    function launchInTerminal(args) {
        const cmd = [
            Quickshell.shellDir + "/scripts/open-terminal.sh",
            "--",
            Quickshell.shellDir + "/scripts/container-terminal.sh"
        ].concat(args)
        Quickshell.execDetached(cmd)
        root.terminalLaunchRequested()
    }

    function launchContainerShell(container) {
        const name = String(container?.name ?? "")
        if (!name) return
        const dbx = (Boolean(container?.isDistrobox) && root.distroboxAvailable && root.distroboxPath.length > 0)
            ? root.distroboxPath
            : "-"
        root.launchInTerminal(["shell", root.runtimeName, name, dbx])
    }

    function launchContainerLogs(container) {
        const name = String(container?.name ?? "")
        if (!name) return
        root.launchInTerminal(["logs", root.runtimeName, name])
    }

    function launchContainerUpgrade(container) {
        const name = String(container?.name ?? "")
        if (!name || !root.distroboxAvailable) return
        root.launchInTerminal(["upgrade", root.distroboxPath, name])
    }

    function launchUpgradeAll() {
        if (!root.distroboxAvailable) return
        root.launchInTerminal(["upgrade-all", root.distroboxPath])
    }

    function launchCreateOrClone() {
        if (!root.distroboxAvailable || !root.validName(root.createName))
            return
        if (root.cloneSourceName.length > 0) {
            root.launchInTerminal(["clone", root.distroboxPath, root.cloneSourceName, root.createName.trim()])
            return
        }
        const img = root.createImage.trim()
        if (!img || img.startsWith("-"))
            return
        const flags = []
        if (root.createInit) flags.push("init")
        if (root.createNvidia) flags.push("nvidia")
        if (root.createNoEntry) flags.push("no-entry")
        root.launchInTerminal(["create", root.distroboxPath, root.createName.trim(), img, flags.join(",")])
    }

    function launchExportedApp(app) {
        const containerName = root.activeName
        const execRaw = String(app?.exec ?? "")
        if (!containerName || !root.distroboxAvailable || !execRaw)
            return
        const cleaned = execRaw.replace(/\s+%[fFuUdDnNickvm]/g, "").trim()
        if (!cleaned)
            return
        const parts = cleaned.split(/\s+/)
        Quickshell.execDetached([root.distroboxPath, "enter", "--name", containerName, "--"].concat(parts))
        root.terminalLaunchRequested()
    }

    function openExportsForSelected() {
        if (!root.selectedContainer || !root.distroboxAvailable)
            return
        root.studioView = "exports"
        exportsQuery.refresh()
    }

    onActiveChanged: {
        if (root.active) {
            root.pendingRemoveName = ""
            statusQuery.refresh()
        }
    }

    onAllContainersChanged: {
        if (root.selectedContainerName.length === 0 && root.allContainers.length > 0)
            root.selectedContainerName = String(root.allContainers[0]?.name ?? "")
    }

    function maybeAutoInstallDistrobox() {
        if (!root.active || root.autoInstallAttempted || bundleAction.busy)
            return
        if (statusQuery.result?.ok !== true || !root.runtimeAvailable || root.distroboxAvailable)
            return
        root.autoInstallAttempted = true
        bundleAction.run(["install-distrobox"])
    }

    Timer {
        id: liveRefreshTimer
        interval: 4500
        repeat: true
        running: root.active && !root.anyBusy
        onTriggered: statusQuery.refresh()
    }

    Timer {
        id: copyFeedbackTimer
        interval: 1600
        repeat: false
        onTriggered: root.copiedImageFeedback = false
    }

    CommandJson {
        id: statusQuery
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "containers", "status"]
        interval: 0
        autoStart: false
        timeoutMs: 8000
        onGenerationChanged: root.maybeAutoInstallDistrobox()
    }

    CommandJson {
        id: exportsQuery
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "containers", "exports", root.activeName]
        interval: 0
        autoStart: false
        timeoutMs: 25000
    }

    CommandAction {
        id: lifecycleAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "containers"]
        timeoutMs: 25000
        fallbackError: "Falha ao executar ação no container."
        refreshTarget: statusQuery
        onSucceeded: root.pendingRemoveName = ""
    }

    CommandAction {
        id: exportAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "containers"]
        timeoutMs: 25000
        fallbackError: "Falha ao exportar/remover item."
        refreshTarget: exportsQuery
    }

    CommandAction {
        id: bundleAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "containers"]
        timeoutMs: 70000
        fallbackError: "Falha ao instalar Distrobox na pasta do usuário."
        refreshTarget: statusQuery
    }

    CommandAction {
        id: compatAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "containers"]
        timeoutMs: 25000
        fallbackError: "Falha ao carregar catálogo de imagens do Distrobox."
        refreshTarget: statusQuery
    }

    ColumnLayout {
        id: mainColumn
        anchors.fill: parent
        spacing: root.themeColors.spacingTokens.sm

        // Top Header Bar
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 32
            spacing: root.themeColors.spacingTokens.sm

            // Segmented Tabs
            Rectangle {
                Layout.preferredWidth: tabsRow.implicitWidth + 6
                Layout.preferredHeight: 30
                radius: 15
                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                border.width: 1
                border.color: root.cBorder

                Row {
                    id: tabsRow
                    anchors.centerIn: parent
                    spacing: 2

                    Repeater {
                        model: [
                            { id: "overview", label: I18n.t("containers.tab.overview", { count: root.allContainers.length }) },
                            { id: "create", label: root.cloneSourceName.length > 0 ? I18n.t("containers.tab.clone") : I18n.t("containers.tab.create") }
                        ]

                        delegate: Rectangle {
                            id: tabPill
                            required property var modelData
                            readonly property bool isCurrent: root.studioView === tabPill.modelData.id
                                || (root.studioView === "exports" && tabPill.modelData.id === "overview")

                            width: tabLabel.implicitWidth + 20
                            height: 24
                            radius: 12
                            color: tabPill.isCurrent
                                   ? root.cAccent
                                   : (tabHover.hovered ? root.themeColors.glassHoverSurface : "transparent")

                            Text {
                                id: tabLabel
                                anchors.centerIn: parent
                                text: tabPill.modelData.label
                                color: tabPill.isCurrent ? root.themeColors.backgroundOpaque : root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                font.weight: tabPill.isCurrent ? Font.DemiBold : Font.Medium
                            }

                            HoverHandler { id: tabHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    root.pendingRemoveName = ""
                                    root.studioView = tabPill.modelData.id
                                }
                            }
                        }
                    }
                }
            }

            Item { Layout.fillWidth: true }

            // Runtime Badge
            Pill {
                theme: root.themeColors
                text: root.runtimeAvailable ? root.runtimeName.toUpperCase() : I18n.t("containers.no_runtime")
                tablerIcon: "package"
                highlighted: root.runtimeAvailable
            }

            // Distrobox status or quick install pill
            Rectangle {
                visible: root.runtimeAvailable
                Layout.preferredWidth: dbxRow.implicitWidth + 16
                Layout.preferredHeight: 26
                radius: 13
                color: root.distroboxAvailable
                       ? root.themeColors.withAlpha(root.cGreen, 0.14)
                       : root.themeColors.withAlpha(root.cAccent, 0.18)
                border.width: 1
                border.color: root.distroboxAvailable
                              ? root.themeColors.withAlpha(root.cGreen, 0.38)
                              : root.themeColors.withAlpha(root.cAccent, 0.45)

                Row {
                    id: dbxRow
                    anchors.centerIn: parent
                    spacing: 5
                    TablerIcon {
                        width: 13
                        height: 13
                        anchors.verticalCenter: parent.verticalCenter
                        iconName: root.distroboxAvailable ? "package" : "dashboard-plus"
                        iconColor: root.distroboxAvailable ? root.cGreen : root.cAccent
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: bundleAction.busy
                              ? "Instalando Distrobox…"
                              : (root.distroboxAvailable
                                 ? ("Distrobox " + (root.distroboxVersion.length > 0 ? root.distroboxVersion : root.distroboxSource))
                                 : "Instalar Distrobox (Usuário)")
                        color: root.distroboxAvailable ? root.cGreen : root.cAccent
                        font.family: root.themeColors.fontFamily
                        font.pixelSize: root.themeColors.typeTokens.meta
                        font.weight: Font.DemiBold
                    }
                }

                HoverHandler {
                    enabled: !root.distroboxAvailable && !bundleAction.busy
                    cursorShape: Qt.PointingHandCursor
                }
                TapHandler {
                    enabled: !root.distroboxAvailable && !bundleAction.busy
                    onTapped: bundleAction.run(["install-distrobox"])
                }
            }

            // Upgrade all Distrobox button
            Rectangle {
                visible: root.distroboxAvailable && root.hasAnyDistroboxContainer
                Layout.preferredWidth: upAllLabel.implicitWidth + 16
                Layout.preferredHeight: 26
                radius: 13
                color: upAllHover.hovered ? root.cCardHover : root.cCard
                border.width: 1
                border.color: root.cBorder

                Text {
                    id: upAllLabel
                    anchors.centerIn: parent
                    text: I18n.t("containers.upgrade_all")
                    color: root.cForeground
                    font.family: root.themeColors.fontFamily
                    font.pixelSize: root.themeColors.typeTokens.meta
                    font.weight: Font.Medium
                }
                HoverHandler { id: upAllHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: root.launchUpgradeAll() }
            }

            // Refresh button
            PopupIconButton {
                theme: root.themeColors
                tablerIcon: "bar-refresh"
                onClicked: {
                    statusQuery.refresh()
                    if (root.studioView === "exports" && root.activeName.length > 0)
                        exportsQuery.refresh()
                }
            }
        }

        // Inline Error / Busy Banner
        Rectangle {
            visible: root.activeError.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: errorText.implicitHeight + 12
            radius: root.themeColors.radiusSm
            color: root.themeColors.withAlpha(root.cRed, 0.14)
            border.width: 1
            border.color: root.themeColors.withAlpha(root.cRed, 0.40)

            Text {
                id: errorText
                anchors.fill: parent
                anchors.margins: 6
                text: root.activeError
                color: root.cRed
                wrapMode: Text.Wrap
                font.family: root.themeColors.fontFamily
                font.pixelSize: root.themeColors.typeTokens.meta
            }
        }

        // Split Body
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: root.themeColors.spacingTokens.md

            // LEFT PANE: Container List
            Rectangle {
                Layout.preferredWidth: 310
                Layout.fillHeight: true
                radius: root.themeColors.radiusMd
                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.36)
                border.width: 1
                border.color: root.cBorder
                clip: true

                ListView {
                    id: containerListView
                    anchors.fill: parent
                    anchors.margins: 6
                    spacing: 5
                    clip: true
                    model: root.filteredContainers

                    delegate: Rectangle {
                        id: rowCard
                        required property var modelData
                        required property int index

                        readonly property string rowName: String(rowCard.modelData?.name ?? "")
                        readonly property bool isSelected: rowCard.rowName === root.activeName
                        readonly property bool isRunning: Boolean(rowCard.modelData?.running)
                        readonly property bool isDbx: Boolean(rowCard.modelData?.isDistrobox)
                        readonly property string distroColorHex: String(rowCard.modelData?.distro?.color ?? "")
                        readonly property string statusText: String(rowCard.modelData?.status ?? rowCard.modelData?.state ?? "")
                        readonly property string cpuTxt: String(rowCard.modelData?.stats?.cpuPercent ?? "")
                        readonly property string memTxt: String(rowCard.modelData?.stats?.memPercent ?? "")

                        width: containerListView.width
                        height: 62
                        radius: root.themeColors.radiusSm
                        color: rowCard.isSelected
                               ? root.themeColors.withAlpha(root.cAccent, 0.16)
                               : (rowHover.hovered ? root.cCardHover : root.cCard)
                        border.width: 1
                        border.color: rowCard.isSelected
                                      ? root.themeColors.withAlpha(root.cAccent, 0.55)
                                      : root.cBorder

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: 8
                            spacing: 8

                            // Distro / Status accent bar
                            Rectangle {
                                Layout.preferredWidth: 4
                                Layout.fillHeight: true
                                radius: 2
                                color: rowCard.distroColorHex.length > 0
                                       ? rowCard.distroColorHex
                                       : (rowCard.isRunning ? root.cGreen : root.cSecondary)
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6

                                    Text {
                                        Layout.fillWidth: true
                                        text: rowCard.rowName
                                        color: root.cForeground
                                        elide: Text.ElideRight
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.body
                                        font.weight: Font.DemiBold
                                    }

                                    Rectangle {
                                        Layout.preferredWidth: kindTag.implicitWidth + 10
                                        Layout.preferredHeight: 16
                                        radius: 8
                                        color: rowCard.isDbx
                                               ? root.themeColors.withAlpha(root.cAccent, 0.18)
                                               : root.themeColors.withAlpha(root.cSecondary, 0.14)

                                        Text {
                                            id: kindTag
                                            anchors.centerIn: parent
                                            text: rowCard.isDbx ? "DBX" : root.runtimeName.toUpperCase()
                                            color: rowCard.isDbx ? root.cAccent : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: 9
                                            font.weight: Font.Bold
                                        }
                                    }
                                }

                                Text {
                                    Layout.fillWidth: true
                                    text: String(rowCard.modelData?.image ?? "")
                                    color: root.cSecondary
                                    elide: Text.ElideMiddle
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                }

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6

                                    Rectangle {
                                        Layout.preferredWidth: 7
                                        Layout.preferredHeight: 7
                                        radius: 3.5
                                        color: rowCard.isRunning ? root.cGreen : root.cSecondary
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        text: rowCard.statusText
                                        color: rowCard.isRunning ? root.cGreen : root.cSecondary
                                        elide: Text.ElideRight
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: 10
                                    }

                                    Text {
                                        visible: rowCard.isRunning && rowCard.cpuTxt.length > 0
                                        text: "CPU " + rowCard.cpuTxt + (rowCard.memTxt.length > 0 ? " · " + rowCard.memTxt : "")
                                        color: root.cSecondary
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: 10
                                    }
                                }
                            }
                        }

                        HoverHandler { id: rowHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: {
                                root.pendingRemoveName = ""
                                root.selectedContainerName = rowCard.rowName
                                if (root.studioView === "create")
                                    root.studioView = "overview"
                                else if (root.studioView === "exports")
                                    exportsQuery.refresh()
                            }
                        }
                    }

                    EmptyState {
                        anchors.centerIn: parent
                        width: parent.width - 24
                        visible: root.filteredContainers.length === 0
                        theme: root.themeColors
                        tablerIcon: "package"
                        title: root.runtimeAvailable ? I18n.t("containers.none") : I18n.t("containers.runtime_unavailable")
                        subtitle: root.runtimeAvailable
                                  ? (root.searchFilter.length > 0 ? "Nenhum resultado para o filtro." : "Crie um Distrobox na aba ao lado.")
                                  : "Instale podman ou docker para gerenciar containers."
                    }
                }
            }

            // RIGHT PANE: Overview / Exports / Create
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: root.themeColors.radiusMd
                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.36)
                border.width: 1
                border.color: root.cBorder
                clip: true

                Flickable {
                    id: detailFlick
                    anchors.fill: parent
                    anchors.margins: 12
                    clip: true
                    contentWidth: width
                    contentHeight: detailStack.implicitHeight + 8

                    WheelKinetic { scrollTarget: detailFlick }

                    ColumnLayout {
                        id: detailStack
                        width: detailFlick.width
                        spacing: root.themeColors.spacingTokens.md

                        // VIEW 1: OVERVIEW
                        ColumnLayout {
                            visible: root.studioView === "overview" && root.selectedContainer !== null
                            Layout.fillWidth: true
                            spacing: root.themeColors.spacingTokens.sm

                            readonly property var sel: root.selectedContainer ?? ({})
                            readonly property bool selRunning: Boolean(sel.running)
                            readonly property bool selDbx: Boolean(sel.isDistrobox)
                            readonly property var selStats: sel.stats ?? null
                            readonly property var selPorts: Array.isArray(sel.ports) ? sel.ports : []
                            readonly property var selNets: Array.isArray(sel.networks) ? sel.networks : []

                            // Header Card
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: headerInner.implicitHeight + 20
                                radius: root.themeColors.radiusMd
                                color: root.cCard
                                border.width: 1
                                border.color: root.cBorder

                                ColumnLayout {
                                    id: headerInner
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    spacing: 6

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8

                                        Text {
                                            Layout.fillWidth: true
                                            text: String(root.selectedContainer?.name ?? "")
                                            color: root.cForeground
                                            elide: Text.ElideRight
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: 16
                                            font.weight: Font.Bold
                                        }

                                        Rectangle {
                                            visible: String(root.selectedContainer?.distro?.label ?? "").length > 0
                                            Layout.preferredWidth: distroLbl.implicitWidth + 14
                                            Layout.preferredHeight: 20
                                            radius: 10
                                            color: root.themeColors.withAlpha(
                                                String(root.selectedContainer?.distro?.color ?? root.cAccent), 0.20)
                                            border.width: 1
                                            border.color: root.themeColors.withAlpha(
                                                String(root.selectedContainer?.distro?.color ?? root.cAccent), 0.50)

                                            Text {
                                                id: distroLbl
                                                anchors.centerIn: parent
                                                text: String(root.selectedContainer?.distro?.label ?? "")
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                                font.weight: Font.DemiBold
                                            }
                                        }

                                        Rectangle {
                                            Layout.preferredWidth: idLbl.implicitWidth + 12
                                            Layout.preferredHeight: 20
                                            radius: 10
                                            color: root.themeColors.withAlpha(root.cSecondary, 0.14)
                                            Text {
                                                id: idLbl
                                                anchors.centerIn: parent
                                                text: String(root.selectedContainer?.shortId ?? "")
                                                color: root.cSecondary
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                            }
                                        }
                                    }

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8

                                        Text {
                                            Layout.fillWidth: true
                                            text: String(root.selectedContainer?.image ?? "")
                                            color: root.cSecondary
                                            elide: Text.ElideMiddle
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.caption
                                        }

                                        Rectangle {
                                            Layout.preferredWidth: copyImgLbl.implicitWidth + 14
                                            Layout.preferredHeight: 22
                                            radius: 11
                                            color: copyHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cSecondary, 0.12)
                                            border.width: 1
                                            border.color: root.cBorder

                                            Text {
                                                id: copyImgLbl
                                                anchors.centerIn: parent
                                                text: root.copiedImageFeedback ? I18n.t("containers.copied_image") : I18n.t("containers.copy_image")
                                                color: root.copiedImageFeedback ? root.cGreen : root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                            }
                                            HoverHandler { id: copyHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                onTapped: {
                                                    const img = String(root.selectedContainer?.image ?? "")
                                                    if (img.length > 0) {
                                                        Quickshell.execDetached(["wl-copy", img])
                                                        root.copiedImageFeedback = true
                                                        copyFeedbackTimer.restart()
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    Text {
                                        visible: String(root.selectedContainer?.createdAt ?? "").length > 0
                                                 || Array.isArray(root.selectedContainer?.networks)
                                        Layout.fillWidth: true
                                        text: {
                                            const parts = []
                                            const created = String(root.selectedContainer?.createdAt ?? "")
                                            if (created) parts.push("Criado: " + created)
                                            const nets = Array.isArray(root.selectedContainer?.networks) ? root.selectedContainer.networks : []
                                            if (nets.length > 0) parts.push("Rede: " + nets.join(", "))
                                            const ports = Array.isArray(root.selectedContainer?.ports) ? root.selectedContainer.ports : []
                                            if (ports.length > 0) parts.push("Portas: " + ports.join(", "))
                                            return parts.join(" · ")
                                        }
                                        color: root.cSecondary
                                        wrapMode: Text.Wrap
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                    }
                                }
                            }

                            // Primary Controls Card
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: ctrlCol.implicitHeight + 20
                                radius: root.themeColors.radiusMd
                                color: root.cCard
                                border.width: 1
                                border.color: root.cBorder

                                ColumnLayout {
                                    id: ctrlCol
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    spacing: 10

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8

                                        Text {
                                            Layout.fillWidth: true
                                            text: I18n.t("containers.status", { status: String(root.selectedContainer?.status ?? root.selectedContainer?.state ?? "") })
                                            color: Boolean(root.selectedContainer?.running) ? root.cGreen : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.caption
                                            font.weight: Font.DemiBold
                                        }

                                        Text {
                                            visible: lifecycleAction.busy
                                            text: I18n.t("containers.running_action")
                                            color: root.cAccent
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.meta
                                        }
                                    }

                                    Flow {
                                        Layout.fillWidth: true
                                        spacing: 8

                                        // Open Terminal / Enter
                                        Rectangle {
                                            width: termBtnRow.implicitWidth + 20
                                            height: 30
                                            radius: root.themeColors.radiusSm
                                            color: root.themeColors.withAlpha(root.cAccent, 0.22)
                                            border.width: 1
                                            border.color: root.themeColors.withAlpha(root.cAccent, 0.55)

                                            Row {
                                                id: termBtnRow
                                                anchors.centerIn: parent
                                                spacing: 6
                                                TablerIcon {
                                                    width: 14; height: 14
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    iconName: "bar-terminal"
                                                    iconColor: root.cAccent
                                                }
                                                Text {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    text: Boolean(root.selectedContainer?.isDistrobox) ? I18n.t("containers.enter_terminal") : I18n.t("containers.open_shell")
                                                    color: root.cForeground
                                                    font.family: root.themeColors.fontFamily
                                                    font.pixelSize: root.themeColors.typeTokens.caption
                                                    font.weight: Font.DemiBold
                                                }
                                            }
                                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: root.launchContainerShell(root.selectedContainer) }
                                        }

                                        // Start / Stop
                                        Rectangle {
                                            readonly property bool isRun: Boolean(root.selectedContainer?.running)
                                            width: powerLbl.implicitWidth + 20
                                            height: 30
                                            radius: root.themeColors.radiusSm
                                            color: powerHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cSecondary, 0.12)
                                            border.width: 1
                                            border.color: root.cBorder

                                            Text {
                                                id: powerLbl
                                                anchors.centerIn: parent
                                                text: parent.isRun ? I18n.t("containers.stop") : I18n.t("containers.start")
                                                color: parent.isRun ? root.cYellow : root.cGreen
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.caption
                                                font.weight: Font.DemiBold
                                            }
                                            HoverHandler { id: powerHover; enabled: !lifecycleAction.busy; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                enabled: !lifecycleAction.busy
                                                onTapped: lifecycleAction.run([parent.isRun ? "stop" : "start", root.activeName])
                                            }
                                        }

                                        // Restart
                                        Rectangle {
                                            width: rstLbl.implicitWidth + 20
                                            height: 30
                                            radius: root.themeColors.radiusSm
                                            color: rstHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cSecondary, 0.12)
                                            border.width: 1
                                            border.color: root.cBorder

                                            Text {
                                                id: rstLbl
                                                anchors.centerIn: parent
                                                text: I18n.t("containers.restart")
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.caption
                                            }
                                            HoverHandler { id: rstHover; enabled: !lifecycleAction.busy; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                enabled: !lifecycleAction.busy
                                                onTapped: lifecycleAction.run(["restart", root.activeName])
                                            }
                                        }

                                        // Logs
                                        Rectangle {
                                            width: logsLbl.implicitWidth + 20
                                            height: 30
                                            radius: root.themeColors.radiusSm
                                            color: logsHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cSecondary, 0.12)
                                            border.width: 1
                                            border.color: root.cBorder

                                            Text {
                                                id: logsLbl
                                                anchors.centerIn: parent
                                                text: I18n.t("containers.view_logs")
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.caption
                                            }
                                            HoverHandler { id: logsHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: root.launchContainerLogs(root.selectedContainer) }
                                        }
                                    }

                                    // Live Stats Grid (when running)
                                    GridLayout {
                                        visible: Boolean(root.selectedContainer?.running) && root.selectedContainer?.stats !== null && root.selectedContainer?.stats !== undefined
                                        Layout.fillWidth: true
                                        columns: 3
                                        rowSpacing: 6
                                        columnSpacing: 12

                                        readonly property var st: root.selectedContainer?.stats ?? ({})

                                        Column {
                                            Text { text: "CPU"; color: root.cSecondary; font.family: root.themeColors.fontFamily; font.pixelSize: 10 }
                                            Text { text: String(parent.parent.st.cpuPercent ?? "-"); color: root.cForeground; font.family: root.themeColors.fontFamily; font.pixelSize: root.themeColors.typeTokens.caption; font.weight: Font.DemiBold }
                                        }
                                        Column {
                                            Text { text: I18n.t("containers.memory"); color: root.cSecondary; font.family: root.themeColors.fontFamily; font.pixelSize: 10 }
                                            Text { text: String(parent.parent.st.memUsage ?? "-"); color: root.cForeground; font.family: root.themeColors.fontFamily; font.pixelSize: root.themeColors.typeTokens.caption; font.weight: Font.DemiBold }
                                        }
                                        Column {
                                            Text { text: "PIDs"; color: root.cSecondary; font.family: root.themeColors.fontFamily; font.pixelSize: 10 }
                                            Text { text: String(parent.parent.st.pids ?? "-"); color: root.cForeground; font.family: root.themeColors.fontFamily; font.pixelSize: root.themeColors.typeTokens.caption; font.weight: Font.DemiBold }
                                        }
                                        Column {
                                            Text { text: I18n.t("containers.net_io"); color: root.cSecondary; font.family: root.themeColors.fontFamily; font.pixelSize: 10 }
                                            Text { text: String(parent.parent.st.netIo ?? "-"); color: root.cForeground; font.family: root.themeColors.fontFamily; font.pixelSize: 11 }
                                        }
                                        Column {
                                            Text { text: I18n.t("containers.disk_io"); color: root.cSecondary; font.family: root.themeColors.fontFamily; font.pixelSize: 10 }
                                            Text { text: String(parent.parent.st.blockIo ?? "-"); color: root.cForeground; font.family: root.themeColors.fontFamily; font.pixelSize: 11 }
                                        }
                                    }
                                }
                            }

                            // Distrobox Actions Card
                            Rectangle {
                                visible: Boolean(root.selectedContainer?.isDistrobox)
                                Layout.fillWidth: true
                                Layout.preferredHeight: dbxActionsCol.implicitHeight + 20
                                radius: root.themeColors.radiusMd
                                color: root.cCard
                                border.width: 1
                                border.color: root.cBorder

                                ColumnLayout {
                                    id: dbxActionsCol
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    spacing: 8

                                    Text {
                                        text: I18n.t("containers.distrobox_actions")
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        font.weight: Font.DemiBold
                                    }

                                    Text {
                                        visible: !root.distroboxAvailable
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: I18n.t("containers.distrobox_hint")
                                        color: root.cSecondary
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                    }

                                    Flow {
                                        visible: root.distroboxAvailable
                                        Layout.fillWidth: true
                                        spacing: 8

                                        Rectangle {
                                            width: expBtnLbl.implicitWidth + 20
                                            height: 28
                                            radius: root.themeColors.radiusSm
                                            color: expHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cAccent, 0.14)
                                            border.width: 1
                                            border.color: root.themeColors.withAlpha(root.cAccent, 0.40)

                                            Text {
                                                id: expBtnLbl
                                                anchors.centerIn: parent
                                                text: I18n.t("containers.exports")
                                                color: root.cAccent
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.meta
                                                font.weight: Font.DemiBold
                                            }
                                            HoverHandler { id: expHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: root.openExportsForSelected() }
                                        }

                                        Rectangle {
                                            width: upBtnLbl.implicitWidth + 20
                                            height: 28
                                            radius: root.themeColors.radiusSm
                                            color: upHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cSecondary, 0.12)
                                            border.width: 1
                                            border.color: root.cBorder

                                            Text {
                                                id: upBtnLbl
                                                anchors.centerIn: parent
                                                text: I18n.t("containers.upgrade")
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.meta
                                            }
                                            HoverHandler { id: upHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: root.launchContainerUpgrade(root.selectedContainer) }
                                        }

                                        Rectangle {
                                            width: clnBtnLbl.implicitWidth + 20
                                            height: 28
                                            radius: root.themeColors.radiusSm
                                            color: clnHover.hovered ? root.cCardHover : root.themeColors.withAlpha(root.cSecondary, 0.12)
                                            border.width: 1
                                            border.color: root.cBorder

                                            Text {
                                                id: clnBtnLbl
                                                anchors.centerIn: parent
                                                text: I18n.t("containers.clone")
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.meta
                                            }
                                            HoverHandler { id: clnHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                onTapped: {
                                                    root.cloneSourceName = root.activeName
                                                    root.createName = root.activeName + "-clone"
                                                    root.studioView = "create"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Danger Zone Card
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: dangerRow.implicitHeight + 16
                                radius: root.themeColors.radiusMd
                                color: root.themeColors.withAlpha(root.cRed, 0.08)
                                border.width: 1
                                border.color: root.themeColors.withAlpha(root.cRed, 0.28)

                                RowLayout {
                                    id: dangerRow
                                    anchors.fill: parent
                                    anchors.margins: 8
                                    spacing: 8

                                    Text {
                                        Layout.fillWidth: true
                                        text: root.pendingRemoveName === root.activeName
                                              ? ("Confirmar exclusão permanente de " + root.activeName + "?")
                                              : "Remover container permanentemente"
                                        color: root.cRed
                                        elide: Text.ElideRight
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                    }

                                    Rectangle {
                                        visible: root.pendingRemoveName === root.activeName
                                        Layout.preferredWidth: cancelRmLbl.implicitWidth + 16
                                        Layout.preferredHeight: 26
                                        radius: root.themeColors.radiusSm
                                        color: root.cCard
                                        border.width: 1
                                        border.color: root.cBorder
                                        Text {
                                            id: cancelRmLbl
                                            anchors.centerIn: parent
                                            text: I18n.t("common.cancel")
                                            color: root.cForeground
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.meta
                                        }
                                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: root.pendingRemoveName = "" }
                                    }

                                    Rectangle {
                                        Layout.preferredWidth: rmBtnLbl.implicitWidth + 16
                                        Layout.preferredHeight: 26
                                        radius: root.themeColors.radiusSm
                                        color: root.pendingRemoveName === root.activeName
                                               ? root.cRed
                                               : root.themeColors.withAlpha(root.cRed, 0.16)
                                        border.width: 1
                                        border.color: root.themeColors.withAlpha(root.cRed, 0.45)

                                        Text {
                                            id: rmBtnLbl
                                            anchors.centerIn: parent
                                            text: root.pendingRemoveName === root.activeName ? I18n.t("common.confirm") : I18n.t("common.delete")
                                            color: root.pendingRemoveName === root.activeName ? root.themeColors.backgroundOpaque : root.cRed
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.meta
                                            font.weight: Font.DemiBold
                                        }
                                        HoverHandler { enabled: !lifecycleAction.busy; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            enabled: !lifecycleAction.busy
                                            onTapped: {
                                                if (root.pendingRemoveName === root.activeName)
                                                    lifecycleAction.run(["remove", root.activeName])
                                                else
                                                    root.pendingRemoveName = root.activeName
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Empty detail when no containers selected on overview
                        Item {
                            visible: root.studioView === "overview" && root.selectedContainer === null
                            Layout.fillWidth: true
                            Layout.preferredHeight: 360

                            EmptyState {
                                anchors.centerIn: parent
                                theme: root.themeColors
                                tablerIcon: "package"
                                title: root.runtimeAvailable ? I18n.t("containers.select_or_create") : I18n.t("containers.runtime_not_found")
                                subtitle: root.runtimeAvailable
                                          ? "Use a aba 'Criar Distrobox' para provisionar uma distro Linux isolada."
                                          : "Instale podman ou docker para usar o gerenciador."
                            }
                        }

                        // VIEW 2: EXPORTS (Apps & Binaries)
                        ColumnLayout {
                            visible: root.studioView === "exports"
                            Layout.fillWidth: true
                            spacing: root.themeColors.spacingTokens.sm

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8

                                Rectangle {
                                    Layout.preferredWidth: backExpLbl.implicitWidth + 16
                                    Layout.preferredHeight: 26
                                    radius: root.themeColors.radiusSm
                                    color: root.cCard
                                    border.width: 1
                                    border.color: root.cBorder
                                    Text {
                                        id: backExpLbl
                                        anchors.centerIn: parent
                                        text: I18n.t("common.back")
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: root.studioView = "overview" }
                                }

                                Text {
                                    Layout.fillWidth: true
                                    text: I18n.t("containers.exports_of", { name: root.activeName })
                                    color: root.cForeground
                                    elide: Text.ElideRight
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.body
                                    font.weight: Font.DemiBold
                                }

                                Text {
                                    visible: exportsQuery.running || exportAction.busy
                                    text: exportsQuery.running ? I18n.t("common.loading") : I18n.t("common.applying")
                                    color: root.cAccent
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                }
                            }

                            // Binary export input row
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 38
                                radius: root.themeColors.radiusSm
                                color: root.cCard
                                border.width: 1
                                border.color: binInput.activeFocus ? root.cAccent : root.cBorder

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: 6
                                    spacing: 8

                                    TextInput {
                                        id: binInput
                                        Layout.fillWidth: true
                                        text: root.binaryInputText
                                        onTextChanged: root.binaryInputText = text
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        verticalAlignment: TextInput.AlignVCenter
                                        clip: true
                                        Keys.onEscapePressed: root.searchFocusRequested()
                                        Keys.onReturnPressed: {
                                            const b = root.binaryInputText.trim()
                                            if (b.length > 0 && !exportAction.busy) {
                                                exportAction.run(["export-bin", root.activeName, b])
                                                root.binaryInputText = ""
                                            }
                                        }

                                        Text {
                                            visible: binInput.text.length === 0
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: "Exportar binário (ex: nvim, btop ou /usr/bin/htop)"
                                            color: root.cSecondary
                                            font: binInput.font
                                        }
                                    }

                                    Rectangle {
                                        readonly property bool canExport: root.binaryInputText.trim().length > 0 && !exportAction.busy
                                        Layout.preferredWidth: expBinLbl.implicitWidth + 16
                                        Layout.preferredHeight: 24
                                        radius: 12
                                        color: parent.canExport
                                               ? root.themeColors.withAlpha(root.cAccent, 0.24)
                                               : root.themeColors.withAlpha(root.cSecondary, 0.10)
                                        Text {
                                            id: expBinLbl
                                            anchors.centerIn: parent
                                            text: "Exportar bin"
                                            color: parent.canExport ? root.cAccent : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: 10
                                            font.weight: Font.DemiBold
                                        }
                                        HoverHandler { enabled: parent.canExport; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            enabled: parent.canExport
                                            onTapped: {
                                                const b = root.binaryInputText.trim()
                                                exportAction.run(["export-bin", root.activeName, b])
                                                root.binaryInputText = ""
                                            }
                                        }
                                    }
                                }
                            }

                            // Exported Binaries list
                            ColumnLayout {
                                visible: root.exportBinaries.length > 0
                                Layout.fillWidth: true
                                spacing: 4

                                Text {
                                    text: "Binários exportados (" + root.exportBinaries.length + ")"
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    font.weight: Font.DemiBold
                                }

                                Repeater {
                                    model: root.exportBinaries
                                    delegate: Rectangle {
                                        id: binRow
                                        required property var modelData
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 34
                                        radius: root.themeColors.radiusSm
                                        color: root.cCard
                                        border.width: 1
                                        border.color: root.cBorder

                                        RowLayout {
                                            anchors.fill: parent
                                            anchors.margins: 8
                                            spacing: 8
                                            Text {
                                                text: String(binRow.modelData?.name ?? "")
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.caption
                                                font.weight: Font.DemiBold
                                            }
                                            Text {
                                                Layout.fillWidth: true
                                                text: String(binRow.modelData?.sourcePath ?? "")
                                                color: root.cSecondary
                                                elide: Text.ElideMiddle
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                            }
                                            Rectangle {
                                                Layout.preferredWidth: unbLbl.implicitWidth + 12
                                                Layout.preferredHeight: 22
                                                radius: 11
                                                color: root.themeColors.withAlpha(root.cRed, 0.14)
                                                Text {
                                                    id: unbLbl
                                                    anchors.centerIn: parent
                                                    text: "Remover"
                                                    color: root.cRed
                                                    font.family: root.themeColors.fontFamily
                                                    font.pixelSize: 10
                                                }
                                                HoverHandler { enabled: !exportAction.busy; cursorShape: Qt.PointingHandCursor }
                                                TapHandler {
                                                    enabled: !exportAction.busy
                                                    onTapped: exportAction.run([
                                                        "unexport-bin",
                                                        root.activeName,
                                                        String(binRow.modelData?.sourcePath ?? binRow.modelData?.exportedPath ?? "")
                                                    ])
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Desktop Apps list
                            Text {
                                text: "Aplicativos (.desktop) no container (" + root.exportApps.length + ")"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: Font.DemiBold
                            }

                            Repeater {
                                model: root.exportApps
                                delegate: Rectangle {
                                    id: appRow
                                    required property var modelData
                                    readonly property bool isExported: Boolean(appRow.modelData?.exported)

                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 44
                                    radius: root.themeColors.radiusSm
                                    color: root.cCard
                                    border.width: 1
                                    border.color: appRow.isExported
                                                  ? root.themeColors.withAlpha(root.cGreen, 0.40)
                                                  : root.cBorder

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.margins: 8
                                        spacing: 8

                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: 1
                                            Text {
                                                Layout.fillWidth: true
                                                text: String(appRow.modelData?.name ?? "")
                                                color: root.cForeground
                                                elide: Text.ElideRight
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.typeTokens.caption
                                                font.weight: Font.DemiBold
                                            }
                                            Text {
                                                Layout.fillWidth: true
                                                text: String(appRow.modelData?.exec ?? "")
                                                color: root.cSecondary
                                                elide: Text.ElideMiddle
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                            }
                                        }

                                        Rectangle {
                                            Layout.preferredWidth: runAppLbl.implicitWidth + 12
                                            Layout.preferredHeight: 24
                                            radius: 12
                                            color: root.themeColors.withAlpha(root.cSecondary, 0.14)
                                            Text {
                                                id: runAppLbl
                                                anchors.centerIn: parent
                                                text: "Executar"
                                                color: root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                            }
                                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: root.launchExportedApp(appRow.modelData) }
                                        }

                                        Rectangle {
                                            Layout.preferredWidth: togAppLbl.implicitWidth + 14
                                            Layout.preferredHeight: 24
                                            radius: 12
                                            color: appRow.isExported
                                                   ? root.themeColors.withAlpha(root.cRed, 0.15)
                                                   : root.themeColors.withAlpha(root.cAccent, 0.20)
                                            Text {
                                                id: togAppLbl
                                                anchors.centerIn: parent
                                                text: appRow.isExported ? "Desexportar" : "Exportar"
                                                color: appRow.isExported ? root.cRed : root.cAccent
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                                font.weight: Font.DemiBold
                                            }
                                            HoverHandler { enabled: !exportAction.busy; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                enabled: !exportAction.busy
                                                onTapped: exportAction.run([
                                                    appRow.isExported ? "unexport-app" : "export-app",
                                                    root.activeName,
                                                    String(appRow.modelData?.desktopPath ?? "")
                                                ])
                                            }
                                        }
                                    }
                                }
                            }

                            EmptyState {
                                visible: !exportsQuery.running && root.exportApps.length === 0
                                Layout.fillWidth: true
                                Layout.preferredHeight: 160
                                theme: root.themeColors
                                tablerIcon: "package"
                                title: "Nenhum aplicativo encontrado"
                                subtitle: "Instale apps gráficos dentro do container para exportá-los ao menu."
                            }
                        }

                        // VIEW 3: CREATE / CLONE DISTROBOX
                        ColumnLayout {
                            visible: root.studioView === "create"
                            Layout.fillWidth: true
                            spacing: root.themeColors.spacingTokens.sm

                            // Banner when Distrobox not yet installed
                            Rectangle {
                                visible: !root.distroboxAvailable
                                Layout.fillWidth: true
                                Layout.preferredHeight: setupCol.implicitHeight + 20
                                radius: root.themeColors.radiusMd
                                color: root.themeColors.withAlpha(root.cAccent, 0.12)
                                border.width: 1
                                border.color: root.themeColors.withAlpha(root.cAccent, 0.42)

                                ColumnLayout {
                                    id: setupCol
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    spacing: 8

                                    Text {
                                        Layout.fillWidth: true
                                        text: bundleAction.busy
                                              ? "Instalando Distrobox automaticamente…"
                                              : "Distrobox ainda não instalado"
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.body
                                        font.weight: Font.DemiBold
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: bundleAction.busy
                                              ? "Baixando Distrobox 1.8.2.5 verificado por SHA-256 em ~/.local/share/lume-shell/distrobox-bundled…"
                                              : "O Lume baixa o Distrobox 1.8.2.5 automaticamente em ~/.local/share/lume-shell/distrobox-bundled (sem root)."
                                        color: root.cSecondary
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                    }
                                    Rectangle {
                                        Layout.preferredWidth: instLbl.implicitWidth + 20
                                        Layout.preferredHeight: 30
                                        radius: root.themeColors.radiusSm
                                        color: root.cAccent
                                        Text {
                                            id: instLbl
                                            anchors.centerIn: parent
                                            text: bundleAction.busy
                                                  ? "Baixando Distrobox…"
                                                  : (root.autoInstallAttempted ? "Tentar instalar novamente" : "Instalar Distrobox no Usuário")
                                            color: root.themeColors.backgroundOpaque
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.caption
                                            font.weight: Font.DemiBold
                                        }
                                        HoverHandler { enabled: !bundleAction.busy; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            enabled: !bundleAction.busy
                                            onTapped: bundleAction.run(["install-distrobox"])
                                        }
                                    }
                                }
                            }

                            // Clone mode notice
                            Rectangle {
                                visible: root.cloneSourceName.length > 0
                                Layout.fillWidth: true
                                Layout.preferredHeight: 34
                                radius: root.themeColors.radiusSm
                                color: root.themeColors.withAlpha(root.cAccent, 0.14)
                                border.width: 1
                                border.color: root.themeColors.withAlpha(root.cAccent, 0.40)

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: 8
                                    Text {
                                        Layout.fillWidth: true
                                        text: "Clonando container: " + root.cloneSourceName
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        font.weight: Font.DemiBold
                                    }
                                    Rectangle {
                                        Layout.preferredWidth: newInsteadLbl.implicitWidth + 12
                                        Layout.preferredHeight: 22
                                        radius: 11
                                        color: root.cCard
                                        Text {
                                            id: newInsteadLbl
                                            anchors.centerIn: parent
                                            text: "Criar do zero"
                                            color: root.cAccent
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: 10
                                        }
                                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: {
                                                root.cloneSourceName = ""
                                                root.createName = ""
                                            }
                                        }
                                    }
                                }
                            }

                            // Distro presets (when creating new)
                            ColumnLayout {
                                visible: root.cloneSourceName.length === 0
                                Layout.fillWidth: true
                                spacing: 6

                                Text {
                                    text: "Distro sugerida"
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    font.weight: Font.DemiBold
                                }

                                Flow {
                                    Layout.fillWidth: true
                                    spacing: 6

                                    Repeater {
                                        model: root.recommendedDistros
                                        delegate: Rectangle {
                                            id: presetChip
                                            required property var modelData
                                            readonly property string pImg: String(presetChip.modelData?.image ?? "")
                                            readonly property bool isChosen: root.createImage === presetChip.pImg
                                            readonly property bool isLocal: root.isImageDownloaded(presetChip.pImg)

                                            width: chipRow.implicitWidth + 16
                                            height: 28
                                            radius: 14
                                            color: presetChip.isChosen
                                                   ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                                   : (chipHover.hovered ? root.cCardHover : root.cCard)
                                            border.width: 1
                                            border.color: presetChip.isChosen
                                                          ? root.cAccent
                                                          : root.cBorder

                                            Row {
                                                id: chipRow
                                                anchors.centerIn: parent
                                                spacing: 5
                                                Rectangle {
                                                    width: 8; height: 8; radius: 4
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    color: String(presetChip.modelData?.color ?? root.cAccent)
                                                }
                                                Text {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    text: String(presetChip.modelData?.label ?? "") + (presetChip.isLocal ? " ✓" : "")
                                                    color: root.cForeground
                                                    font.family: root.themeColors.fontFamily
                                                    font.pixelSize: root.themeColors.typeTokens.meta
                                                    font.weight: presetChip.isChosen ? Font.DemiBold : Font.Normal
                                                }
                                            }
                                            HoverHandler { id: chipHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                onTapped: {
                                                    root.createImage = presetChip.pImg
                                                    if (root.createName.trim().length === 0)
                                                        root.createName = String(presetChip.modelData?.distroId ?? "box") + "-box"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Container Name field
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 4

                                Text {
                                    text: "Nome do container"
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    font.weight: Font.DemiBold
                                }

                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 34
                                    radius: root.themeColors.radiusSm
                                    color: root.cCard
                                    border.width: 1
                                    border.color: nameField.activeFocus
                                                  ? root.cAccent
                                                  : (root.createName.length > 0 && !root.validName(root.createName) ? root.cRed : root.cBorder)

                                    TextInput {
                                        id: nameField
                                        anchors.fill: parent
                                        anchors.margins: 8
                                        text: root.createName
                                        onTextChanged: root.createName = text
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        verticalAlignment: TextInput.AlignVCenter
                                        clip: true
                                        Keys.onEscapePressed: root.searchFocusRequested()
                                        Keys.onReturnPressed: root.launchCreateOrClone()

                                        Text {
                                            visible: nameField.text.length === 0
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: "ex: arch-dev ou ubuntu-work"
                                            color: root.cSecondary
                                            font: nameField.font
                                        }
                                    }
                                }
                            }

                            // Image URL field (when not cloning)
                            ColumnLayout {
                                visible: root.cloneSourceName.length === 0
                                Layout.fillWidth: true
                                spacing: 4

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 8

                                    Text {
                                        Layout.fillWidth: true
                                        text: "Imagem OCI"
                                        color: root.cSecondary
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.meta
                                        font.weight: Font.DemiBold
                                    }

                                    Rectangle {
                                        visible: root.distroboxAvailable
                                        Layout.preferredWidth: catBtnLbl.implicitWidth + 14
                                        Layout.preferredHeight: 22
                                        radius: 11
                                        color: catHover.hovered ? root.cCardHover : root.cCard
                                        border.width: 1
                                        border.color: root.cBorder

                                        Text {
                                            id: catBtnLbl
                                            anchors.centerIn: parent
                                            text: compatAction.busy
                                                  ? "Buscando catálogo…"
                                                  : (root.compatibleImages.length > 0 ? "Atualizar catálogo" : "Carregar catálogo Distrobox")
                                            color: root.cAccent
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: 10
                                            font.weight: Font.DemiBold
                                        }
                                        HoverHandler { id: catHover; enabled: !compatAction.busy; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            enabled: !compatAction.busy
                                            onTapped: compatAction.run(["compatibility"])
                                        }
                                    }
                                }

                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 34
                                    radius: root.themeColors.radiusSm
                                    color: root.cCard
                                    border.width: 1
                                    border.color: imageField.activeFocus ? root.cAccent : root.cBorder

                                    TextInput {
                                        id: imageField
                                        anchors.fill: parent
                                        anchors.margins: 8
                                        text: root.createImage
                                        onTextChanged: root.createImage = text
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.typeTokens.caption
                                        verticalAlignment: TextInput.AlignVCenter
                                        clip: true
                                        Keys.onEscapePressed: root.searchFocusRequested()
                                    }
                                }

                                Flow {
                                    visible: root.matchingCompatImages.length > 0
                                    Layout.fillWidth: true
                                    spacing: 4

                                    Repeater {
                                        model: root.matchingCompatImages
                                        delegate: Rectangle {
                                            id: tagChip
                                            required property var modelData
                                            readonly property string tagImg: String(tagChip.modelData ?? "")
                                            readonly property bool isChosen: root.createImage === tagChip.tagImg

                                            width: tagLbl.implicitWidth + 14
                                            height: 22
                                            radius: 11
                                            color: tagChip.isChosen
                                                   ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                                   : (tagHover.hovered ? root.cCardHover : root.cCard)
                                            border.width: 1
                                            border.color: tagChip.isChosen ? root.cAccent : root.cBorder

                                            Text {
                                                id: tagLbl
                                                anchors.centerIn: parent
                                                text: tagChip.tagImg + (root.isImageDownloaded(tagChip.tagImg) ? " ✓" : "")
                                                color: tagChip.isChosen ? root.cAccent : root.cSecondary
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 10
                                            }
                                            HoverHandler { id: tagHover; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                onTapped: root.createImage = tagChip.tagImg
                                            }
                                        }
                                    }
                                }
                            }

                            // Options flags (systemd, NVIDIA, no-entry)
                            Flow {
                                visible: root.cloneSourceName.length === 0
                                Layout.fillWidth: true
                                spacing: 8

                                Repeater {
                                    model: [
                                        { key: "init", label: "systemd (--init)", value: root.createInit },
                                        { key: "nvidia", label: "NVIDIA (--nvidia)", value: root.createNvidia },
                                        { key: "no-entry", label: "Ocultar apps (--no-entry)", value: root.createNoEntry }
                                    ]
                                    delegate: Rectangle {
                                        id: flagChip
                                        required property var modelData
                                        readonly property bool on: Boolean(flagChip.modelData?.value)

                                        width: flagLbl.implicitWidth + 18
                                        height: 28
                                        radius: 14
                                        color: flagChip.on
                                               ? root.themeColors.withAlpha(root.cAccent, 0.20)
                                               : root.cCard
                                        border.width: 1
                                        border.color: flagChip.on ? root.cAccent : root.cBorder

                                        Text {
                                            id: flagLbl
                                            anchors.centerIn: parent
                                            text: (flagChip.on ? "✓ " : "") + String(flagChip.modelData?.label ?? "")
                                            color: flagChip.on ? root.cAccent : root.cForeground
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.meta
                                        }
                                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: {
                                                const k = String(flagChip.modelData?.key ?? "")
                                                if (k === "init") root.createInit = !root.createInit
                                                else if (k === "nvidia") root.createNvidia = !root.createNvidia
                                                else if (k === "no-entry") root.createNoEntry = !root.createNoEntry
                                            }
                                        }
                                    }
                                }
                            }

                            // Submit Create / Clone button
                            Rectangle {
                                readonly property bool canSubmit: root.distroboxAvailable
                                    && root.validName(root.createName)
                                    && (root.cloneSourceName.length > 0 || root.createImage.trim().length > 0)

                                Layout.preferredWidth: submitLbl.implicitWidth + 28
                                Layout.preferredHeight: 34
                                radius: root.themeColors.radiusSm
                                color: parent.canSubmit
                                       ? root.cAccent
                                       : root.themeColors.withAlpha(root.cSecondary, 0.16)

                                Text {
                                    id: submitLbl
                                    anchors.centerIn: parent
                                    text: root.cloneSourceName.length > 0 ? "Clonar no Terminal" : "Criar Distrobox no Terminal"
                                    color: parent.canSubmit ? root.themeColors.backgroundOpaque : root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    font.weight: Font.DemiBold
                                }
                                HoverHandler { enabled: parent.canSubmit; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    enabled: parent.canSubmit
                                    onTapped: root.launchCreateOrClone()
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

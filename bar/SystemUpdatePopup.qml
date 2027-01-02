pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.components
import qs.services

BarPopupWindow {
    id: root

    property var repoData: ({})
    property var aurData: ({})
    property var flatpakData: ({})
    property var brewData: ({})
    property var appImageData: ({})
    property bool showPackages: false
    property bool showAllBackends: false
    property bool updateRunning: false
    property string updateMessage: ""
    property bool updateSucceeded: false
    property int updateStage: 0
    property int updateStageCount: 0
    property int updateProgress: -1
    property bool rebootRequired: false
    property string logActionError: ""

    signal refreshRequested()
    signal refreshIfStaleRequested()
    signal updateRequested(string backend)
    signal terminalUpdateRequested(string backend)

    CommandAction {
        id: openLogAction
        baseCommand: ["python3", "-B", Quickshell.shellDir + "/scripts/update-log.py"]
        fallbackError: I18n.t("updates.log_open_error")
        onSucceeded: root.logActionError = ""
        onFailed: root.logActionError = I18n.t("updates.log_open_error_prefix", { error: error })
    }

    readonly property int repoCount: Number(repoData?.count ?? 0)
    readonly property int aurCount: Number(aurData?.count ?? 0)
    readonly property int flatpakCount: Number(flatpakData?.count ?? 0)
    readonly property int brewCount: Number(brewData?.count ?? 0)
    readonly property int appImageCount: Number(appImageData?.count ?? 0)
    readonly property int totalCount: repoCount + aurCount + flatpakCount + brewCount + appImageCount

    function backendSubtitle(data, fallback) {
        const status = String(data?.status ?? "")
        if (status === "timeout") return I18n.t("updates.backend_timeout")
        if (status === "error") return I18n.t("updates.backend_error")
        return fallback
    }

    readonly property var backendSpecs: [
        {
            id: "repo", title: I18n.t("updates.repo.title"),
            subtitle: root.backendSubtitle(root.repoData, I18n.t("updates.repo.subtitle")),
            icon: "package", accent: root.theme.primary, data: root.repoData, count: root.repoCount
        },
        {
            id: "aur", title: "AUR",
            subtitle: root.backendSubtitle(root.aurData, I18n.t("updates.aur.subtitle")),
            icon: "bar-code", accent: root.theme.pink, data: root.aurData, count: root.aurCount
        },
        {
            id: "flatpak", title: "Flatpak",
            subtitle: root.backendSubtitle(root.flatpakData, I18n.t("updates.flatpak.subtitle")),
            icon: "package", accent: root.theme.cyan, data: root.flatpakData, count: root.flatpakCount
        },
        {
            id: "brew", title: "Homebrew",
            subtitle: root.backendSubtitle(root.brewData, I18n.t("updates.brew.subtitle")),
            icon: "bar-coffee", accent: root.theme.orange, data: root.brewData, count: root.brewCount
        },
        {
            id: "appimage", title: "AppImages",
            subtitle: root.backendSubtitle(root.appImageData, "Gear Lever"),
            icon: "bar-file", accent: root.theme.orange, data: root.appImageData, count: root.appImageCount
        }
    ]

    function backendIsAlert(spec) {
        const status = String(spec?.data?.status ?? "")
        return status === "timeout" || status === "error"
    }

    readonly property bool hasUpdateError: !root.updateRunning && root.updateMessage.length > 0 && !root.updateSucceeded
    readonly property bool hasBackendAlerts: root.activeBackendSpecs.some(spec => root.backendIsAlert(spec))
    readonly property bool hasAnyAlertState: root.hasUpdateError || (root.totalCount === 0 && root.hasBackendAlerts)

    readonly property var activeBackendSpecs: backendSpecs.filter(
        spec => spec.count > 0 || root.backendIsAlert(spec)
    )
    readonly property var idleBackendNames: backendSpecs
        .filter(spec => spec.count === 0 && !root.backendIsAlert(spec))
        .map(spec => spec.title)
    readonly property var visibleBackendSpecs:
        (root.showAllBackends || root.activeBackendSpecs.length === 0)
        ? root.backendSpecs
        : root.activeBackendSpecs

    readonly property string breakdownText: {
        const parts = []
        if (repoCount > 0) parts.push(repoCount + " Repo")
        if (aurCount > 0) parts.push(aurCount + " AUR")
        if (flatpakCount > 0) parts.push(flatpakCount + " Flatpak")
        if (brewCount > 0) parts.push(brewCount + " Brew")
        if (appImageCount > 0) parts.push(appImageCount + " AppImage")
        return parts.join(" · ")
    }

    readonly property color heroAccent: {
        if (root.updateRunning) return root.theme.updateAccent
        if (root.hasUpdateError) return root.theme.red
        if (root.rebootRequired) return root.theme.yellow
        if (root.totalCount > 0) return root.theme.primary
        if (root.hasBackendAlerts) return root.theme.yellow
        return root.theme.green
    }

    readonly property var packageRows: {
        const rows = []
        const append = (label, accent, data) => {
            const items = data?.items ?? []
            for (let i = 0; i < items.length; i++) {
                rows.push({
                    "backend": label,
                    "accent": accent,
                    "text": String(items[i] ?? "")
                })
            }
        }
        append("Repo", theme.primary, repoData)
        append("AUR", theme.pink, aurData)
        append("Flatpak", theme.cyan, flatpakData)
        append("Brew", theme.orange, brewData)
        append("AppImage", theme.orange, appImageData)
        return rows
    }

    popupWidth: 348
    popupHeight: contentColumn.implicitHeight + root.theme.popupInsets.standard * 2
    topGap: root.theme.popupInsets.smallPlus
    align: "center"
    visible: false
    grabFocus: true

    onVisibleChanged: {
        if (visible) {
            root.logActionError = ""
            card.forceActiveFocus()
            if (!root.updateRunning)
                root.refreshIfStaleRequested()
        }
    }

    function statusText(data, count) {
        const status = String(data?.status ?? "")
        if (status === "timeout") return I18n.t("updates.status_timeout")
        if (status === "error") return I18n.t("updates.status_error")
        if (count === 0) return "ok"
        return String(count)
    }

    function statusColor(data, count, accent) {
        const status = String(data?.status ?? "")
        if (status === "timeout") return theme.yellow
        if (status === "error") return theme.red
        if (count === 0) return theme.green
        return accent
    }

    PopupCard {
        id: card
        theme: root.theme
        cardColor: root.theme.background
        opened: root.visible
        anchors.fill: parent

        Keys.onEscapePressed: root.visible = false

        Column {
            id: contentColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: root.theme.popupInsets.standard
            spacing: root.theme.spacingTokens.md

            // Hero summary card
            Rectangle {
                width: parent.width
                height: heroCol.implicitHeight + 24
                radius: root.theme.radiusLg
                color: root.theme.adaptiveCardSurface
                border.width: 1
                border.color: root.theme.withAlpha(
                    root.heroAccent,
                    (root.totalCount > 0 || root.updateRunning || root.rebootRequired || root.hasAnyAlertState)
                        ? 0.35 : 0.22
                )

                Column {
                    id: heroCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 12
                    spacing: 10

                    RowLayout {
                        width: parent.width
                        spacing: 10

                        Rectangle {
                            Layout.preferredWidth: 36
                            Layout.preferredHeight: 36
                            Layout.alignment: Qt.AlignVCenter
                            radius: root.theme.radiusMd
                            color: root.theme.withAlpha(root.heroAccent, 0.16)

                            TablerIcon {
                                anchors.centerIn: parent
                                width: root.theme.iconTokens.lgPlus
                                height: root.theme.iconTokens.lgPlus
                                iconName: root.updateRunning ? "bar-refresh"
                                          : (root.hasUpdateError ? "close"
                                             : (root.totalCount === 0 && !root.hasBackendAlerts ? "circle-check" : "bar-refresh"))
                                iconColor: root.heroAccent

                                RotationAnimation on rotation {
                                    running: root.updateRunning && root.theme.qmlAnimationsEnabled
                                    from: 0
                                    to: 360
                                    duration: 900
                                    loops: Animation.Infinite
                                }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignVCenter
                            spacing: 1

                            Text {
                                Layout.fillWidth: true
                                text: root.updateRunning
                                      ? I18n.t("updates.updating_title")
                                      : (root.hasUpdateError
                                         ? I18n.t("updates.failed_subtitle")
                                         : (root.totalCount === 0
                                            ? (root.hasBackendAlerts ? I18n.t("updates.partial_check") : I18n.t("updates.all_up_to_date"))
                                            : (root.totalCount === 1
                                               ? I18n.t("updates.one_available")
                                               : I18n.t("updates.many_available", { count: root.totalCount }))))
                                color: root.theme.foreground
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.titleMedium
                                font.weight: Font.Bold
                                elide: Text.ElideRight
                            }

                            Text {
                                Layout.fillWidth: true
                                text: root.updateRunning
                                      ? (root.updateMessage.length > 0 ? root.updateMessage : I18n.t("updates.preparing"))
                                      : (root.hasUpdateError
                                         ? root.updateMessage
                                         : (root.breakdownText.length > 0
                                            ? root.breakdownText
                                            : (root.hasBackendAlerts
                                               ? I18n.t("updates.some_failed")
                                               : I18n.t("updates.up_to_date_sub"))))
                                color: root.hasUpdateError ? root.theme.red : root.theme.textMuted
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.meta
                                wrapMode: root.hasUpdateError ? Text.Wrap : Text.NoWrap
                                maximumLineCount: root.hasUpdateError ? 3 : 1
                                elide: Text.ElideRight
                            }
                        }

                        PopupIconButton {
                            id: refreshButton
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 28
                            Layout.alignment: Qt.AlignVCenter
                            opacity: enabled ? 1 : 0.4
                            radius: root.theme.radiusSm
                            theme: root.theme
                            tablerIcon: "bar-refresh"
                            iconPixelSize: root.theme.iconTokens.md
                            normalBackground: root.theme.glassCardSurface
                            hoverBackground: root.theme.glassHoverSurface
                            normalForeground: root.theme.primary
                            hoverForeground: root.theme.primary
                            enabled: !root.updateRunning
                            onClicked: root.refreshRequested()
                        }
                    }

                    Column {
                        width: parent.width
                        spacing: 5
                        visible: root.updateRunning && root.updateStageCount > 0

                        RowLayout {
                            width: parent.width

                            Text {
                                Layout.fillWidth: true
                                text: I18n.t("updates.stage", { stage: root.updateStage, total: root.updateStageCount })
                                color: root.theme.offWhite
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.meta
                                font.weight: Font.Medium
                            }

                            Text {
                                visible: root.updateProgress >= 0
                                text: root.updateProgress + "%"
                                color: root.theme.primary
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.meta
                                font.weight: Font.Bold
                            }
                        }

                        Rectangle {
                            width: parent.width
                            height: 6
                            radius: height / 2
                            color: root.theme.surfaceVariant
                            clip: true

                            Rectangle {
                                width: parent.width * Math.max(0, Math.min(1,
                                    root.updateProgress >= 0
                                        ? ((root.updateStage - 1 + root.updateProgress / 100)
                                           / root.updateStageCount)
                                        : (root.updateStage / root.updateStageCount)))
                                height: parent.height
                                radius: parent.radius
                                color: root.theme.updateAccent

                                Behavior on width {
                                    enabled: root.theme.qmlAnimationsEnabled
                                    NumberAnimation {
                                        duration: root.theme.motionMedium
                                        easing.type: root.theme.motionEasing
                                    }
                                }
                            }
                        }
                    }

                    // Compact success/result pill when idle and last run succeeded
                    RowLayout {
                        width: parent.width
                        spacing: 6
                        visible: !root.updateRunning && root.updateMessage.length > 0 && root.updateSucceeded

                        TablerIcon {
                            Layout.preferredWidth: 14
                            Layout.preferredHeight: 14
                            iconName: "circle-check"
                            iconColor: root.theme.green
                        }

                        Text {
                            Layout.fillWidth: true
                            text: root.updateMessage
                            color: root.theme.green
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.typeTokens.meta
                            wrapMode: Text.Wrap
                            maximumLineCount: 2
                            elide: Text.ElideRight
                        }
                    }
                }
            }

            // Reboot warning banner
            Rectangle {
                width: parent.width
                height: Math.max(32, rebootRow.implicitHeight + 12)
                radius: root.theme.radiusMd
                visible: root.rebootRequired
                color: root.theme.withAlpha(root.theme.yellow, 0.14)
                border.width: 1
                border.color: root.theme.withAlpha(root.theme.yellow, 0.42)

                RowLayout {
                    id: rebootRow
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8

                    TablerIcon {
                        Layout.preferredWidth: 15
                        Layout.preferredHeight: 15
                        iconName: "bar-refresh"
                        iconColor: root.theme.yellow
                    }

                    Text {
                        Layout.fillWidth: true
                        text: I18n.t("updates.reboot_banner")
                        color: root.theme.yellow
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                }
            }

            // Unified backends card
            Rectangle {
                width: parent.width
                height: backendCol.implicitHeight + 8
                radius: root.theme.radiusLg
                color: root.theme.adaptiveCardSurface
                border.width: 1
                border.color: root.theme.adaptiveCardBorder

                Column {
                    id: backendCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 4
                    spacing: 2

                    Repeater {
                        model: root.visibleBackendSpecs

                        delegate: UpdateBackendRow {
                            required property var modelData
                            width: backendCol.width
                            theme: root.theme
                            tablerIcon: modelData.icon
                            title: modelData.title
                            subtitle: modelData.subtitle
                            accentColor: modelData.accent
                            statusText: root.statusText(modelData.data, modelData.count)
                            statusColor: root.statusColor(modelData.data, modelData.count, modelData.accent)
                            statusAlert: root.backendIsAlert(modelData)
                            hasPending: modelData.count > 0
                            actionEnabled: !root.updateRunning
                            onRunRequested: root.updateRequested(modelData.id)
                        }
                    }
                }
            }

            // Collapsed summary line for up-to-date backends
            Rectangle {
                width: parent.width
                height: 26
                radius: root.theme.radiusSm
                visible: root.activeBackendSpecs.length > 0 && root.idleBackendNames.length > 0
                color: idleToggleHover.hovered ? root.theme.withAlpha(root.theme.surfaceHover, 0.45) : "transparent"

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 6
                    anchors.rightMargin: 6
                    spacing: 6

                    TablerIcon {
                        Layout.preferredWidth: 13
                        Layout.preferredHeight: 13
                        iconName: "circle-check"
                        iconColor: root.theme.green
                    }

                    Text {
                        Layout.fillWidth: true
                        text: root.showAllBackends
                              ? I18n.t("updates.hide_idle")
                              : I18n.t("updates.idle_prefix", { names: root.idleBackendNames.join(" · ") })
                        color: root.theme.textMuted
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        elide: Text.ElideRight
                    }

                    Text {
                        text: root.showAllBackends ? I18n.t("common.less") : I18n.t("common.more")
                        color: root.theme.primary
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                    }
                }

                HoverHandler { id: idleToggleHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: root.showAllBackends = !root.showAllBackends }
            }

            // Primary CTA
            Rectangle {
                width: parent.width
                height: 36
                radius: root.theme.radiusMd
                readonly property bool canUpdateAll: !root.updateRunning && root.totalCount > 0
                opacity: canUpdateAll ? 1 : 0.45
                color: canUpdateAll && updateAllHover.hovered
                       ? root.theme.withAlpha(root.theme.primary, 0.30)
                       : root.theme.withAlpha(root.theme.primary, 0.18)
                border.width: 1
                border.color: root.theme.withAlpha(root.theme.primary, 0.55)

                Row {
                    anchors.centerIn: parent
                    spacing: 8

                    TablerIcon {
                        width: root.theme.iconTokens.md
                        height: root.theme.iconTokens.md
                        iconName: "bar-refresh"
                        iconColor: root.theme.primary
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Text {
                        text: root.updateRunning
                              ? I18n.t("updates.updating")
                              : (root.totalCount > 0 ? I18n.t("updates.update_all") : I18n.t("updates.up_to_date_btn"))
                        color: root.theme.primary
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                        font.weight: Font.Bold
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                HoverHandler {
                    id: updateAllHover
                    cursorShape: (!root.updateRunning && root.totalCount > 0) ? Qt.PointingHandCursor : Qt.ArrowCursor
                }
                TapHandler {
                    enabled: !root.updateRunning && root.totalCount > 0
                    onTapped: root.updateRequested("all")
                }
            }

            // Compact secondary action bar (3 balanced items)
            RowLayout {
                width: parent.width
                spacing: 6

                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 30
                    radius: root.theme.radiusSm
                    color: root.showPackages
                           ? root.theme.withAlpha(root.theme.primary, 0.14)
                           : (packagesHover.hovered ? root.theme.glassHoverSurface : root.theme.glassCardSurface)
                    border.width: 1
                    border.color: root.showPackages
                                  ? root.theme.withAlpha(root.theme.primary, 0.4)
                                  : root.theme.borderSubtle

                    Text {
                        anchors.centerIn: parent
                        width: parent.width - 12
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideRight
                        text: root.showPackages
                              ? I18n.t("common.hide")
                              : I18n.t("updates.packages_count", { count: root.packageRows.length })
                        color: root.showPackages ? root.theme.primary : root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                    }

                    HoverHandler { id: packagesHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: root.showPackages = !root.showPackages }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 30
                    radius: root.theme.radiusSm
                    opacity: root.updateRunning ? 0.4 : 1
                    color: !root.updateRunning && termUpdateHover.hovered
                           ? root.theme.glassHoverSurface
                           : root.theme.glassCardSurface
                    border.width: 1
                    border.color: root.theme.borderSubtle

                    Text {
                        anchors.centerIn: parent
                        width: parent.width - 12
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideRight
                        text: I18n.t("common.terminal")
                        color: root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                    }

                    HoverHandler {
                        id: termUpdateHover
                        cursorShape: root.updateRunning ? Qt.ArrowCursor : Qt.PointingHandCursor
                    }
                    TapHandler {
                        enabled: !root.updateRunning
                        onTapped: {
                            root.terminalUpdateRequested("all")
                            root.visible = false
                        }
                    }
                }

                Rectangle {
                    readonly property bool logEnabled: !openLogAction.busy && (root.updateRunning || root.updateMessage.length > 0)
                    Layout.fillWidth: true
                    Layout.preferredHeight: 30
                    radius: root.theme.radiusSm
                    opacity: logEnabled ? 1 : 0.4
                    color: logEnabled && progressLogHover.hovered
                           ? root.theme.glassHoverSurface
                           : root.theme.glassCardSurface
                    border.width: 1
                    border.color: root.theme.borderSubtle

                    Text {
                        anchors.centerIn: parent
                        width: parent.width - 12
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideRight
                        text: root.updateRunning ? I18n.t("common.view_log") : I18n.t("common.log")
                        color: root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                    }

                    HoverHandler {
                        id: progressLogHover
                        cursorShape: (openLogAction.busy || !(root.updateRunning || root.updateMessage.length > 0))
                                     ? Qt.ArrowCursor : Qt.PointingHandCursor
                    }
                    TapHandler {
                        enabled: !openLogAction.busy && (root.updateRunning || root.updateMessage.length > 0)
                        onTapped: openLogAction.run(["open"])
                    }
                }
            }

            Text {
                width: parent.width
                visible: root.logActionError.length > 0
                text: root.logActionError
                color: root.theme.red
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
                wrapMode: Text.Wrap
            }

            // Expandable package list drawer
            Rectangle {
                width: parent.width
                height: root.showPackages ? (root.packageRows.length === 0 ? 72 : 168) : 0
                visible: root.showPackages
                radius: root.theme.radiusMd
                color: root.theme.glassCardSurface
                border.width: 1
                border.color: root.theme.borderSubtle
                clip: true

                EmptyState {
                    anchors.centerIn: parent
                    visible: root.packageRows.length === 0
                    theme: root.theme
                    title: I18n.t("updates.no_pending")
                    titleColor: root.theme.surfaceVariantForeground
                    titleSize: root.theme.typeTokens.body
                }

                ListView {
                    id: packageList
                    anchors.fill: parent
                    anchors.margins: 8
                    visible: root.packageRows.length > 0
                    model: root.packageRows
                    spacing: 4
                    clip: true

                    WheelKinetic { scrollTarget: packageList }

                    delegate: RowLayout {
                        id: packageRow
                        required property var modelData
                        width: ListView.view.width
                        height: Math.max(24, pkgBadgeText.implicitHeight + 8)
                        spacing: 8

                        Rectangle {
                            Layout.preferredWidth: pkgBadgeText.implicitWidth + 10
                            Layout.preferredHeight: Math.max(18, pkgBadgeText.implicitHeight + 4)
                            Layout.alignment: Qt.AlignVCenter
                            radius: height / 2
                            color: root.theme.withAlpha(packageRow.modelData.accent, 0.16)

                            Text {
                                id: pkgBadgeText
                                anchors.centerIn: parent
                                text: packageRow.modelData.backend
                                color: packageRow.modelData.accent
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.meta
                                font.weight: Font.Bold
                            }
                        }

                        Text {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignVCenter
                            text: packageRow.modelData.text
                            color: root.theme.offWhite
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.typeTokens.meta
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }
    }

    Shortcut {
        sequence: "Escape"
        onActivated: root.visible = false
    }
}

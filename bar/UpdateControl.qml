import QtQuick
import qs.components
import qs.services
import "../services/UpdateAvailability.js" as UpdateAvailability

Item {
    id: root

    required property var theme
    property bool plain: false

    readonly property int updateCount: UpdateState.totalUpdates
    readonly property bool updating: UpdateState.updateRunning
    readonly property bool rebootRequired: UpdateState.rebootRequired
    readonly property bool available: UpdateAvailability.shouldShowIndicator(
        updateCount, updating) || rebootRequired

    function togglePopup() {
        updatePopup.visible = !updatePopup.visible
    }

    visible: available
    implicitWidth: available ? pill.implicitWidth : 0
    implicitHeight: root.theme.pillHeight

    Pill {
        id: pill
        anchors.fill: parent
        theme: root.theme
        plain: root.plain
        text: ""
        tablerIcon: "bar-refresh"
        iconSize: root.theme.barIconSize
        fontPixelSize: root.theme.iconTokens.lg
        spinning: root.updating && root.theme.qmlAnimationsEnabled
        textColor: root.updating ? root.theme.updateAccent : root.theme.surfaceForeground
        iconColor: root.updating || root.theme.hasFunctionalAccents
                   ? root.theme.updateAccent
                   : root.theme.surfaceForeground
        highlighted: updatePopup.visible || root.updating
        tooltipText: root.updating
            ? UpdateState.updateMessage
            : root.updateCount > 0
                ? (root.updateCount === 1
                   ? I18n.t("bar.updates.one")
                   : I18n.t("bar.updates.many", { count: root.updateCount }))
                  + (root.rebootRequired ? " · " + I18n.t("bar.updates.reboot_suffix") : "")
                : root.rebootRequired
                    ? I18n.t("bar.updates.reboot_only")
                    : I18n.t("bar.updates.title")

        mouseArea.onClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton)
                root.togglePopup()
        }
    }

    SystemUpdatePopup {
        id: updatePopup
        theme: root.theme
        target: pill
        repoData: UpdateState.repoData
        aurData: UpdateState.aurData
        flatpakData: UpdateState.flatpakData
        brewData: UpdateState.brewData
        appImageData: UpdateState.appImageData
        updateRunning: UpdateState.updateRunning
        updateMessage: UpdateState.updateMessage
        updateSucceeded: UpdateState.updateSucceeded
        updateStage: UpdateState.updateStage
        updateStageCount: UpdateState.updateStageCount
        updateProgress: UpdateState.updateProgress
        rebootRequired: UpdateState.rebootRequired

        onRefreshRequested: UpdateState.refreshUpdates()
        onRefreshIfStaleRequested: UpdateState.refreshIfStale()
        onUpdateRequested: function(backend) { UpdateState.startUpdate(backend) }
        onTerminalUpdateRequested: function(backend) { UpdateState.openInTerminal(backend) }
    }
}

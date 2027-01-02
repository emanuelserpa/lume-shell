import QtQuick
import qs.bar
import qs.components
import qs.services

Item {
    id: root

    required property var theme
    property bool plain: false

    implicitWidth: pill.implicitWidth
    implicitHeight: root.theme.pillHeight

    readonly property int notificationCount: NotificationState.count
    readonly property bool dnd: NotificationState.dnd
    readonly property bool hasCritical: NotificationState.hasCritical

    Pill {
        id: pill
        anchors.fill: parent
        theme: root.theme
        plain: root.plain
        text: ""
        tablerIcon: root.dnd ? "bell-off" : "bell"
        iconSize: root.theme.barIconSize
        fontPixelSize: root.theme.iconTokens.lg
        textColor: {
            if (root.hasCritical) return root.theme.red
            if (root.dnd) return root.theme.surfaceVariantForeground
            if (root.notificationCount > 0) return root.theme.notificationAccent
            return root.theme.offWhite
        }
        highlighted: notificationPopup.visible || recordingPopup.visible || root.hasCritical

        Rectangle {
            visible: root.notificationCount > 0 || root.hasCritical
            width: root.theme.spacingTokens.xsPlus
            height: width
            radius: width / 2
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.rightMargin: root.theme.spacingTokens.xs
            anchors.topMargin: root.theme.spacingTokens.tight
            color: root.hasCritical ? root.theme.red : root.theme.notificationAccent
        }

        tooltipText: {
            let text = I18n.t("bar.notifications.tooltip")
            if (root.notificationCount > 0)
                text = root.notificationCount === 1
                    ? I18n.t("bar.notifications.one")
                    : I18n.t("bar.notifications.many", { count: root.notificationCount })
            if (root.dnd)
                text += " · " + I18n.t("bar.notifications.dnd_suffix")
            return text
        }

        mouseArea.onClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton) {
                notificationPopup.toggle()
            } else if (mouse.button === Qt.RightButton) {
                NotificationState.toggleDnd()
            }
        }
    }

    Connections {
        target: NotificationState
        function onTogglePopupRequested() {
            notificationPopup.toggle()
        }
    }

    Connections {
        target: ScreenRecordingState
        function onRecordingStopped() {
            recordingPopup.visible = false
        }
        function onStartFailed() {
            recordingPopup.visible = true
        }
    }

    NotificationPopup {
        id: notificationPopup
        theme: root.theme
        target: pill
        onOpenRecordingDetailsRequested: recordingPopup.visible = true
    }

    ScreenRecordingPopup {
        id: recordingPopup
        theme: root.theme
        target: pill
        recording: ScreenRecordingState.recording
        hasAudio: ScreenRecordingState.hasAudio
        audioMode: ScreenRecordingState.audioMode
        busy: ScreenRecordingState.busy
        elapsedText: ScreenRecordingState.elapsedText
        errorText: ScreenRecordingState.errorText
        savedPath: ScreenRecordingState.lastSaved
        onStartRequested: function(mode, selectedAudioMode) {
            recordingPopup.visible = false
            ScreenRecordingState.requestStart(mode, selectedAudioMode)
        }
        onStopRequested: ScreenRecordingState.stop()
    }
}

import QtQuick
import QtQuick.Window
import Quickshell
import qs.components
import qs.services

Item {
    id: root
    required property var theme
    property bool plain: true
    property bool active: dashboardPopup.visible

    readonly property var clockCfg: BarPreferenceState.clock
    readonly property string dateText: clockCfg.showDate
        ? BarPreferenceState.formatClockDate(clock.date)
        : ""
    readonly property string timeText: Qt.formatDateTime(clock.date, BarPreferenceState.clockTimePattern())

    signal toggleDashboardRequested()

    implicitWidth: pill.implicitWidth
    implicitHeight: root.theme.pillHeight

    SystemClock {
        id: clock
        precision: root.clockCfg.showSeconds ? SystemClock.Seconds : SystemClock.Minutes
    }

    // SystemClock sleeps until the next minute boundary on the monotonic
    // clock, which does not advance during suspend: after resume it can
    // stay stale for the whole suspended duration. Periodically restart
    // its internal timer so it resyncs shortly after resume.
    Timer {
        interval: 20000
        repeat: true
        running: !root.clockCfg.showSeconds
        onTriggered: {
            clock.enabled = false
            clock.enabled = true
        }
    }

    Connections {
        target: WeatherState
        function onToggleDashboardRequested(targetWindow) {
            if (targetWindow === root.Window.window)
                dashboardPopup.toggle()
        }
    }

    Pill {
        id: pill
        anchors.fill: parent
        theme: root.theme
        plain: root.plain
        highlighted: root.active
        textColor: root.active ? root.theme.clockAccent : root.theme.foreground
        text: ""
        implicitWidth: clockContent.implicitWidth + 10

        Row {
            id: clockContent
            anchors.centerIn: parent
            spacing: root.theme.spacingTokens.xs
            TablerIcon {
                visible: root.clockCfg.showDate && root.clockCfg.showIcons
                anchors.verticalCenter: parent.verticalCenter
                width: root.theme.barIconSize; height: width
                iconName: "bar-calendar"
                iconColor: root.active
                           ? root.theme.clockAccent
                           : (root.theme.hasFunctionalAccents ? root.theme.clockAccent : root.theme.offWhite)
                opacity: 0.85
            }
            Text {
                visible: root.clockCfg.showDate
                anchors.verticalCenter: parent.verticalCenter
                text: root.dateText
                font.family: root.theme.barStyleSpec.monospaceClock ? root.theme.monoFontFamily : root.theme.fontFamily
                font.pixelSize: root.theme.iconTokens.lg
                font.weight: Font.Medium
                font.features: { "tnum": 1 }
                color: root.active
                       ? root.theme.clockAccent
                       : (root.theme.barStyleSpec.hasTopScrim ? root.theme.surfaceForeground : root.theme.offWhite)
                opacity: root.theme.barStyleSpec.hasTopScrim ? 0.92 : 0.88
            }
            Item {
                visible: root.clockCfg.showDate
                width: root.theme.spacingTokens.xs
                height: 1
            }
            TablerIcon {
                visible: root.clockCfg.showIcons
                anchors.verticalCenter: parent.verticalCenter
                width: root.theme.barIconSize; height: width
                iconName: "bar-clock"
                iconColor: root.active
                           ? root.theme.clockAccent
                           : (root.theme.hasFunctionalAccents ? root.theme.clockAccent : root.theme.foreground)
                opacity: 0.92
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: root.timeText
                font.family: root.theme.barStyleSpec.monospaceClock ? root.theme.monoFontFamily : root.theme.fontFamily
                font.pixelSize: root.theme.iconTokens.lg
                font.weight: Font.DemiBold
                font.features: { "tnum": 1 }
                color: pill.textColor
            }
        }

        tooltipText: BarPreferenceState.formatClockFullDate(clock.date)
            + "\n"
            + (IdleState.inhibited
               ? "Calendário e clima • Tela mantida acesa (botão direito)"
               : "Calendário e clima • Botão direito: manter tela acesa")

        mouseArea.onClicked: function(mouse) {
            if (mouse.button === Qt.LeftButton) {
                root.toggleDashboardRequested()
                dashboardPopup.toggle()
            } else if (mouse.button === Qt.RightButton) {
                IdleState.inhibited = !IdleState.inhibited
            }
        }
    }

    CenterDashboardPopup {
        id: dashboardPopup
        theme: root.theme
        target: root.parent ? root.parent : root
    }
}

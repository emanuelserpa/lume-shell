import QtQuick
import QtQuick.Layouts
import qs.components

Rectangle {
    id: root

    required property var theme
    property string icon: "󰏗"
    property string tablerIcon: ""
    property string title: "Backend"
    property string subtitle: ""
    property color accentColor: theme.accent
    property string statusText: "0"
    property color statusColor: accentColor
    property bool statusAlert: false
    property bool hasPending: false
    property bool actionEnabled: true

    signal runRequested()

    implicitHeight: Math.max(46, textColumn.implicitHeight + 14)
    height: implicitHeight
    radius: root.theme.radiusMd
    color: root.actionEnabled && rowHover.hovered
           ? root.theme.withAlpha(root.theme.surfaceHover, 0.55)
           : "transparent"

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        spacing: 10

        Rectangle {
            Layout.preferredWidth: 30
            Layout.preferredHeight: 30
            Layout.alignment: Qt.AlignVCenter
            radius: root.theme.radiusSm
            color: root.theme.withAlpha(root.accentColor, root.hasPending || root.statusAlert ? 0.16 : 0.08)

            Text {
                visible: root.tablerIcon.length === 0
                anchors.centerIn: parent
                text: root.icon
                color: root.accentColor
                font.family: root.theme.nerdFontFamily
                font.pixelSize: root.theme.iconTokens.mdPlus
            }

            TablerIcon {
                visible: root.tablerIcon.length > 0
                anchors.centerIn: parent
                width: root.theme.iconTokens.mdPlus
                height: root.theme.iconTokens.mdPlus
                iconName: root.tablerIcon
                iconColor: root.hasPending || root.statusAlert ? root.accentColor : root.theme.textMuted
            }
        }

        ColumnLayout {
            id: textColumn
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignVCenter
            spacing: 1

            Text {
                Layout.fillWidth: true
                text: root.title
                color: root.hasPending || root.statusAlert
                       ? root.theme.foreground
                       : root.theme.offWhite
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.body
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }

            Text {
                Layout.fillWidth: true
                visible: root.subtitle.length > 0
                text: root.subtitle
                color: root.theme.textMuted
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
                elide: Text.ElideRight
            }
        }

        Rectangle {
            Layout.alignment: Qt.AlignVCenter
            Layout.preferredWidth: Math.max(30, statusLabel.implicitWidth + 14)
            Layout.preferredHeight: Math.max(22, statusLabel.implicitHeight + 6)
            radius: height / 2
            color: root.hasPending || root.statusAlert
                   ? root.theme.withAlpha(root.statusColor, 0.16)
                   : root.theme.withAlpha(root.theme.green, 0.12)
            border.width: 1
            border.color: root.hasPending || root.statusAlert
                          ? root.theme.withAlpha(root.statusColor, 0.35)
                          : root.theme.withAlpha(root.theme.green, 0.25)

            Text {
                id: statusLabel
                anchors.centerIn: parent
                text: root.statusText
                color: root.statusColor
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
                font.weight: Font.Bold
            }
        }

        Rectangle {
            id: runButton
            Layout.preferredWidth: 28
            Layout.preferredHeight: 28
            Layout.alignment: Qt.AlignVCenter
            radius: height / 2
            opacity: root.actionEnabled ? 1 : 0.38
            color: root.actionEnabled && runHover.hovered
                   ? root.theme.withAlpha(root.accentColor, 0.24)
                   : root.theme.surfaceContainer
            border.width: 1
            border.color: root.actionEnabled && runHover.hovered
                          ? root.theme.withAlpha(root.accentColor, 0.5)
                          : root.theme.borderSubtle

            TablerIcon {
                anchors.centerIn: parent
                width: root.theme.iconTokens.smPlus
                height: root.theme.iconTokens.smPlus
                iconName: "bar-play"
                iconColor: root.hasPending || root.statusAlert
                           ? root.accentColor
                           : root.theme.textMuted
            }

            HoverHandler {
                id: runHover
                cursorShape: root.actionEnabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            }
            TapHandler {
                enabled: root.actionEnabled
                onTapped: root.runRequested()
            }
        }
    }

    HoverHandler { id: rowHover }
}

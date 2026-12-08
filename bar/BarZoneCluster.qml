pragma ComponentBehavior: Bound

import QtQuick
import qs.services

Row {
    id: root

    required property var theme
    required property var screen
    required property var panelWindow
    required property var launcherController
    required property var moduleIds
    property string zoneId: "left"

    readonly property bool hasVisibleModules: implicitWidth > 0

    spacing: zoneId === "left" ? theme.barIslandSpacing
           : zoneId === "center" ? theme.spacingTokens.smPlus
           : theme.spacingTokens.xsPlus

    function componentFor(moduleId) {
        switch (moduleId) {
        case "start": return compStart
        case "workspaces": return compWorkspaces
        case "weather": return compWeather
        case "clock": return compClock
        case "media": return compMedia
        case "status": return compStatus
        case "tray": return compTray
        case "network": return compNetwork
        case "bluetooth": return compBluetooth
        case "printer": return compPrinter
        case "monitor": return compMonitor
        case "updates": return compUpdates
        case "battery": return compBattery
        case "audio": return compAudio
        case "notifications": return compNotifications
        default: return null
        }
    }

    Component {
        id: compStart
        StartButton {
            theme: root.theme
            plain: true
            launcherController: root.launcherController
        }
    }
    Component {
        id: compWorkspaces
        Workspaces {
            theme: root.theme
            screen: root.screen
            plain: true
        }
    }
    Component {
        id: compWeather
        Weather {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compClock
        Clock {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compMedia
        MediaIsland {
            theme: root.theme
        }
    }
    Component {
        id: compStatus
        StatusIsland {
            theme: root.theme
        }
    }
    Component {
        id: compTray
        Tray {
            theme: root.theme
            panelWindow: root.panelWindow
            plain: true
        }
    }
    Component {
        id: compNetwork
        Network {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compBluetooth
        Bluetooth {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compPrinter
        Printer {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compMonitor
        SystemMonitor {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compUpdates
        UpdateControl {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compBattery
        Battery {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compAudio
        Audio {
            theme: root.theme
            plain: true
        }
    }
    Component {
        id: compNotifications
        NotificationControl {
            theme: root.theme
            plain: true
        }
    }

    Repeater {
        model: root.moduleIds

        delegate: Row {
            id: moduleSlot
            required property string modelData
            required property int index

            readonly property bool loadedVisible: Boolean(
                moduleLoader.item
                && moduleLoader.item.visible
                && moduleLoader.item.implicitWidth > 0
            )
            readonly property string nextId: index + 1 < root.moduleIds.length
                ? String(root.moduleIds[index + 1] ?? "")
                : ""
            readonly property bool showDotAfter: modelData === "weather" && nextId === "clock"
            readonly property bool showGapAfter: modelData === "start" && nextId === "workspaces"

            visible: loadedVisible
            spacing: showDotAfter ? root.theme.spacingTokens.smPlus : 0
            anchors.verticalCenter: root.verticalCenter

            Loader {
                id: moduleLoader
                anchors.verticalCenter: parent.verticalCenter
                sourceComponent: root.componentFor(moduleSlot.modelData)
                width: item ? item.implicitWidth : 0
                height: item ? item.implicitHeight : 0
            }

            // Breathing room between Start and Workspaces, or subtle dot between Weather and Clock.
            Item {
                visible: moduleSlot.showGapAfter
                width: root.theme.spacingTokens.xsPlus
                height: 1
                anchors.verticalCenter: parent.verticalCenter
            }

            Text {
                visible: moduleSlot.showDotAfter
                anchors.verticalCenter: parent.verticalCenter
                text: "·"
                color: root.theme.grey
                opacity: 0.75
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.bodyEmphasis
            }
        }
    }
}

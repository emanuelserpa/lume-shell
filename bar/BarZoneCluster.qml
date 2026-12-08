pragma ComponentBehavior: Bound

import QtQuick
import qs.components
import qs.services
import "../services/BarLayout.js" as BarLayout

Row {
    id: root

    required property var theme
    required property var screen
    required property var panelWindow
    required property var launcherController
    required property var moduleIds
    property string zoneId: "left"

    readonly property bool hasVisibleModules: implicitWidth > 0
    readonly property int zoneSpacing: zoneId === "left" ? root.theme.barIslandSpacing
                                     : zoneId === "center" ? root.theme.spacingTokens.smPlus
                                     : root.theme.spacingTokens.xsPlus
    readonly property var segments: BarLayout.zoneSegments(root.moduleIds)

    height: root.theme.barIslandHeight
    spacing: 0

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
        id: segmentRepeater
        model: root.segments

        delegate: Row {
            id: segmentSlot
            required property var modelData
            required property int index

            readonly property int pad: root.theme.barStyleSpec.usesIslands
                ? root.theme.barIslandPadding
                : 0
            readonly property bool hasContent: segRow.implicitWidth > 0
            readonly property bool hasPreviousSegmentContent: {
                for (let i = segmentSlot.index - 1; i >= 0; i--) {
                    const prev = segmentRepeater.itemAt(i)
                    if (prev && prev.hasContent)
                        return true
                }
                return false
            }

            height: root.theme.barIslandHeight
            spacing: 0

            // Separate floating capsules get a clean gap only when both sides have content.
            Item {
                visible: segmentSlot.hasContent && segmentSlot.hasPreviousSegmentContent
                width: root.theme.barStyleSpec.usesIslands
                    ? root.theme.spacingTokens.sm
                    : root.zoneSpacing
                height: 1
            }

            Item {
                id: capsuleBox
                width: segmentSlot.hasContent ? (segRow.implicitWidth + segmentSlot.pad * 2) : 0
                height: root.theme.barIslandHeight

                BarIslandSurface {
                    theme: root.theme
                    target: segRow
                    visible: root.theme.barStyleSpec.usesIslands && segmentSlot.hasContent
                }

                Row {
                    id: segRow
                    anchors.centerIn: parent
                    height: root.theme.barIslandHeight
                    spacing: 0

                    Repeater {
                        id: moduleRepeater
                        model: segmentSlot.modelData.moduleIds

                        delegate: Row {
                            id: moduleSlot
                            required property string modelData
                            required property int index

                            // Keep slot visible so child widgets keep their own visible/implicitWidth bindings active.
                            readonly property bool showContent: Boolean(
                                moduleLoader.item
                                && moduleLoader.item.visible
                                && moduleLoader.item.implicitWidth > 0
                            )
                            readonly property string previousContentId: {
                                for (let i = moduleSlot.index - 1; i >= 0; i--) {
                                    const prev = moduleRepeater.itemAt(i)
                                    if (prev && prev.showContent)
                                        return String(prev.modelData ?? "")
                                }
                                return ""
                            }
                            readonly property bool hasPreviousContent: previousContentId.length > 0
                            readonly property bool showDotBefore: showContent && modelData === "clock" && previousContentId === "weather"
                            readonly property int gapBefore: {
                                if (!showContent || !hasPreviousContent || showDotBefore)
                                    return 0
                                if (modelData === "workspaces" && previousContentId === "start")
                                    return root.zoneSpacing + root.theme.spacingTokens.xsPlus
                                if (previousContentId === "tray")
                                    return root.zoneSpacing + root.theme.spacingTokens.md
                                return root.zoneSpacing
                            }

                            height: root.theme.barIslandHeight
                            spacing: 0

                            Item {
                                visible: moduleSlot.gapBefore > 0
                                width: moduleSlot.gapBefore
                                height: 1
                            }

                            Row {
                                visible: moduleSlot.showDotBefore
                                height: parent.height
                                spacing: 0

                                Item {
                                    width: root.theme.spacingTokens.smPlus
                                    height: 1
                                }
                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "·"
                                    color: root.theme.grey
                                    opacity: 0.75
                                    font.family: root.theme.fontFamily
                                    font.pixelSize: root.theme.typeTokens.bodyEmphasis
                                }
                                Item {
                                    width: root.theme.spacingTokens.smPlus
                                    height: 1
                                }
                            }

                            Item {
                                width: moduleSlot.showContent ? moduleLoader.implicitWidth : 0
                                height: parent.height

                                Loader {
                                    id: moduleLoader
                                    anchors.verticalCenter: parent.verticalCenter
                                    sourceComponent: root.componentFor(moduleSlot.modelData)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

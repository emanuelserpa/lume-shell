pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Wayland
import qs
import qs.components
import qs.services
import "../services/BarLayout.js" as BarLayout

// qmllint disable uncreatable-type
PanelWindow {
    // The compositor plugin provides the concrete PanelWindow implementation.
    // qmllint enable uncreatable-type
    id: root

    property var launcherController: null
    readonly property bool projectionOwner: {
        if (CompositorState.mangoCompatibilityEnabled && MangoState.focusedOutput.length > 0)
            // QuickshellScreenInfo exposes name at runtime; qmllint metadata omits it.
            // qmllint disable missing-property
            return root.screen.name === MangoState.focusedOutput
            // qmllint enable missing-property
        if (CompositorState.hyprlandNativeEnabled) {
            // Quickshell.Hyprland singleton requires runtime plugin metadata in Qt 6.12+.
            // qmllint disable unqualified
            const monitor = Hyprland.monitorFor(root.screen)
            // qmllint enable unqualified
            if (monitor !== null && monitor !== undefined)
                return Boolean(monitor.focused)
        }
        return Quickshell.screens.length === 0 || root.screen === Quickshell.screens[0]
    }
    // Quickshell.PanelWindow metadata is incomplete when stubbed in QML tests.
    // qmllint disable unqualified
    anchors {
        top: true
        left: true
        right: true
    }
    // qmllint enable unqualified

    IdleInhibitor {
        window: root
        enabled: IdleState.inhibited
    }

    implicitHeight: barTheme.barHeight
    color: "transparent"
    // qmllint disable unqualified
    surfaceFormat.opaque: false
    // qmllint enable unqualified
    exclusiveZone: barTheme.barHeight
    WlrLayershell.namespace: barTheme.barStyleSpec.hasTopScrim
        ? "lume-shell-transparent-bar"
        : "quickshell"

    Theme { id: barTheme }

    Rectangle {
        id: topScrim
        anchors.fill: parent
        visible: barTheme.barStyleSpec.hasTopScrim
        gradient: Gradient {
            GradientStop {
                position: 0.0
                color: barTheme.withAlpha(barTheme.barTopScrim, barTheme.isLight ? 0.54 : 0.76)
            }
            GradientStop {
                position: 0.52
                color: barTheme.withAlpha(barTheme.barTopScrim, barTheme.isLight ? 0.30 : 0.48)
            }
            GradientStop {
                position: 0.84
                color: barTheme.withAlpha(barTheme.barTopScrim, barTheme.isLight ? 0.08 : 0.14)
            }
            GradientStop {
                position: 1.0
                color: barTheme.withAlpha(barTheme.barTopScrim, 0.0)
            }
        }
    }

    Rectangle {
        id: panel
        readonly property int edgeMargin: barTheme.barStyleSpec.usesIslands
            ? Math.max(0, barTheme.spacingTokens.md - barTheme.barIslandPadding)
            : barTheme.spacingTokens.md
        readonly property int clusterGap: barTheme.barStyleSpec.usesIslands
            ? BarPreferenceState.islandSpacing
            : barTheme.spacingTokens.sm
        readonly property int submapGap: leftIsland.hasVisibleModules
            ? (barTheme.barStyleSpec.usesIslands
               ? barTheme.barIslandPadding + barTheme.spacingTokens.sm
               : barTheme.spacingTokens.sm)
            : barTheme.spacingTokens.md
        readonly property var zoneGeom: BarLayout.computeZoneGeometry(
            width,
            edgeMargin,
            clusterGap,
            submapGap,
            barTheme.spacingTokens.md,
            leftIsland.hasVisibleModules ? leftIsland.implicitWidth : 0,
            submapWidget.visible ? submapWidget.implicitWidth : 0,
            centerCluster.hasVisibleModules ? centerCluster.implicitWidth : 0,
            rightIsland.hasVisibleModules ? rightIsland.implicitWidth : 0
        )

        anchors.fill: parent
        anchors.margins: barTheme.barPanelInset
        color: "transparent"
        border.width: 0

        Rectangle {
            anchors.fill: parent
            visible: barTheme.barStyleSpec.hasBarBackdrop
            radius: barTheme.barIslandRadius
            color: barTheme.barIslandSurface
            border.width: barTheme.barStyleSpec.bottomHairlineOnly ? 0 : 1
            border.color: barTheme.barIslandBorder

            Rectangle {
                visible: barTheme.barStyleSpec.bottomHairlineOnly
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 1
                color: barTheme.borderSubtle
            }
        }

        BarIslandSurface {
            theme: barTheme
            target: submapIslandSlot
            visible: barTheme.barStyleSpec.usesIslands && submapWidget.visible
        }

        BarZoneCluster {
            id: leftIsland
            theme: barTheme
            screen: root.screen
            panelWindow: root
            launcherController: root.launcherController
            zoneId: "left"
            islands: BarPreferenceState.layout.left
            width: Math.min(implicitWidth, panel.zoneGeom.leftAllocW)
            clip: width < implicitWidth
            anchors.left: parent.left
            anchors.leftMargin: panel.edgeMargin
            anchors.verticalCenter: parent.verticalCenter
        }

        Item {
            id: submapIslandSlot
            anchors.left: leftIsland.right
            anchors.leftMargin: panel.submapGap
            anchors.verticalCenter: parent.verticalCenter
            implicitWidth: submapWidget.visible ? submapWidget.implicitWidth : 0
            width: implicitWidth
            height: barTheme.barIslandHeight

            Submap {
                id: submapWidget
                theme: barTheme
                plain: true
                anchors.centerIn: parent
            }
        }

        BarZoneCluster {
            id: centerCluster
            theme: barTheme
            screen: root.screen
            panelWindow: root
            launcherController: root.launcherController
            zoneId: "center"
            islands: BarPreferenceState.layout.center
            width: Math.min(implicitWidth, panel.zoneGeom.centerAllocW)
            clip: width < implicitWidth
            x: panel.zoneGeom.centerX
            anchors.verticalCenter: parent.verticalCenter
        }

        BarZoneCluster {
            id: rightIsland
            theme: barTheme
            screen: root.screen
            panelWindow: root
            launcherController: root.launcherController
            zoneId: "right"
            islands: BarPreferenceState.layout.right
            width: Math.min(implicitWidth, panel.zoneGeom.rightAllocW)
            clip: width < implicitWidth
            anchors.right: parent.right
            anchors.rightMargin: panel.edgeMargin
            anchors.verticalCenter: parent.verticalCenter
        }

        DisplayProjectionPopup {
            theme: barTheme
            target: rightIsland
            ownerActive: root.projectionOwner
        }

        NotificationImageArchiver {
            active: root.projectionOwner
        }

    }
}

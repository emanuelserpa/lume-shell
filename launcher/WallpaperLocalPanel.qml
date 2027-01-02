pragma ComponentBehavior: Bound

import QtQuick
import qs.services

Item {
    id: root

    required property var themeColors
    required property var wallpaperItems
    required property string galleryTab
    property int selectedIndex: -1
    property string kbZone: "gallery"
    property var previewColors: null

    readonly property color stageAccent: root.previewColors?.accent ?? root.themeColors.accent
    readonly property color stageForeground: root.previewColors?.foreground ?? root.themeColors.foreground
    readonly property color stageSurface: root.themeColors.withAlpha(
        Qt.color(root.previewColors?.backgroundOpaque ?? root.themeColors.backgroundOpaque),
        root.themeColors.backgroundAlpha
    )
    readonly property color stageGreen: root.previewColors?.green ?? root.themeColors.green

    signal previewRequested(var delegate)
    signal selectedIndexRequested(int index)
    signal keyboardZoneRequested(string zone)
    signal wallpaperSelectionRequested()
    signal activateRequested()
    signal moveRequested(int delta)

    function wpCarouselOffset(index) {
        const count = root.wallpaperItems.length
        if (count === 0)
            return 1000
        let offset = index - root.selectedIndex
        if (offset > count / 2)
            offset -= count
        else if (offset < -count / 2)
            offset += count
        return offset
    }

                    Item {
                        id: coverFlow
                        visible: root.galleryTab === "local"
                        anchors.fill: parent
                        anchors.margins: 8

                        Repeater {
                            model: root.wallpaperItems

                            delegate: Rectangle {
                                id: wallpaperDelegate
                                required property var modelData
                                required property int index

                                readonly property int flowOffset: root.wpCarouselOffset(index)
                                readonly property int wallpaperIndex: index
                                readonly property var wallpaper: modelData
                                readonly property bool needsPreview: /\.(webp|avif|jxl)$/i.test(String(wallpaper?.path ?? ""))
                                readonly property real distance: Math.abs(flowOffset)
                                readonly property real cardScale: distance === 0 ? 1.0 : (distance === 1 ? 0.78 : 0.60)
                                readonly property real cardRotation: flowOffset === 0 ? 0 : -flowOffset * 14
                                property string previewSource: ""

                                width: 416
                                height: 234
                                x: coverFlow.width / 2 - width / 2 + flowOffset * 265
                                y: (coverFlow.height - height) / 2 + distance * 4
                                scale: cardScale
                                rotation: cardRotation
                                z: 20 - distance
                                opacity: distance === 0 ? 1.0 : (distance === 1 ? 0.68 : 0.30)
                                visible: Math.abs(flowOffset) <= 2 && wallpaper !== null
                                transformOrigin: Item.Center
                                radius: root.themeColors.radiusMd
                                clip: true
                                color: root.themeColors.surface
                                border.width: wallpaperDelegate.wallpaper?.current ? 2 : (flowOffset === 0 ? 2 : 1)
                                border.color: wallpaperDelegate.wallpaper?.current
                                              ? root.themeColors.green
                                              : (flowOffset === 0 ? root.themeColors.accent : root.themeColors.borderSubtle)

                            Behavior on x { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on y { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on scale { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on rotation { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on opacity { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionStandard; easing.type: root.themeColors.motionEasing } }

                            onVisibleChanged: root.previewRequested(wallpaperDelegate)
                            onWallpaperChanged: {
                                previewSource = ""
                                Qt.callLater(function() {
                                    root.previewRequested(wallpaperDelegate)
                                })
                            }
                            Component.onCompleted: Qt.callLater(function() {
                                root.previewRequested(wallpaperDelegate)
                            })

                            Image {
                                anchors.fill: parent
                                fillMode: Image.PreserveAspectCrop
                                asynchronous: true
                                sourceSize.width: 608
                                sourceSize.height: 312
                                source: {
                                    if (!wallpaperDelegate.visible || !wallpaperDelegate.wallpaper?.path)
                                        return ""
                                    if (wallpaperDelegate.needsPreview)
                                        return wallpaperDelegate.previewSource
                                    return "file://" + encodeURI(String(wallpaperDelegate.wallpaper.path))
                                }
                            }

                            // Mini-barra ao vivo do shell sobreposta ao card central
                            Item {
                                id: heroBarOverlay
                                readonly property var barSpec: BarPreferenceState.styleSpec
                                visible: wallpaperDelegate.flowOffset === 0
                                anchors.top: parent.top
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.margins: barSpec.docked ? 0 : 8
                                height: barSpec.docked ? 16 : 18

                                // Fundo contínuo para Contínua, Omarchy ou Sharp
                                Rectangle {
                                    anchors.fill: parent
                                    visible: heroBarOverlay.barSpec.hasBarBackdrop
                                    radius: heroBarOverlay.barSpec.docked ? 0
                                          : (heroBarOverlay.barSpec.cornerRadius >= 10 ? 9 : 3)
                                    color: heroBarOverlay.barSpec.docked
                                           ? root.themeColors.backgroundOpaque
                                           : root.stageSurface
                                    border.width: heroBarOverlay.barSpec.bottomHairlineOnly ? 0 : 1
                                    border.color: root.themeColors.barIslandBorder

                                    Rectangle {
                                        visible: heroBarOverlay.barSpec.bottomHairlineOnly
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.bottom: parent.bottom
                                        height: 1
                                        color: root.themeColors.borderSubtle
                                    }
                                }

                                // Grupo esquerdo simulado
                                Rectangle {
                                    anchors.left: parent.left
                                    anchors.leftMargin: heroBarOverlay.barSpec.docked ? 6 : 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 48
                                    height: heroBarOverlay.height
                                    radius: 9
                                    color: heroBarOverlay.barSpec.usesIslands ? root.stageSurface : "transparent"
                                    border.width: heroBarOverlay.barSpec.usesIslands ? 1 : 0
                                    border.color: root.themeColors.barIslandBorder
                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 4
                                        Rectangle { width: 6; height: 6; radius: heroBarOverlay.barSpec.itemRadius > 0 ? 3 : 0; color: root.stageForeground; opacity: 0.85 }
                                        Item {
                                            width: 12; height: 6
                                            Rectangle {
                                                anchors.fill: parent
                                                radius: heroBarOverlay.barSpec.itemRadius > 0 ? 3 : 0
                                                color: heroBarOverlay.barSpec.underlineActiveWorkspace ? "transparent" : root.stageAccent
                                            }
                                            Rectangle {
                                                visible: heroBarOverlay.barSpec.underlineActiveWorkspace
                                                anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                                                height: 2; color: root.stageAccent
                                            }
                                        }
                                        Rectangle { width: 6; height: 6; radius: heroBarOverlay.barSpec.itemRadius > 0 ? 3 : 0; color: root.themeColors.textMuted; opacity: 0.6 }
                                    }
                                }

                                // Grupo central simulado
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 64
                                    height: heroBarOverlay.height
                                    radius: 9
                                    color: heroBarOverlay.barSpec.usesIslands ? root.stageSurface : "transparent"
                                    border.width: heroBarOverlay.barSpec.usesIslands ? 1 : 0
                                    border.color: root.themeColors.barIslandBorder
                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 5
                                        Rectangle { width: 14; height: 5; radius: 2.5; color: root.stageForeground; opacity: 0.8 }
                                        Rectangle { width: 22; height: 5; radius: 2.5; color: root.stageForeground; opacity: 0.95 }
                                    }
                                }

                                // Grupo direito simulado
                                Rectangle {
                                    anchors.right: parent.right
                                    anchors.rightMargin: heroBarOverlay.barSpec.docked ? 6 : 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 58
                                    height: heroBarOverlay.height
                                    radius: 9
                                    color: heroBarOverlay.barSpec.usesIslands ? root.stageSurface : "transparent"
                                    border.width: heroBarOverlay.barSpec.usesIslands ? 1 : 0
                                    border.color: root.themeColors.barIslandBorder
                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 4
                                        Rectangle { width: 6; height: 6; radius: 3; color: root.stageForeground; opacity: 0.85 }
                                        Rectangle { width: 14; height: 6; radius: 3; color: root.stageGreen }
                                        Rectangle { width: 6; height: 6; radius: 3; color: root.stageForeground; opacity: 0.85 }
                                    }
                                }
                            }

                            // Pílula inferior do card central (status / ação imediata)
                            Rectangle {
                                visible: wallpaperDelegate.flowOffset === 0
                                anchors.bottom: parent.bottom
                                anchors.bottomMargin: 8
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: Math.min(parent.width - 20, stageCaptionRow.implicitWidth + 18)
                                height: 22
                                radius: 11
                                color: root.themeColors.backgroundOpaque
                                opacity: 0.90
                                border.width: 1
                                border.color: wallpaperDelegate.wallpaper?.current
                                              ? root.themeColors.withAlpha(root.themeColors.green, 0.6)
                                              : root.themeColors.glassBorder

                                Row {
                                    id: stageCaptionRow
                                    anchors.centerIn: parent
                                    spacing: 6

                                    Text {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: wallpaperDelegate.wallpaper?.current ? "✓" : "󰸉"
                                        color: wallpaperDelegate.wallpaper?.current ? root.themeColors.green : root.themeColors.accent
                                        font.family: root.themeColors.nerdFontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: Font.Bold
                                    }

                                    Text {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: wallpaperDelegate.wallpaper?.current
                                              ? String(wallpaperDelegate.wallpaper?.filename ?? "Wallpaper ativo")
                                              : I18n.t("wallpaper.apply_file", { name: String(wallpaperDelegate.wallpaper?.filename ?? "wallpaper") })
                                        color: root.themeColors.foreground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: Font.Medium
                                        elide: Text.ElideMiddle
                                    }
                                }
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (wallpaperDelegate.wallpaperIndex < 0)
                                        return
                                    root.keyboardZoneRequested("gallery")
                                                                        if (root.selectedIndex === wallpaperDelegate.wallpaperIndex) {
                                        root.activateRequested()
                                    } else {
                                        root.selectedIndexRequested(wallpaperDelegate.wallpaperIndex)
                                        root.wallpaperSelectionRequested()
                                    }
                                }
                                onDoubleClicked: {
                                    if (wallpaperDelegate.wallpaperIndex < 0)
                                        return
                                    root.selectedIndexRequested(wallpaperDelegate.wallpaperIndex)
                                    root.activateRequested()
                                }
                            }
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        z: 30
                        acceptedButtons: Qt.NoButton
                        onWheel: function(wheel) {
                            const delta = wheel.angleDelta.x !== 0 ? wheel.angleDelta.x : wheel.angleDelta.y
                            if (delta !== 0)
                                root.moveRequested(delta < 0 ? 1 : -1)
                        }
                    }
}
}

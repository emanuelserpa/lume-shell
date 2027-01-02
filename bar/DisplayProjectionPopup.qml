pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import qs.components
import qs.services

BarPopupWindow {
    id: root
    required property bool ownerActive

    property int selectedIndex: 0

    readonly property var modes: DisplayProjectionState.options
    readonly property string activeModeLabel: {
        const selected = root.modes.find(function(option) { return option.selected })
        return String(selected?.title ?? I18n.t("projection.custom_layout"))
    }
    readonly property int connectedMonitorCount: DisplayProjectionState.statusData.monitors?.length ?? 0

    popupWidth: root.theme.popupWidths.medium
    popupHeight: 318
    topGap: root.theme.popupInsets.small
    align: "right"
    visible: root.ownerActive && DisplayProjectionState.opened
    grabFocus: true
    dismissOnBackdropClick: false
    onDismissRequested: DisplayProjectionState.close()

    function activate(index) {
        if (index < 0 || index >= root.modes.length || DisplayProjectionState.busy)
            return
        root.selectedIndex = index
        DisplayProjectionState.applyMode(root.modes[index].id)
    }

    onVisibleChanged: {
        if (!visible)
            return
        const selected = root.modes.findIndex(function(option) { return option.selected })
        root.selectedIndex = selected >= 0 ? selected : 0
        card.forceActiveFocus()
    }

    PopupCard {
        id: card
        theme: root.theme
        cardColor: root.theme.background
        opened: root.visible
        anchors.fill: parent
        cardClip: true
        focus: true

        Keys.onEscapePressed: DisplayProjectionState.close()
        Keys.onUpPressed: {
            if (root.modes.length > 0)
                root.selectedIndex = (root.selectedIndex + root.modes.length - 1) % root.modes.length
        }
        Keys.onDownPressed: {
            if (root.modes.length > 0)
                root.selectedIndex = (root.selectedIndex + 1) % root.modes.length
        }
        Keys.onReturnPressed: root.activate(root.selectedIndex)
        Keys.onEnterPressed: root.activate(root.selectedIndex)

        PopupHeader {
            id: header
            theme: root.theme
            leadingTablerIcon: "device-desktop"
            title: I18n.t("projection.title")
            subtitle: DisplayProjectionState.loading
                ? I18n.t("projection.detecting")
                : (root.connectedMonitorCount === 1
                    ? I18n.t("projection.monitors_one", { count: root.connectedMonitorCount, mode: root.activeModeLabel })
                    : I18n.t("projection.monitors_many", { count: root.connectedMonitorCount, mode: root.activeModeLabel }))
            subtitleColor: root.theme.surfaceVariantForeground
            horizontalInset: root.theme.popupInsets.large
            topInset: root.theme.popupInsets.large
            headerHeight: 44
            iconBoxSize: 32
            iconBoxRadius: root.theme.radiusSm
            iconBoxColor: root.theme.glassHoverSurface
            iconPixelSize: root.theme.iconTokens.lg
            contentGap: root.theme.spacingTokens.sm
            titlePixelSize: root.theme.typeTokens.subtitle
        }

        Column {
            id: modeList
            anchors.top: header.bottom
            anchors.topMargin: root.theme.spacingTokens.md
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: root.theme.popupInsets.md
            anchors.rightMargin: root.theme.popupInsets.md
            spacing: root.theme.spacingTokens.xs

            Repeater {
                model: root.modes

                delegate: PopupListRow {
                    id: modeRow
                    required property var modelData
                    required property int index

                    theme: root.theme
                    rowHeight: 48
                    active: root.selectedIndex === modeRow.index || Boolean(modeRow.modelData.selected)
                    activeColor: modeRow.modelData.selected
                        ? root.theme.glassActiveSurface
                        : root.theme.glassHoverSurface
                    activeBorderColor: modeRow.modelData.selected
                        ? root.theme.withAlpha(root.theme.primary, 0.36)
                        : root.theme.borderSubtle
                    leadingTablerIcon: "device-desktop"
                    leadingIconPixelSize: root.theme.iconTokens.lg
                    leadingIconColor: modeRow.modelData.selected ? root.theme.primary : root.theme.offWhite
                    title: String(modeRow.modelData.title ?? I18n.t("projection.mode_fallback"))
                    titlePixelSize: root.theme.typeTokens.body
                    titleColor: root.theme.foreground
                    titleWeight: modeRow.modelData.selected ? Font.DemiBold : Font.Medium
                    subtitle: String(modeRow.modelData.subtitle ?? "")
                    subtitlePixelSize: root.theme.typeTokens.meta
                    subtitleColor: root.theme.surfaceVariantForeground
                    trailing: Component {
                        Row {
                            spacing: root.theme.spacingTokens.sm
                            anchors.verticalCenter: parent.verticalCenter

                            Item {
                                id: displayPreview
                                width: modeRow.modelData.id === "extend" || modeRow.modelData.id === "duplicate" ? 42 : 21
                                height: 22
                                anchors.verticalCenter: parent.verticalCenter

                                readonly property bool twoScreens:
                                    modeRow.modelData.id === "extend" || modeRow.modelData.id === "duplicate"
                                readonly property bool mirrored: modeRow.modelData.id === "duplicate"

                                Repeater {
                                    model: displayPreview.twoScreens ? 2 : 1
                                    delegate: Rectangle {
                                        required property int index
                                        width: 18
                                        height: 13
                                        x: displayPreview.mirrored
                                            ? (index === 0 ? 7 : 16)
                                            : (displayPreview.twoScreens ? index * 22 : 1)
                                        y: 1
                                        radius: 2
                                        color: modeRow.modelData.selected
                                            ? root.theme.primaryContainer
                                            : root.theme.glassCardSurface
                                        border.width: 1
                                        border.color: modeRow.modelData.selected
                                            ? root.theme.primary
                                            : root.theme.borderSubtle

                                        Rectangle {
                                            anchors.horizontalCenter: parent.horizontalCenter
                                            anchors.top: parent.bottom
                                            width: 6
                                            height: 2
                                            radius: 1
                                            color: parent.border.color
                                        }
                                    }
                                }
                            }

                            TablerIcon {
                                visible: modeRow.modelData.selected
                                width: root.theme.iconTokens.md
                                height: root.theme.iconTokens.md
                                iconName: "dashboard-check"
                                iconColor: root.theme.primary
                                anchors.verticalCenter: parent.verticalCenter
                            }
                        }
                    }
                    interactionHandlers: Item {
                        TapHandler {
                            enabled: !DisplayProjectionState.busy
                            onTapped: root.activate(modeRow.index)
                        }
                    }
                }
            }
        }

        Text {
            visible: DisplayProjectionState.error.length > 0
            anchors.left: modeList.left
            anchors.right: modeList.right
            anchors.top: modeList.bottom
            anchors.topMargin: root.theme.spacingTokens.sm
            text: DisplayProjectionState.error
            color: root.theme.error
            wrapMode: Text.WordWrap
            font.family: root.theme.fontFamily
            font.pixelSize: root.theme.typeTokens.meta
        }

        Item {
            visible: !DisplayProjectionState.error.length && !DisplayProjectionState.busy
            anchors.left: modeList.left
            anchors.right: modeList.right
            anchors.bottom: parent.bottom
            anchors.bottomMargin: root.theme.popupInsets.md
            height: 22

            Rectangle {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                width: cfgDispLbl.implicitWidth + 16
                height: 22
                radius: 11
                color: cfgDispHov.hovered ? root.theme.glassHoverSurface : root.theme.glassCardSurface
                border.width: 1
                border.color: cfgDispHov.hovered ? root.theme.pillBorderHover : root.theme.borderRegular

                Text {
                    id: cfgDispLbl
                    anchors.centerIn: parent
                    text: I18n.t("projection.open_settings")
                    color: root.theme.primary
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.meta
                    font.weight: Font.DemiBold
                }

                HoverHandler { id: cfgDispHov; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    onTapped: {
                        DisplayProjectionState.close()
                        Quickshell.execDetached(["quickshell", "ipc", "--path", Quickshell.shellDir, "call", "spotlight", "displayEnergy"])
                    }
                }
            }

            Text {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: I18n.t("projection.hint")
                color: root.theme.surfaceVariantForeground
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
            }
        }

        Row {
            visible: DisplayProjectionState.busy
            anchors.left: modeList.left
            anchors.right: modeList.right
            anchors.bottom: parent.bottom
            anchors.bottomMargin: root.theme.popupInsets.md

            Text {
                text: I18n.t("projection.applying")
                color: root.theme.surfaceVariantForeground
                font.family: root.theme.fontFamily
                font.pixelSize: root.theme.typeTokens.meta
            }
        }
    }

    PopupOutsideClick {
        popupWindow: root
        onDismissed: DisplayProjectionState.close()
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import "../../../components"
import "BluetoothLogic.js" as Logic

Item {
    id: root

    required property var theme
    required property var snapshot
    required property bool powered
    required property bool scanActive

    property string queryText: ""
    property string expandedDevicePath: ""

    signal connectRequested(string devicePath)
    signal disconnectRequested(string devicePath)
    signal pairRequested(string devicePath)
    signal cancelPairRequested(string devicePath)
    signal trustToggled(string devicePath, bool trusted)
    signal renameRequested(string devicePath, string newAlias)
    signal removeRequested(string devicePath)

    readonly property var grouped: Logic.filterAdapterDevices(root.snapshot, root.queryText)
    readonly property var allGroupedUnfiltered: Logic.filterAdapterDevices(root.snapshot, "")
    readonly property int totalCount: allGroupedUnfiltered.connected.length
                                      + allGroupedUnfiltered.paired.length
                                      + allGroupedUnfiltered.discovered.length
    readonly property int filteredCount: grouped.connected.length
                                         + grouped.paired.length
                                         + grouped.discovered.length

    component DeviceRowItem: ColumnLayout {
        id: rowItem

        required property var modelData
        required property string sectionKind // "connected" | "paired" | "discovered"

        readonly property string devPath: String(rowItem.modelData.path || "")
        readonly property string displayName: Logic.deviceDisplayName(rowItem.modelData)
        readonly property int batPct: Logic.batteryNumber(rowItem.modelData)
        readonly property var pendingOp: Logic.pendingOpForTarget(root.snapshot, rowItem.devPath)
        readonly property bool isPending: Boolean(pendingOp)
        readonly property bool isExpanded: root.expandedDevicePath === rowItem.devPath
        readonly property bool isConnected: rowItem.sectionKind === "connected"

        Layout.fillWidth: true
        spacing: root.theme.spacingTokens.xs

        PopupListRow {
            id: rowCard
            theme: root.theme
            rowHeight: 54
            active: rowItem.isConnected || rowItem.isExpanded
            activeBorderColor: rowItem.isExpanded
                ? root.theme.accent
                : root.theme.withAlpha(root.theme.powerAccent, 0.38)
            leadingTablerIcon: Logic.iconForCategory(rowItem.modelData.category)
            leadingIconColor: Logic.categoryAccentColor(rowItem.modelData.category, root.theme)
            leadingIconPixelSize: root.theme.iconTokens.xl
            title: rowItem.displayName
            titlePixelSize: root.theme.typeTokens.bodyEmphasis
            subtitle: {
                if (rowItem.isPending) {
                    const k = String(rowItem.pendingOp.kind || "")
                    if (k === "connect") return qsTr("Connecting…")
                    if (k === "disconnect") return qsTr("Disconnecting…")
                    if (k === "pair") return qsTr("Pairing…")
                    if (k === "remove") return qsTr("Removing…")
                    return qsTr("Updating…")
                }
                if (rowItem.sectionKind === "connected") {
                    return rowItem.modelData.has_audio
                        ? qsTr("Connected · Audio")
                        : qsTr("Connected")
                }
                if (rowItem.sectionKind === "paired")
                    return qsTr("Disconnected")
                return qsTr("Available for pairing")
            }
            subtitleColor: rowItem.isPending
                ? root.theme.accent
                : (rowItem.isConnected ? root.theme.powerAccent : root.theme.textMuted)
            cursorShape: Qt.PointingHandCursor
            activeFocusOnTab: true
            Accessible.role: Accessible.ListItem
            Accessible.name: rowItem.displayName
            Keys.onReturnPressed: root.expandedDevicePath = rowItem.isExpanded ? "" : rowItem.devPath
            Keys.onSpacePressed: root.expandedDevicePath = rowItem.isExpanded ? "" : rowItem.devPath

            interactionHandlers: TapHandler {
                onTapped: root.expandedDevicePath = rowItem.isExpanded ? "" : rowItem.devPath
            }

            trailing: RowLayout {
                spacing: root.theme.spacingTokens.sm

                // Compact Lume battery capsule (rendered only when BlueZ Battery1 exists)
                Rectangle {
                    visible: rowItem.batPct >= 0
                    implicitWidth: 42
                    implicitHeight: 20
                    radius: root.theme.radiusXs
                    color: root.theme.surfaceElevated
                    border.width: 1.5
                    border.color: rowItem.batPct <= 15 ? root.theme.red : root.theme.powerAccent

                    Rectangle {
                        anchors.left: parent.left
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        anchors.margins: 2
                        width: Math.max(0, (parent.width - 4) * (rowItem.batPct / 100.0))
                        radius: Math.max(2, root.theme.radiusXs - 2)
                        color: rowItem.batPct <= 15
                            ? root.theme.withAlpha(root.theme.red, 0.35)
                            : root.theme.withAlpha(root.theme.powerAccent, 0.32)
                    }

                    Text {
                        anchors.centerIn: parent
                        text: rowItem.batPct + "%"
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.caption
                        font.weight: Font.Bold
                    }
                }

                // Quick action pill (Connect / Pair) matching Lume Bluetooth visual concept
                Rectangle {
                    visible: rowItem.sectionKind === "paired" || rowItem.sectionKind === "discovered"
                    implicitWidth: quickLbl.implicitWidth + 18
                    implicitHeight: 26
                    radius: root.theme.radiusSm
                    opacity: rowItem.isPending ? 0.55 : 1.0
                    color: quickHover.hovered
                        ? root.theme.withAlpha(root.theme.networkAccent, 0.28)
                        : root.theme.withAlpha(root.theme.networkAccent, 0.16)
                    border.width: 1
                    border.color: root.theme.withAlpha(root.theme.networkAccent, 0.35)
                    Accessible.role: Accessible.Button
                    Accessible.name: rowItem.sectionKind === "paired" ? qsTr("Connect") : qsTr("Pair")

                    Text {
                        id: quickLbl
                        anchors.centerIn: parent
                        text: rowItem.sectionKind === "paired" ? qsTr("Connect") : qsTr("Pair")
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                    }

                    HoverHandler {
                        id: quickHover
                        cursorShape: Qt.PointingHandCursor
                    }
                    TapHandler {
                        enabled: !rowItem.isPending
                        onTapped: {
                            if (rowItem.sectionKind === "paired")
                                root.connectRequested(rowItem.devPath)
                            else
                                root.pairRequested(rowItem.devPath)
                        }
                    }
                }

                TablerIcon {
                    Layout.preferredWidth: root.theme.iconTokens.smPlus
                    Layout.preferredHeight: root.theme.iconTokens.smPlus
                    iconName: rowItem.isExpanded ? "dashboard-arrow-down" : "dashboard-chevron-right"
                    iconColor: root.theme.textMuted
                }
            }
        }

        DeviceDetailsDrawer {
            visible: rowItem.isExpanded
            theme: root.theme
            device: rowItem.modelData
            pending: rowItem.isPending
            powered: root.powered
            onConnectRequested: function(dp) { root.connectRequested(dp) }
            onDisconnectRequested: function(dp) { root.disconnectRequested(dp) }
            onPairRequested: function(dp) { root.pairRequested(dp) }
            onCancelPairRequested: function(dp) { root.cancelPairRequested(dp) }
            onTrustToggled: function(dp, tr) { root.trustToggled(dp, tr) }
            onRenameRequested: function(dp, al) { root.renameRequested(dp, al) }
            onRemoveRequested: function(dp) { root.removeRequested(dp) }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: root.theme.spacingTokens.md

        // Search field when >= 4 devices or user already entered a query
        Rectangle {
            visible: root.powered && (root.totalCount >= 4 || root.queryText.length > 0)
            Layout.fillWidth: true
            implicitHeight: 34
            radius: root.theme.radiusSm
            color: root.theme.surface
            border.width: searchInput.activeFocus ? 1.5 : 1
            border.color: searchInput.activeFocus ? root.theme.accent : root.theme.borderSubtle

            SearchField {
                id: searchInput
                theme: root.theme
                anchors.fill: parent
                anchors.leftMargin: root.theme.popupInsets.standard
                anchors.rightMargin: root.theme.popupInsets.standard
                placeholderText: qsTr("Filter by name or address…")
                placeholderColor: root.theme.textMuted
                font.pixelSize: root.theme.typeTokens.body
                debounceInterval: 100
                onQueryChanged: function(q) { root.queryText = q }
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            EmptyState {
                visible: !root.powered
                anchors.centerIn: parent
                width: Math.min(parent.width - 24, 340)
                height: 120
                theme: root.theme
                tablerIcon: "bluetooth-off"
                iconSize: root.theme.iconTokens.hero
                title: qsTr("Bluetooth is turned off")
                subtitle: qsTr("Turn on the adapter above to view paired and nearby devices.")
            }

            EmptyState {
                visible: root.powered && root.queryText.trim().length > 0 && root.filteredCount === 0
                anchors.centerIn: parent
                width: Math.min(parent.width - 24, 340)
                height: 110
                theme: root.theme
                tablerIcon: "bar-search"
                title: qsTr("No matching devices")
                subtitle: qsTr("Try another device name or Bluetooth address.")
            }

            Flickable {
                id: scrollArea
                visible: root.powered && !(root.queryText.trim().length > 0 && root.filteredCount === 0)
                anchors.fill: parent
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                contentWidth: width
                contentHeight: listCol.implicitHeight

                WheelKinetic {
                    id: wheelKinetic
                    scrollTarget: scrollArea
                }

                ColumnLayout {
                    id: listCol
                    width: scrollArea.width - (scrollArea.contentHeight > scrollArea.height ? 8 : 0)
                    spacing: root.theme.spacingTokens.lg

                    // 1. CONNECTED
                    ColumnLayout {
                        visible: root.grouped.connected.length > 0
                        Layout.fillWidth: true
                        spacing: root.theme.spacingTokens.xsPlus

                        Text {
                            text: qsTr("CONNECTED")
                            color: root.theme.textMuted
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.typeTokens.caption
                            font.weight: Font.DemiBold
                            font.letterSpacing: 0.6
                            Accessible.role: Accessible.Heading
                        }

                        Repeater {
                            model: root.grouped.connected
                            delegate: DeviceRowItem {
                                sectionKind: "connected"
                            }
                        }
                    }

                    // 2. PAIRED DEVICES
                    ColumnLayout {
                        visible: root.grouped.paired.length > 0
                        Layout.fillWidth: true
                        spacing: root.theme.spacingTokens.xsPlus

                        Text {
                            text: qsTr("PAIRED DEVICES")
                            color: root.theme.textMuted
                            font.family: root.theme.fontFamily
                            font.pixelSize: root.theme.typeTokens.caption
                            font.weight: Font.DemiBold
                            font.letterSpacing: 0.6
                            Accessible.role: Accessible.Heading
                        }

                        Repeater {
                            model: root.grouped.paired
                            delegate: DeviceRowItem {
                                sectionKind: "paired"
                            }
                        }
                    }

                    // 3. NEARBY DEVICES
                    ColumnLayout {
                        visible: root.grouped.discovered.length > 0 || root.queryText.trim().length === 0
                        Layout.fillWidth: true
                        spacing: root.theme.spacingTokens.xsPlus

                        RowLayout {
                            Layout.fillWidth: true

                            Text {
                                Layout.fillWidth: true
                                text: qsTr("NEARBY DEVICES")
                                color: root.theme.textMuted
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.caption
                                font.weight: Font.DemiBold
                                font.letterSpacing: 0.6
                                Accessible.role: Accessible.Heading
                            }

                            Text {
                                visible: root.scanActive
                                text: qsTr("Scanning…")
                                color: root.theme.networkAccent
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.caption
                                font.weight: Font.Medium
                            }
                        }

                        EmptyState {
                            visible: root.grouped.discovered.length === 0 && root.queryText.trim().length === 0
                            Layout.fillWidth: true
                            implicitHeight: 68
                            theme: root.theme
                            title: root.scanActive
                                ? qsTr("Searching for nearby devices…")
                                : qsTr("No nearby devices found")
                            titleSize: root.theme.typeTokens.meta
                        }

                        Repeater {
                            model: root.grouped.discovered
                            delegate: DeviceRowItem {
                                sectionKind: "discovered"
                            }
                        }
                    }
                }
            }

            ScrollBar {
                target: scrollArea
                theme: root.theme
                wheelController: wheelKinetic
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                anchors.right: parent.right
            }
        }
    }
}

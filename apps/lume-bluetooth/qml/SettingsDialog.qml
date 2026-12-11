pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../../../components"

Item {
    id: root

    required property var theme
    required property var activeAdapter
    required property bool powered

    property bool opened: false

    signal closed()
    signal discoverableToggled(bool enabled)

    visible: root.opened

    Rectangle {
        anchors.fill: parent
        color: root.theme.withAlpha(root.theme.backgroundOpaque, 0.72)

        TapHandler { onTapped: root.closed() }
    }

    Rectangle {
        anchors.centerIn: parent
        width: Math.min(parent.width - 28, 396)
        implicitHeight: col.implicitHeight + root.theme.popupInsets.panel * 2
        radius: root.theme.radiusLg
        color: root.theme.surface
        border.width: 1
        border.color: root.theme.border

        Keys.onEscapePressed: root.closed()

        ColumnLayout {
            id: col
            anchors.fill: parent
            anchors.margins: root.theme.popupInsets.panel
            spacing: root.theme.spacingTokens.md

            RowLayout {
                Layout.fillWidth: true

                Text {
                    Layout.fillWidth: true
                    text: qsTr("Settings")
                    color: root.theme.foreground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.titleLarge
                    font.weight: Font.Bold
                    Accessible.role: Accessible.Heading
                }

                CloseButton {
                    theme: root.theme
                    accessibleLabel: qsTr("Close settings")
                    onClicked: root.closed()
                }
            }

            // Adapter discoverable visibility toggle
            RowLayout {
                visible: Boolean(root.activeAdapter)
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.sm

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2

                    Text {
                        text: qsTr("Discoverable")
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                        font.weight: Font.DemiBold
                    }

                    Text {
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                        text: qsTr("Allow nearby devices to find this computer")
                        color: root.theme.textMuted
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.caption
                    }
                }

                MaterialSwitch {
                    id: discSwitch
                    theme: root.theme
                    checked: Boolean(root.activeAdapter && root.activeAdapter.discoverable)
                    enabled: root.powered
                    accessibleLabel: qsTr("Discoverable")
                    onClicked: root.discoverableToggled(discSwitch.checked)
                }
            }

            Rectangle {
                Layout.fillWidth: true
                height: 1
                color: root.theme.borderSubtle
            }

            // Theme sync with Lume Shell
            RowLayout {
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.sm

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2

                    Text {
                        text: qsTr("Follow Lume Shell theme")
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.body
                        font.weight: Font.DemiBold
                    }

                    Text {
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                        text: root.theme.syncedFromLumeShell
                            ? qsTr("Synced: %1").arg(String(root.theme.activeThemeName || ""))
                            : qsTr("Using standalone Lume Original palette")
                        textFormat: Text.PlainText
                        color: root.theme.textMuted
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.caption
                    }
                }

                MaterialSwitch {
                    id: syncSwitch
                    theme: root.theme
                    checked: Boolean(root.theme.syncWithLumeShell)
                    accessibleLabel: qsTr("Follow Lume Shell theme")
                    onClicked: root.theme.syncWithLumeShell = syncSwitch.checked
                }
            }

            // Standalone theme mode chips
            ColumnLayout {
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.xs

                Text {
                    text: qsTr("Appearance")
                    color: root.theme.textMuted
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.caption
                    font.weight: Font.DemiBold
                }

                Flow {
                    Layout.fillWidth: true
                    spacing: root.theme.spacingTokens.xs

                    Repeater {
                        model: [
                            { id: "auto", label: qsTr("Auto") },
                            { id: "dark", label: qsTr("Dark") },
                            { id: "light", label: qsTr("Light") },
                            { id: "oled", label: qsTr("OLED") }
                        ]

                        delegate: Rectangle {
                            id: modeChip
                            required property var modelData
                            readonly property bool selected: String(root.theme.themeMode) === String(modeChip.modelData.id)
                            implicitWidth: modeLbl.implicitWidth + 16
                            implicitHeight: 26
                            radius: root.theme.radiusSm
                            color: modeChip.selected ? root.theme.accentMuted : root.theme.surfaceElevated
                            border.width: activeFocus ? 2 : 1
                            border.color: activeFocus
                                ? root.theme.accent
                                : (modeChip.selected ? root.theme.accent : root.theme.borderSubtle)
                            activeFocusOnTab: true
                            Keys.onReturnPressed: root.theme.themeMode = String(modeChip.modelData.id)
                            Keys.onSpacePressed: root.theme.themeMode = String(modeChip.modelData.id)

                            Text {
                                id: modeLbl
                                anchors.centerIn: parent
                                text: String(modeChip.modelData.label)
                                color: modeChip.selected ? root.theme.accent : root.theme.offWhite
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.meta
                                font.weight: modeChip.selected ? Font.DemiBold : Font.Normal
                            }

                            TapHandler {
                                onTapped: root.theme.themeMode = String(modeChip.modelData.id)
                            }
                        }
                    }
                }
            }

            // Language selector (en / pt_BR)
            ColumnLayout {
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.xs

                Text {
                    text: qsTr("Language")
                    color: root.theme.textMuted
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.caption
                    font.weight: Font.DemiBold
                }

                Flow {
                    Layout.fillWidth: true
                    spacing: root.theme.spacingTokens.xs

                    Repeater {
                        model: [
                            { id: "auto", label: qsTr("System") },
                            { id: "en", label: "English" },
                            { id: "pt_BR", label: "Português (Brasil)" }
                        ]

                        delegate: Rectangle {
                            id: langChip
                            required property var modelData
                            readonly property bool selected: String(root.theme.language) === String(langChip.modelData.id)
                            implicitWidth: langLbl.implicitWidth + 16
                            implicitHeight: 26
                            radius: root.theme.radiusSm
                            color: langChip.selected ? root.theme.accentMuted : root.theme.surfaceElevated
                            border.width: activeFocus ? 2 : 1
                            border.color: activeFocus
                                ? root.theme.accent
                                : (langChip.selected ? root.theme.accent : root.theme.borderSubtle)
                            activeFocusOnTab: true
                            Keys.onReturnPressed: root.theme.language = String(langChip.modelData.id)
                            Keys.onSpacePressed: root.theme.language = String(langChip.modelData.id)

                            Text {
                                id: langLbl
                                anchors.centerIn: parent
                                text: String(langChip.modelData.label)
                                color: langChip.selected ? root.theme.accent : root.theme.offWhite
                                font.family: root.theme.fontFamily
                                font.pixelSize: root.theme.typeTokens.meta
                            }

                            TapHandler {
                                onTapped: root.theme.language = String(langChip.modelData.id)
                            }
                        }
                    }
                }
            }

            // Animations toggle (reduced motion)
            RowLayout {
                Layout.fillWidth: true
                spacing: root.theme.spacingTokens.sm

                Text {
                    Layout.fillWidth: true
                    text: qsTr("Enable animations")
                    color: root.theme.foreground
                    font.family: root.theme.fontFamily
                    font.pixelSize: root.theme.typeTokens.body
                }

                MaterialSwitch {
                    id: animSwitch
                    theme: root.theme
                    checked: Boolean(root.theme.qmlAnimationsEnabled)
                    accessibleLabel: qsTr("Enable animations")
                    onClicked: root.theme.qmlAnimationsEnabled = animSwitch.checked
                }
            }
        }
    }
}

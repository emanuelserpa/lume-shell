pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import qs.components
import qs.services
import "../services/BluetoothModel.js" as BluetoothModel

PopupWindow {
    id: root

    required property var theme
    required property Item target

    signal openedChanged(bool opened)
    signal manageRequested()

    readonly property bool backendReady: BluetoothState.backendReady
    readonly property bool powered: BluetoothState.powered
    readonly property bool available: BluetoothState.available
    readonly property var connectedDevices: BluetoothState.connectedDevices
    readonly property var pairedDevices: BluetoothState.pairedDevices
    readonly property var powerOp: BluetoothState.activeAdapter
        ? BluetoothState.pendingOpFor(BluetoothState.activeAdapter.path)
        : null
    readonly property bool powerBusy: root.powerOp !== null && root.powerOp.kind === "power"
    readonly property bool hasAdapterError: BluetoothState.errorText.length > 0
        && (BluetoothState.errorTarget.length === 0
            || (BluetoothState.activeAdapter !== null
                && BluetoothState.errorTarget === String(BluetoothState.activeAdapter.path)))

    // PopupAnchor metadata is incomplete in this qmllint version.
    // qmllint disable missing-property unqualified unresolved-type
    anchor.item: target
    // qmllint disable missing-type
    anchor.edges: Edges.Bottom | Edges.Right
    anchor.gravity: Edges.Bottom | Edges.Left
    // qmllint enable missing-type
    anchor.margins.top: root.theme.popupInsets.small
    // qmllint enable missing-property unqualified unresolved-type

    readonly property real fixedHeaderHeight: 14 + 38 + 10 + 1 + 10 + 14
    readonly property real footerHeight: 40
    implicitWidth: root.theme.popupWidths.large
    implicitHeight: Math.min(480, fixedHeaderHeight + Math.min(340, scrollContent.implicitHeight) + footerHeight)

    color: "transparent"
    surfaceFormat.opaque: false
    visible: false
    grabFocus: true

    onVisibleChanged: {
        root.openedChanged(visible)
        if (visible)
            card.forceActiveFocus()
    }

    function batteryColor(status) {
        if (status === "low")
            return root.theme.red
        if (status === "medium")
            return root.theme.yellow
        return root.theme.green
    }

    PopupCard {
        id: card
        theme: root.theme
        opened: root.visible
        anchors.fill: parent
        cardClip: true

        Keys.onEscapePressed: root.visible = false

        PopupHeader {
            id: headerSection
            theme: root.theme
            leadingTablerIcon: root.powered ? "bluetooth" : "bluetooth-off"
            leadingIconColor: !root.powered
                ? root.theme.grey
                : (root.connectedDevices.length > 0 ? root.theme.primary : root.theme.secondary)
            title: "Bluetooth"
            subtitle: {
                if (!root.backendReady)
                    return "Reconectando…"
                if (root.powerBusy)
                    return "Aplicando alteração…"
                if (root.hasAdapterError)
                    return BluetoothState.errorText
                if (!root.available)
                    return "Bluetooth indisponível"
                if (!root.powered)
                    return "Desligado"
                if (root.connectedDevices.length > 0) {
                    const first = root.connectedDevices[0]
                    const bat = BluetoothModel.batteryInfo(first)
                    return BluetoothModel.displayName(first)
                        + (bat ? " • " + bat.pct + "%" : "")
                        + (root.connectedDevices.length > 1 ? " (+" + (root.connectedDevices.length - 1) + ")" : "")
                }
                return BluetoothState.scanActive ? "Busca ativa no sistema" : "Ligado"
            }
            subtitleColor: root.hasAdapterError
                ? root.theme.red
                : (root.powerBusy
                   ? root.theme.primary
                   : (root.connectedDevices.length > 0
                      ? root.theme.primary
                      : root.theme.surfaceVariantForeground))

            PopupIconButton {
                width: 26
                height: 26
                visible: root.backendReady && root.available
                anchors.verticalCenter: parent.verticalCenter
                theme: root.theme
                tablerIcon: "bar-refresh"
                onClicked: BluetoothState.refresh()
            }

            PopupSettingsButton {
                width: 26
                height: 26
                anchors.verticalCenter: parent.verticalCenter
                theme: root.theme
                onClicked: root.manageRequested()
            }

            MaterialSwitch {
                anchors.verticalCenter: parent.verticalCenter
                theme: root.theme
                checked: root.powered
                enabled: root.backendReady && root.available && !root.powerBusy
                accessibleLabel: "Bluetooth"
                onClicked: BluetoothState.setPowered(checked)
            }
        }

        Rectangle {
            id: divider
            anchors.top: headerSection.bottom
            anchors.topMargin: root.theme.popupInsets.standard
            anchors.left: parent.left
            anchors.leftMargin: root.theme.popupInsets.outer
            anchors.right: parent.right
            anchors.rightMargin: root.theme.popupInsets.outer
            height: 1
            color: root.theme.outlineVariant
        }

        Flickable {
            id: scrollArea
            anchors.top: divider.bottom
            anchors.topMargin: root.theme.popupInsets.standard
            anchors.left: parent.left
            anchors.leftMargin: root.theme.popupInsets.outer
            anchors.right: parent.right
            anchors.rightMargin: root.theme.popupInsets.outer
            anchors.bottom: footerDivider.top
            anchors.bottomMargin: root.theme.spacingTokens.sm
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            contentWidth: width
            contentHeight: scrollContent.implicitHeight

            WheelKinetic { scrollTarget: scrollArea }

            Column {
                id: scrollContent
                width: parent.width
                spacing: root.theme.spacingTokens.lg

                EmptyState {
                    visible: !root.backendReady
                    width: parent.width
                    height: 52
                    theme: root.theme
                    tablerIcon: "bluetooth-off"
                    title: "Reconectando serviço Bluetooth…"
                }

                EmptyState {
                    visible: root.backendReady && !root.available
                    width: parent.width
                    height: 52
                    theme: root.theme
                    tablerIcon: "bluetooth-off"
                    title: "Nenhum adaptador Bluetooth encontrado"
                }

                EmptyState {
                    visible: root.backendReady && root.available && !root.powered
                    width: parent.width
                    height: 52
                    theme: root.theme
                    tablerIcon: "bluetooth-off"
                    title: "Ligue o Bluetooth para conectar dispositivos"
                }

                EmptyState {
                    visible: root.backendReady
                        && root.available
                        && root.powered
                        && root.connectedDevices.length === 0
                        && root.pairedDevices.length === 0
                    width: parent.width
                    height: 56
                    theme: root.theme
                    tablerIcon: "bluetooth"
                    title: "Nenhum dispositivo salvo"
                    subtitle: "Abra Conectividade para procurar e parear"
                }

                // Conectados
                Column {
                    visible: root.powered && root.connectedDevices.length > 0
                    width: parent.width
                    spacing: root.theme.spacingTokens.xsPlus

                    Text {
                        text: "CONECTADOS"
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                        font.letterSpacing: 0.5
                    }

                    Column {
                        width: parent.width
                        spacing: root.theme.spacingTokens.xs

                        Repeater {
                            model: root.connectedDevices

                            delegate: PopupListRow {
                                id: connRow
                                required property var modelData
                                readonly property string devPath: String(connRow.modelData.path ?? "")
                                readonly property var op: BluetoothState.pendingOpFor(connRow.devPath)
                                readonly property var bat: BluetoothModel.batteryInfo(connRow.modelData)
                                readonly property bool hasErr: BluetoothState.errorTarget === connRow.devPath
                                    && BluetoothState.errorText.length > 0
                                theme: root.theme
                                rowHeight: 44
                                active: true
                                activeBorderColor: root.theme.withAlpha(root.theme.primary, 0.35)
                                leadingTablerIcon: BluetoothModel.iconFor(
                                    connRow.modelData.category,
                                    connRow.modelData.icon,
                                    connRow.modelData.name
                                )
                                leadingIconColor: root.theme.primary
                                leadingIconPixelSize: root.theme.iconTokens.lgPlus
                                title: BluetoothModel.displayName(connRow.modelData)
                                titlePixelSize: root.theme.typeTokens.subtitle
                                subtitle: connRow.op
                                    ? BluetoothModel.opStatusLabel(connRow.op.kind)
                                    : (connRow.hasErr
                                       ? BluetoothState.errorText
                                       : (connRow.bat ? "Conectado · " + connRow.bat.label : "Conectado"))
                                subtitleColor: connRow.hasErr
                                    ? root.theme.red
                                    : (connRow.bat && connRow.bat.status === "low"
                                       ? root.theme.red
                                       : root.theme.primary)
                                trailing: Row {
                                    spacing: root.theme.spacingTokens.sm

                                    TablerIcon {
                                        visible: connRow.bat !== null
                                        width: root.theme.iconTokens.sm
                                        height: root.theme.iconTokens.sm
                                        iconName: "battery"
                                        iconColor: connRow.bat ? root.batteryColor(connRow.bat.status) : root.theme.offWhite
                                        anchors.verticalCenter: parent.verticalCenter
                                    }

                                    Rectangle {
                                        width: 78
                                        height: 24
                                        radius: root.theme.radiusSm
                                        opacity: connRow.op ? 0.6 : 1.0
                                        color: discHover.hovered
                                            ? root.theme.withAlpha(root.theme.red, 0.25)
                                            : root.theme.withAlpha(root.theme.red, 0.12)
                                        border.width: 1
                                        border.color: root.theme.withAlpha(root.theme.red, 0.30)

                                        Text {
                                            anchors.centerIn: parent
                                            text: "Desconectar"
                                            color: root.theme.red
                                            font.family: root.theme.fontFamily
                                            font.pixelSize: root.theme.typeTokens.caption
                                        }

                                        HoverHandler { id: discHover }
                                        TapHandler {
                                            enabled: root.backendReady && connRow.op === null
                                            onTapped: BluetoothState.disconnect(connRow.devPath)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Pareados / conhecidos
                Column {
                    visible: root.powered && root.pairedDevices.length > 0
                    width: parent.width
                    spacing: root.theme.spacingTokens.xsPlus

                    Text {
                        text: "CONHECIDOS"
                        color: root.theme.foreground
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.DemiBold
                        font.letterSpacing: 0.5
                    }

                    Column {
                        width: parent.width
                        spacing: root.theme.spacingTokens.xs

                        Repeater {
                            model: root.pairedDevices

                            delegate: PopupListRow {
                                id: pairedRow
                                required property var modelData
                                readonly property string devPath: String(pairedRow.modelData.path ?? "")
                                readonly property var op: BluetoothState.pendingOpFor(pairedRow.devPath)
                                readonly property bool hasErr: BluetoothState.errorTarget === pairedRow.devPath
                                    && BluetoothState.errorText.length > 0
                                theme: root.theme
                                rowHeight: 42
                                leadingTablerIcon: BluetoothModel.iconFor(
                                    pairedRow.modelData.category,
                                    pairedRow.modelData.icon,
                                    pairedRow.modelData.name
                                )
                                leadingIconColor: root.theme.offWhite
                                leadingIconPixelSize: root.theme.iconTokens.lgPlus
                                title: BluetoothModel.displayName(pairedRow.modelData)
                                subtitle: pairedRow.op
                                    ? BluetoothModel.opStatusLabel(pairedRow.op.kind)
                                    : (pairedRow.hasErr
                                       ? BluetoothState.errorText
                                       : (pairedRow.modelData.pairing ? "Pareando…" : (pairedRow.modelData.paired ? "Pareado" : "Conhecido")))
                                subtitleColor: pairedRow.hasErr
                                    ? root.theme.red
                                    : (pairedRow.op || pairedRow.modelData.pairing
                                       ? root.theme.primary
                                       : root.theme.surfaceVariantForeground)
                                trailing: Rectangle {
                                    width: pairedRow.modelData.pairing ? 66 : 64
                                    height: 24
                                    radius: root.theme.radiusSm
                                    opacity: pairedRow.op && !pairedRow.modelData.pairing ? 0.6 : 1.0
                                    color: pairedRow.modelData.pairing
                                        ? root.theme.withAlpha(root.theme.red, 0.14)
                                        : (connHover.hovered
                                           ? root.theme.withAlpha(root.theme.primary, 0.25)
                                           : root.theme.withAlpha(root.theme.primary, 0.12))
                                    border.width: 1
                                    border.color: pairedRow.modelData.pairing
                                        ? root.theme.withAlpha(root.theme.red, 0.30)
                                        : root.theme.withAlpha(root.theme.primary, 0.30)

                                    Text {
                                        anchors.centerIn: parent
                                        text: pairedRow.modelData.pairing ? "Cancelar" : "Conectar"
                                        color: pairedRow.modelData.pairing ? root.theme.red : root.theme.primary
                                        font.family: root.theme.fontFamily
                                        font.pixelSize: root.theme.typeTokens.caption
                                        font.weight: Font.DemiBold
                                    }

                                    HoverHandler { id: connHover }
                                    TapHandler {
                                        enabled: root.backendReady && (pairedRow.modelData.pairing || pairedRow.op === null)
                                        onTapped: {
                                            if (pairedRow.modelData.pairing)
                                                BluetoothState.cancelPair(pairedRow.devPath)
                                            else
                                                BluetoothState.connect(pairedRow.devPath)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Rectangle {
            id: footerDivider
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: footerRow.top
            anchors.leftMargin: root.theme.popupInsets.outer
            anchors.rightMargin: root.theme.popupInsets.outer
            height: 1
            color: root.theme.outlineVariant
        }

        Item {
            id: footerRow
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: root.footerHeight

            Rectangle {
                anchors.fill: parent
                anchors.margins: root.theme.spacingTokens.xs
                radius: root.theme.radiusSm
                color: manageHover.hovered ? root.theme.glassHoverSurface : "transparent"

                Row {
                    anchors.centerIn: parent
                    spacing: root.theme.spacingTokens.xsPlus

                    TablerIcon {
                        width: root.theme.iconTokens.smPlus
                        height: root.theme.iconTokens.smPlus
                        iconName: "bluetooth"
                        iconColor: manageHover.hovered ? root.theme.primary : root.theme.offWhite
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Text {
                        text: "Gerenciar em Conectividade"
                        color: manageHover.hovered ? root.theme.primary : root.theme.offWhite
                        font.family: root.theme.fontFamily
                        font.pixelSize: root.theme.typeTokens.meta
                        font.weight: Font.Medium
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }

                HoverHandler { id: manageHover }
                TapHandler { onTapped: root.manageRequested() }
            }
        }
    }

    Shortcut {
        sequence: "Escape"
        onActivated: root.visible = false
    }
}

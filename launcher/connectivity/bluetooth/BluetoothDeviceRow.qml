pragma ComponentBehavior: Bound

import QtQuick
import qs.components
import qs.services
import "../../../services/BluetoothModel.js" as BluetoothModel

PopupListRow {
    id: root

    required property var themeColors
    required property var device
    property bool selected: false
    property string stateGroup: "available" // "connected" | "paired" | "available"

    signal activated()

    readonly property string devPath: String(root.device?.path ?? "")
    readonly property var op: BluetoothState.pendingOpFor(root.devPath)
    readonly property var bat: BluetoothModel.batteryInfo(root.device)
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary

    theme: root.themeColors
    rowHeight: root.stateGroup === "connected" ? 44 : (root.stateGroup === "paired" ? 42 : 40)
    active: root.selected
    activeBorderColor: root.cAccent
    leadingTablerIcon: BluetoothModel.iconFor(root.device?.category, root.device?.icon, root.device?.name)
    leadingIconColor: root.stateGroup === "connected"
        ? root.cAccent
        : (root.stateGroup === "paired" ? root.themeColors.surfaceForeground : root.themeColors.surfaceVariantForeground)
    title: BluetoothModel.displayName(root.device)
    subtitle: {
        if (root.op)
            return BluetoothModel.opStatusLabel(root.op.kind)
        if (root.stateGroup === "connected")
            return root.bat ? "Conectado · " + root.bat.label : "Conectado"
        if (root.stateGroup === "paired")
            return root.device?.pairing ? "Pareando…" : (root.device?.paired ? "Pareado" : "Conhecido")
        const cat = BluetoothModel.categoryLabel(root.device?.category)
        if (root.device?.rssi !== null && root.device?.rssi !== undefined)
            return cat + " · " + root.device.rssi + " dBm"
        return cat
    }
    subtitleColor: {
        if (root.op || root.device?.pairing)
            return root.cAccent
        if (root.stateGroup === "connected")
            return (root.bat && root.bat.status === "low") ? root.themeColors.red : root.cAccent
        return root.themeColors.surfaceVariantForeground
    }
    trailing: TablerIcon {
        visible: root.stateGroup === "connected" && Boolean(root.device?.trusted)
        width: root.themeColors.iconTokens.sm
        height: root.themeColors.iconTokens.sm
        iconName: "check"
        iconColor: root.themeColors.green
    }

    TapHandler {
        onTapped: root.activated()
    }
}

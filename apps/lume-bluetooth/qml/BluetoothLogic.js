.pragma library

function activeAdapter(snapshot) {
    if (!snapshot)
        return null
    const adapters = snapshot.adapters || []
    const activePath = String(snapshot.active_adapter_path || "")
    for (let i = 0; i < adapters.length; i++) {
        if (String(adapters[i].path || "") === activePath)
            return adapters[i]
    }
    return adapters.length > 0 ? adapters[0] : null
}

function deviceDisplayName(device) {
    if (!device)
        return ""
    const alias = String(device.alias || "").trim()
    if (alias.length > 0)
        return alias
    const name = String(device.name || "").trim()
    if (name.length > 0)
        return name
    return String(device.address || "")
}

function isHumanDiscoveredName(device) {
    if (!device)
        return false
    const raw = String(device.name || device.alias || "").trim()
    if (raw.length === 0)
        return false
    if (/^([0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}$/.test(raw))
        return false
    if (/^[0-9A-Fa-f]{8}-([0-9A-Fa-f]{4}-){3}[0-9A-Fa-f]{12}$/.test(raw))
        return false
    return true
}

function filterAdapterDevices(snapshot, queryText) {
    const adapter = activeAdapter(snapshot)
    if (!adapter || !adapter.powered)
        return { connected: [], paired: [], discovered: [] }

    const adapterPath = String(adapter.path || "")
    const q = String(queryText || "").trim().toLowerCase()
    const devs = snapshot.devices || []

    const connected = []
    const paired = []
    const discovered = []

    for (let i = 0; i < devs.length; i++) {
        const d = devs[i]
        if (String(d.adapter_path || "") !== adapterPath)
            continue

        const display = deviceDisplayName(d).toLowerCase()
        const addr = String(d.address || "").toLowerCase()
        if (q.length > 0 && !display.includes(q) && !addr.includes(q))
            continue

        if (d.connected) {
            connected.push(d)
        } else if (d.paired) {
            paired.push(d)
        } else if (isHumanDiscoveredName(d)) {
            discovered.push(d)
        }
    }

    return {
        connected: connected,
        paired: paired,
        discovered: discovered
    }
}

function pendingOpForTarget(snapshot, targetPath) {
    const ops = snapshot && snapshot.pending_ops ? snapshot.pending_ops : []
    for (let i = ops.length - 1; i >= 0; i--) {
        const op = ops[i]
        if (String(op.target_path || "") === String(targetPath || "")
                && (op.phase === "requested" || op.phase === "pending")) {
            return op
        }
    }
    return null
}

function iconForCategory(category) {
    switch (String(category || "")) {
    case "audio_headphones":
    case "audio_speaker":
        return "headphones"
    case "input_keyboard":
        return "bar-keyboard"
    case "input_mouse":
        return "mouse"
    case "input_gamepad":
        return "bar-game"
    case "phone":
        return "device-mobile"
    case "computer":
        return "device-desktop"
    case "wearable":
        return "bar-clock"
    default:
        return "bluetooth"
    }
}

function categoryAccentColor(category, theme) {
    if (!theme)
        return "white"
    switch (String(category || "")) {
    case "audio_headphones":
    case "audio_speaker":
        return theme.mediaAccent
    case "input_mouse":
    case "computer":
        return theme.navigationAccent
    case "input_keyboard":
    case "wearable":
        return theme.clockAccent
    case "phone":
        return theme.notificationAccent
    case "input_gamepad":
        return theme.updateAccent
    default:
        return theme.networkAccent
    }
}

function batteryNumber(device) {
    if (!device || device.battery === null || device.battery === undefined)
        return -1
    const n = Number(device.battery)
    if (isNaN(n) || n < 0 || n > 100)
        return -1
    return Math.round(n)
}

function formatPasskey6(val) {
    const s = String(Math.max(0, Number(val || 0)))
    return s.padStart(6, "0")
}

function localizedError(code) {
    switch (String(code || "")) {
    case "err_bluez_unavailable":
        return qsTr("Bluetooth service is unavailable.")
    case "err_no_adapter":
        return qsTr("No Bluetooth adapter was detected.")
    case "err_adapter_off":
        return qsTr("Turn on Bluetooth before performing this action.")
    case "err_adapter_mismatch":
        return qsTr("The selected device belongs to a different adapter.")
    case "err_device_not_found":
        return qsTr("The device is no longer available.")
    case "err_auth_rejected":
        return qsTr("Authentication was rejected.")
    case "err_auth_timeout":
        return qsTr("Authentication timed out.")
    case "err_auth_canceled":
        return qsTr("Pairing was cancelled.")
    case "err_connection_failed":
        return qsTr("Could not connect to the device.")
    case "err_operation_in_flight":
        return qsTr("Another operation is already running on this device.")
    case "err_permission_denied":
        return qsTr("Bluetooth operation was denied by system policy.")
    case "err_unsupported":
        return qsTr("This device does not support the requested operation.")
    case "err_invalid_input":
        return qsTr("Please check the entered value.")
    default:
        return String(code || "").length > 0
               ? qsTr("Bluetooth operation failed.")
               : ""
    }
}

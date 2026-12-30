.pragma library

function displayName(device) {
    if (!device)
        return ""
    const alias = String(device.alias ?? "").trim()
    if (alias.length > 0)
        return alias
    const name = String(device.name ?? "").trim()
    if (name.length > 0)
        return name
    return String(device.address ?? "")
}

function isNamedDiscoveryDevice(device) {
    if (!device)
        return false
    const raw = String(device.alias || device.name || "").trim()
    if (raw.length === 0)
        return false
    const mac = String(device.address ?? "").trim()
    if (mac.length > 0 && raw.toLowerCase() === mac.toLowerCase())
        return false
    if (/^[0-9a-f]{2}([-:][0-9a-f]{2}){5}$/i.test(raw))
        return false
    return true
}

function compareByName(a, b) {
    return displayName(a).toLowerCase().localeCompare(displayName(b).toLowerCase())
}

function partitionDevices(devices, activeAdapterPath) {
    const connected = []
    const paired = []
    const available = []
    const seen = {}
    const list = Array.isArray(devices) ? devices : []
    const adapter = String(activeAdapterPath ?? "")

    for (let i = 0; i < list.length; i++) {
        const dev = list[i]
        if (!dev)
            continue
        const devAdapter = String(dev.adapter_path ?? "")
        if (adapter.length > 0 && devAdapter.length > 0 && devAdapter !== adapter)
            continue
        const key = String(dev.path || dev.address || "")
        if (key.length > 0) {
            if (seen[key])
                continue
            seen[key] = true
        }
        if (dev.connected) {
            connected.push(dev)
        } else if (dev.paired || dev.pairing || dev.trusted) {
            paired.push(dev)
        } else if (isNamedDiscoveryDevice(dev)) {
            available.push(dev)
        }
    }

    connected.sort(compareByName)
    paired.sort(compareByName)
    available.sort(function(a, b) {
        const ra = (a.rssi !== undefined && a.rssi !== null) ? Number(a.rssi) : -999
        const rb = (b.rssi !== undefined && b.rssi !== null) ? Number(b.rssi) : -999
        if (ra !== rb)
            return rb - ra
        return compareByName(a, b)
    })

    return {
        connected: connected,
        paired: paired,
        available: available
    }
}

function iconFor(category, iconName, deviceName) {
    switch (String(category ?? "")) {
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
    }

    const full = (String(iconName ?? "") + " " + String(deviceName ?? "")).toLowerCase()
    if (full.includes("headset") || full.includes("headphone") || full.includes("audio")
            || full.includes("earphone") || full.includes("earbuds") || full.includes("moondrop")
            || full.includes("airpods") || full.includes("buds") || full.includes("speaker"))
        return "headphones"
    if (full.includes("gamepad") || full.includes("controller") || full.includes("joystick")
            || full.includes("xbox") || full.includes("ps4") || full.includes("ps5")
            || full.includes("dualshock") || full.includes("dualsense"))
        return "bar-game"
    if (full.includes("keyboard") || full.includes("teclado") || full.includes("keychron"))
        return "bar-keyboard"
    if (full.includes("mouse") || full.includes("trackpad"))
        return "mouse"
    if (full.includes("phone") || full.includes("iphone") || full.includes("android")
            || full.includes("galaxy") || full.includes("pixel"))
        return "device-mobile"
    if (full.includes("computer") || full.includes("laptop") || full.includes("desktop"))
        return "device-desktop"
    if (full.includes("watch") || full.includes("band"))
        return "bar-clock"
    return "bluetooth"
}

function categoryLabel(category) {
    switch (String(category ?? "")) {
    case "audio_headphones": return "Fones de ouvido"
    case "audio_speaker": return "Alto-falante"
    case "input_keyboard": return "Teclado"
    case "input_mouse": return "Mouse"
    case "input_gamepad": return "Controle"
    case "phone": return "Telefone"
    case "computer": return "Computador"
    case "wearable": return "Vestível"
    default: return "Dispositivo"
    }
}

function batteryInfo(device) {
    if (!device || !device.connected)
        return null
    if (device.battery === null || device.battery === undefined)
        return null
    const pct = Number(device.battery)
    if (!isFinite(pct) || pct < 0 || pct > 100)
        return null
    const rounded = Math.round(pct)
    let status = "good"
    let stateLabel = "Bateria boa"
    if (rounded <= 15) {
        status = "low"
        stateLabel = "Bateria baixa"
    } else if (rounded <= 35) {
        status = "medium"
        stateLabel = "Bateria média"
    }
    return {
        pct: rounded,
        status: status,
        label: rounded + "% · " + stateLabel
    }
}

function pendingOpForTarget(pendingOps, targetPath) {
    const list = Array.isArray(pendingOps) ? pendingOps : []
    const target = String(targetPath ?? "")
    if (target.length === 0)
        return null
    for (let i = list.length - 1; i >= 0; i--) {
        const op = list[i]
        if (!op)
            continue
        if (String(op.target_path ?? "") === target
                && (op.phase === "requested" || op.phase === "pending"))
            return op
    }
    return null
}

function opStatusLabel(kind) {
    switch (String(kind ?? "")) {
    case "connect": return "Conectando…"
    case "disconnect": return "Desconectando…"
    case "pair": return "Pareando…"
    case "cancel_pair": return "Cancelando pareamento…"
    case "remove": return "Removendo…"
    case "trust":
    case "untrust": return "Atualizando confiança…"
    case "rename": return "Renomeando…"
    case "power": return "Aplicando alteração…"
    case "discoverable": return "Atualizando visibilidade…"
    default: return "Aguarde…"
    }
}

function tooltipFor(bluezAvailable, adapter, connectedDevices) {
    if (!bluezAvailable || !adapter)
        return "Bluetooth indisponível"
    if (!adapter.powered)
        return "Bluetooth desligado"
    const list = Array.isArray(connectedDevices) ? connectedDevices : []
    if (list.length === 0)
        return "Bluetooth: Nenhum dispositivo"
    if (list.length === 1) {
        const dev = list[0]
        const bat = batteryInfo(dev)
        return "Bluetooth: " + displayName(dev) + (bat ? " • " + bat.pct + "%" : "")
    }
    const firstTwo = [displayName(list[0]), displayName(list[1])].join(", ")
    return "Bluetooth: " + firstTwo + (list.length > 2 ? " (+" + (list.length - 2) + ")" : "")
}

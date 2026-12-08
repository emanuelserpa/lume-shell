.pragma library

var ZONES = [
    { id: "left", label: "Esquerda" },
    { id: "center", label: "Centro" },
    { id: "right", label: "Direita" }
]

var MODULES = [
    { id: "start", label: "Busca", glyph: "", defaultZone: "left" },
    { id: "workspaces", label: "Workspaces", glyph: "󰖟", defaultZone: "left" },
    { id: "weather", label: "Clima", glyph: "󰖕", defaultZone: "center" },
    { id: "clock", label: "Relógio", glyph: "󰥔", defaultZone: "center" },
    { id: "media", label: "Mídia", glyph: "", defaultZone: "right" },
    { id: "status", label: "Indicadores", glyph: "󰑊", defaultZone: "right" },
    { id: "tray", label: "Bandeja", glyph: "󰏖", defaultZone: "right" },
    { id: "network", label: "Rede", glyph: "󰖩", defaultZone: "right" },
    { id: "bluetooth", label: "Bluetooth", glyph: "󰂯", defaultZone: "right" },
    { id: "printer", label: "Impressora", glyph: "󰐪", defaultZone: "right" },
    { id: "monitor", label: "Monitor", glyph: "󰍛", defaultZone: "right" },
    { id: "updates", label: "Atualizações", glyph: "󰚰", defaultZone: "right" },
    { id: "battery", label: "Bateria", glyph: "󰁹", defaultZone: "right" },
    { id: "audio", label: "Áudio", glyph: "󰕾", defaultZone: "right" },
    { id: "notifications", label: "Notificações", glyph: "󰂚", defaultZone: "right" }
]

var _KNOWN_BY_ID = (function() {
    const map = ({})
    for (let i = 0; i < MODULES.length; i++)
        map[MODULES[i].id] = MODULES[i]
    return map
})()

function isValidZone(zone) {
    return zone === "left" || zone === "center" || zone === "right"
}

function isKnownModule(moduleId) {
    return Boolean(_KNOWN_BY_ID[String(moduleId ?? "")])
}

function metaFor(moduleId) {
    return _KNOWN_BY_ID[String(moduleId ?? "")] ?? null
}

function defaultLayout() {
    return {
        left: ["start", "workspaces"],
        center: ["weather", "clock"],
        right: [
            "media", "status", "tray", "network", "bluetooth",
            "printer", "monitor", "updates", "battery", "audio", "notifications"
        ]
    }
}

function normalizeLayout(raw) {
    const defaults = defaultLayout()
    if (!raw || typeof raw !== "object" || Array.isArray(raw))
        return defaults

    const seen = ({})
    const result = { left: [], center: [], right: [] }
    const zones = ["left", "center", "right"]

    for (let z = 0; z < zones.length; z++) {
        const zone = zones[z]
        const list = Array.isArray(raw[zone]) ? raw[zone] : []
        for (let i = 0; i < list.length; i++) {
            const id = String(list[i] ?? "")
            if (isKnownModule(id) && !seen[id]) {
                seen[id] = true
                result[zone].push(id)
            }
        }
    }

    for (let i = 0; i < MODULES.length; i++) {
        const mod = MODULES[i]
        if (!seen[mod.id]) {
            seen[mod.id] = true
            result[mod.defaultZone].push(mod.id)
        }
    }

    return result
}

function isDefaultLayout(layout) {
    const normalized = normalizeLayout(layout)
    const defaults = defaultLayout()
    const zones = ["left", "center", "right"]
    for (let z = 0; z < zones.length; z++) {
        const zone = zones[z]
        const a = normalized[zone]
        const b = defaults[zone]
        if (a.length !== b.length)
            return false
        for (let i = 0; i < a.length; i++) {
            if (a[i] !== b[i])
                return false
        }
    }
    return true
}

function moduleZone(layout, moduleId) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    const zones = ["left", "center", "right"]
    for (let z = 0; z < zones.length; z++) {
        if (normalized[zones[z]].indexOf(id) >= 0)
            return zones[z]
    }
    return metaFor(id)?.defaultZone ?? "right"
}

function moveModuleToZone(layout, moduleId, targetZone) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id) || !isValidZone(targetZone))
        return normalized

    const copy = {
        left: normalized.left.filter(function(item) { return item !== id }),
        center: normalized.center.filter(function(item) { return item !== id }),
        right: normalized.right.filter(function(item) { return item !== id })
    }
    copy[targetZone].push(id)
    return copy
}

function zoneSegments(moduleIds) {
    const ids = Array.isArray(moduleIds) ? moduleIds : []
    const segments = []
    let current = []

    for (let i = 0; i < ids.length; i++) {
        const id = String(ids[i] ?? "")
        if (!isKnownModule(id))
            continue
        if (id === "media" || id === "status") {
            if (current.length > 0) {
                segments.push({ standalone: false, moduleIds: current })
                current = []
            }
            segments.push({ standalone: true, moduleIds: [id] })
        } else {
            current.push(id)
        }
    }

    if (current.length > 0)
        segments.push({ standalone: false, moduleIds: current })
    return segments
}

function moveModule(layout, moduleId, delta) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id))
        return normalized

    const step = Number(delta) < 0 ? -1 : 1
    const zones = ["left", "center", "right"]
    const zone = moduleZone(normalized, id)
    const zoneIndex = zones.indexOf(zone)
    const copy = {
        left: normalized.left.slice(),
        center: normalized.center.slice(),
        right: normalized.right.slice()
    }
    const list = copy[zone]
    const idx = list.indexOf(id)
    if (idx < 0)
        return normalized

    const targetIdx = idx + step
    if (targetIdx >= 0 && targetIdx < list.length) {
        const tmp = list[idx]
        list[idx] = list[targetIdx]
        list[targetIdx] = tmp
        return copy
    }

    // Cross island boundary seamlessly
    const nextZoneIdx = zoneIndex + step
    if (nextZoneIdx < 0 || nextZoneIdx >= zones.length)
        return normalized

    list.splice(idx, 1)
    const nextZone = zones[nextZoneIdx]
    if (step < 0)
        copy[nextZone].push(id)
    else
        copy[nextZone].unshift(id)
    return copy
}

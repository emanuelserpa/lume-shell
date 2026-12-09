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

var DATE_FORMATS = [
    { id: "dd/MM", label: "09/12" },
    { id: "ddd dd/MM", label: "qua 09/12" },
    { id: "dd MMM", label: "09 dez" },
    { id: "ddd, dd MMM", label: "qua, 09 dez" }
]

var PT_WEEKDAYS_SHORT = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"]
var PT_WEEKDAYS_FULL = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"]
var PT_MONTHS_SHORT = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"]
var PT_MONTHS_FULL = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"]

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

function isValidDateFormat(fmt) {
    return DATE_FORMATS.some(function(entry) { return entry.id === fmt })
}

function defaultClock() {
    return {
        format24h: true,
        showSeconds: false,
        showDate: true,
        dateFormat: "dd/MM",
        showIcons: true
    }
}

function normalizeClock(raw) {
    const defaults = defaultClock()
    if (!raw || typeof raw !== "object" || Array.isArray(raw))
        return defaults
    const fmt = String(raw.dateFormat ?? defaults.dateFormat)
    return {
        format24h: raw.format24h === undefined ? defaults.format24h : Boolean(raw.format24h),
        showSeconds: raw.showSeconds === undefined ? defaults.showSeconds : Boolean(raw.showSeconds),
        showDate: raw.showDate === undefined ? defaults.showDate : Boolean(raw.showDate),
        dateFormat: isValidDateFormat(fmt) ? fmt : defaults.dateFormat,
        showIcons: raw.showIcons === undefined ? defaults.showIcons : Boolean(raw.showIcons)
    }
}

function isDefaultClock(clock) {
    const n = normalizeClock(clock)
    const d = defaultClock()
    return n.format24h === d.format24h
        && n.showSeconds === d.showSeconds
        && n.showDate === d.showDate
        && n.dateFormat === d.dateFormat
        && n.showIcons === d.showIcons
}

function clockTimePattern(clock) {
    const cfg = normalizeClock(clock)
    if (cfg.format24h)
        return cfg.showSeconds ? "HH:mm:ss" : "HH:mm"
    return cfg.showSeconds ? "h:mm:ss ap" : "h:mm ap"
}

function _pad2(value) {
    return value < 10 ? "0" + String(value) : String(value)
}

function formatClockDate(date, formatId) {
    const d = date instanceof Date ? date : new Date(date)
    if (isNaN(d.getTime()))
        return ""
    const day = _pad2(d.getDate())
    const monthNum = _pad2(d.getMonth() + 1)
    const weekday = PT_WEEKDAYS_SHORT[d.getDay()] ?? ""
    const monthName = PT_MONTHS_SHORT[d.getMonth()] ?? ""
    switch (String(formatId ?? "dd/MM")) {
    case "ddd dd/MM":
        return weekday + " " + day + "/" + monthNum
    case "dd MMM":
        return day + " " + monthName
    case "ddd, dd MMM":
        return weekday + ", " + day + " " + monthName
    case "dd/MM":
    default:
        return day + "/" + monthNum
    }
}

function formatClockFullDate(date) {
    const d = date instanceof Date ? date : new Date(date)
    if (isNaN(d.getTime()))
        return ""
    const weekday = PT_WEEKDAYS_FULL[d.getDay()] ?? ""
    const monthName = PT_MONTHS_FULL[d.getMonth()] ?? ""
    return weekday + ", " + String(d.getDate()) + " de " + monthName + " de " + String(d.getFullYear())
}

function defaultLayout() {
    return {
        left: ["start", "workspaces"],
        center: ["weather", "clock"],
        right: [
            "media", "status", "tray", "network", "bluetooth",
            "printer", "monitor", "updates", "battery", "audio", "notifications"
        ],
        hidden: []
    }
}

function normalizeLayout(raw) {
    const defaults = defaultLayout()
    if (!raw || typeof raw !== "object" || Array.isArray(raw))
        return defaults

    const seen = ({})
    const result = { left: [], center: [], right: [], hidden: [] }
    const buckets = ["left", "center", "right", "hidden"]

    for (let b = 0; b < buckets.length; b++) {
        const bucket = buckets[b]
        const list = Array.isArray(raw[bucket]) ? raw[bucket] : []
        for (let i = 0; i < list.length; i++) {
            const id = String(list[i] ?? "")
            if (isKnownModule(id) && !seen[id]) {
                seen[id] = true
                result[bucket].push(id)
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
    const buckets = ["left", "center", "right", "hidden"]
    for (let b = 0; b < buckets.length; b++) {
        const bucket = buckets[b]
        const a = normalized[bucket]
        const bList = defaults[bucket]
        if (a.length !== bList.length)
            return false
        for (let i = 0; i < a.length; i++) {
            if (a[i] !== bList[i])
                return false
        }
    }
    return true
}

function isModuleHidden(layout, moduleId) {
    const normalized = normalizeLayout(layout)
    return normalized.hidden.indexOf(String(moduleId ?? "")) >= 0
}

function moduleZone(layout, moduleId) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    const buckets = ["left", "center", "right", "hidden"]
    for (let b = 0; b < buckets.length; b++) {
        if (normalized[buckets[b]].indexOf(id) >= 0)
            return buckets[b]
    }
    return metaFor(id)?.defaultZone ?? "right"
}

function _withoutModule(layout, id) {
    return {
        left: layout.left.filter(function(item) { return item !== id }),
        center: layout.center.filter(function(item) { return item !== id }),
        right: layout.right.filter(function(item) { return item !== id }),
        hidden: layout.hidden.filter(function(item) { return item !== id })
    }
}

function moveModuleToZone(layout, moduleId, targetZone) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id) || !isValidZone(targetZone))
        return normalized

    const copy = _withoutModule(normalized, id)
    copy[targetZone].push(id)
    return copy
}

function setModuleHidden(layout, moduleId, hidden) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id))
        return normalized

    const copy = _withoutModule(normalized, id)
    if (hidden) {
        copy.hidden.push(id)
    } else {
        const restoreZone = metaFor(id)?.defaultZone ?? "right"
        copy[restoreZone].push(id)
    }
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
    if (zoneIndex < 0)
        return normalized

    const copy = {
        left: normalized.left.slice(),
        center: normalized.center.slice(),
        right: normalized.right.slice(),
        hidden: normalized.hidden.slice()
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

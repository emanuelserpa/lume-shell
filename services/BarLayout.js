.pragma library

var ZONES = [
    { id: "left", label: "Esquerda" },
    { id: "center", label: "Centro" },
    { id: "right", label: "Direita" }
]

var DEFAULT_ISLAND_SPACING = 6
var MIN_ISLAND_SPACING = 0
var MAX_ISLAND_SPACING = 24

var MODULES = [
    { id: "start", label: "Busca", glyph: "", defaultZone: "left", standalone: false },
    { id: "workspaces", label: "Workspaces", glyph: "󰖟", defaultZone: "left", standalone: false },
    { id: "weather", label: "Clima", glyph: "󰖕", defaultZone: "center", standalone: false },
    { id: "clock", label: "Relógio", glyph: "󰥔", defaultZone: "center", standalone: false },
    { id: "media", label: "Mídia", glyph: "", defaultZone: "right", standalone: true },
    { id: "status", label: "Indicadores", glyph: "󰑊", defaultZone: "right", standalone: true },
    { id: "tray", label: "Bandeja", glyph: "󰏖", defaultZone: "right", standalone: false },
    { id: "network", label: "Rede", glyph: "󰖩", defaultZone: "right", standalone: false },
    { id: "bluetooth", label: "Bluetooth", glyph: "󰂯", defaultZone: "right", standalone: false },
    { id: "printer", label: "Impressora", glyph: "󰐪", defaultZone: "right", standalone: false },
    { id: "monitor", label: "Monitor", glyph: "󰍛", defaultZone: "right", standalone: false },
    { id: "updates", label: "Atualizações", glyph: "󰚰", defaultZone: "right", standalone: false },
    { id: "battery", label: "Bateria", glyph: "󰁹", defaultZone: "right", standalone: false },
    { id: "audio", label: "Áudio", glyph: "󰕾", defaultZone: "right", standalone: false },
    { id: "notifications", label: "Notificações", glyph: "󰂚", defaultZone: "right", standalone: false }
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

var EN_WEEKDAYS_SHORT = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
var EN_WEEKDAYS_FULL = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
var EN_MONTHS_SHORT = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
var EN_MONTHS_FULL = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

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

function normalizeIslandSpacing(raw) {
    if (raw === undefined || raw === null || raw === "")
        return DEFAULT_ISLAND_SPACING
    const num = Number(raw)
    if (!isFinite(num))
        return DEFAULT_ISLAND_SPACING
    return Math.max(MIN_ISLAND_SPACING, Math.min(MAX_ISLAND_SPACING, Math.round(num)))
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

function formatClockDate(date, formatId, lang) {
    const d = date instanceof Date ? date : new Date(date)
    if (isNaN(d.getTime()))
        return ""
    const isEn = String(lang ?? "pt_BR") === "en_US"
    const day = _pad2(d.getDate())
    const monthNum = _pad2(d.getMonth() + 1)
    const weekday = (isEn ? EN_WEEKDAYS_SHORT : PT_WEEKDAYS_SHORT)[d.getDay()] ?? ""
    const monthName = (isEn ? EN_MONTHS_SHORT : PT_MONTHS_SHORT)[d.getMonth()] ?? ""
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

function formatClockFullDate(date, lang) {
    const d = date instanceof Date ? date : new Date(date)
    if (isNaN(d.getTime()))
        return ""
    const isEn = String(lang ?? "pt_BR") === "en_US"
    const weekday = (isEn ? EN_WEEKDAYS_FULL : PT_WEEKDAYS_FULL)[d.getDay()] ?? ""
    const monthName = (isEn ? EN_MONTHS_FULL : PT_MONTHS_FULL)[d.getMonth()] ?? ""
    if (isEn)
        return weekday + ", " + monthName + " " + String(d.getDate()) + ", " + String(d.getFullYear())
    return weekday + ", " + String(d.getDate()) + " de " + monthName + " de " + String(d.getFullYear())
}

function _groupFlatZoneModules(moduleIds) {
    const islands = []
    let current = []
    for (let i = 0; i < moduleIds.length; i++) {
        const id = moduleIds[i]
        if (metaFor(id)?.standalone) {
            if (current.length > 0) {
                islands.push(current)
                current = []
            }
            islands.push([id])
        } else {
            current.push(id)
        }
    }
    if (current.length > 0)
        islands.push(current)
    return islands
}

function defaultLayout() {
    const grouped = { left: [], center: [], right: [] }
    for (let i = 0; i < MODULES.length; i++)
        grouped[MODULES[i].defaultZone].push(MODULES[i].id)
    return {
        left: _groupFlatZoneModules(grouped.left),
        center: _groupFlatZoneModules(grouped.center),
        right: _groupFlatZoneModules(grouped.right),
        hidden: []
    }
}

function normalizeLayout(raw) {
    const defaults = defaultLayout()
    if (!raw || typeof raw !== "object" || Array.isArray(raw))
        return defaults

    const seen = ({})
    const result = { left: [], center: [], right: [], hidden: [] }
    const zones = ["left", "center", "right"]

    for (let z = 0; z < zones.length; z++) {
        const zone = zones[z]
        const list = Array.isArray(raw[zone]) ? raw[zone] : []
        const hasNested = list.some(function(entry) { return Array.isArray(entry) })
        if (hasNested) {
            for (let i = 0; i < list.length; i++) {
                if (!Array.isArray(list[i]))
                    continue
                const island = []
                for (let j = 0; j < list[i].length; j++) {
                    const id = String(list[i][j] ?? "")
                    if (isKnownModule(id) && !seen[id]) {
                        seen[id] = true
                        island.push(id)
                    }
                }
                result[zone].push(island)
            }
        } else {
            const flat = []
            for (let i = 0; i < list.length; i++) {
                const id = String(list[i] ?? "")
                if (isKnownModule(id) && !seen[id]) {
                    seen[id] = true
                    flat.push(id)
                }
            }
            result[zone] = _groupFlatZoneModules(flat)
        }
    }

    const rawHidden = Array.isArray(raw.hidden) ? raw.hidden : []
    for (let i = 0; i < rawHidden.length; i++) {
        const id = String(rawHidden[i] ?? "")
        if (isKnownModule(id) && !seen[id]) {
            seen[id] = true
            result.hidden.push(id)
        }
    }

    for (let i = 0; i < MODULES.length; i++) {
        const mod = MODULES[i]
        if (seen[mod.id])
            continue
        seen[mod.id] = true
        const target = result[mod.defaultZone]
        const last = target.length > 0 ? target[target.length - 1] : null
        const lastStandaloneOnly = Boolean(last && last.length > 0 && last.every(function(id) {
            return Boolean(metaFor(id)?.standalone)
        }))
        if (mod.standalone || !last || lastStandaloneOnly)
            target.push([mod.id])
        else
            last.push(mod.id)
    }

    return result
}

function _cloneLayout(layout) {
    const normalized = normalizeLayout(layout)
    return {
        left: normalized.left.map(function(island) { return island.slice() }),
        center: normalized.center.map(function(island) { return island.slice() }),
        right: normalized.right.map(function(island) { return island.slice() }),
        hidden: normalized.hidden.slice()
    }
}

function _arraysEqual(a, b) {
    if (a.length !== b.length)
        return false
    for (let i = 0; i < a.length; i++) {
        if (a[i] !== b[i])
            return false
    }
    return true
}

function isDefaultLayout(layout) {
    const normalized = normalizeLayout(layout)
    const defaults = defaultLayout()
    const zones = ["left", "center", "right"]
    for (let z = 0; z < zones.length; z++) {
        const zone = zones[z]
        const aIslands = normalized[zone]
        const bIslands = defaults[zone]
        if (aIslands.length !== bIslands.length)
            return false
        for (let i = 0; i < aIslands.length; i++) {
            if (!_arraysEqual(aIslands[i], bIslands[i]))
                return false
        }
    }
    return _arraysEqual(normalized.hidden, defaults.hidden)
}

function zoneIslands(layout, zone) {
    if (!isValidZone(zone))
        return []
    return normalizeLayout(layout)[zone]
}

function zoneFlatModules(layout, zone) {
    const islands = zoneIslands(layout, zone)
    const flat = []
    for (let i = 0; i < islands.length; i++) {
        for (let j = 0; j < islands[i].length; j++)
            flat.push(islands[i][j])
    }
    return flat
}

function isModuleHidden(layout, moduleId) {
    const normalized = normalizeLayout(layout)
    return normalized.hidden.indexOf(String(moduleId ?? "")) >= 0
}

function moduleLocation(layout, moduleId) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    const zones = ["left", "center", "right"]
    for (let z = 0; z < zones.length; z++) {
        const zone = zones[z]
        const islands = normalized[zone]
        for (let i = 0; i < islands.length; i++) {
            const idx = islands[i].indexOf(id)
            if (idx >= 0)
                return { zone: zone, islandIndex: i, moduleIndex: idx }
        }
    }
    const hiddenIdx = normalized.hidden.indexOf(id)
    if (hiddenIdx >= 0)
        return { zone: "hidden", islandIndex: -1, moduleIndex: hiddenIdx }
    return { zone: metaFor(id)?.defaultZone ?? "right", islandIndex: 0, moduleIndex: -1 }
}

function moduleZone(layout, moduleId) {
    return moduleLocation(layout, moduleId).zone
}

function _withoutModule(layout, id) {
    const copy = _cloneLayout(layout)
    const zones = ["left", "center", "right"]
    for (let z = 0; z < zones.length; z++) {
        const zone = zones[z]
        copy[zone] = copy[zone].map(function(island) {
            return island.filter(function(item) { return item !== id })
        })
    }
    copy.hidden = copy.hidden.filter(function(item) { return item !== id })
    return copy
}

function addIsland(layout, zone) {
    const copy = _cloneLayout(layout)
    if (!isValidZone(zone))
        return { layout: copy, zone: "left", islandIndex: 0 }
    copy[zone].push([])
    return { layout: copy, zone: zone, islandIndex: copy[zone].length - 1 }
}

function removeIsland(layout, zone, islandIndex) {
    const copy = _cloneLayout(layout)
    if (!isValidZone(zone))
        return copy
    const idx = Number(islandIndex)
    if (isNaN(idx) || idx < 0 || idx >= copy[zone].length)
        return copy
    const removed = copy[zone].splice(idx, 1)[0]
    for (let i = 0; i < removed.length; i++)
        copy.hidden.push(removed[i])
    return copy
}

function moveIsland(layout, zone, islandIndex, delta) {
    const copy = _cloneLayout(layout)
    if (!isValidZone(zone))
        return { layout: copy, zone: "left", islandIndex: 0 }
    const idx = Number(islandIndex)
    const islands = copy[zone]
    if (isNaN(idx) || idx < 0 || idx >= islands.length)
        return { layout: copy, zone: zone, islandIndex: 0 }

    const step = Number(delta) < 0 ? -1 : 1
    const targetIdx = idx + step
    if (targetIdx >= 0 && targetIdx < islands.length) {
        const tmp = islands[idx]
        islands[idx] = islands[targetIdx]
        islands[targetIdx] = tmp
        return { layout: copy, zone: zone, islandIndex: targetIdx }
    }

    const zones = ["left", "center", "right"]
    const nextZoneIdx = zones.indexOf(zone) + step
    if (nextZoneIdx < 0 || nextZoneIdx >= zones.length)
        return { layout: copy, zone: zone, islandIndex: idx }

    const moved = islands.splice(idx, 1)[0]
    const nextZone = zones[nextZoneIdx]
    if (step < 0) {
        copy[nextZone].push(moved)
        return { layout: copy, zone: nextZone, islandIndex: copy[nextZone].length - 1 }
    }
    copy[nextZone].unshift(moved)
    return { layout: copy, zone: nextZone, islandIndex: 0 }
}

function moveIslandToZone(layout, zone, islandIndex, targetZone) {
    const copy = _cloneLayout(layout)
    if (!isValidZone(zone) || !isValidZone(targetZone))
        return { layout: copy, zone: isValidZone(zone) ? zone : "left", islandIndex: 0 }
    const idx = Number(islandIndex)
    if (isNaN(idx) || idx < 0 || idx >= copy[zone].length)
        return { layout: copy, zone: zone, islandIndex: 0 }
    if (zone === targetZone)
        return { layout: copy, zone: zone, islandIndex: idx }

    const moved = copy[zone].splice(idx, 1)[0]
    copy[targetZone].push(moved)
    return { layout: copy, zone: targetZone, islandIndex: copy[targetZone].length - 1 }
}

function moveModuleToIsland(layout, moduleId, targetZone, targetIslandIndex) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id) || !isValidZone(targetZone))
        return normalized

    const copy = _withoutModule(normalized, id)
    const targetList = copy[targetZone]
    if (targetList.length === 0) {
        targetList.push([id])
        return copy
    }
    const idx = Math.max(0, Math.min(targetList.length - 1, Number(targetIslandIndex) || 0))
    targetList[idx].push(id)
    return copy
}

function moveModuleToZone(layout, moduleId, targetZone) {
    const normalized = normalizeLayout(layout)
    const targetIslands = normalized[targetZone]
    const targetIdx = Array.isArray(targetIslands) && targetIslands.length > 0 ? targetIslands.length - 1 : 0
    return moveModuleToIsland(normalized, moduleId, targetZone, targetIdx)
}

function setModuleHidden(layout, moduleId, hidden, targetZone, targetIslandIndex) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id))
        return normalized

    const copy = _withoutModule(normalized, id)
    if (hidden) {
        copy.hidden.push(id)
        return copy
    }

    const zone = isValidZone(targetZone) ? targetZone : (metaFor(id)?.defaultZone ?? "right")
    const list = copy[zone]
    if (list.length === 0) {
        list.push([id])
        return copy
    }
    if (targetIslandIndex !== undefined && targetIslandIndex !== null) {
        const idx = Math.max(0, Math.min(list.length - 1, Number(targetIslandIndex)))
        if (!isNaN(idx)) {
            list[idx].push(id)
            return copy
        }
    }
    list[list.length - 1].push(id)
    return copy
}

function zoneSegments(zoneIslandsOrModules) {
    const input = Array.isArray(zoneIslandsOrModules) ? zoneIslandsOrModules : []
    const hasNested = input.some(function(entry) { return Array.isArray(entry) })
    if (hasNested) {
        const out = []
        for (let i = 0; i < input.length; i++) {
            if (!Array.isArray(input[i]))
                continue
            const valid = []
            for (let j = 0; j < input[i].length; j++) {
                const id = String(input[i][j] ?? "")
                if (isKnownModule(id))
                    valid.push(id)
            }
            if (valid.length > 0)
                out.push({ moduleIds: valid })
        }
        return out
    }
    return _groupFlatZoneModules(input.filter(isKnownModule).map(String)).map(function(group) {
        return { moduleIds: group }
    })
}

function moveModule(layout, moduleId, delta) {
    const normalized = normalizeLayout(layout)
    const id = String(moduleId ?? "")
    if (!isKnownModule(id))
        return normalized

    const loc = moduleLocation(normalized, id)
    const zones = ["left", "center", "right"]
    const zoneIndex = zones.indexOf(loc.zone)
    if (zoneIndex < 0 || loc.moduleIndex < 0)
        return normalized

    const step = Number(delta) < 0 ? -1 : 1
    const copy = _cloneLayout(normalized)
    const zoneIslandsList = copy[loc.zone]
    const island = zoneIslandsList[loc.islandIndex]

    const targetIdx = loc.moduleIndex + step
    if (targetIdx >= 0 && targetIdx < island.length) {
        const tmp = island[loc.moduleIndex]
        island[loc.moduleIndex] = island[targetIdx]
        island[targetIdx] = tmp
        return copy
    }

    island.splice(loc.moduleIndex, 1)

    const nextIslandIdx = loc.islandIndex + step
    if (nextIslandIdx >= 0 && nextIslandIdx < zoneIslandsList.length) {
        if (step < 0)
            zoneIslandsList[nextIslandIdx].push(id)
        else
            zoneIslandsList[nextIslandIdx].unshift(id)
        return copy
    }

    const nextZoneIdx = zoneIndex + step
    if (nextZoneIdx < 0 || nextZoneIdx >= zones.length) {
        // Put back if already at outer edge of the bar.
        if (step < 0)
            island.unshift(id)
        else
            island.push(id)
        return copy
    }

    const nextZone = zones[nextZoneIdx]
    const nextIslands = copy[nextZone]
    if (nextIslands.length === 0) {
        nextIslands.push([id])
        return copy
    }
    if (step < 0)
        nextIslands[nextIslands.length - 1].push(id)
    else
        nextIslands[0].unshift(id)
    return copy
}

function computeZoneGeometry(panelWidth, edgeMargin, clusterGap, submapGap, noLeftSubmapMargin, leftNatW, submapW, centerNatW, rightNatW) {
    const w = Math.max(0, Number(panelWidth) || 0)
    const margin = Math.max(0, Number(edgeMargin) || 0)
    const gap = Math.max(0, Number(clusterGap) || 0)
    const sGap = Math.max(0, Number(submapGap) || 0)
    const subNoLeft = Math.max(0, Number(noLeftSubmapMargin) || 0)
    const lNat = Math.max(0, Number(leftNatW) || 0)
    const sNat = Math.max(0, Number(submapW) || 0)
    const cNat = Math.max(0, Number(centerNatW) || 0)
    const rNat = Math.max(0, Number(rightNatW) || 0)

    const innerWidth = Math.max(0, w - margin * 2)
    const activeCount = (lNat > 0 || sNat > 0 ? 1 : 0) + (cNat > 0 ? 1 : 0) + (rNat > 0 ? 1 : 0)
    const minGaps = Math.max(0, activeCount - 1) * gap + (sNat > 0 && lNat > 0 ? sGap : 0)
    const available = Math.max(0, innerWidth - minGaps - sNat)
    const centerAllocW = Math.min(cNat, available)
    const sidesBudget = Math.max(0, available - centerAllocW)
    const sidesNat = lNat + rNat
    const leftAllocW = sidesNat > sidesBudget && sidesNat > 0
        ? Math.floor(sidesBudget * (lNat / sidesNat))
        : lNat
    const rightAllocW = sidesNat > sidesBudget && sidesNat > 0
        ? Math.max(0, sidesBudget - leftAllocW)
        : rNat
    const leftEnd = margin + leftAllocW + (sNat > 0 ? ((leftAllocW > 0 ? sGap : subNoLeft) + sNat) : 0)
    const rightStart = w - margin - rightAllocW
    const minCenterX = (leftAllocW > 0 || sNat > 0) ? (leftEnd + gap) : margin
    const maxCenterX = Math.max(
        minCenterX,
        (rightAllocW > 0 ? (rightStart - gap) : (w - margin)) - centerAllocW
    )
    const centerX = Math.max(minCenterX, Math.min(maxCenterX, (w - centerAllocW) / 2))
    return {
        leftAllocW: leftAllocW,
        centerAllocW: centerAllocW,
        rightAllocW: rightAllocW,
        centerX: centerX,
        minCenterX: minCenterX,
        maxCenterX: maxCenterX,
        leftEnd: leftEnd,
        rightStart: rightStart
    }
}

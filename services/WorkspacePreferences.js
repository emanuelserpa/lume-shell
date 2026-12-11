.pragma library

var MAX_WORKSPACES = 10
var DEFAULT_ORDER = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
var SUBSCRIPT_DIGITS = ["₀", "₁", "₂", "₃", "₄", "₅", "₆", "₇", "₈", "₉", "₁₀"]

var BAR_POSITIONS = [
    { id: "left", label: "Esquerda" },
    { id: "center", label: "Centro" },
    { id: "right", label: "Direita" }
]

var NUMBER_MODES = [
    { id: "auto", label: "Automático" },
    { id: "subscript", label: "Subscrito (₁ ₂)" },
    { id: "plain", label: "Número (1 2)" },
    { id: "icon_only", label: "Só ícone" }
]

var LUME_PRESET_ICONS = {
    "1": "󰖟",
    "2": "",
    "3": "󰭹",
    "4": "󰎆",
    "5": "󰉋",
    "6": "󰈙",
    "7": "",
    "8": "󰊗",
    "9": "󰅩",
    "10": ""
}

var ICON_PALETTE = [
    { glyph: "󰖟", label: "Web" },
    { glyph: "", label: "Terminal" },
    { glyph: "󰅩", label: "Código" },
    { glyph: "󰭹", label: "Chat" },
    { glyph: "󰎆", label: "Música" },
    { glyph: "󰉋", label: "Arquivos" },
    { glyph: "󰈙", label: "Docs" },
    { glyph: "", label: "Ferramentas" },
    { glyph: "󰊗", label: "Jogos" },
    { glyph: "", label: "Config" },
    { glyph: "󰨞", label: "Editor" },
    { glyph: "󰊢", label: "Git" },
    { glyph: "󰡨", label: "Containers" },
    { glyph: "󰆼", label: "Banco" },
    { glyph: "󰖂", label: "Vídeo" },
    { glyph: "󰋋", label: "Áudio" },
    { glyph: "󰇮", label: "Email" },
    { glyph: "󰃭", label: "Agenda" },
    { glyph: "󰅟", label: "Nuvem" },
    { glyph: "", label: "Arch" },
    { glyph: "󰌽", label: "Linux" },
    { glyph: "󰀻", label: "Apps" },
    { glyph: "󰚀", label: "IA" },
    { glyph: "󰒍", label: "Servidor" },
    { glyph: "󰌾", label: "Privado" },
    { glyph: "󰏘", label: "Design" },
    { glyph: "󰕾", label: "Mídia" },
    { glyph: "󰖨", label: "Notas" },
    { glyph: "󰈈", label: "Foco" },
    { glyph: "󰋑", label: "Favorito" }
]

function defaultConfig() {
    return {
        order: DEFAULT_ORDER.slice(),
        icons: ({}),
        numberMode: "auto",
        barPosition: "left",
        workspaceCount: MAX_WORKSPACES,
        occupiedOnly: true
    }
}

function isValidNumberMode(mode) {
    return NUMBER_MODES.some(function(entry) { return entry.id === mode })
}

function isValidBarPosition(position) {
    return BAR_POSITIONS.some(function(entry) { return entry.id === position })
}

function normalizeOrder(rawOrder) {
    const seen = ({})
    const result = []
    if (Array.isArray(rawOrder)) {
        for (let i = 0; i < rawOrder.length; i++) {
            const rawItem = rawOrder[i]
            if (typeof rawItem === "boolean")
                continue
            const num = Number(rawItem)
            if (Number.isInteger(num) && num >= 1 && num <= MAX_WORKSPACES && !seen[num]) {
                seen[num] = true
                result.push(num)
            }
        }
    }
    for (let id = 1; id <= MAX_WORKSPACES; id++) {
        if (!seen[id])
            result.push(id)
    }
    return result
}

function normalizeIcons(rawIcons) {
    const result = ({})
    if (!rawIcons || typeof rawIcons !== "object" || Array.isArray(rawIcons))
        return result
    for (let id = 1; id <= MAX_WORKSPACES; id++) {
        const key = String(id)
        if (!Object.prototype.hasOwnProperty.call(rawIcons, key))
            continue
        const text = String(rawIcons[key] ?? "").trim()
        if (text.length > 0)
            result[key] = text.slice(0, 24)
    }
    return result
}

function normalizeConfig(raw) {
    const defaults = defaultConfig()
    if (!raw || typeof raw !== "object")
        return defaults
    const countNum = Number(raw.workspaceCount)
    const workspaceCount = Number.isInteger(countNum)
        ? Math.max(1, Math.min(MAX_WORKSPACES, countNum))
        : defaults.workspaceCount
    return {
        order: normalizeOrder(raw.order),
        icons: normalizeIcons(raw.icons),
        numberMode: isValidNumberMode(raw.numberMode) ? raw.numberMode : defaults.numberMode,
        barPosition: isValidBarPosition(raw.barPosition) ? raw.barPosition : defaults.barPosition,
        workspaceCount: workspaceCount,
        occupiedOnly: raw.occupiedOnly === undefined ? defaults.occupiedOnly : Boolean(raw.occupiedOnly)
    }
}

function mergeConfigEdits(loadedConfig, edits) {
    const merged = normalizeConfig(loadedConfig)
    for (const key of Object.keys(edits ?? {})) {
        if (Object.prototype.hasOwnProperty.call(merged, key))
            merged[key] = edits[key]
    }
    return normalizeConfig(merged)
}

function isDefaultOrder(order) {
    const normalized = normalizeOrder(order)
    for (let i = 0; i < DEFAULT_ORDER.length; i++) {
        if (normalized[i] !== DEFAULT_ORDER[i])
            return false
    }
    return true
}

function visibleIds(config) {
    const cfg = normalizeConfig(config)
    return cfg.order.slice(0, cfg.workspaceCount)
}

function moveVisibleId(order, workspaceCount, workspaceId, delta) {
    const normalized = normalizeOrder(order)
    const count = Math.max(1, Math.min(MAX_WORKSPACES, Number(workspaceCount) || MAX_WORKSPACES))
    const idx = normalized.indexOf(Number(workspaceId))
    if (idx < 0 || idx >= count)
        return normalized
    const targetIdx = idx + (Number(delta) < 0 ? -1 : 1)
    if (targetIdx < 0 || targetIdx >= count)
        return normalized
    const copy = normalized.slice()
    const temp = copy[idx]
    copy[idx] = copy[targetIdx]
    copy[targetIdx] = temp
    return copy
}

function adjacentSlotId(slots, currentId, delta) {
    const items = slots ?? []
    if (items.length < 2)
        return null
    const target = Number(currentId)
    const idx = items.findIndex(function(item) {
        return Number(item?.id ?? item) === target
    })
    if (idx < 0)
        return Number(items[0]?.id ?? items[0] ?? 0) || null
    const step = Number(delta) < 0 ? -1 : 1
    const nextIdx = (idx + step + items.length) % items.length
    const nextItem = items[nextIdx]
    const nextId = Number(nextItem?.id ?? nextItem ?? 0)
    return nextId > 0 ? nextId : null
}

function sortWorkspacesByOrder(workspaces, order, maximum) {
    const items = (workspaces ?? []).slice()
    const normalizedOrder = normalizeOrder(order)
    const rank = ({})
    for (let i = 0; i < normalizedOrder.length; i++)
        rank[normalizedOrder[i]] = i
    const maxCount = Number.isInteger(Number(maximum)) && Number(maximum) > 0
        ? Math.min(MAX_WORKSPACES, Number(maximum))
        : MAX_WORKSPACES

    const ordered = []
    const extras = []
    for (let i = 0; i < items.length; i++) {
        const ws = items[i]
        const raw = ws?.number ?? ws?.id ?? ws?.name
        const num = Number(raw)
        if (Number.isInteger(num) && num >= 1 && num <= MAX_WORKSPACES) {
            if (rank[num] < maxCount)
                ordered.push({ ws: ws, rank: rank[num] })
        } else {
            extras.push(ws)
        }
    }
    ordered.sort(function(a, b) { return a.rank - b.rank })
    return ordered.map(function(entry) { return entry.ws }).concat(extras)
}

function subscriptFor(workspaceId) {
    const id = Number(workspaceId)
    if (id >= 1 && id <= 10)
        return SUBSCRIPT_DIGITS[id]
    return String(workspaceId ?? "")
}

function stripTrailingWorkspaceNumber(text) {
    return String(text ?? "")
        .replace(/\s*[₀-₉]+$/, "")
        .replace(/\s+[0-9]+$/, "")
        .trim()
}

function hasExplicitNumberSuffix(text) {
    const value = String(text ?? "").trim()
    return /[₀-₉]+$/.test(value) || /(?:^|\s)[0-9]+$/.test(value)
}

function formatLabel(config, workspaceId, rawCompositorLabel) {
    const cfg = normalizeConfig(config)
    const id = Number(workspaceId)
    const key = String(id)
    const customIcon = String(cfg.icons[key] ?? "").trim()
    const raw = String(rawCompositorLabel ?? "").trim()
    const mode = cfg.numberMode

    if (customIcon.length === 0 && mode === "auto")
        return raw.length > 0 ? raw : key

    let baseIcon = customIcon
    if (baseIcon.length === 0) {
        const stripped = stripTrailingWorkspaceNumber(raw)
        baseIcon = /^[0-9]+$/.test(stripped) ? "" : stripped
    }

    if (mode === "icon_only") {
        if (baseIcon.length > 0)
            return baseIcon
        return raw.length > 0 ? raw : key
    }

    if (mode === "plain") {
        const cleanBase = stripTrailingWorkspaceNumber(baseIcon)
        if (cleanBase.length > 0 && cleanBase !== key)
            return cleanBase + " " + key
        return key
    }

    // "subscript" or "auto" with custom icon
    if (customIcon.length > 0 && hasExplicitNumberSuffix(customIcon))
        return customIcon
    const sub = subscriptFor(id)
    if (baseIcon.length > 0 && baseIcon !== key)
        return baseIcon + " " + sub
    return mode === "subscript" ? sub : (raw.length > 0 ? raw : key)
}

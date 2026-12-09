.pragma library

const DEFAULT_CONFIG = {
    enabled: true,
    dimSeconds: 270,
    dimPercent: 10,
    lockSeconds: 300,
    dpmsSeconds: 305,
    suspendBatterySeconds: 420
}

function clampSeconds(value, fallback) {
    if (value === null || value === undefined)
        return fallback
    const n = Number(value)
    if (!Number.isFinite(n) || n < 0)
        return fallback
    const rounded = Math.round(n)
    if (rounded === 0)
        return 0
    return Math.max(10, Math.min(86400, rounded))
}

function normalizeConfig(raw) {
    const src = (raw && typeof raw === "object") ? raw : ({})
    const dimPctRaw = Number(src.dimPercent)
    const dimPercent = Number.isFinite(dimPctRaw)
        ? Math.max(1, Math.min(100, Math.round(dimPctRaw)))
        : DEFAULT_CONFIG.dimPercent

    return {
        enabled: src.enabled === undefined ? DEFAULT_CONFIG.enabled : Boolean(src.enabled),
        dimSeconds: clampSeconds(src.dimSeconds, DEFAULT_CONFIG.dimSeconds),
        dimPercent: dimPercent,
        lockSeconds: clampSeconds(src.lockSeconds, DEFAULT_CONFIG.lockSeconds),
        dpmsSeconds: clampSeconds(src.dpmsSeconds, DEFAULT_CONFIG.dpmsSeconds),
        suspendBatterySeconds: clampSeconds(src.suspendBatterySeconds, DEFAULT_CONFIG.suspendBatterySeconds)
    }
}

function parseConfigText(text) {
    const trimmed = String(text ?? "").trim()
    if (trimmed.length === 0)
        return normalizeConfig(null)
    try {
        return normalizeConfig(JSON.parse(trimmed))
    } catch (e) {
        return normalizeConfig(null)
    }
}

function effectiveInhibited(manualInhibited, screenSaverInhibited) {
    return Boolean(manualInhibited) || Boolean(screenSaverInhibited)
}

function isPluggedPower(hasDaemonPower, daemonOnAc, upowerPlugged) {
    if (hasDaemonPower)
        return Boolean(daemonOnAc)
    return Boolean(upowerPlugged)
}

function shouldSuspendOnIdle(config, plugged) {
    if (!config || !config.enabled)
        return false
    if (!(Number(config.suspendBatterySeconds) > 0))
        return false
    return !Boolean(plugged)
}

function parseDaemonEvent(line) {
    const trimmed = String(line ?? "").trim()
    if (trimmed.length === 0)
        return null
    try {
        const obj = JSON.parse(trimmed)
        if (!obj || typeof obj !== "object" || typeof obj.type !== "string")
            return null
        return obj
    } catch (e) {
        return null
    }
}

function formatOomKillNotice(evt) {
    if (!evt || evt.type !== "oom_kill")
        return null
    const target = String(evt.target ?? "").trim() || "um aplicativo"
    const source = String(evt.source ?? "").trim()
    const reason = String(evt.reason ?? "").trim()
    const origin = source === "systemd-oomd" ? " pelo systemd-oomd"
                 : source === "earlyoom" ? " pelo earlyoom"
                 : source === "systemd" ? " pelo kernel"
                 : ""
    const body = reason && reason !== "oom-kill" && source === "systemd-oomd"
        ? target + " foi encerrado" + origin + " por falta de memória (" + reason + ")."
        : target + " foi encerrado" + origin + " porque o sistema ficou sem memória."
    return {
        appName: "Memória",
        appIcon: "dialog-warning",
        summary: "Falta de memória evitada",
        body: body,
        urgency: "critical",
        dedupKey: target.toLowerCase()
    }
}

function isDuplicateOomKill(lastKey, lastAtMs, nextKey, nowMs) {
    if (!lastKey || !nextKey || lastKey !== nextKey)
        return false
    return (Number(nowMs) - Number(lastAtMs)) < 4000
}

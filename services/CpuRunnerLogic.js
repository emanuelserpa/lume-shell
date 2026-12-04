.pragma library

const RUN_THRESHOLD = 15
const WALK_FRAME_COUNT = 4
const RUN_FRAME_COUNT = 5
const WALK_MAX_INTERVAL_MS = 290
const WALK_MIN_INTERVAL_MS = 210
const RUN_MAX_INTERVAL_MS = 185
const RUN_MIN_INTERVAL_MS = 48

function modeFor(cpuPercent) {
    const value = Number(cpuPercent)
    if (!Number.isFinite(value) || value < 0)
        return "idle"
    return value >= RUN_THRESHOLD ? "run" : "walk"
}

function isRunning(cpuPercent) {
    return modeFor(cpuPercent) !== "idle"
}

function frameCountFor(cpuPercent) {
    const mode = modeFor(cpuPercent)
    if (mode === "run")
        return RUN_FRAME_COUNT
    if (mode === "walk")
        return WALK_FRAME_COUNT
    return 1
}

function intervalMs(cpuPercent) {
    const mode = modeFor(cpuPercent)
    if (mode === "idle")
        return 0
    const clamped = Math.max(0, Math.min(100, Number(cpuPercent)))
    if (mode === "walk") {
        const progress = clamped / RUN_THRESHOLD
        return Math.round(WALK_MAX_INTERVAL_MS - (WALK_MAX_INTERVAL_MS - WALK_MIN_INTERVAL_MS) * progress)
    }
    const progress = (clamped - RUN_THRESHOLD) / (100 - RUN_THRESHOLD)
    return Math.round(RUN_MAX_INTERVAL_MS - (RUN_MAX_INTERVAL_MS - RUN_MIN_INTERVAL_MS) * Math.pow(progress, 0.68))
}

function nextFrame(currentFrame, cpuPercent) {
    const count = frameCountFor(cpuPercent)
    if (count <= 1)
        return 0
    const index = Math.floor(Number(currentFrame))
    const safeIndex = Number.isFinite(index) && index >= 0 ? index : 0
    return (safeIndex + 1) % count
}

function frameIconName(cpuPercent, frameIndex) {
    const mode = modeFor(cpuPercent)
    if (mode === "idle")
        return "bar-cat-idle"
    const count = frameCountFor(cpuPercent)
    const index = Math.floor(Number(frameIndex))
    const safeIndex = Number.isFinite(index) ? ((index % count) + count) % count : 0
    return "bar-cat-" + mode + "-" + String(safeIndex)
}

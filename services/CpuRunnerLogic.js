.pragma library

const RUN_THRESHOLD = 15
const WALK_FRAME_COUNT = 20
const RUN_FRAME_COUNT = 12
const BASE_CURVE_FRAMES = 5
const WALK_CADENCE_SCALE = 1.15
const MIN_INTERVAL_MS = 16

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
    // CatWalk cadence scaled across higher-resolution 20-frame walk and 12-frame gallop.
    const catWalkFrameMs = Math.ceil(5000 / Math.sqrt(clamped + 35) - 400)
    const cycleScale = mode === "walk"
        ? (BASE_CURVE_FRAMES * WALK_CADENCE_SCALE) / WALK_FRAME_COUNT
        : BASE_CURVE_FRAMES / RUN_FRAME_COUNT
    return Math.max(MIN_INTERVAL_MS, Math.ceil(catWalkFrameMs * cycleScale))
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

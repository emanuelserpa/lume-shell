.pragma library

const IDLE_THRESHOLD = 10
const FRAME_COUNT = 5
const MAX_INTERVAL_MS = 210
const MIN_INTERVAL_MS = 48

function isRunning(cpuPercent) {
    const value = Number(cpuPercent)
    return Number.isFinite(value) && value >= IDLE_THRESHOLD
}

function intervalMs(cpuPercent) {
    if (!isRunning(cpuPercent))
        return 0
    const clamped = Math.max(IDLE_THRESHOLD, Math.min(100, Number(cpuPercent)))
    const progress = (clamped - IDLE_THRESHOLD) / (100 - IDLE_THRESHOLD)
    return Math.round(MAX_INTERVAL_MS - (MAX_INTERVAL_MS - MIN_INTERVAL_MS) * Math.pow(progress, 0.72))
}

function nextFrame(currentFrame) {
    const index = Math.floor(Number(currentFrame))
    const safeIndex = Number.isFinite(index) && index >= 0 ? index : 0
    return (safeIndex + 1) % FRAME_COUNT
}

function frameIconName(cpuPercent, frameIndex) {
    if (!isRunning(cpuPercent))
        return "bar-cat-idle"
    const index = Math.floor(Number(frameIndex))
    const safeIndex = Number.isFinite(index) ? ((index % FRAME_COUNT) + FRAME_COUNT) % FRAME_COUNT : 0
    return "bar-cat-run-" + String(safeIndex)
}

.pragma library

const LOW_BATTERY_THRESHOLD = 15
const HYSTERESIS_THRESHOLD = 18

function evaluateBatteryTransition(state, percentage, isDischarging, isPlugged, activeProfile, autoUltraEcoEnabled) {
    const autoAllowed = autoUltraEcoEnabled === undefined ? true : Boolean(autoUltraEcoEnabled)
    const prevAuto = Boolean(state?.autoApplied)
    const prevWasPlugged = Boolean(state?.wasPlugged)
    const next = {
        autoApplied: prevAuto,
        manualOverride: Boolean(state?.manualOverride),
        wasPlugged: Boolean(isPlugged),
        previousProfile: String(state?.previousProfile || "balanced"),
        action: "none",
        targetProfile: ""
    }

    if (isPlugged) {
        next.manualOverride = false
        next.autoApplied = false
        if (activeProfile === "extra-low-power" && (prevAuto || !prevWasPlugged)) {
            next.action = "restore"
            next.targetProfile = "balanced"
        }
        return next
    }

    if (percentage > HYSTERESIS_THRESHOLD) {
        next.manualOverride = false
        // Recover from sleep/offline charging above hysteresis even when the
        // shell did not observe the live AC plugged-in transition.
        if (prevAuto && activeProfile === "extra-low-power") {
            next.autoApplied = false
            next.action = "restore"
            next.targetProfile = next.previousProfile || "balanced"
            return next
        }
    }

    if (!isDischarging || !autoAllowed) {
        return next
    }

    if (percentage <= LOW_BATTERY_THRESHOLD
            && !next.autoApplied
            && !next.manualOverride
            && activeProfile !== "extra-low-power") {
        next.previousProfile = activeProfile && activeProfile !== "extra-low-power"
            ? activeProfile : "balanced"
        next.autoApplied = true
        next.action = "activate"
        next.targetProfile = "extra-low-power"
    }

    return next
}

function noteManualSelection(state, selectedProfile, percentage, isPlugged) {
    const next = {
        autoApplied: false,
        manualOverride: Boolean(state?.manualOverride),
        wasPlugged: Boolean(isPlugged),
        previousProfile: String(state?.previousProfile || "balanced")
    }
    if (selectedProfile === "extra-low-power") {
        next.manualOverride = false
    } else if (!isPlugged && percentage <= LOW_BATTERY_THRESHOLD) {
        next.manualOverride = true
    }
    return next
}

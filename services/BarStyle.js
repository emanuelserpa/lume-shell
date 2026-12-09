.pragma library

var MODES = [
    { id: "islands", label: "Ilhas" },
    { id: "continuous", label: "Contínua" },
    { id: "omarchy", label: "Omarchy" },
    { id: "transparent", label: "Transparente" },
    { id: "flat", label: "Sharp" }
]

function isValidMode(mode) {
    return MODES.some(function(entry) { return entry.id === mode })
}

function normalizeMode(mode) {
    return isValidMode(mode) ? mode : "islands"
}

function spec(mode) {
    switch (normalizeMode(mode)) {
    case "continuous":
        return {
            id: "continuous",
            barHeight: 37,
            panelInset: 3,
            usesIslands: false,
            hasBarBackdrop: true,
            hasTopScrim: false,
            docked: false,
            cornerRadius: 15,
            itemRadius: 6,
            monospaceClock: false,
            bottomHairlineOnly: false,
            underlineActiveWorkspace: false
        }
    case "omarchy":
        // Compact edge-to-edge strip inspired by Omarchy's default Waybar.
        return {
            id: "omarchy",
            barHeight: 30,
            panelInset: 0,
            usesIslands: false,
            hasBarBackdrop: true,
            hasTopScrim: false,
            docked: true,
            cornerRadius: 0,
            itemRadius: 0,
            monospaceClock: true,
            bottomHairlineOnly: true,
            underlineActiveWorkspace: true
        }
    case "transparent":
        // Chrome-free floating widgets directly over the wallpaper.
        return {
            id: "transparent",
            barHeight: 34,
            panelInset: 3,
            usesIslands: false,
            hasBarBackdrop: false,
            hasTopScrim: true,
            docked: false,
            cornerRadius: 14,
            itemRadius: 6,
            monospaceClock: false,
            bottomHairlineOnly: false,
            underlineActiveWorkspace: false
        }
    case "flat":
        // Single floating bar with crisp rectangular corners.
        return {
            id: "flat",
            barHeight: 35,
            panelInset: 3,
            usesIslands: false,
            hasBarBackdrop: true,
            hasTopScrim: false,
            docked: false,
            cornerRadius: 4,
            itemRadius: 4,
            monospaceClock: false,
            bottomHairlineOnly: false,
            underlineActiveWorkspace: false
        }
    case "islands":
    default:
        return {
            id: "islands",
            barHeight: 37,
            panelInset: 3,
            usesIslands: true,
            hasBarBackdrop: false,
            hasTopScrim: false,
            docked: false,
            cornerRadius: 15,
            itemRadius: 6,
            monospaceClock: false,
            bottomHairlineOnly: false,
            underlineActiveWorkspace: false
        }
    }
}

.pragma library

/**
 * Resolve a desktop entry ID to the `.desktop` target accepted by `gtk-launch`.
 * App IDs such as `org.telegram.desktop` already end in `.desktop`, so passing
 * them bare causes `gtk-launch` to skip appending `.desktop` and fail.
 */
function gtkLaunchTarget(rawId, lookupById) {
    const id = String(rawId ?? "").trim()
    if (!/^[A-Za-z0-9._-]+$/.test(id))
        return ""
    if (typeof lookupById === "function") {
        if (lookupById(id))
            return id + ".desktop"
        if (id.endsWith(".desktop")) {
            const trimmed = id.slice(0, -8)
            if (trimmed.length > 0 && lookupById(trimmed))
                return id
        }
    }
    return id.endsWith(".desktop") ? id : (id + ".desktop")
}

function systemdLaunchCommand(desktopTarget) {
    return [
        "systemd-run", "--user", "--scope", "--slice=app.slice", "--",
        "gtk-launch", "--", desktopTarget
    ]
}

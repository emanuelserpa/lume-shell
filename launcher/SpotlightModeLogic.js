.pragma library

var actionRoutes = [
    {id: "themes", prefixes: [":tema", ":theme", ":config", ":barra", ":bar", ":workspaces", ":ws"], title: "Personalização", sources: ["themeActions"]},
    {id: "display-energy", prefixes: [":tela"], title: "Tela & Energia", sources: ["nightlightActions", "energyActions"]},
    {id: "nightlight", prefixes: [":luz", ":night", ":display"], title: "Luz Noturna", sources: ["nightlightActions"]},
    {id: "energy", prefixes: [":energia", ":power", ":bateria"], title: "Energia", sources: ["energyActions"]},
    {id: "capture", prefixes: [":captura", ":capture", ":qr"], title: "Captura e compartilhamento", sources: ["captureActions"]},
    {id: "connectivity", prefixes: [":conectividade", ":connectivity", ":conexoes", ":conex", ":bluetooth", ":bt"], title: "Conectividade", sources: []},
    {id: "connections", prefixes: [":rede", ":net"], title: "Rede & Conexões", sources: ["connectionActions"]},
    {id: "system", prefixes: [":sistema", ":system"], title: "Sistema & Sessão", sources: ["systemActionsList", "sessionActions"]},
    {id: "session", prefixes: [":sessao", ":session"], title: "Sessão", sources: ["sessionActions"]},
    {id: "containers", prefixes: [":containers", ":container", ":box", ":distrobox"], title: "Containers & Distrobox", sources: []}
]

function actionRoute(query) {
    const value = String(query ?? "").trim().toLowerCase()
    for (const route of actionRoutes) {
        for (const prefix of route.prefixes) {
            if (value.startsWith(prefix))
                return {id: route.id, prefix: prefix, title: route.title, sources: route.sources}
        }
    }
    return null
}

function parentActionPrefix(query, exactMatchOnly) {
    const route = actionRoute(query)
    if (!route)
        return null
    const trimmed = String(query ?? "").trim().toLowerCase()
    if (exactMatchOnly && trimmed !== route.prefix)
        return null
    return ": "
}

function modeForQuery(query) {
    const value = String(query ?? "").trim()
    if (value.startsWith(">")) return "command"
    if (value.startsWith("=")) return "calculation"
    if (value.startsWith("@")) return "files"
    if (value.startsWith("#")) return "clipboard"
    if (value.startsWith(";")) return "emoji"
    if (value.startsWith("!")) return "kill"
    if (value.startsWith("~")) return "windows"
    if (value.startsWith(":")) {
        const routeId = actionRoute(value)?.id
        if (routeId === "themes")
            return "themes"
        if (routeId === "display-energy" || routeId === "nightlight" || routeId === "energy")
            return "display-energy"
        if (routeId === "containers")
            return "containers"
        if (routeId === "connectivity")
            return "connectivity"
        return "actions"
    }
    return "universal"
}

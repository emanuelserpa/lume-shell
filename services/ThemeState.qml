pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import qs.services
import "CommandResult.js" as CommandResult
import "ThemeRequest.js" as ThemeRequest

Item {
    id: root
    visible: false
    width: 0
    height: 0

    property string currentTheme: "lume-original"
    property string activeOrigin: "official"
    property string migrationNotice: ""
    property string error: ""
    property var themeRequest: ThemeRequest.create()
    property var catalogThemes: []
    property var catalogFamilies: [
        { id: "lume-original", name: "Lume Original", variants: ["lume-original", "lume-original-light", "lume-original-oled"], labels: ["Dark", "Light", "OLED"], defaultId: "lume-original", accent: "#36D9E7" },
        { id: "catppuccin", name: "Catppuccin", variants: ["catppuccin-latte", "catppuccin-frappe", "catppuccin-macchiato", "catppuccin-mocha"], labels: ["Latte", "Frappé", "Macchiato", "Mocha"], defaultId: "catppuccin-mocha", accent: "#89b4fa" },
        { id: "rose-pine", name: "Rosé Pine", variants: ["rose-pine", "rose-pine-moon", "rose-pine-dawn"], labels: ["Main", "Moon", "Dawn"], defaultId: "rose-pine", accent: "#c4a7e7" }
    ]
    property var integrations: []
    property var adapterBusy: ({})
    property string integrationMessage: ""
    property string integrationMessageTone: "info"
    property string adapterError: ""
    property int adapterRevision: 0
    property var pendingAdapterQueue: []
    property var diagnosticReport: null
    property bool diagnosticBusy: false
    property var userThemes: []
    property var userThemeErrors: []
    property bool packageBusy: false

    function applyCommandResult(text, includeCurrentTheme) {
        const response = CommandResult.decode(text)
        if (!response.ok) {
            root.error = response.error
            console.warn("Theme manager helper failed:", response.error)
            return
        }

        const result = response.data
        if (result.variants)
            root.dynamicVariants = result.variants
        if (result.theme && result.theme.id && result.theme.colors) {
            if (result.theme.id.startsWith("chameleon")) {
                root.dynamicChameleon = result.theme.colors
            } else if (!root.palettes[result.theme.id]) {
                // Keep non-official legacy or user themes synchronized without hardcoding them in QML.
                const nextDyn = Object.assign({}, root.dynamicVariants)
                nextDyn[result.theme.id] = result.theme
                root.dynamicVariants = nextDyn
            }
        }
        if (result.catalog) {
            if (Array.isArray(result.catalog.themes))
                root.catalogThemes = result.catalog.themes
            if (Array.isArray(result.catalog.families))
                root.catalogFamilies = result.catalog.families
        }
        if (result.origin)
            root.activeOrigin = String(result.origin)
        root.migrationNotice = String(result.migration_notice ?? "")
        if (includeCurrentTheme && result.current
                && (root.palettes[result.current] || root.dynamicVariants[result.current]
                    || (result.theme && result.theme.id === result.current)))
            root.currentTheme = result.current
        if (result.adapters)
            root.syncedAdapters = result.adapters
        if (Array.isArray(result.integrations))
            root.integrations = result.integrations
        if (Array.isArray(result.user_themes))
            root.userThemes = result.user_themes
        if (Array.isArray(result.user_theme_errors))
            root.userThemeErrors = result.user_theme_errors
        root.error = ""
    }

    function paletteForId(themeId) {
        return root.palettes[themeId] ?? root.resolvedDynamicPalette(themeId)
    }

    function importUserTheme(filePath, overwrite) {
        if (!filePath || packageProc.running)
            return false
        root.packageBusy = true
        const args = ["import-theme", String(filePath)]
        if (overwrite)
            args.push("--overwrite")
        packageProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py"].concat(args)
        packageProc.running = true
        return true
    }

    function removeUserTheme(themeOrPkgId) {
        if (!themeOrPkgId || packageProc.running)
            return false
        root.packageBusy = true
        packageProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "remove-theme", String(themeOrPkgId)]
        packageProc.running = true
        return true
    }

    function exportThemePackage(themeId, outputPath) {
        if (!themeId || packageProc.running)
            return false
        root.packageBusy = true
        const args = ["export-theme", String(themeId)]
        if (outputPath)
            args.push(String(outputPath))
        packageProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py"].concat(args)
        packageProc.running = true
        return true
    }

    function _refreshAdapterBusyFromState() {
        const next = {}
        if (adapterProc.running && adapterProc.activeAdapter.length > 0)
            next[adapterProc.activeAdapter] = true
        for (let i = 0; i < root.pendingAdapterQueue.length; ++i)
            next[root.pendingAdapterQueue[i].adapterId] = true
        root.adapterBusy = next
    }

    function _startNextAdapterCommand() {
        if (adapterProc.running || root.pendingAdapterQueue.length === 0) {
            root._refreshAdapterBusyFromState()
            return
        }
        const q = root.pendingAdapterQueue.slice()
        const nextItem = q.shift()
        root.pendingAdapterQueue = q
        adapterProc.activeAdapter = nextItem.adapterId
        adapterProc.activeRevision = nextItem.revision
        adapterProc.streamHandled = false
        adapterProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py"].concat(nextItem.cmdArgs)
        adapterProc.running = true
        root._refreshAdapterBusyFromState()
    }

    function _queueAdapterCommand(adapterId, cmdArgs) {
        const aid = String(adapterId ?? "").trim()
        if (!aid)
            return false
        root.adapterRevision += 1
        const rev = root.adapterRevision
        // Coalesce pending operations for the same adapter while preserving other queued adapters.
        const filtered = root.pendingAdapterQueue.filter(item => item.adapterId !== aid)
        filtered.push({ adapterId: aid, cmdArgs: cmdArgs, revision: rev })
        root.pendingAdapterQueue = filtered
        root.integrationMessage = ""
        root.adapterError = ""
        root.integrationMessageTone = "info"
        root._startNextAdapterCommand()
        return true
    }

    function setAdapterEnabled(adapterId, enabled) {
        return root._queueAdapterCommand(adapterId, ["set-adapter", String(adapterId), enabled ? "on" : "off"])
    }

    function retryAdapter(adapterId) {
        const aid = String(adapterId ?? "").trim()
        const entry = (root.integrations || []).find(item => String(item.id ?? "") === aid)
        if (entry && !entry.enabled) {
            root.adapterError = "Integração '" + aid + "' está desativada (opt-in)."
            root.integrationMessage = root.adapterError
            root.integrationMessageTone = "error"
            return false
        }
        return root._queueAdapterCommand(aid, ["retry-adapter", aid])
    }

    function restoreAdapter(adapterId) {
        return root._queueAdapterCommand(adapterId, ["restore-adapter", String(adapterId)])
    }

    function runDiagnose() {
        if (diagnoseProc.running)
            return false
        root.diagnosticBusy = true
        diagnoseProc.streamHandled = false
        diagnoseProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "diagnose"]
        diagnoseProc.running = true
        return true
    }

    readonly property var defaultThemesList: [
        { id: "lume-original", name: "Lume Original", category: "dark", origin: "official", accent: "#36D9E7" },
        { id: "lume-original-light", name: "Lume Original Light", category: "light", origin: "official", accent: "#006F80" },
        { id: "lume-original-oled", name: "Lume Original OLED", category: "dark", origin: "official", accent: "#36D9E7" },
        { id: "catppuccin-latte", name: "Catppuccin Latte", category: "light", origin: "official", accent: "#1e66f5" },
        { id: "catppuccin-frappe", name: "Catppuccin Frappé", category: "dark", origin: "official", accent: "#8caaee" },
        { id: "catppuccin-macchiato", name: "Catppuccin Macchiato", category: "dark", origin: "official", accent: "#8aadf4" },
        { id: "catppuccin-mocha", name: "Catppuccin Mocha", category: "dark", origin: "official", accent: "#89b4fa" },
        { id: "chameleon", name: "Chameleon", category: "dark", origin: "dynamic", accent: root.palettes["chameleon"]?.accent ?? "#4ca8e0" },
        { id: "chameleon-light", name: "Chameleon Light", category: "light", origin: "dynamic", accent: root.palettes["chameleon-light"]?.accent ?? "#4a6fa5" },
        { id: "chameleon-oled", name: "Chameleon OLED", category: "dark", origin: "dynamic", accent: root.palettes["chameleon-oled"]?.accent ?? "#3ea9e7" },
        { id: "dracula", name: "Dracula", category: "dark", origin: "official", accent: "#bd93f9" },
        { id: "everforest", name: "Everforest", category: "dark", origin: "official", accent: "#a7c080" },
        { id: "gruvbox", name: "Gruvbox", category: "dark", origin: "official", accent: "#fe8019" },
        { id: "nord", name: "Nord", category: "dark", origin: "official", accent: "#88c0d0" },
        { id: "rose-pine", name: "Rosé Pine", category: "dark", origin: "official", accent: "#c4a7e7" },
        { id: "rose-pine-moon", name: "Rosé Pine Moon", category: "dark", origin: "official", accent: "#c4a7e7" },
        { id: "rose-pine-dawn", name: "Rosé Pine Dawn", category: "light", origin: "official", accent: "#286983" }
    ]

    readonly property var themesList: root.catalogThemes.length > 0 ? root.catalogThemes : root.defaultThemesList

    readonly property var palettes: ({
        "lume-original": {
            id: "lume-original",
            name: "Lume Original",
            category: "dark",
            backgroundAlpha: 0.85,
            backgroundOpaque: "#10131C",
            surface: "#171C29",
            surfaceElevated: "#202638",
            surfaceHover: "#202638",
            surfaceSelected: "#293249",
            surfaceVariant: "#202638",
            border: "#343D54",
            borderSubtle: "#262E42",
            foreground: "#E6EDF7",
            offWhite: "#C7D2E5",
            grey: "#8996AF",
            textMuted: "#8996AF",
            textDisabled: "#58657D",
            red: "#FF5470",
            green: "#8CE99A",
            yellow: "#FFC857",
            blue: "#6C9EFF",
            pink: "#FF6B9D",
            violet: "#BD93F9",
            cyan: "#36D9E7",
            orange: "#FF8A65",
            accent: "#36D9E7",
            accentMuted: "#1C4854",
            secondary: "#BD93F9",
            tertiary: "#FF6B9D",
            selectionAccent: "#36D9E7",
            heroBackdropStart: "#0C0E16",
            heroBackdropCenter: "#10131C",
            heroBackdropEnd: "#07090E",
            functionalAccents: {
                navigation: "#36D9E7",
                workspace: "#36D9E7",
                media: "#BD93F9",
                notifications: "#FF6B9D",
                clock: "#FFC857",
                weather: "#FFC857",
                power: "#8CE99A",
                network: "#6C9EFF",
                update: "#FF8A65"
            }
        },
        "lume-original-light": {
            id: "lume-original-light",
            name: "Lume Original Light",
            category: "light",
            backgroundAlpha: 0.94,
            backgroundOpaque: "#EEF1F8",
            surface: "#FFFFFF",
            surfaceElevated: "#E0E6F0",
            surfaceHover: "#E0E6F0",
            surfaceSelected: "#D5DFEE",
            surfaceVariant: "#E0E6F0",
            border: "#BAC5D8",
            borderSubtle: "#CFD8E8",
            foreground: "#252D42",
            offWhite: "#3B4661",
            grey: "#505D73",
            textMuted: "#505D73",
            textDisabled: "#78849C",
            red: "#B82844",
            green: "#1E703E",
            yellow: "#8F5800",
            blue: "#2D57B0",
            pink: "#B8246B",
            violet: "#6D41B8",
            cyan: "#006F80",
            orange: "#AA421E",
            accent: "#006F80",
            accentMuted: "#C4E4EB",
            secondary: "#6D41B8",
            tertiary: "#B8246B",
            selectionAccent: "#006F80",
            heroBackdropStart: "#E0E6F0",
            heroBackdropCenter: "#EEF1F8",
            heroBackdropEnd: "#D5DFEE",
            functionalAccents: {
                navigation: "#006F80",
                workspace: "#006F80",
                media: "#6D41B8",
                notifications: "#B8246B",
                clock: "#8F5800",
                weather: "#8F5800",
                power: "#1E703E",
                network: "#2D57B0",
                update: "#AA421E"
            }
        },
        "lume-original-oled": {
            id: "lume-original-oled",
            name: "Lume Original OLED",
            category: "dark",
            backgroundAlpha: 0.96,
            backgroundOpaque: "#000000",
            surface: "#10131C",
            surfaceElevated: "#191E2B",
            surfaceHover: "#191E2B",
            surfaceSelected: "#252D40",
            surfaceVariant: "#191E2B",
            border: "#30394D",
            borderSubtle: "#1E2535",
            foreground: "#F0F4FC",
            offWhite: "#C7D2E5",
            grey: "#8996AF",
            textMuted: "#8996AF",
            textDisabled: "#58657D",
            red: "#FF5470",
            green: "#8CE99A",
            yellow: "#FFC857",
            blue: "#6C9EFF",
            pink: "#FF6B9D",
            violet: "#BD93F9",
            cyan: "#36D9E7",
            orange: "#FF8A65",
            accent: "#36D9E7",
            accentMuted: "#153A46",
            secondary: "#BD93F9",
            tertiary: "#FF6B9D",
            selectionAccent: "#36D9E7",
            heroBackdropStart: "#000000",
            heroBackdropCenter: "#000000",
            heroBackdropEnd: "#10131C",
            functionalAccents: {
                navigation: "#36D9E7",
                workspace: "#36D9E7",
                media: "#BD93F9",
                notifications: "#FF6B9D",
                clock: "#FFC857",
                weather: "#FFC857",
                power: "#8CE99A",
                network: "#6C9EFF",
                update: "#FF8A65"
            }
        },
        "catppuccin-mocha": {
            id: "catppuccin-mocha",
            name: "Catppuccin Mocha",
            backgroundAlpha: 0.75,
            backgroundOpaque: "#1e1e2e",
            surface: "#313244",
            surfaceHover: "#45475a",
            foreground: "#cdd6f4",
            offWhite: "#bac2de",
            grey: "#585b70",
            red: "#f38ba8",
            green: "#a6e3a1",
            yellow: "#f9e2af",
            blue: "#89b4fa",
            pink: "#f5c2e7",
            cyan: "#94e2d5",
            orange: "#fab387",
            accent: "#89b4fa",
            selectionAccent: "#6c63bb",
            heroBackdropStart: "#181825",
            heroBackdropCenter: "#1e1e2e",
            heroBackdropEnd: "#11111b"
        },
        "catppuccin-frappe": {
            id: "catppuccin-frappe",
            name: "Catppuccin Frappé",
            backgroundAlpha: 0.75,
            backgroundOpaque: "#303446",
            surface: "#414559",
            surfaceHover: "#51576d",
            foreground: "#c6d0f5",
            offWhite: "#b5bfe2",
            grey: "#737994",
            red: "#e78284",
            green: "#a6d189",
            yellow: "#e5c890",
            blue: "#8caaee",
            pink: "#f4b8e4",
            cyan: "#81c8be",
            orange: "#ef9f76",
            accent: "#8caaee",
            selectionAccent: "#8caaee",
            heroBackdropStart: "#292c3c",
            heroBackdropCenter: "#303446",
            heroBackdropEnd: "#232634"
        },
        "catppuccin-macchiato": {
            id: "catppuccin-macchiato",
            name: "Catppuccin Macchiato",
            backgroundAlpha: 0.75,
            backgroundOpaque: "#24273a",
            surface: "#363a4f",
            surfaceHover: "#494d64",
            foreground: "#cad3f5",
            offWhite: "#b8c0e0",
            grey: "#6e738d",
            red: "#ed8796",
            green: "#a6da95",
            yellow: "#eed49f",
            blue: "#8aadf4",
            pink: "#f5bde6",
            cyan: "#8bd5ca",
            orange: "#f5a97f",
            accent: "#8aadf4",
            selectionAccent: "#8aadf4",
            heroBackdropStart: "#1e2030",
            heroBackdropCenter: "#24273a",
            heroBackdropEnd: "#181926"
        },
        "nord": {
            id: "nord",
            name: "Nord",
            backgroundAlpha: 0.80,
            backgroundOpaque: "#2e3440",
            surface: "#3b4252",
            surfaceHover: "#434c5e",
            foreground: "#eceff4",
            offWhite: "#e5e9f0",
            grey: "#4c566a",
            red: "#bf616a",
            green: "#a3be8c",
            yellow: "#ebcb8b",
            blue: "#88c0d0",
            pink: "#b48ead",
            cyan: "#8fbcbb",
            orange: "#d08770",
            accent: "#88c0d0"
        },
        "gruvbox": {
            id: "gruvbox",
            name: "Gruvbox",
            backgroundAlpha: 0.82,
            backgroundOpaque: "#282828",
            surface: "#3c3836",
            surfaceHover: "#504945",
            foreground: "#ebdbb2",
            offWhite: "#d5c4a1",
            grey: "#665c54",
            red: "#fb4934",
            green: "#b8bb26",
            yellow: "#fabd2f",
            blue: "#83a598",
            pink: "#d3869b",
            cyan: "#8ec07c",
            orange: "#fe8019",
            accent: "#fe8019"
        },
        "dracula": {
            id: "dracula",
            name: "Dracula",
            backgroundAlpha: 0.80,
            backgroundOpaque: "#282a36",
            surface: "#343746",
            surfaceHover: "#44475a",
            foreground: "#f8f8f2",
            offWhite: "#e2e2dc",
            grey: "#6272a4",
            red: "#ff5555",
            green: "#50fa7b",
            yellow: "#f1fa8c",
            blue: "#bd93f9",
            pink: "#ff79c6",
            cyan: "#8be9fd",
            orange: "#ffb86c",
            accent: "#bd93f9"
        },
        "everforest": {
            id: "everforest",
            name: "Everforest",
            backgroundAlpha: 0.80,
            backgroundOpaque: "#2d353b",
            surface: "#343f44",
            surfaceHover: "#3d484d",
            foreground: "#d3c6aa",
            offWhite: "#e6dfb8",
            grey: "#7a8478",
            red: "#e67e80",
            green: "#a7c080",
            yellow: "#dbbc7f",
            blue: "#7fbbb3",
            pink: "#d699b6",
            cyan: "#83c092",
            orange: "#e69875",
            accent: "#a7c080"
        },
        "rose-pine": {
            id: "rose-pine",
            name: "Rosé Pine",
            backgroundAlpha: 0.78,
            backgroundOpaque: "#191724",
            surface: "#1f1d2e",
            surfaceHover: "#26233a",
            foreground: "#e0def4",
            offWhite: "#908caa",
            grey: "#6e6a86",
            red: "#eb6f92",
            green: "#9ccfd8",
            yellow: "#f6c177",
            blue: "#31748f",
            pink: "#ebbcba",
            cyan: "#c4a7e7",
            orange: "#ea9a97",
            accent: "#c4a7e7"
        },
        "rose-pine-moon": {
            id: "rose-pine-moon",
            name: "Rosé Pine Moon",
            backgroundAlpha: 0.78,
            backgroundOpaque: "#232136",
            surface: "#2a273f",
            surfaceHover: "#393552",
            foreground: "#e0def4",
            offWhite: "#908caa",
            grey: "#6e6a86",
            red: "#eb6f92",
            green: "#9ccfd8",
            yellow: "#f6c177",
            blue: "#3e8fb0",
            pink: "#ea9a97",
            cyan: "#c4a7e7",
            orange: "#ea9a97",
            accent: "#c4a7e7",
            selectionAccent: "#c4a7e7",
            heroBackdropStart: "#1b1928",
            heroBackdropCenter: "#232136",
            heroBackdropEnd: "#1b1928"
        },
        "rose-pine-dawn": {
            id: "rose-pine-dawn",
            name: "Rosé Pine Dawn",
            category: "light",
            backgroundAlpha: 0.94,
            backgroundOpaque: "#faf4ed",
            surface: "#fffaf3",
            surfaceHover: "#f2e9e1",
            foreground: "#575279",
            offWhite: "#797593",
            grey: "#9893a5",
            red: "#b4637a",
            green: "#56949f",
            yellow: "#ea9d34",
            blue: "#286983",
            pink: "#d7827e",
            cyan: "#907aa9",
            orange: "#d7827e",
            accent: "#286983",
            selectionAccent: "#286983",
            heroBackdropStart: "#f4ede8",
            heroBackdropCenter: "#faf4ed",
            heroBackdropEnd: "#fffaf3"
        },
        "catppuccin-latte": {
            id: "catppuccin-latte",
            name: "Catppuccin Latte",
            category: "light",
            backgroundAlpha: 0.94,
            backgroundOpaque: "#eff1f5",
            surface: "#e6e9ef",
            surfaceHover: "#dce0e8",
            foreground: "#4c4f69",
            offWhite: "#5c5f77",
            grey: "#8c8fa1",
            red: "#d20f39",
            green: "#40a02b",
            yellow: "#df8e1d",
            blue: "#1e66f5",
            pink: "#ea76cb",
            cyan: "#179299",
            orange: "#fe640b",
            accent: "#1e66f5",
            surfaceVariant: "#dce0e8"
        },
        "chameleon": {
            id: "chameleon",
            name: "Chameleon",
            category: "dark",
            backgroundAlpha: dynamicVariants["chameleon"]?.colors?.backgroundAlpha ?? dynamicChameleon?.backgroundAlpha ?? 0.78,
            backgroundOpaque: dynamicVariants["chameleon"]?.colors?.backgroundOpaque ?? dynamicChameleon?.backgroundOpaque ?? "#06131b",
            surface: dynamicVariants["chameleon"]?.colors?.surface ?? dynamicChameleon?.surface ?? "#12212b",
            surfaceElevated: dynamicVariants["chameleon"]?.colors?.surfaceElevated ?? dynamicChameleon?.surfaceElevated ?? "#1c2e38",
            surfaceHover: dynamicVariants["chameleon"]?.colors?.surfaceHover ?? dynamicChameleon?.surfaceHover ?? "#283b46",
            surfaceSelected: dynamicVariants["chameleon"]?.colors?.surfaceSelected ?? dynamicChameleon?.surfaceSelected ?? "#354b58",
            surfaceVariant: dynamicVariants["chameleon"]?.colors?.surfaceVariant ?? dynamicChameleon?.surfaceVariant ?? "#1c2e38",
            border: dynamicVariants["chameleon"]?.colors?.border ?? dynamicChameleon?.border ?? "#2e404b",
            borderSubtle: dynamicVariants["chameleon"]?.colors?.borderSubtle ?? dynamicChameleon?.borderSubtle ?? "#223039",
            foreground: dynamicVariants["chameleon"]?.colors?.foreground ?? dynamicChameleon?.foreground ?? "#ecf3f8",
            offWhite: dynamicVariants["chameleon"]?.colors?.offWhite ?? dynamicChameleon?.offWhite ?? "#cfd9e0",
            onSurfaceVariant: dynamicVariants["chameleon"]?.colors?.onSurfaceVariant ?? dynamicChameleon?.onSurfaceVariant ?? "#cfd9e0",
            grey: dynamicVariants["chameleon"]?.colors?.grey ?? dynamicChameleon?.grey ?? "#8d9ba3",
            textMuted: dynamicVariants["chameleon"]?.colors?.textMuted ?? dynamicChameleon?.textMuted ?? "#707c85",
            textDisabled: dynamicVariants["chameleon"]?.colors?.textDisabled ?? dynamicChameleon?.textDisabled ?? "#4e575d",
            red: dynamicVariants["chameleon"]?.colors?.red ?? dynamicChameleon?.red ?? "#e86884",
            green: dynamicVariants["chameleon"]?.colors?.green ?? dynamicChameleon?.green ?? "#56c888",
            yellow: dynamicVariants["chameleon"]?.colors?.yellow ?? dynamicChameleon?.yellow ?? "#d3d165",
            blue: dynamicVariants["chameleon"]?.colors?.blue ?? dynamicChameleon?.blue ?? "#43a6ee",
            pink: dynamicVariants["chameleon"]?.colors?.pink ?? dynamicChameleon?.pink ?? "#d390e6",
            cyan: dynamicVariants["chameleon"]?.colors?.cyan ?? dynamicChameleon?.cyan ?? "#4fccd8",
            orange: dynamicVariants["chameleon"]?.colors?.orange ?? dynamicChameleon?.orange ?? "#f98a72",
            accent: dynamicVariants["chameleon"]?.colors?.accent ?? dynamicChameleon?.accent ?? "#3aaae4",
            accentMuted: dynamicVariants["chameleon"]?.colors?.accentMuted ?? dynamicChameleon?.accentMuted ?? "#2a5269"
        },
        "chameleon-oled": {
            id: "chameleon-oled",
            name: "Chameleon OLED",
            category: "dark",
            backgroundAlpha: dynamicVariants["chameleon-oled"]?.colors?.backgroundAlpha ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.backgroundAlpha : null) ?? 0.96,
            backgroundOpaque: dynamicVariants["chameleon-oled"]?.colors?.backgroundOpaque ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.backgroundOpaque : null) ?? "#000000",
            surface: dynamicVariants["chameleon-oled"]?.colors?.surface ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.surface : null) ?? "#0c1015",
            surfaceElevated: dynamicVariants["chameleon-oled"]?.colors?.surfaceElevated ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.surfaceElevated : null) ?? "#141a20",
            surfaceHover: dynamicVariants["chameleon-oled"]?.colors?.surfaceHover ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.surfaceHover : null) ?? "#1e252c",
            surfaceSelected: dynamicVariants["chameleon-oled"]?.colors?.surfaceSelected ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.surfaceSelected : null) ?? "#28323b",
            surfaceVariant: dynamicVariants["chameleon-oled"]?.colors?.surfaceVariant ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.surfaceVariant : null) ?? "#141a20",
            border: dynamicVariants["chameleon-oled"]?.colors?.border ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.border : null) ?? "#26303a",
            borderSubtle: dynamicVariants["chameleon-oled"]?.colors?.borderSubtle ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.borderSubtle : null) ?? "#182028",
            foreground: dynamicVariants["chameleon-oled"]?.colors?.foreground ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.foreground : null) ?? "#ffffff",
            offWhite: dynamicVariants["chameleon-oled"]?.colors?.offWhite ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.offWhite : null) ?? "#dce2e8",
            onSurfaceVariant: dynamicVariants["chameleon-oled"]?.colors?.onSurfaceVariant ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.onSurfaceVariant : null) ?? "#dce2e8",
            grey: dynamicVariants["chameleon-oled"]?.colors?.grey ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.grey : null) ?? "#8d9aa3",
            textMuted: dynamicVariants["chameleon-oled"]?.colors?.textMuted ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.textMuted : null) ?? "#707d86",
            textDisabled: dynamicVariants["chameleon-oled"]?.colors?.textDisabled ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.textDisabled : null) ?? "#4a555e",
            red: dynamicVariants["chameleon-oled"]?.colors?.red ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.red : null) ?? "#f25d81",
            green: dynamicVariants["chameleon-oled"]?.colors?.green ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.green : null) ?? "#3dcb81",
            yellow: dynamicVariants["chameleon-oled"]?.colors?.yellow ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.yellow : null) ?? "#d5d14f",
            blue: dynamicVariants["chameleon-oled"]?.colors?.blue ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.blue : null) ?? "#26a7fa",
            pink: dynamicVariants["chameleon-oled"]?.colors?.pink ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.pink : null) ?? "#d98aee",
            cyan: dynamicVariants["chameleon-oled"]?.colors?.cyan ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.cyan : null) ?? "#29cedd",
            orange: dynamicVariants["chameleon-oled"]?.colors?.orange ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.orange : null) ?? "#ff8368",
            accent: dynamicVariants["chameleon-oled"]?.colors?.accent ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.accent : null) ?? "#27b8fc",
            accentMuted: dynamicVariants["chameleon-oled"]?.colors?.accentMuted ?? (root.currentTheme === "chameleon-oled" ? dynamicChameleon?.accentMuted : null) ?? "#1a3b50"
        },
        "chameleon-light": {
            id: "chameleon-light",
            name: "Chameleon Light",
            category: "light",
            backgroundAlpha: dynamicVariants["chameleon-light"]?.colors?.backgroundAlpha ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.backgroundAlpha : null) ?? 0.94,
            backgroundOpaque: dynamicVariants["chameleon-light"]?.colors?.backgroundOpaque ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.backgroundOpaque : null) ?? "#eef0f6",
            surface: dynamicVariants["chameleon-light"]?.colors?.surface ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.surface : null) ?? "#e6e9f1",
            surfaceElevated: dynamicVariants["chameleon-light"]?.colors?.surfaceElevated ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.surfaceElevated : null) ?? "#dde1ea",
            surfaceHover: dynamicVariants["chameleon-light"]?.colors?.surfaceHover ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.surfaceHover : null) ?? "#d3d8e3",
            surfaceSelected: dynamicVariants["chameleon-light"]?.colors?.surfaceSelected ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.surfaceSelected : null) ?? "#c3cbda",
            surfaceVariant: dynamicVariants["chameleon-light"]?.colors?.surfaceVariant ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.surfaceVariant : null) ?? "#dde1ea",
            border: dynamicVariants["chameleon-light"]?.colors?.border ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.border : null) ?? "#b9c1d1",
            borderSubtle: dynamicVariants["chameleon-light"]?.colors?.borderSubtle ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.borderSubtle : null) ?? "#cfd5e2",
            foreground: dynamicVariants["chameleon-light"]?.colors?.foreground ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.foreground : null) ?? "#232838",
            offWhite: dynamicVariants["chameleon-light"]?.colors?.offWhite ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.offWhite : null) ?? "#39415a",
            onSurfaceVariant: dynamicVariants["chameleon-light"]?.colors?.onSurfaceVariant ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.onSurfaceVariant : null) ?? "#39415a",
            grey: dynamicVariants["chameleon-light"]?.colors?.grey ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.grey : null) ?? "#6b7490",
            textMuted: dynamicVariants["chameleon-light"]?.colors?.textMuted ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.textMuted : null) ?? "#6b7490",
            textDisabled: dynamicVariants["chameleon-light"]?.colors?.textDisabled ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.textDisabled : null) ?? "#9aa2b8",
            red: dynamicVariants["chameleon-light"]?.colors?.red ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.red : null) ?? "#c94f5e",
            green: dynamicVariants["chameleon-light"]?.colors?.green ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.green : null) ?? "#3d8a52",
            yellow: dynamicVariants["chameleon-light"]?.colors?.yellow ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.yellow : null) ?? "#9a7414",
            blue: dynamicVariants["chameleon-light"]?.colors?.blue ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.blue : null) ?? "#2f6fd0",
            pink: dynamicVariants["chameleon-light"]?.colors?.pink ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.pink : null) ?? "#b050a8",
            cyan: dynamicVariants["chameleon-light"]?.colors?.cyan ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.cyan : null) ?? "#1f8a94",
            orange: dynamicVariants["chameleon-light"]?.colors?.orange ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.orange : null) ?? "#c25a1e",
            accent: dynamicVariants["chameleon-light"]?.colors?.accent ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.accent : null) ?? "#4a6fa5",
            accentMuted: dynamicVariants["chameleon-light"]?.colors?.accentMuted ?? (root.currentTheme === "chameleon-light" ? dynamicChameleon?.accentMuted : null) ?? "#b9c9e4"
        }
    })

    property var dynamicVariants: ({})
    property var dynamicChameleon: null
    property var syncedAdapters: ({ "lume-shell": true, "kitty": false, "ghostty": false, "hyprland": false, "hyprlock": false, "gtk": false, "btop": false, "qt": false, "labwc": false, "mango": false, "fastfetch": false, "omarchy": false, "regreet": false })

    function resolvedDynamicPalette(themeId) {
        const dyn = dynamicVariants[themeId]
        if (!dyn)
            return null
        if (dyn.colors) {
            return Object.assign({}, dyn.colors, {
                id: dyn.id ?? themeId,
                name: dyn.name ?? themeId,
                category: dyn.category ?? "dark",
                accent: dyn.accent ?? dyn.colors.accent,
                functionalAccents: dyn.functionalAccents ?? ({})
            })
        }
        return null
    }

    readonly property var currentPalette: palettes[currentTheme] ?? resolvedDynamicPalette(currentTheme) ?? palettes["lume-original"]
    readonly property var activeFunctionalAccents: {
        const dyn = dynamicVariants[currentTheme]
        if (dyn && dyn.functionalAccents)
            return dyn.functionalAccents
        return currentPalette?.functionalAccents ?? ({})
    }

    function refresh() {
        if (!initProc.running && !setProc.running && !updateProc.running
                && !root.themeRequest.pending)
            initProc.running = true
    }

    function setTheme(name) {
        const id = String(name ?? "").trim().toLowerCase()
        if (palettes[id] || dynamicVariants[id] || themesList.some(t => t.id === id)) {
            root.currentTheme = id
            ThemeRequest.request(root.themeRequest, id)
            setDebounce.restart()
        }
    }

    Timer {
        id: setDebounce
        interval: 150
        repeat: false
        onTriggered: {
            if (setProc.running || updateProc.running || initProc.running) {
                setDebounce.restart()
                return
            }
            const id = ThemeRequest.take(root.themeRequest)
            if (!id)
                return
            setProc.revision = root.themeRequest.revision
            setProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "set", id]
            setProc.running = true
        }
    }

    function nextTheme() {
        const keys = themesList.map(t => t.id)
        const idx = keys.indexOf(root.currentTheme)
        const nextId = keys[(idx + 1) % keys.length]
        root.setTheme(nextId)
    }

    Timer {
        id: refreshDebounce
        interval: 350
        repeat: false
        onTriggered: root.refresh()
    }

    // O wallpaper do greeter acompanha qualquer troca; Chameleon também
    // recalcula a paleta. O gerenciador evita reescrever assets sem mudanças.
    Timer {
        id: updateDebounce
        interval: 600
        repeat: false
        onTriggered: {
            if (updateProc.running || setProc.running || initProc.running || root.themeRequest.pending) {
                updateDebounce.restart()
            } else {
                updateProc.revision = root.themeRequest.revision
                updateProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "update-wallpaper"]
                updateProc.running = true
            }
        }
    }

    FileView {
        id: wallpaperWatcher
        path: ShellPaths.currentWallpaper
        watchChanges: true
        printErrors: false

        onFileChanged: {
            this.reload()
            updateDebounce.restart()
        }
    }

    FileView {
        id: paletteWatcher
        path: ShellPaths.stateFile("chameleon-palette.json")
        watchChanges: true
        printErrors: false

        onFileChanged: {
            this.reload()
            if (root.currentTheme.startsWith("chameleon")) {
                refreshDebounce.restart()
            }
        }
    }

    Process {
        id: setProc
        property int revision: 0
        stdout: StdioCollector {
            onStreamFinished: {
                if (ThemeRequest.isCurrent(root.themeRequest, setProc.revision))
                    root.applyCommandResult(this.text, false)
            }
        }
    }

    Process {
        id: updateProc
        property int revision: 0
        stdout: StdioCollector {
            onStreamFinished: {
                if (ThemeRequest.isCurrent(root.themeRequest, updateProc.revision))
                    root.applyCommandResult(this.text, false)
            }
        }
    }

    Process {
        id: initProc
        property int revision: 0
        property bool streamHandled: false
        onRunningChanged: {
            if (running) {
                revision = root.themeRequest.revision
                streamHandled = false
            }
        }
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "get"]
        running: true
        stdout: StdioCollector {
            onStreamFinished: {
                initProc.streamHandled = true
                if (ThemeRequest.isCurrent(root.themeRequest, initProc.revision)) {
                    root.applyCommandResult(this.text, true)
                    const hyprlockEntry = (root.integrations || []).find(item => String(item.id ?? "") === "hyprlock")
                    if (hyprlockEntry && hyprlockEntry.enabled && !hyprlockEntry.inSync)
                        hyprlockInitProc.running = true
                }
            }
        }
    }

    Process {
        id: hyprlockInitProc
        command: ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "sync-hyprlock"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const result = JSON.parse(this.text)
                    if (!result.ok && !result.skipped)
                        console.warn("ThemeState: Hyprlock palette bootstrap failed:", result.error)
                } catch (error) {
                    console.warn("ThemeState: invalid Hyprlock palette bootstrap response:", error)
                }
            }
        }
    }

    Process {
        id: adapterProc
        property string activeAdapter: ""
        property int activeRevision: 0
        property bool streamHandled: false
        stdout: StdioCollector {
            onStreamFinished: {
                adapterProc.streamHandled = true
                const aid = adapterProc.activeAdapter
                const rev = adapterProc.activeRevision
                adapterProc.activeAdapter = ""
                const response = CommandResult.decode(this.text)
                const data = response.data || ({})
                const isLatest = (rev === root.adapterRevision)
                // Always synchronize persisted preference list when present, even on sync failure.
                if (isLatest && Array.isArray(data.integrations))
                    root.integrations = data.integrations
                if (!response.ok) {
                    const errText = String(response.error ?? "Falha na integração.")
                    root.error = errText
                    if (isLatest) {
                        root.adapterError = errText
                        root.integrationMessage = errText
                        root.integrationMessageTone = "error"
                    }
                } else {
                    root.error = ""
                    if (isLatest) {
                        root.adapterError = ""
                        if (data.restore) {
                            const r = data.restore
                            const count = Array.isArray(r.restored) ? r.restored.length : 0
                            if (r.status === "partial") {
                                root.integrationMessageTone = "warning"
                                root.integrationMessage = "Restauração parcial (" + aid + "): " + count + " removido(s), conflitos preservados."
                            } else if (count > 0) {
                                root.integrationMessageTone = "success"
                                root.integrationMessage = "Restaurado (" + aid + "): " + count + " item(ns) gerenciado(s) removidos com segurança."
                            } else {
                                root.integrationMessageTone = "info"
                                root.integrationMessage = "Nenhuma alteração gerenciada pelo Lume encontrada para " + aid + "."
                            }
                        } else if (data.status === "partial" || data.status === "restart_required") {
                            root.integrationMessageTone = "warning"
                            root.integrationMessage = data.status === "restart_required"
                                ? "Configuração aplicada para " + aid + " (reabra os aplicativos afetados)."
                                : "Sincronização parcial para " + aid + "; verifique os avisos abaixo."
                        } else if (data.enabled === false) {
                            root.integrationMessageTone = "info"
                            root.integrationMessage = "Integração '" + aid + "' desativada."
                        }
                    }
                }
                root._startNextAdapterCommand()
            }
        }
        onRunningChanged: {
            if (!running && !adapterProc.streamHandled && adapterProc.activeAdapter.length > 0) {
                Qt.callLater(() => {
                    if (!adapterProc.running && !adapterProc.streamHandled && adapterProc.activeAdapter.length > 0) {
                        adapterProc.activeAdapter = ""
                        root.adapterError = "Operação de integração encerrada sem resposta."
                        root.integrationMessage = root.adapterError
                        root.integrationMessageTone = "error"
                        root._startNextAdapterCommand()
                    }
                })
            }
        }
    }

    Process {
        id: diagnoseProc
        property bool streamHandled: false
        stdout: StdioCollector {
            onStreamFinished: {
                diagnoseProc.streamHandled = true
                root.diagnosticBusy = false
                const response = CommandResult.decode(this.text)
                if (!response.ok) {
                    const errText = String(response.error ?? "Falha ao executar diagnóstico.")
                    root.error = errText
                    root.adapterError = errText
                    root.integrationMessage = errText
                    root.integrationMessageTone = "error"
                    return
                }
                root.diagnosticReport = response.data
                root.adapterError = ""
            }
        }
        onRunningChanged: {
            if (!running && !diagnoseProc.streamHandled) {
                Qt.callLater(() => {
                    if (!diagnoseProc.running && !diagnoseProc.streamHandled) {
                        root.diagnosticBusy = false
                        root.adapterError = "Diagnóstico encerrado sem resposta."
                    }
                })
            }
        }
    }

    Process {
        id: packageProc
        property bool streamHandled: false
        onRunningChanged: {
            if (running) {
                streamHandled = false
            } else if (!packageProc.streamHandled) {
                Qt.callLater(() => {
                    if (!packageProc.running && !packageProc.streamHandled)
                        root.packageBusy = false
                })
            }
        }
        stdout: StdioCollector {
            onStreamFinished: {
                packageProc.streamHandled = true
                root.packageBusy = false
                const response = CommandResult.decode(this.text)
                if (!response.ok) {
                    const errText = String(response.error ?? "Falha no pacote de tema.")
                    root.error = errText
                    root.integrationMessage = errText
                    root.integrationMessageTone = "error"
                    return
                }
                root.applyCommandResult(this.text, true)
                const data = response.data
                if (data.removed) {
                    root.integrationMessageTone = data.fallbackApplied ? "warning" : "success"
                    root.integrationMessage = data.fallbackApplied
                        ? "Tema comunitário ativo removido; tema alternado para " + String(data.current ?? "lume-original") + "."
                        : "Tema comunitário removido."
                } else if (data.imported) {
                    root.integrationMessageTone = "success"
                    root.integrationMessage = "Tema comunitário instalado: " + String(data.imported.name ?? data.imported.id ?? "")
                }
            }
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.components
import qs.controlcenter
import qs.services
import "../services/CommandResult.js" as CommandResult
import "GalleryNav.js" as GalleryNav

Item {
    id: root

    signal folderPickerRequested()
    signal folderPickerFinished()
    signal wallpaperSelectionRequested()
    signal onlineKeywordFocusReleased()

    required property var themeColors
    property var selectedItem: null
    property bool active: false
    property string filterText: ""
    property string kbZone: "gallery"
    property int catIndex: -1
    readonly property var themeFamilies: ThemeState.catalogFamilies
    property var wallpaperColors: []
    property string colorWallpaper: ""
    property string selectedSourceColor: "auto"
    property string previewVariant: "chameleon"
    property var previewTheme: null
    property bool colorBusy: false
    property bool previewPending: false
    property bool colorMode: false
    property int colorIndex: 0
    property int colorActionIndex: 0
    property int appearanceVariantIndex: 0
    property string studioSection: "wallpaper"
    property string catalogCategoryFilter: "all"
    property string pendingRemoveThemeId: ""
    property bool glassExpanded: false
    property bool syncingKeywordText: false
    property string pendingColorListPath: ""
    property string pendingApplyColorPath: ""
    property string pendingApplyColorValue: ""
    readonly property bool isChameleonActive: ThemeState.currentTheme.startsWith("chameleon")
    readonly property var stagePalette: (root.isChameleonActive && root.previewTheme?.colors)
                                        ? root.previewTheme.colors
                                        : null
    readonly property color stageAccent: root.stagePalette?.accent ?? root.stagePalette?.primary ?? root.cAccent
    readonly property color stageForeground: root.stagePalette?.foreground ?? root.cForeground
    readonly property color stageSurface: root.themeColors.withAlpha(
        Qt.color(root.stagePalette?.backgroundOpaque ?? root.themeColors.backgroundOpaque),
        root.themeColors.backgroundAlpha
    )
    readonly property color stageGreen: root.stagePalette?.green ?? root.themeColors.green
    readonly property real preferredHeight: studioColumn.implicitHeight + 24

    function paletteForEntry(entry) {
        if (!entry)
            return ThemeState.currentPalette
        if (entry.catalogKind === "family") {
            const activeInFamily = entry.variants.indexOf(ThemeState.currentTheme) >= 0
                                   ? ThemeState.currentTheme
                                   : entry.defaultId
            return ThemeState.paletteForId(activeInFamily) ?? ThemeState.currentPalette
        }
        if (entry.id === "chameleon") {
            if (root.previewTheme?.colors)
                return root.previewTheme.colors
            const activeChameleon = ThemeState.currentTheme.startsWith("chameleon")
                                    ? ThemeState.currentTheme
                                    : "chameleon"
            return ThemeState.paletteForId(activeChameleon) ?? ThemeState.currentPalette
        }
        return ThemeState.paletteForId(entry.id) ?? ThemeState.currentPalette
    }

    function subtitleForEntry(entry) {
        if (!entry)
            return ""
        if (entry.id === "chameleon")
            return "Dinâmico · Wallpaper"
        if (entry.origin === "user") {
            const author = String(entry.author ?? "Comunidade")
            return entry.catalogKind === "family"
                   ? "Comunidade · " + entry.variants.length + " estilos"
                   : "Comunidade · " + author
        }
        if (entry.origin === "legacy")
            return "Legado preservado"
        if (entry.catalogKind === "family")
            return entry.variants.length + " estilos"
        return entry.category === "light" ? "Claro" : "Escuro"
    }

    function activeWallpaperPath() {
        const item = root.wallpaperItems.find(function(w) { return w.current })
        return item ? String(item.path ?? "") : ""
    }

    readonly property string miniDesktopWallpaperUrl: {
        const path = root.activeWallpaperPath()
        if (!path || /\.(webp|avif|jxl)$/i.test(path))
            return ""
        return "file://" + encodeURI(path)
    }

    function targetWallpaperPath() {
        const previewed = String(root.selectedWallpaper?.path ?? "")
        if (previewed.length > 0)
            return previewed
        return root.activeWallpaperPath()
    }

    function refreshWallpaperColors(explicitPath) {
        const path = String(explicitPath ?? root.targetWallpaperPath())
        root.previewVariant = ThemeState.currentTheme.startsWith("chameleon")
                ? ThemeState.currentTheme : "chameleon"
        if (!path) {
            root.wallpaperColors = []
            root.colorWallpaper = ""
            root.previewTheme = null
            root.colorBusy = false
            return
        }
        if (colorListProc.running) {
            root.pendingColorListPath = path
            return
        }
        root.pendingColorListPath = ""
        root.colorBusy = true
        colorListProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py", "wallpaper-colors", path]
        colorListProc.running = true
    }

    function requestColorPreview() {
        if (!root.colorWallpaper || !root.isChameleonActive)
            return
        if (colorPreviewProc.running) {
            root.previewPending = true
            return
        }
        root.colorBusy = true
        colorPreviewProc.requestPath = root.colorWallpaper
        colorPreviewProc.requestColor = root.selectedSourceColor
        colorPreviewProc.requestVariant = root.previewVariant
        colorPreviewProc.command = [
            "python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py",
            "preview-wallpaper-color", root.colorWallpaper,
            root.selectedSourceColor, root.previewVariant
        ]
        colorPreviewProc.running = true
    }

    function applyChameleonChoice(sourceColor, variantId) {
        const targetPath = root.targetWallpaperPath()
        const activePath = root.activeWallpaperPath()
        const resolvedColor = String(sourceColor ?? root.selectedSourceColor ?? "auto")
        const resolvedVariant = String(variantId ?? (ThemeState.currentTheme.startsWith("chameleon")
                                                     ? ThemeState.currentTheme
                                                     : "chameleon"))
        root.selectedSourceColor = resolvedColor
        root.previewVariant = resolvedVariant

        // Se o usuário está pré-visualizando outro wallpaper no carrossel, atualiza o preview
        // imediatamente e guarda o tom escolhido para quando o wallpaper for aplicado.
        if (targetPath.length > 0 && targetPath !== activePath) {
            root.pendingApplyColorPath = targetPath
            root.pendingApplyColorValue = resolvedColor
            if (resolvedVariant !== ThemeState.currentTheme)
                ThemeState.setTheme(resolvedVariant)
            root.requestColorPreview()
            return
        }

        if (!activePath) {
            ThemeState.setTheme(resolvedVariant)
            return
        }
        if (colorApplyProc.running)
            return
        root.colorBusy = true
        colorApplyProc.command = [
            "python3", "-B", Quickshell.shellDir + "/scripts/theme-manager.py",
            "set-wallpaper-color", activePath, resolvedColor, resolvedVariant
        ]
        colorApplyProc.running = true
        root.requestColorPreview()
    }

    function cancelColorPreview() {
        root.colorMode = false
        root.previewPending = false
        root.previewTheme = null
    }

    function navigateStudio(section) {
        const resolved = (section === "themes" || section === "bar") ? section : "wallpaper"
        root.studioSection = resolved
        if (resolved === "wallpaper") {
            root.wpSyncIndex()
            root.kbZone = "gallery"
        } else if (resolved === "bar") {
            root.kbZone = "barStyle"
        } else {
            root.kbZone = "catalog"
        }
    }

    function activateStudioPrimary() {
        if (root.kbZone === "studioTab") {
            root.switchStudioSection()
            return
        }
        if (root.kbZone === "barLayout") {
            barLayoutSection.cycleSelectedZone()
            return
        }
        if (root.kbZone === "wsSlots") {
            workspaceSection.selectAdjacentSlot(1, false)
            return
        }
        if (root.kbZone === "wsIcons") {
            workspaceSection.activateSelectedIcon()
            return
        }
        if (root.kbZone === "galleryTab") {
            const nextTab = root.galleryTab === "online" ? "local" : "online"
            root.setGalleryTab(nextTab)
            return
        }
        if (root.kbZone === "onlineFilter") {
            root.onlineFilterMove(1)
            return
        }
        if (root.kbZone === "gallery") {
            root.wpActivateSelected()
            return
        }
        if (root.kbZone === "barStyle") {
            const modes = BarPreferenceState.modes ?? []
            if (modes.length > 0)
                BarPreferenceState.setSurface(String(BarPreferenceState.surface || modes[0].id))
            return
        }
        if (root.kbZone === "variant") {
            const variants = root.appearanceVariants()
            if (variants.length > 0) {
                const chosen = variants[Math.min(Math.max(0, root.appearanceVariantIndex), variants.length - 1)]
                if (root.isChameleonActive)
                    root.applyChameleonChoice(root.selectedSourceColor, chosen.id)
                else
                    ThemeState.setTheme(chosen.id)
            }
            return
        }
        if (root.kbZone === "colors" && root.isChameleonActive) {
            const choice = root.colorIndex === 0
                           ? "auto"
                           : String(root.wallpaperColors[root.colorIndex - 1] ?? "auto")
            root.applyChameleonChoice(choice, root.previewVariant)
            return
        }
        if (!root.catActivateSelected()) {
            root.catIndex = 0
            root.catActivateSelected()
        }
    }

    function activatePaletteControl() {
        if (root.kbZone === "glass") {
            GlassState.setAlpha(0.68)
            return
        }
        root.activateStudioPrimary()
    }

    function barLayoutMove(delta, reorder) {
        barLayoutSection.stepSelectedModule(delta, reorder)
    }

    function wsSlotMove(delta, reorder) {
        workspaceSection.selectAdjacentSlot(delta, reorder)
    }

    function wsIconMove(dx, dy) {
        workspaceSection.moveIconCursor(dx, dy)
    }

    function barStyleMove(delta) {
        const modes = BarPreferenceState.modes ?? []
        if (modes.length === 0 || !BarPreferenceState.loaded)
            return
        let index = modes.findIndex(function(mode) { return mode.id === BarPreferenceState.surface })
        if (index < 0)
            index = 0
        index = (index + delta + modes.length) % modes.length
        BarPreferenceState.setSurface(modes[index].id)
        root.kbZone = "barStyle"
    }

    function glassMove(delta) {
        if (root.themeColors.labwcSession)
            return
        GlassState.setAlpha(Math.round((GlassState.alpha + delta * 0.05) * 100) / 100)
        root.kbZone = "glass"
    }

    function colorMove(delta) {
        const n = root.wallpaperColors.length + 1
        if (n < 1)
            return
        root.colorIndex = (root.colorIndex + delta + n) % n
        const chosenColor = root.colorIndex === 0 ? "auto" : String(root.wallpaperColors[root.colorIndex - 1] ?? "auto")
        root.applyChameleonChoice(chosenColor, root.previewVariant)
    }

    function variantMove(delta) {
        const choices = root.appearanceVariants()
        if (choices.length === 0)
            return
        const activeId = ThemeState.currentTheme
        let index = choices.findIndex(function(choice) { return choice.id === activeId })
        if (index < 0)
            index = root.appearanceVariantIndex
        index = (index + delta + choices.length) % choices.length
        root.appearanceVariantIndex = index
        root.kbZone = "variant"
        if (root.isChameleonActive)
            root.applyChameleonChoice(root.selectedSourceColor, choices[index].id)
        else
            ThemeState.setTheme(choices[index].id)
    }

    function appearanceVariants() {
        const current = ThemeState.currentTheme
        if (current.startsWith("chameleon"))
            return [
                { id: "chameleon", label: "Escuro" },
                { id: "chameleon-light", label: "Claro" },
                { id: "chameleon-oled", label: "OLED" }
            ]
        const family = root.appearanceFamily()
        if (!family)
            return []
        return family.variants.map(function(id, index) { return { id: id, label: family.labels[index] } })
    }

    function appearanceFamily() {
        if (ThemeState.currentTheme.startsWith("chameleon"))
            return null
        return root.themeFamilies.find(function(f) {
            return f.variants.length > 1 && f.variants.indexOf(ThemeState.currentTheme) >= 0
        }) ?? null
    }

    function colorActionMove(delta) {
        root.colorMove(delta)
    }

    Process {
        id: colorListProc
        stdout: StdioCollector {
            onStreamFinished: {
                const response = CommandResult.decode(this.text)
                root.colorBusy = false
                if (response.ok) {
                    const data = response.data
                    root.colorWallpaper = String(data.wallpaper ?? "")
                    root.wallpaperColors = data.colors ?? []
                    if (root.pendingApplyColorPath === root.colorWallpaper && root.pendingApplyColorValue.length > 0) {
                        root.selectedSourceColor = root.pendingApplyColorValue
                    } else {
                        root.selectedSourceColor = data.selected ?? "auto"
                    }
                    root.colorIndex = root.selectedSourceColor === "auto"
                        ? 0
                        : Math.max(0, root.wallpaperColors.indexOf(root.selectedSourceColor) + 1)
                    if (root.isChameleonActive)
                        root.requestColorPreview()
                } else {
                    WallpaperState.actionError = response.error
                }
                if (root.pendingColorListPath.length > 0 && root.pendingColorListPath !== root.colorWallpaper) {
                    const nextPath = root.pendingColorListPath
                    root.pendingColorListPath = ""
                    Qt.callLater(function() { root.refreshWallpaperColors(nextPath) })
                }
            }
        }
    }

    Process {
        id: colorPreviewProc
        property string requestPath: ""
        property string requestColor: ""
        property string requestVariant: ""
        stdout: StdioCollector {
            onStreamFinished: {
                const response = CommandResult.decode(this.text)
                const stillCurrent = colorPreviewProc.requestPath === root.colorWallpaper
                        && colorPreviewProc.requestColor === root.selectedSourceColor
                        && colorPreviewProc.requestVariant === root.previewVariant
                if (stillCurrent) {
                    root.colorBusy = false
                    if (response.ok)
                        root.previewTheme = response.data.theme
                    else
                        WallpaperState.actionError = response.error
                }
                if (root.previewPending) {
                    root.previewPending = false
                    Qt.callLater(root.requestColorPreview)
                }
            }
        }
    }

    Process {
        id: colorApplyProc
        stdout: StdioCollector {
            onStreamFinished: {
                const response = CommandResult.decode(this.text)
                root.colorBusy = false
                if (response.ok)
                    ThemeState.applyCommandResult(this.text, true)
                else
                    WallpaperState.actionError = response.error
            }
        }
    }

    function catEntries() {
        const q = (root.studioSection === "themes" || root.galleryTab !== "online")
                  ? String(root.filterText ?? "").replace(/^:\w*\s*/, "").trim().toLowerCase()
                  : ""
        const themes = (ThemeState.themesList ?? []).filter(function(t) {
            if (t.id === "chameleon-light" || t.id === "chameleon-oled")
                return false
            return true
        })
        const familyIds = []
        root.themeFamilies.forEach(function(f) { familyIds.push.apply(familyIds, f.variants) })
        const matchesOriginAndCategory = function(isLightEntry, entryOrigin) {
            if (root.catalogCategoryFilter === "user")
                return entryOrigin === "user"
            if (root.catalogCategoryFilter === "light")
                return isLightEntry
            if (root.catalogCategoryFilter === "dark")
                return !isLightEntry
            return true
        }
        const singles = themes.filter(function(t) {
            const isLight = String(t.category ?? "dark") === "light"
            return familyIds.indexOf(t.id) < 0
                && matchesOriginAndCategory(isLight, String(t.origin ?? "official"))
                && (q.length === 0 || String(t.name ?? "").toLowerCase().includes(q))
        })
        const families = root.themeFamilies.filter(function(f) {
            const hasLight = f.variants.some(function(id) {
                return String(ThemeState.paletteForId(id)?.category ?? "dark") === "light"
            })
            const hasDark = f.variants.some(function(id) {
                return String(ThemeState.paletteForId(id)?.category ?? "dark") !== "light"
            })
            if (root.catalogCategoryFilter === "user" && String(f.origin ?? "official") !== "user")
                return false
            if (root.catalogCategoryFilter === "light" && !hasLight)
                return false
            if (root.catalogCategoryFilter === "dark" && !hasDark)
                return false
            if (q.length === 0 || f.name.toLowerCase().includes(q))
                return true
            return f.variants.some(function(id) {
                const theme = themes.find(function(t) { return t.id === id })
                return theme && theme.name.toLowerCase().includes(q)
            })
        }).map(function(f) {
            return {
                id: "family:" + f.id,
                familyId: f.id,
                name: f.name,
                accent: f.accent,
                origin: f.origin ?? "official",
                catalogKind: "family",
                variants: f.variants,
                labels: f.labels,
                defaultId: f.defaultId
            }
        })
        const combined = singles.concat(families)
        const priority = { "family:lume-original": 0, "chameleon": 1 }
        return combined.sort(function(a, b) {
            const pa = priority[a.id] !== undefined ? priority[a.id] : 10
            const pb = priority[b.id] !== undefined ? priority[b.id] : 10
            if (pa !== pb)
                return pa - pb
            return 0
        })
    }

    function entryContainsTheme(entry, themeId) {
        if (!entry)
            return false
        if (entry.catalogKind === "family")
            return entry.variants.indexOf(themeId) >= 0
        if (entry.id === "chameleon")
            return String(themeId ?? "").startsWith("chameleon")
        return entry.id === themeId
    }

    function activateCatalogEntry(entry) {
        if (!entry)
            return false
        if (entry.catalogKind === "family") {
            if (!root.entryContainsTheme(entry, ThemeState.currentTheme))
                ThemeState.setTheme(entry.defaultId)
            return true
        }
        if (entry.id === "chameleon") {
            const targetVariant = ThemeState.currentTheme.startsWith("chameleon")
                                  ? ThemeState.currentTheme
                                  : "chameleon"
            ThemeState.setTheme(targetVariant)
            Qt.callLater(root.refreshWallpaperColors)
            return true
        }
        ThemeState.setTheme(entry.id)
        return true
    }

    function switchStudioSection(targetSection, delta) {
        const sections = ["wallpaper", "themes", "integrations", "bar"]
        let next
        if (targetSection && sections.indexOf(targetSection) >= 0) {
            next = targetSection
        } else {
            const cur = sections.indexOf(root.studioSection)
            const step = Number(delta) < 0 ? -1 : 1
            next = sections[((cur < 0 ? 0 : cur) + step + sections.length) % sections.length]
        }
        root.studioSection = next
        if (onlineKeywordInput.activeFocus)
            root.onlineKeywordFocusReleased()
        if (workspaceSection.iconInputFocused)
            root.onlineKeywordFocusReleased()
        if (next === "wallpaper") {
            root.wpSyncIndex()
            root.kbZone = root.kbZone === "studioTab" ? "studioTab" : "gallery"
        } else if (next === "bar") {
            root.kbZone = root.kbZone === "studioTab" ? "studioTab" : "barStyle"
        } else {
            if (root.kbZone !== "studioTab")
                root.kbZone = root.appearanceVariants().length > 0 ? "variant" : "catalog"
            if (root.catIndex < 0) {
                const items = root.catEntries()
                const cur = items.findIndex(function(t) { return root.entryContainsTheme(t, ThemeState.currentTheme) })
                root.catIndex = cur >= 0 ? cur : 0
            }
        }
        studioFlick.contentY = 0
    }

    function enterStudioTab() {
        if (root.studioSection === "wallpaper") {
            root.kbZone = "gallery"
            return
        }
        if (root.studioSection === "bar") {
            root.kbZone = "barStyle"
            return
        }
        root.kbZone = root.appearanceVariants().length > 0 ? "variant" : "catalog"
    }

    function toggleKbZone(backwards) {
        const hasVariants = root.appearanceVariants().length > 0
        const hasColors = root.isChameleonActive && root.wallpaperColors.length > 0
        let zones
        if (root.studioSection === "wallpaper") {
            zones = ["studioTab", "galleryTab"]
            if (root.galleryTab === "online") {
                zones.push("onlineFilter")
                if (WallpaperState.onlineSource === "wallhaven")
                    zones.push("onlineSearch")
            }
            zones.push("gallery")
            if (hasColors)
                zones.push("colors")
        } else if (root.studioSection === "bar") {
            zones = ["studioTab", "barStyle", "barLayout", "wsSlots", "wsIcons"]
        } else {
            zones = ["studioTab"]
            if (hasVariants)
                zones.push("variant")
            if (hasColors)
                zones.push("colors")
            if (!root.themeColors.labwcSession)
                zones.push("glass")
            zones.push("catalog")
        }
        let zoneIndex = zones.indexOf(root.kbZone)
        if (zoneIndex < 0)
            zoneIndex = 0
        root.kbZone = zones[(zoneIndex + (backwards ? zones.length - 1 : 1)) % zones.length]
        if (root.kbZone === "catalog" && root.catIndex < 0) {
            const items = root.catEntries()
            const cur = items.findIndex(function(t) { return root.entryContainsTheme(t, ThemeState.currentTheme) })
            root.catIndex = cur >= 0 ? cur : 0
        }
        if (root.kbZone === "onlineSearch") {
            Qt.callLater(function() {
                onlineKeywordInput.forceActiveFocus()
                onlineKeywordInput.selectAll()
            })
        } else if (onlineKeywordInput.activeFocus) {
            root.onlineKeywordFocusReleased()
        }
        if (root.kbZone === "studioTab" || root.kbZone === "galleryTab" || root.kbZone === "onlineFilter"
                || root.kbZone === "onlineSearch" || root.kbZone === "gallery" || root.kbZone === "barStyle")
            studioFlick.contentY = 0
        else if (root.kbZone === "catalog")
            studioFlick.contentY = Math.max(0, studioFlick.contentHeight - studioFlick.height)
    }

    function catMove(dx, dy) {
        const items = root.catEntries()
        if (items.length === 0)
            return
        let idx = root.catIndex
        if (idx < 0 || idx >= items.length) {
            const cur = items.findIndex(function(t) { return root.entryContainsTheme(t, ThemeState.currentTheme) })
            idx = cur >= 0 ? cur : 0
        } else {
            idx = GalleryNav.gridMove(idx, items.length, 3, dx, dy)
        }
        root.catIndex = idx
        root.kbZone = "catalog"
        root.studioSection = "themes"
        root.catEnsureVisible()
    }

    function catEnsureVisible() {
        if (root.catIndex < 0)
            return
        const rowH = 62 + root.themeColors.spacingTokens.sm
        const y = Math.floor(root.catIndex / 3) * rowH
        if (y < themesFlick.contentY)
            themesFlick.contentY = y
        else if (y + rowH > themesFlick.contentY + themesFlick.height)
            themesFlick.contentY = Math.min(y + rowH - themesFlick.height, themesFlick.contentHeight - themesFlick.height)
    }

    function catActivateSelected() {
        const items = root.catEntries()
        const item = items[root.catIndex]
        return root.activateCatalogEntry(item)
    }

    Timer {
        id: onlineSearchDebounce
        interval: 420
        repeat: false
        onTriggered: {
            if (root.studioSection === "wallpaper"
                    && root.galleryTab === "online"
                    && WallpaperState.onlineSource === "wallhaven") {
                const q = String(root.filterText ?? "").replace(/^:\w*\s*/, "").trim()
                root.selectOnlineFilter("wallhaven", q, 1)
            }
        }
    }

    onFilterTextChanged: {
        root.catIndex = -1
        const rawFilter = String(root.filterText ?? "").trim()
        if (/^:(?:barra|bar|workspaces|ws)\b/i.test(rawFilter)) {
            if (root.studioSection !== "bar")
                root.switchStudioSection("bar")
            return
        }
        // Opening the mode writes its prefix into the search field. That empty
        // filter must not steal the initial gallery focus; real filter text
        // searches Wallhaven when in Online mode, or filters themes otherwise.
        const query = rawFilter.replace(/^:\w*\s*/, "").trim()
        if (root.studioSection === "wallpaper" && root.galleryTab === "online" && WallpaperState.onlineSource === "wallhaven") {
            root.syncingKeywordText = true
            onlineKeywordInput.text = query
            root.syncingKeywordText = false
            onlineSearchDebounce.restart()
            return
        }
        if (query.length > 0) {
            root.kbZone = "catalog"
            root.studioSection = "themes"
        }
    }

    property int wpIndex: -1
    property string galleryTab: "local"
    property int onlineIndex: 0
    readonly property var onlinePresets: [
        { id: "", label: "Em alta" },
        { id: "minimal", label: "Minimal" },
        { id: "landscape", label: "Paisagem" },
        { id: "dark", label: "Escuro" },
        { id: "space", label: "Espaço" }
    ]
    property var previewQueue: []
    property var activePreviewRequest: null

    readonly property var wallpaperItems: WallpaperState.wpItems ?? []
    readonly property var selectedWallpaper: (root.wpIndex >= 0 && root.wpIndex < root.wallpaperItems.length)
                                             ? root.wallpaperItems[root.wpIndex]
                                             : null

    onWpIndexChanged: {
        if (root.active && root.wpIndex >= 0)
            wpColorDebounce.restart()
    }

    Timer {
        id: wpColorDebounce
        interval: 110
        repeat: false
        onTriggered: {
            const path = root.targetWallpaperPath()
            if (path.length > 0 && path !== root.colorWallpaper)
                root.refreshWallpaperColors(path)
        }
    }

    function wpSyncIndex() {
        root.wpIndex = GalleryNav.syncIndex(root.wallpaperItems, function(item) { return item.current })
        root.localStripEnsureVisible()
    }

    function localStripEnsureVisible() {
        if (root.wpIndex < 0)
            return
        const tileW = 110 + root.themeColors.spacingTokens.xs
        const x = root.wpIndex * tileW
        if (x < localStripFlick.contentX)
            localStripFlick.contentX = x
        else if (x + tileW > localStripFlick.contentX + localStripFlick.width)
            localStripFlick.contentX = Math.min(x + tileW - localStripFlick.width, Math.max(0, localStripFlick.contentWidth - localStripFlick.width))
    }

    function setGalleryTab(tab) {
        root.galleryTab = tab === "online" ? "online" : "local"
        root.studioSection = "wallpaper"
        root.kbZone = "gallery"
        if (onlineKeywordInput.activeFocus)
            root.onlineKeywordFocusReleased()
        if (root.galleryTab === "online") {
            const items = WallpaperState.onlineItems ?? []
            if (items.length === 0 && !WallpaperState.onlineLoading)
                WallpaperState.fetchOnline(WallpaperState.onlineSource, WallpaperState.onlineQuery, 1)
            else if (items.length > 0 && (root.onlineIndex < 0 || root.onlineIndex >= items.length))
                root.onlineIndex = 0
        }
    }

    function toggleGalleryTab() {
        root.setGalleryTab(root.galleryTab === "online" ? "local" : "online")
        root.kbZone = "galleryTab"
    }

    function onlineFilterMove(delta) {
        if (root.galleryTab !== "online")
            return
        const options = [{ source: "bing", query: "" }].concat(
            root.onlinePresets.map(function(p) { return { source: "wallhaven", query: p.id } })
        )
        let idx = options.findIndex(function(opt) {
            return opt.source === WallpaperState.onlineSource
                && (opt.source === "bing" || opt.query === WallpaperState.onlineQuery)
        })
        if (idx < 0)
            idx = 1
        idx = (idx + delta + options.length) % options.length
        root.kbZone = "onlineFilter"
        root.selectOnlineFilter(options[idx].source, options[idx].query, 1)
    }

    function onlinePageMove(delta) {
        if (root.studioSection !== "wallpaper" || root.galleryTab !== "online"
                || WallpaperState.onlineSource !== "wallhaven" || WallpaperState.onlineLoading)
            return
        const nextPage = Math.max(1, Math.min(50, WallpaperState.onlinePage + delta))
        if (nextPage !== WallpaperState.onlinePage)
            root.selectOnlineFilter("wallhaven", WallpaperState.onlineQuery, nextPage)
    }

    function saveOnlineSelected() {
        if (root.studioSection !== "wallpaper" || root.galleryTab !== "online")
            return false
        const online = WallpaperState.onlineItems ?? []
        const item = online[root.onlineIndex]
        if (!item || WallpaperState.isWorking || item.downloaded)
            return false
        WallpaperState.saveOnline(item.fullUrl, item.filename)
        return true
    }

    function selectOnlineFilter(source, query, page) {
        root.onlineIndex = 0
        onlineFlick.contentY = 0
        WallpaperState.fetchOnline(source, query, page)
    }

    function submitOnlineKeyword(query) {
        const cleaned = String(query ?? "").trim()
        if (cleaned === WallpaperState.onlineQuery && (WallpaperState.onlineItems ?? []).length > 0)
            return
        root.selectOnlineFilter("wallhaven", cleaned, 1)
    }

    function onlineEnsureVisible() {
        const items = WallpaperState.onlineItems ?? []
        if (root.onlineIndex < 0 || root.onlineIndex >= items.length)
            return
        const rowH = 112 + root.themeColors.spacingTokens.sm
        const y = Math.floor(root.onlineIndex / 3) * rowH
        if (y < onlineFlick.contentY)
            onlineFlick.contentY = y
        else if (y + rowH > onlineFlick.contentY + onlineFlick.height)
            onlineFlick.contentY = Math.min(y + rowH - onlineFlick.height, Math.max(0, onlineFlick.contentHeight - onlineFlick.height))
    }

    function wpMove(d) {
        root.wpMoveGrid(d, 0)
    }

    function wpMoveGrid(dx, dy) {
        if (root.galleryTab === "online") {
            const online = WallpaperState.onlineItems ?? []
            if (online.length === 0)
                return
            root.studioSection = "wallpaper"
            if (dx !== 0 && dy === 0 && (root.onlineIndex < 0 || root.onlineIndex >= online.length))
                root.onlineIndex = 0
            else if (dy !== 0)
                root.onlineIndex = GalleryNav.gridMove(Math.max(0, root.onlineIndex), online.length, 3, dx, dy)
            else
                root.onlineIndex = GalleryNav.linearMove(root.onlineIndex, online.length, dx)
            root.kbZone = "gallery"
            root.onlineEnsureVisible()
            return
        }
        const items = root.wallpaperItems
        if (items.length === 0)
            return
        const delta = dx !== 0 ? dx : dy
        root.studioSection = "wallpaper"
        root.wpIndex = GalleryNav.linearMove(root.wpIndex, items.length, delta)
        root.kbZone = "gallery"
        root.localStripEnsureVisible()
    }

    function wpCarouselOffset(index) {
        const count = root.wallpaperItems.length
        if (count === 0)
            return 1000
        let offset = index - root.wpIndex
        if (offset > count / 2)
            offset -= count
        else if (offset < -count / 2)
            offset += count
        return offset
    }

    function wpActivateSelected() {
        if (root.galleryTab === "online") {
            const online = WallpaperState.onlineItems ?? []
            const item = online[root.onlineIndex]
            if (!item || WallpaperState.isWorking)
                return false
            WallpaperState.applyOnline(item.fullUrl, item.filename)
            return true
        }
        const items = root.wallpaperItems
        const item = items[root.wpIndex]
        if (!item)
            return false
        if (!item.current)
            root.applyWallpaper(item.path)
        return true
    }

    function helperResponse(text, context, fallbackError) {
        const response = CommandResult.decode(text)
        if (!response.ok) {
            WallpaperState.actionError = response.error ?? fallbackError ?? ""
            console.warn(context + " failed:", WallpaperState.actionError)
        }
        return response
    }

    function requestWallpaperPreview(delegate) {
        const path = String(delegate.wallpaper?.path ?? "")
        if (!delegate.visible || !delegate.needsPreview || !path || delegate.previewSource)
            return
        if (root.activePreviewRequest?.delegate === delegate
                || root.previewQueue.some(request => request.delegate === delegate && request.path === path))
            return
        root.previewQueue = root.previewQueue.concat([{delegate: delegate, path: path}])
        root.runNextWallpaperPreview()
    }

    function runNextWallpaperPreview() {
        if (wallpaperPreviewProc.running)
            return
        while (root.previewQueue.length > 0) {
            const request = root.previewQueue[0]
            root.previewQueue = root.previewQueue.slice(1)
            if (!request.delegate.visible || !request.delegate.needsPreview
                    || String(request.delegate.wallpaper?.path ?? "") !== request.path
                    || request.delegate.previewSource)
                continue
            root.activePreviewRequest = request
            WallpaperState.actionError = ""
            wallpaperPreviewProc.command = [
                "python3", "-B", Quickshell.shellDir + "/scripts/wallpaper-action.py",
                "preview", request.path
            ]
            wallpaperPreviewProc.running = true
            return
        }
    }

    Process {
        id: wallpaperPreviewProc
        stdout: StdioCollector {
            onStreamFinished: {
                const request = root.activePreviewRequest
                const response = root.helperResponse(this.text, "Wallpaper preview helper")
                if (response.ok && response.data.preview && request?.delegate
                        && String(request.delegate.wallpaper?.path ?? "") === request.path) {
                    request.delegate.previewSource = "file://" + encodeURI(String(response.data.preview))
                }
                root.activePreviewRequest = null
                Qt.callLater(root.runNextWallpaperPreview)
            }
        }
    }

    Process {
        id: wpFolderProc
        stdout: StdioCollector {
            onStreamFinished: {
                root.folderPickerFinished()
                root.refreshGallery()
            }
        }
    }

    Timer {
        id: folderPickerDelay
        interval: 150
        repeat: false
        onTriggered: {
            wpFolderProc.command = ["python3", "-B", Quickshell.shellDir + "/scripts/wallpaper-action.py", "folder"]
            wpFolderProc.running = true
        }
    }

    function refreshGallery() {
        WallpaperState.refreshGallery()
    }

    function applyWallpaper(path) {
        WallpaperState.applyWallpaper(path)
    }

    Connections {
        target: WallpaperState
        function onGalleryChanged() {
            root.wpSyncIndex()
            const activePath = root.activeWallpaperPath()
            if (root.isChameleonActive && root.pendingApplyColorPath === activePath && root.pendingApplyColorValue.length > 0) {
                const pendingColor = root.pendingApplyColorValue
                root.pendingApplyColorPath = ""
                root.pendingApplyColorValue = ""
                root.applyChameleonChoice(pendingColor, ThemeState.currentTheme)
            } else if (root.targetWallpaperPath() !== root.colorWallpaper) {
                root.refreshWallpaperColors()
            }
        }
        function onOnlineChanged() {
            const items = WallpaperState.onlineItems ?? []
            if (items.length === 0)
                root.onlineIndex = 0
            else
                root.onlineIndex = GalleryNav.clampIndex(root.onlineIndex, items.length)
        }
    }

    Connections {
        target: ThemeState
        function onCurrentThemeChanged() {
            if (ThemeState.currentTheme.startsWith("chameleon")) {
                root.previewVariant = ThemeState.currentTheme
                if (root.wallpaperColors.length === 0 || root.activeWallpaperPath() !== root.colorWallpaper)
                    root.refreshWallpaperColors()
            }
        }
    }

    onActiveChanged: {
        if (active) {
            // Enter Theme Studio on the wallpaper carousel, with the active
            // wallpaper selected. Spotlight keeps Qt keyboard focus in its
            // search field and routes navigation through this logical zone.
            root.studioSection = "wallpaper"
            root.kbZone = "gallery"
            root.wpSyncIndex()
            Qt.callLater(root.refreshGallery)
            Qt.callLater(root.refreshWallpaperColors)
        }
    }

    readonly property color cForeground: root.themeColors.foreground
    readonly property color cSecondary: root.themeColors.offWhite
    readonly property color cMuted: root.themeColors.textMuted
    readonly property color cAccent: root.themeColors.accent
    readonly property color cCardBg: root.themeColors.glassPanelSurface
    readonly property color cCardHover: root.themeColors.glassHoverSurface
    readonly property color cBorder: root.themeColors.borderSubtle

    visible: root.active

    Flickable {
        id: studioFlick
        activeFocusOnTab: false
        anchors.fill: parent
        anchors.margins: 4
        clip: true
        contentWidth: width
        contentHeight: studioColumn.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        WheelKinetic { scrollTarget: studioFlick }

        Column {
            id: studioColumn
            width: parent.width
            spacing: root.themeColors.spacingTokens.md

            // =================================================================
            // 0. CABEÇALHO UNIFICADO: [ Wallpapers | Temas & Barra ] + CONTEXTO
            // =================================================================
            RowLayout {
                id: studioHeaderRow
                width: parent.width
                height: 32
                spacing: root.themeColors.spacingTokens.sm

                // Segmented Control Principal: Wallpapers | Temas & Barra
                Rectangle {
                    width: studioTabRow.implicitWidth + 6
                    height: 30
                    radius: 15
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                    border.width: root.kbZone === "studioTab" ? 2 : 1
                    border.color: root.kbZone === "studioTab" ? root.cAccent : root.themeColors.glassBorderSubtle

                    Row {
                        id: studioTabRow
                        anchors.centerIn: parent
                        spacing: 2

                        Repeater {
                            model: [
                                { id: "wallpaper", label: "Wallpapers" },
                                { id: "themes", label: "Temas" },
                                { id: "integrations", label: "Integrações" },
                                { id: "bar", label: "Barra" }
                            ]
                            delegate: Rectangle {
                                id: studioTabBtn
                                required property var modelData
                                readonly property bool selected: root.studioSection === modelData.id
                                width: studioTabLabel.implicitWidth + 18
                                height: 24
                                radius: 12
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (studioTabHov.hovered ? root.cCardHover : "transparent")
                                border.width: selected ? 1 : 0
                                border.color: root.themeColors.glassBorderSubtle

                                Text {
                                    id: studioTabLabel
                                    anchors.centerIn: parent
                                    text: studioTabBtn.modelData.label
                                    color: studioTabBtn.selected ? root.cForeground : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: studioTabBtn.selected ? Font.DemiBold : Font.Medium
                                }

                                HoverHandler { id: studioTabHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.switchStudioSection(studioTabBtn.modelData.id)
                                }
                            }
                        }
                    }
                }

                Item { Layout.fillWidth: true }

                // Controles contextuais da aba Wallpapers
                Row {
                    visible: root.studioSection === "wallpaper"
                    spacing: 6

                    // Segmented Local | Online
                    Rectangle {
                        width: galleryTabRow.implicitWidth + 4
                        height: 28
                        radius: 14
                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                        border.width: root.kbZone === "galleryTab" ? 2 : 1
                        border.color: root.kbZone === "galleryTab" ? root.cAccent : root.themeColors.glassBorderSubtle

                        Row {
                            id: galleryTabRow
                            anchors.centerIn: parent
                            spacing: 2

                            Repeater {
                                model: [
                                    { id: "local", label: "Local" },
                                    { id: "online", label: "Online" }
                                ]
                                delegate: Rectangle {
                                    id: galleryTabBtn
                                    required property var modelData
                                    readonly property bool selected: root.galleryTab === modelData.id
                                    width: galleryTabLabel.implicitWidth + 14
                                    height: 22
                                    radius: 11
                                    color: selected
                                           ? root.themeColors.surfaceElevated
                                           : (galleryTabHov.hovered ? root.cCardHover : "transparent")

                                    Text {
                                        id: galleryTabLabel
                                        anchors.centerIn: parent
                                        text: galleryTabBtn.modelData.label
                                        color: galleryTabBtn.selected ? root.cForeground : root.cMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: galleryTabBtn.selected ? Font.DemiBold : Font.Medium
                                    }
                                    HoverHandler { id: galleryTabHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: root.setGalleryTab(galleryTabBtn.modelData.id)
                                    }
                                }
                            }
                        }
                    }

                    // Paginação ‹ Pág › (Wallhaven)
                    Rectangle {
                        visible: root.galleryTab === "online" && WallpaperState.onlineSource === "wallhaven"
                        width: pagePillRow.implicitWidth + 6
                        height: 28
                        radius: 14
                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                        border.width: 1
                        border.color: root.themeColors.glassBorderSubtle

                        Row {
                            id: pagePillRow
                            anchors.centerIn: parent
                            spacing: 2

                            Rectangle {
                                id: prevPageBtn
                                readonly property bool canGoBack: WallpaperState.onlinePage > 1 && !WallpaperState.onlineLoading
                                width: 20
                                height: 22
                                radius: 11
                                color: canGoBack && prevPageHov.hovered ? root.cCardHover : "transparent"

                                Text {
                                    anchors.centerIn: parent
                                    text: "‹"
                                    color: prevPageBtn.canGoBack ? root.cForeground : root.cMuted
                                    opacity: prevPageBtn.canGoBack ? 1.0 : 0.40
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                    font.weight: Font.Bold
                                }
                                HoverHandler { id: prevPageHov; cursorShape: prevPageBtn.canGoBack ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                TapHandler {
                                    enabled: prevPageBtn.canGoBack
                                    onTapped: root.selectOnlineFilter("wallhaven", WallpaperState.onlineQuery, WallpaperState.onlinePage - 1)
                                }
                            }

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: String(WallpaperState.onlinePage)
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                font.weight: Font.DemiBold
                                horizontalAlignment: Text.AlignHCenter
                                width: 16
                            }

                            Rectangle {
                                id: nextPageBtn
                                readonly property bool canGoNext: !WallpaperState.onlineLoading && WallpaperState.onlinePage < 50
                                width: 20
                                height: 22
                                radius: 11
                                color: canGoNext && nextPageHov.hovered ? root.cCardHover : "transparent"

                                Text {
                                    anchors.centerIn: parent
                                    text: "›"
                                    color: nextPageBtn.canGoNext ? root.cAccent : root.cMuted
                                    opacity: nextPageBtn.canGoNext ? 1.0 : 0.40
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                    font.weight: Font.Bold
                                }
                                HoverHandler { id: nextPageHov; cursorShape: nextPageBtn.canGoNext ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                TapHandler {
                                    enabled: nextPageBtn.canGoNext
                                    onTapped: root.selectOnlineFilter("wallhaven", WallpaperState.onlineQuery, WallpaperState.onlinePage + 1)
                                }
                            }
                        }
                    }

                    // Recarregar (Bing)
                    Rectangle {
                        visible: root.galleryTab === "online" && WallpaperState.onlineSource === "bing"
                        width: 28
                        height: 28
                        radius: 14
                        color: refreshBingHov.hovered ? root.cCardHover : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                        border.width: 1
                        border.color: refreshBingHov.hovered ? root.cAccent : root.themeColors.glassBorderSubtle

                        Text {
                            anchors.centerIn: parent
                            text: "󰑐"
                            color: root.cAccent
                            font.family: root.themeColors.nerdFontFamily
                            font.pixelSize: root.themeColors.spotlightBodyFontSize
                        }
                        HoverHandler { id: refreshBingHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            enabled: !WallpaperState.onlineLoading
                            onTapped: root.selectOnlineFilter("bing", "", 1)
                        }
                    }

                    // Pasta e Aleatório (Local)
                    Rectangle {
                        visible: root.galleryTab === "local"
                        width: folderBtnRow.implicitWidth + 14
                        height: 28
                        radius: 14
                        color: folderHov.hovered ? root.cCardHover : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                        border.width: 1
                        border.color: folderHov.hovered ? root.cAccent : root.themeColors.glassBorderSubtle

                        Row {
                            id: folderBtnRow
                            anchors.centerIn: parent
                            spacing: 5
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: "󰉋"
                                color: root.cAccent
                                font.family: root.themeColors.nerdFontFamily
                                font.pixelSize: root.themeColors.spotlightBodyFontSize
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: "Pasta"
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                font.weight: Font.Medium
                            }
                        }
                        HoverHandler { id: folderHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: {
                                if (!wpFolderProc.running && !folderPickerDelay.running) {
                                    root.folderPickerRequested()
                                    folderPickerDelay.start()
                                }
                            }
                        }
                    }

                    Rectangle {
                        visible: root.galleryTab === "local"
                        width: 28
                        height: 28
                        radius: 14
                        color: randHov.hovered ? root.cCardHover : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                        border.width: 1
                        border.color: randHov.hovered ? root.cAccent : root.themeColors.glassBorderSubtle

                        Text {
                            anchors.centerIn: parent
                            text: "󰑐"
                            color: root.cAccent
                            font.family: root.themeColors.nerdFontFamily
                            font.pixelSize: root.themeColors.spotlightBodyFontSize
                        }
                        HoverHandler { id: randHov; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: WallpaperState.randomWallpaper()
                        }
                    }
                }

                // Filtro de categoria na aba Temas & Barra (Todos | Escuros | Claros)
                Rectangle {
                    visible: root.studioSection === "themes"
                    width: catFilterRow.implicitWidth + 4
                    height: 28
                    radius: 14
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

                    Row {
                        id: catFilterRow
                        anchors.centerIn: parent
                        spacing: 2

                        Repeater {
                            model: [
                                { id: "all", label: "Todos" },
                                { id: "dark", label: "Escuros" },
                                { id: "light", label: "Claros" },
                                { id: "user", label: "Comunidade" }
                            ]
                            delegate: Rectangle {
                                id: catFilterBtn
                                required property var modelData
                                readonly property bool selected: root.catalogCategoryFilter === modelData.id
                                width: catFilterLabel.implicitWidth + 14
                                height: 22
                                radius: 11
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (catFilterHov.hovered ? root.cCardHover : "transparent")

                                Text {
                                    id: catFilterLabel
                                    anchors.centerIn: parent
                                    text: catFilterBtn.modelData.label
                                    color: catFilterBtn.selected ? root.cForeground : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: catFilterBtn.selected ? Font.DemiBold : Font.Medium
                                }
                                HoverHandler { id: catFilterHov; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        root.catalogCategoryFilter = catFilterBtn.modelData.id
                                        root.catIndex = -1
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // =================================================================
            // 1. ABA WALLPAPERS (ESPAÇO AMPLO PARA LOCAL + ONLINE)
            // =================================================================
            Column {
                id: wallpaperSectionColumn
                visible: root.studioSection === "wallpaper"
                width: parent.width
                spacing: root.themeColors.spacingTokens.md

                Rectangle {
                    id: heroStage
                    width: parent.width
                    height: root.galleryTab === "online" ? 416 : 262
                    radius: root.themeColors.radiusLg
                    color: root.galleryTab === "online"
                           ? root.themeColors.adaptiveCardSurface
                           : (root.kbZone === "gallery" ? root.themeColors.adaptiveCardSurface : "transparent")
                    border.width: root.kbZone === "gallery" ? 2 : (root.galleryTab === "online" ? 1 : 0)
                    border.color: root.kbZone === "gallery" ? root.cAccent : root.themeColors.adaptiveCardBorder
                    clip: true

                    Behavior on height {
                        enabled: root.themeColors.qmlAnimationsEnabled
                        NumberAnimation { duration: root.themeColors.motionFast; easing.type: root.themeColors.motionEasing }
                    }

                    Item {
                        id: coverFlow
                        visible: root.galleryTab === "local"
                        anchors.fill: parent
                        anchors.margins: 8

                        Repeater {
                            model: root.wallpaperItems

                            delegate: Rectangle {
                                id: wallpaperDelegate
                                required property var modelData
                                required property int index

                                readonly property int flowOffset: root.wpCarouselOffset(index)
                                readonly property int wallpaperIndex: index
                                readonly property var wallpaper: modelData
                                readonly property bool needsPreview: /\.(webp|avif|jxl)$/i.test(String(wallpaper?.path ?? ""))
                                readonly property real distance: Math.abs(flowOffset)
                                readonly property real cardScale: distance === 0 ? 1.0 : (distance === 1 ? 0.78 : 0.60)
                                readonly property real cardRotation: flowOffset === 0 ? 0 : -flowOffset * 14
                                property string previewSource: ""

                                width: 416
                                height: 234
                                x: coverFlow.width / 2 - width / 2 + flowOffset * 265
                                y: (coverFlow.height - height) / 2 + distance * 4
                                scale: cardScale
                                rotation: cardRotation
                                z: 20 - distance
                                opacity: distance === 0 ? 1.0 : (distance === 1 ? 0.68 : 0.30)
                                visible: Math.abs(flowOffset) <= 2 && wallpaper !== null
                                transformOrigin: Item.Center
                                radius: root.themeColors.radiusMd
                                clip: true
                                color: root.themeColors.surface
                                border.width: wallpaperDelegate.wallpaper?.current ? 2 : (flowOffset === 0 ? 2 : 1)
                                border.color: wallpaperDelegate.wallpaper?.current
                                              ? root.themeColors.green
                                              : (flowOffset === 0 ? root.cAccent : root.cBorder)

                            Behavior on x { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on y { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on scale { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on rotation { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionLayout; easing.type: root.themeColors.motionEasing } }
                            Behavior on opacity { enabled: root.themeColors.qmlAnimationsEnabled; NumberAnimation { duration: root.themeColors.motionStandard; easing.type: root.themeColors.motionEasing } }

                            onVisibleChanged: root.requestWallpaperPreview(wallpaperDelegate)
                            onWallpaperChanged: {
                                previewSource = ""
                                Qt.callLater(function() {
                                    root.requestWallpaperPreview(wallpaperDelegate)
                                })
                            }
                            Component.onCompleted: Qt.callLater(function() {
                                root.requestWallpaperPreview(wallpaperDelegate)
                            })

                            Image {
                                anchors.fill: parent
                                fillMode: Image.PreserveAspectCrop
                                asynchronous: true
                                sourceSize.width: 608
                                sourceSize.height: 312
                                source: {
                                    if (!wallpaperDelegate.visible || !wallpaperDelegate.wallpaper?.path)
                                        return ""
                                    if (wallpaperDelegate.needsPreview)
                                        return wallpaperDelegate.previewSource
                                    return "file://" + encodeURI(String(wallpaperDelegate.wallpaper.path))
                                }
                            }

                            // Mini-barra ao vivo do shell sobreposta ao card central
                            Item {
                                id: heroBarOverlay
                                readonly property var barSpec: BarPreferenceState.styleSpec
                                visible: wallpaperDelegate.flowOffset === 0
                                anchors.top: parent.top
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.margins: barSpec.docked ? 0 : 8
                                height: barSpec.docked ? 16 : 18

                                // Fundo contínuo para Contínua, Omarchy ou Sharp
                                Rectangle {
                                    anchors.fill: parent
                                    visible: heroBarOverlay.barSpec.hasBarBackdrop
                                    radius: heroBarOverlay.barSpec.docked ? 0
                                          : (heroBarOverlay.barSpec.cornerRadius >= 10 ? 9 : 3)
                                    color: heroBarOverlay.barSpec.docked
                                           ? root.themeColors.backgroundOpaque
                                           : root.stageSurface
                                    border.width: heroBarOverlay.barSpec.bottomHairlineOnly ? 0 : 1
                                    border.color: root.themeColors.barIslandBorder

                                    Rectangle {
                                        visible: heroBarOverlay.barSpec.bottomHairlineOnly
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.bottom: parent.bottom
                                        height: 1
                                        color: root.themeColors.borderSubtle
                                    }
                                }

                                // Grupo esquerdo simulado
                                Rectangle {
                                    anchors.left: parent.left
                                    anchors.leftMargin: heroBarOverlay.barSpec.docked ? 6 : 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 48
                                    height: heroBarOverlay.height
                                    radius: 9
                                    color: heroBarOverlay.barSpec.usesIslands ? root.stageSurface : "transparent"
                                    border.width: heroBarOverlay.barSpec.usesIslands ? 1 : 0
                                    border.color: root.themeColors.barIslandBorder
                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 4
                                        Rectangle { width: 6; height: 6; radius: heroBarOverlay.barSpec.itemRadius > 0 ? 3 : 0; color: root.stageForeground; opacity: 0.85 }
                                        Item {
                                            width: 12; height: 6
                                            Rectangle {
                                                anchors.fill: parent
                                                radius: heroBarOverlay.barSpec.itemRadius > 0 ? 3 : 0
                                                color: heroBarOverlay.barSpec.underlineActiveWorkspace ? "transparent" : root.stageAccent
                                            }
                                            Rectangle {
                                                visible: heroBarOverlay.barSpec.underlineActiveWorkspace
                                                anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                                                height: 2; color: root.stageAccent
                                            }
                                        }
                                        Rectangle { width: 6; height: 6; radius: heroBarOverlay.barSpec.itemRadius > 0 ? 3 : 0; color: root.cMuted; opacity: 0.6 }
                                    }
                                }

                                // Grupo central simulado
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 64
                                    height: heroBarOverlay.height
                                    radius: 9
                                    color: heroBarOverlay.barSpec.usesIslands ? root.stageSurface : "transparent"
                                    border.width: heroBarOverlay.barSpec.usesIslands ? 1 : 0
                                    border.color: root.themeColors.barIslandBorder
                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 5
                                        Rectangle { width: 14; height: 5; radius: 2.5; color: root.stageForeground; opacity: 0.8 }
                                        Rectangle { width: 22; height: 5; radius: 2.5; color: root.stageForeground; opacity: 0.95 }
                                    }
                                }

                                // Grupo direito simulado
                                Rectangle {
                                    anchors.right: parent.right
                                    anchors.rightMargin: heroBarOverlay.barSpec.docked ? 6 : 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 58
                                    height: heroBarOverlay.height
                                    radius: 9
                                    color: heroBarOverlay.barSpec.usesIslands ? root.stageSurface : "transparent"
                                    border.width: heroBarOverlay.barSpec.usesIslands ? 1 : 0
                                    border.color: root.themeColors.barIslandBorder
                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 4
                                        Rectangle { width: 6; height: 6; radius: 3; color: root.stageForeground; opacity: 0.85 }
                                        Rectangle { width: 14; height: 6; radius: 3; color: root.stageGreen }
                                        Rectangle { width: 6; height: 6; radius: 3; color: root.stageForeground; opacity: 0.85 }
                                    }
                                }
                            }

                            // Pílula inferior do card central (status / ação imediata)
                            Rectangle {
                                visible: wallpaperDelegate.flowOffset === 0
                                anchors.bottom: parent.bottom
                                anchors.bottomMargin: 8
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: Math.min(parent.width - 20, stageCaptionRow.implicitWidth + 18)
                                height: 22
                                radius: 11
                                color: root.themeColors.backgroundOpaque
                                opacity: 0.90
                                border.width: 1
                                border.color: wallpaperDelegate.wallpaper?.current
                                              ? root.themeColors.withAlpha(root.themeColors.green, 0.6)
                                              : root.themeColors.glassBorder

                                Row {
                                    id: stageCaptionRow
                                    anchors.centerIn: parent
                                    spacing: 6

                                    Text {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: wallpaperDelegate.wallpaper?.current ? "✓" : "󰸉"
                                        color: wallpaperDelegate.wallpaper?.current ? root.themeColors.green : root.cAccent
                                        font.family: root.themeColors.nerdFontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: Font.Bold
                                    }

                                    Text {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: wallpaperDelegate.wallpaper?.current
                                              ? String(wallpaperDelegate.wallpaper?.filename ?? "Wallpaper ativo")
                                              : "Aplicar " + String(wallpaperDelegate.wallpaper?.filename ?? "wallpaper")
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: Font.Medium
                                        elide: Text.ElideMiddle
                                    }
                                }
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (wallpaperDelegate.wallpaperIndex < 0)
                                        return
                                    root.kbZone = "gallery"
                                    root.studioSection = "wallpaper"
                                    if (root.wpIndex === wallpaperDelegate.wallpaperIndex) {
                                        root.wpActivateSelected()
                                    } else {
                                        root.wpIndex = wallpaperDelegate.wallpaperIndex
                                        root.wallpaperSelectionRequested()
                                    }
                                }
                                onDoubleClicked: {
                                    if (wallpaperDelegate.wallpaperIndex < 0)
                                        return
                                    root.wpIndex = wallpaperDelegate.wallpaperIndex
                                    root.wpActivateSelected()
                                }
                            }
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        z: 30
                        acceptedButtons: Qt.NoButton
                        onWheel: function(wheel) {
                            const delta = wheel.angleDelta.x !== 0 ? wheel.angleDelta.x : wheel.angleDelta.y
                            if (delta !== 0)
                                root.wpMove(delta < 0 ? 1 : -1)
                        }
                    }
                }

                // Catálogo online sem burocracia (Wallhaven + Bing)
                Column {
                    visible: root.galleryTab === "online"
                    anchors.fill: parent
                    anchors.margins: 10
                    anchors.topMargin: 8
                    spacing: 8

                    // Barra superior de provedor + filtros rápidos (toda a largura livre agora que os controles foram pro cabeçalho)
                    Row {
                        id: topOnlineBar
                        width: parent.width
                        height: 26
                        spacing: 6
                        clip: true

                        // Segmented Wallhaven | Bing
                        Rectangle {
                            id: onlineSrcSwitch
                            width: onlineSrcRow.implicitWidth + 4
                            height: 26
                            radius: 13
                            color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.52)
                            border.width: root.kbZone === "onlineFilter" ? 1 : 0
                            border.color: root.cAccent

                            Row {
                                id: onlineSrcRow
                                anchors.centerIn: parent
                                spacing: 2

                                Repeater {
                                    model: [
                                        { id: "wallhaven", label: "Wallhaven" },
                                        { id: "bing", label: "Bing" }
                                    ]
                                    delegate: Rectangle {
                                        id: onlineSrcBtn
                                        required property var modelData
                                        readonly property bool selected: WallpaperState.onlineSource === modelData.id
                                        width: onlineSrcLabel.implicitWidth + 14
                                        height: 22
                                        radius: 11
                                        color: selected
                                               ? root.themeColors.surfaceElevated
                                               : (onlineSrcHov.hovered ? root.cCardHover : "transparent")
                                        border.width: selected ? 1 : 0
                                        border.color: root.themeColors.glassBorderSubtle

                                        Text {
                                            id: onlineSrcLabel
                                            anchors.centerIn: parent
                                            text: onlineSrcBtn.modelData.label
                                            color: onlineSrcBtn.selected ? root.cForeground : root.cMuted
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                            font.weight: onlineSrcBtn.selected ? Font.DemiBold : Font.Medium
                                        }
                                        HoverHandler { id: onlineSrcHov; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: root.selectOnlineFilter(onlineSrcBtn.modelData.id, "", 1)
                                        }
                                    }
                                }
                            }
                        }

                        // Chips de categoria do Wallhaven
                        Row {
                            id: onlinePresetsRow
                            visible: WallpaperState.onlineSource === "wallhaven"
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 4

                            Repeater {
                                model: root.onlinePresets
                                delegate: Rectangle {
                                    id: onlineTagBtn
                                    required property var modelData
                                    readonly property bool selected: WallpaperState.onlineQuery === modelData.id
                                    width: onlineTagText.implicitWidth + 12
                                    height: 22
                                    radius: 11
                                    color: selected
                                           ? root.themeColors.withAlpha(root.cAccent, 0.22)
                                           : (onlineTagHov.hovered ? root.cCardHover : "transparent")
                                    border.width: selected ? 1 : 0
                                    border.color: root.cAccent

                                    Text {
                                        id: onlineTagText
                                        anchors.centerIn: parent
                                        text: onlineTagBtn.modelData.label
                                        color: onlineTagBtn.selected ? root.cForeground : root.cMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: onlineTagBtn.selected ? Font.DemiBold : Font.Medium
                                    }
                                    HoverHandler { id: onlineTagHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.syncingKeywordText = true
                                            onlineKeywordInput.text = ""
                                            root.syncingKeywordText = false
                                            root.selectOnlineFilter("wallhaven", onlineTagBtn.modelData.id, 1)
                                        }
                                    }
                                }
                            }
                        }

                        // Campo de busca por palavra-chave (keyword) no Wallhaven
                        Rectangle {
                            id: onlineKeywordBox
                            visible: WallpaperState.onlineSource === "wallhaven"
                            width: Math.max(120, topOnlineBar.width - onlineSrcSwitch.width - onlinePresetsRow.width - 12)
                            height: 26
                            radius: 13
                            color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                            border.width: (onlineKeywordInput.activeFocus || root.kbZone === "onlineSearch") ? 2 : 1
                            border.color: (onlineKeywordInput.activeFocus || root.kbZone === "onlineSearch")
                                          ? root.cAccent : root.themeColors.glassBorderSubtle

                            Row {
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 6
                                spacing: 5

                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "󰍉"
                                    color: onlineKeywordInput.activeFocus ? root.cAccent : root.cMuted
                                    font.family: root.themeColors.nerdFontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                }

                                    SearchField {
                                    id: onlineKeywordInput
                                    theme: root.themeColors
                                    activeFocusOnTab: false
                                    width: Math.max(40, parent.width - (clearKeywordBtn.visible ? 36 : 20))
                                    height: parent.height
                                    verticalAlignment: TextInput.AlignVCenter
                                    placeholderText: "Buscar keyword…"
                                    placeholderColor: root.cMuted
                                    color: root.cForeground
                                    selectionColor: root.cAccent
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    debounceInterval: 500
                                    clip: true

                                    onQueryChanged: function(q) {
                                        if (root.syncingKeywordText)
                                            return
                                        if (root.studioSection === "wallpaper"
                                                && root.galleryTab === "online"
                                                && WallpaperState.onlineSource === "wallhaven") {
                                            root.submitOnlineKeyword(q)
                                        }
                                    }

                                    Keys.onReturnPressed: function(event) {
                                        root.submitOnlineKeyword(onlineKeywordInput.text)
                                        root.kbZone = "gallery"
                                        root.onlineKeywordFocusReleased()
                                        event.accepted = true
                                    }
                                    Keys.onEnterPressed: function(event) {
                                        root.submitOnlineKeyword(onlineKeywordInput.text)
                                        root.kbZone = "gallery"
                                        root.onlineKeywordFocusReleased()
                                        event.accepted = true
                                    }
                                    Keys.onTabPressed: function(event) {
                                        root.onlineKeywordFocusReleased()
                                        root.toggleKbZone(false)
                                        event.accepted = true
                                    }
                                    Keys.onBacktabPressed: function(event) {
                                        root.onlineKeywordFocusReleased()
                                        root.toggleKbZone(true)
                                        event.accepted = true
                                    }
                                    Keys.onDownPressed: function(event) {
                                        root.kbZone = "gallery"
                                        root.onlineKeywordFocusReleased()
                                        event.accepted = true
                                    }
                                    Keys.onEscapePressed: function(event) {
                                        if (onlineKeywordInput.text.length > 0) {
                                            onlineKeywordInput.text = ""
                                            root.selectOnlineFilter("wallhaven", "", 1)
                                        } else {
                                            root.kbZone = "gallery"
                                            root.onlineKeywordFocusReleased()
                                        }
                                        event.accepted = true
                                    }
                                }

                                Text {
                                    id: clearKeywordBtn
                                    visible: onlineKeywordInput.text.length > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "×"
                                    color: clearKwHov.hovered ? root.cAccent : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightTitleFontSize
                                    font.weight: Font.Bold

                                    HoverHandler { id: clearKwHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.syncingKeywordText = true
                                            onlineKeywordInput.text = ""
                                            root.syncingKeywordText = false
                                            root.selectOnlineFilter("wallhaven", "", 1)
                                        }
                                    }
                                }
                            }

                            MouseArea {
                                anchors.fill: parent
                                z: -1
                                cursorShape: Qt.IBeamCursor
                                onClicked: {
                                    root.kbZone = "onlineSearch"
                                    onlineKeywordInput.forceActiveFocus()
                                }
                            }
                        }

                        Text {
                            visible: WallpaperState.onlineSource === "bing"
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Foto do Dia · 1080p sem chave"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                        }
                    }

                    // Grade de resultados online
                    Item {
                        width: parent.width
                        height: parent.height - 34

                        Flickable {
                            id: onlineFlick
                            activeFocusOnTab: false
                            anchors.fill: parent
                            clip: true
                            contentWidth: width
                            contentHeight: onlineFlow.implicitHeight
                            boundsBehavior: Flickable.StopAtBounds
                            visible: !WallpaperState.onlineLoading && WallpaperState.onlineError.length === 0 && (WallpaperState.onlineItems ?? []).length > 0

                            WheelKinetic { scrollTarget: onlineFlick }

                            Flow {
                                id: onlineFlow
                                width: parent.width
                                spacing: root.themeColors.spacingTokens.xs

                                Repeater {
                                    model: WallpaperState.onlineItems

                                    delegate: Rectangle {
                                        id: onlineTile
                                        required property var modelData
                                        required property int index
                                        readonly property bool focused: root.kbZone === "gallery" && index === root.onlineIndex

                                        width: Math.floor((onlineFlow.width - onlineFlow.spacing * 2) / 3)
                                        height: 112
                                        radius: root.themeColors.radiusMd
                                        clip: true
                                        color: root.themeColors.surface

                                        Image {
                                            anchors.fill: parent
                                            source: String(onlineTile.modelData.thumbUrl ?? "")
                                            sourceSize.width: 360
                                            sourceSize.height: 202
                                            fillMode: Image.PreserveAspectCrop
                                            asynchronous: true
                                        }

                                        Rectangle {
                                            z: 3
                                            anchors.left: parent.left
                                            anchors.right: parent.right
                                            anchors.bottom: parent.bottom
                                            height: 20
                                            color: onlineTile.focused
                                                   ? root.themeColors.withAlpha(root.cAccent, 0.88)
                                                   : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.72)

                                            Text {
                                                anchors.fill: parent
                                                anchors.leftMargin: 6
                                                anchors.rightMargin: 6
                                                verticalAlignment: Text.AlignVCenter
                                                text: String(onlineTile.modelData.source === "bing"
                                                             ? (onlineTile.modelData.title ?? "Bing")
                                                             : (onlineTile.modelData.resolution ?? ""))
                                                color: onlineTile.focused ? root.themeColors.primaryForeground : root.cForeground
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: 9
                                                font.weight: onlineTile.focused ? Font.DemiBold : Font.Normal
                                                elide: Text.ElideRight
                                            }
                                        }

                                        // Anel de foco acima da imagem para nunca ser encoberto por Image.PreserveAspectCrop
                                        Rectangle {
                                            z: 4
                                            anchors.fill: parent
                                            radius: parent.radius
                                            color: "transparent"
                                            border.width: onlineTile.focused ? 3 : (onlineTile.modelData.downloaded ? 1 : 0)
                                            border.color: onlineTile.focused
                                                          ? root.cAccent
                                                          : root.themeColors.withAlpha(root.themeColors.green, 0.7)
                                        }

                                        MouseArea {
                                            id: onlineTileMouse
                                            anchors.fill: parent
                                            hoverEnabled: true
                                            enabled: !WallpaperState.isWorking
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: {
                                                root.kbZone = "gallery"
                                                root.onlineIndex = onlineTile.index
                                                root.onlineKeywordFocusReleased()
                                                WallpaperState.applyOnline(onlineTile.modelData.fullUrl, onlineTile.modelData.filename)
                                            }
                                        }

                                        // Botão rápido no canto superior direito: ✓ quando já salvo, ↓ para salvar sem trocar o wallpaper atual
                                        Rectangle {
                                            z: 5
                                            anchors.top: parent.top
                                            anchors.right: parent.right
                                            anchors.margins: 4
                                            width: 18
                                            height: 18
                                            radius: 9
                                            color: onlineTile.modelData.downloaded
                                                   ? root.themeColors.backgroundOpaque
                                                   : (saveTileMouse.containsMouse ? root.cAccent : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.85))
                                            opacity: onlineTile.modelData.downloaded || onlineTileMouse.containsMouse || saveTileMouse.containsMouse || onlineTile.focused ? 1.0 : 0.72
                                            border.width: 1
                                            border.color: onlineTile.modelData.downloaded
                                                          ? root.themeColors.withAlpha(root.themeColors.green, 0.7)
                                                          : (saveTileMouse.containsMouse ? root.cAccent : root.themeColors.glassBorderSubtle)

                                            Text {
                                                anchors.centerIn: parent
                                                text: onlineTile.modelData.downloaded ? "✓" : "󰇚"
                                                color: onlineTile.modelData.downloaded
                                                       ? root.themeColors.green
                                                       : (saveTileMouse.containsMouse ? root.themeColors.primaryForeground : root.cForeground)
                                                font.family: root.themeColors.nerdFontFamily
                                                font.pixelSize: 10
                                                font.weight: Font.Bold
                                            }

                                            MouseArea {
                                                id: saveTileMouse
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                enabled: !WallpaperState.isWorking && !onlineTile.modelData.downloaded
                                                cursorShape: onlineTile.modelData.downloaded ? Qt.ArrowCursor : Qt.PointingHandCursor
                                                onClicked: {
                                                    root.kbZone = "gallery"
                                                    root.onlineIndex = onlineTile.index
                                                    WallpaperState.saveOnline(onlineTile.modelData.fullUrl, onlineTile.modelData.filename)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Text {
                            anchors.centerIn: parent
                            visible: WallpaperState.onlineLoading || WallpaperState.isWorking
                            text: WallpaperState.isWorking
                                  ? (WallpaperState.pendingKind === "online-save"
                                     ? "Salvando wallpaper na sua pasta..."
                                     : "Baixando e aplicando wallpaper...")
                                  : ("Buscando no " + (WallpaperState.onlineSource === "bing" ? "Bing" : "Wallhaven") + "...")
                            color: root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        Column {
                            anchors.centerIn: parent
                            spacing: 6
                            visible: !WallpaperState.onlineLoading && WallpaperState.onlineError.length > 0

                            Text {
                                anchors.horizontalCenter: parent.horizontalCenter
                                text: WallpaperState.onlineError
                                color: root.themeColors.red
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                            }
                            Rectangle {
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: retryLabel.implicitWidth + 16
                                height: 24
                                radius: 12
                                color: root.themeColors.surfaceElevated
                                border.width: 1
                                border.color: root.cAccent
                                Text {
                                    id: retryLabel
                                    anchors.centerIn: parent
                                    text: "Tentar novamente"
                                    color: root.cForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.selectOnlineFilter(WallpaperState.onlineSource, WallpaperState.onlineQuery, WallpaperState.onlinePage)
                                }
                            }
                        }
                    }
                }
            }

                // Tira horizontal de miniaturas locais abaixo do carrossel ampliado
                Flickable {
                    id: localStripFlick
                    activeFocusOnTab: false
                    visible: root.galleryTab === "local" && root.wallpaperItems.length > 0
                    width: parent.width
                    height: 68
                    contentWidth: localStripRow.implicitWidth
                    contentHeight: height
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds

                    Row {
                        id: localStripRow
                        height: parent.height
                        spacing: root.themeColors.spacingTokens.xs

                        Repeater {
                            model: root.wallpaperItems

                            delegate: Rectangle {
                                id: localThumbItem
                                required property var modelData
                                required property int index
                                readonly property bool selected: root.wpIndex === index
                                readonly property bool needsPreview: /\.(webp|avif|jxl)$/i.test(String(modelData?.path ?? ""))

                                width: 110
                                height: 64
                                radius: root.themeColors.radiusSm
                                clip: true
                                color: root.themeColors.surface

                                Image {
                                    anchors.fill: parent
                                    fillMode: Image.PreserveAspectCrop
                                    asynchronous: true
                                    sourceSize.width: 220
                                    sourceSize.height: 124
                                    visible: !localThumbItem.needsPreview
                                    source: localThumbItem.needsPreview ? "" : ("file://" + encodeURI(String(localThumbItem.modelData?.path ?? "")))
                                }

                                Rectangle {
                                    z: 4
                                    anchors.fill: parent
                                    radius: parent.radius
                                    color: "transparent"
                                    border.width: localThumbItem.selected ? 2 : (localThumbItem.modelData?.current ? 1 : 0)
                                    border.color: localThumbItem.selected ? root.cAccent : root.themeColors.green
                                }

                                Text {
                                    anchors.centerIn: parent
                                    visible: localThumbItem.needsPreview
                                    text: String(localThumbItem.modelData?.filename ?? "")
                                    width: parent.width - 12
                                    elide: Text.ElideMiddle
                                    horizontalAlignment: Text.AlignHCenter
                                    color: root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: 9
                                }

                                Rectangle {
                                    visible: Boolean(localThumbItem.modelData?.current)
                                    anchors.top: parent.top
                                    anchors.right: parent.right
                                    anchors.margins: 4
                                    width: 15
                                    height: 15
                                    radius: 7.5
                                    color: root.themeColors.backgroundOpaque
                                    Text {
                                        anchors.centerIn: parent
                                        text: "✓"
                                        color: root.themeColors.green
                                        font.pixelSize: 9
                                        font.weight: Font.Bold
                                    }
                                }

                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        root.kbZone = "gallery"
                                        if (root.wpIndex === localThumbItem.index) {
                                            root.wpActivateSelected()
                                        } else {
                                            root.wpIndex = localThumbItem.index
                                            root.wallpaperSelectionRequested()
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Rodapé compacto na aba Wallpapers (Tom do Chameleon ou link para Temas)
                Rectangle {
                    width: parent.width
                    height: 44
                    radius: root.themeColors.radiusLg
                    color: root.themeColors.adaptiveCardSurface
                    border.width: root.kbZone === "colors" ? 2 : 1
                    border.color: root.kbZone === "colors" ? root.cAccent : root.themeColors.adaptiveCardBorder

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        spacing: root.themeColors.spacingTokens.sm

                        Text {
                            text: root.isChameleonActive
                                  ? (root.colorBusy ? "Aplicando tom…" : "Tom do Chameleon")
                                  : ("Tema ativo: " + String(ThemeState.currentPalette?.name ?? ThemeState.currentTheme))
                            color: root.kbZone === "colors" ? root.cAccent : root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightLabelFontSize
                            font.weight: Font.DemiBold
                        }

                        Item { Layout.fillWidth: true }

                        Row {
                            visible: root.isChameleonActive
                            spacing: 8

                            Repeater {
                                model: ["auto"].concat(root.wallpaperColors)
                                delegate: Rectangle {
                                    id: wpToneDot
                                    required property var modelData
                                    required property int index
                                    readonly property bool isAuto: index === 0
                                    readonly property bool isSelected: root.selectedSourceColor === String(modelData)
                                    readonly property bool isFocused: root.kbZone === "colors" && root.colorIndex === index

                                    anchors.verticalCenter: parent.verticalCenter
                                    width: isAuto ? wpToneAutoText.implicitWidth + 14 : 18
                                    height: 18
                                    radius: 9
                                    color: isAuto ? root.themeColors.surfaceElevated : String(modelData)
                                    border.width: isSelected || isFocused ? 2 : 1
                                    border.color: isSelected || isFocused ? root.cForeground : root.themeColors.glassBorderSubtle

                                    Text {
                                        id: wpToneAutoText
                                        anchors.centerIn: parent
                                        visible: wpToneDot.isAuto
                                        text: "Auto"
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: wpToneDot.isSelected ? Font.Bold : Font.Medium
                                    }
                                    Rectangle {
                                        visible: wpToneDot.isSelected && !wpToneDot.isAuto
                                        anchors.centerIn: parent
                                        width: 5; height: 5; radius: 2.5
                                        color: root.cForeground
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        enabled: !colorApplyProc.running
                                        onTapped: {
                                            root.colorIndex = wpToneDot.index
                                            root.kbZone = "colors"
                                            root.applyChameleonChoice(String(wpToneDot.modelData), ThemeState.currentTheme)
                                        }
                                    }
                                }
                            }
                        }

                        Text {
                            visible: !root.isChameleonActive
                            text: "Personalizar em Temas ›"
                            color: goThemesHov.hovered ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            HoverHandler { id: goThemesHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: root.switchStudioSection("themes")
                            }
                        }
                    }
                }
            }

            // =================================================================
            // 2. ABA TEMAS & BARRA (PALCO AO VIVO + BARRA + INSET GROUPED + PALETAS)
            // =================================================================
            Column {
                id: themesSectionColumn
                visible: root.studioSection === "themes"
                width: parent.width
                spacing: root.themeColors.spacingTokens.md

                // Palco ao vivo mostrando wallpaper atual + barra + janela simulada com o tema ativo
                Rectangle {
                    width: parent.width
                    height: 112
                    radius: root.themeColors.radiusLg
                    clip: true
                    color: root.stageBackground
                    border.width: 1
                    border.color: root.themeColors.adaptiveCardBorder

                    Image {
                        anchors.fill: parent
                        visible: root.miniDesktopWallpaperUrl.length > 0
                        source: root.miniDesktopWallpaperUrl
                        sourceSize.width: 560
                        sourceSize.height: 140
                        fillMode: Image.PreserveAspectCrop
                        asynchronous: true
                    }

                    // Micro-barra fiel ao BarPreferenceState.styleSpec
                    Item {
                        id: themeStageBar
                        readonly property var spec: BarPreferenceState.styleSpec
                        anchors.top: parent.top
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.margins: spec.docked ? 0 : 8
                        height: spec.docked ? 16 : 18

                        Rectangle {
                            anchors.fill: parent
                            visible: themeStageBar.spec.hasBarBackdrop
                            radius: themeStageBar.spec.docked ? 0 : (themeStageBar.spec.cornerRadius >= 10 ? 9 : 3)
                            color: themeStageBar.spec.docked ? root.themeColors.backgroundOpaque : root.stageSurface
                            border.width: themeStageBar.spec.bottomHairlineOnly ? 0 : 1
                            border.color: root.themeColors.barIslandBorder
                            Rectangle {
                                visible: themeStageBar.spec.bottomHairlineOnly
                                anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                                height: 1; color: root.themeColors.borderSubtle
                            }
                        }

                        Rectangle {
                            anchors.left: parent.left
                            anchors.leftMargin: themeStageBar.spec.docked ? 8 : 0
                            anchors.verticalCenter: parent.verticalCenter
                            width: 56; height: themeStageBar.height; radius: 9
                            color: themeStageBar.spec.usesIslands ? root.stageSurface : "transparent"
                            border.width: themeStageBar.spec.usesIslands ? 1 : 0
                            border.color: root.themeColors.barIslandBorder
                            Row {
                                anchors.centerIn: parent; spacing: 4
                                Rectangle { width: 6; height: 6; radius: themeStageBar.spec.itemRadius > 0 ? 3 : 0; color: root.stageForeground; opacity: 0.85 }
                                Rectangle { width: 14; height: 6; radius: themeStageBar.spec.itemRadius > 0 ? 3 : 0; color: root.stageAccent }
                                Rectangle { width: 6; height: 6; radius: themeStageBar.spec.itemRadius > 0 ? 3 : 0; color: root.cMuted; opacity: 0.65 }
                            }
                        }

                        Rectangle {
                            anchors.centerIn: parent
                            width: 74; height: themeStageBar.height; radius: 9
                            color: themeStageBar.spec.usesIslands ? root.stageSurface : "transparent"
                            border.width: themeStageBar.spec.usesIslands ? 1 : 0
                            border.color: root.themeColors.barIslandBorder
                            Row {
                                anchors.centerIn: parent; spacing: 5
                                Rectangle { width: 14; height: 5; radius: 2.5; color: root.stageForeground; opacity: 0.78 }
                                Rectangle { width: 24; height: 5; radius: 2.5; color: root.stageForeground; opacity: 0.96 }
                            }
                        }

                        Rectangle {
                            anchors.right: parent.right
                            anchors.rightMargin: themeStageBar.spec.docked ? 8 : 0
                            anchors.verticalCenter: parent.verticalCenter
                            width: 62; height: themeStageBar.height; radius: 9
                            color: themeStageBar.spec.usesIslands ? root.stageSurface : "transparent"
                            border.width: themeStageBar.spec.usesIslands ? 1 : 0
                            border.color: root.themeColors.barIslandBorder
                            Row {
                                anchors.centerIn: parent; spacing: 4
                                Rectangle { width: 6; height: 6; radius: 3; color: root.stageForeground; opacity: 0.85 }
                                Rectangle { width: 14; height: 6; radius: 3; color: root.stageGreen }
                                Rectangle { width: 6; height: 6; radius: 3; color: root.stageForeground; opacity: 0.85 }
                            }
                        }
                    }

                    // Mini-janela flutuante demonstrando o tema ativo em contexto real
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 10
                        width: 268
                        height: 68
                        radius: root.themeColors.radiusMd
                        color: root.stageSurface
                        border.width: 1
                        border.color: root.themeColors.glassBorder

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: 10
                            spacing: 10

                            Column {
                                Layout.fillWidth: true
                                spacing: 4
                                Text {
                                    text: String(ThemeState.currentPalette?.name ?? ThemeState.currentTheme)
                                    color: root.stageForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                    width: parent.width
                                }
                                Text {
                                    text: root.themeColors.isLight ? "Aparência clara" : "Aparência escura"
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                }
                                Row {
                                    spacing: 4
                                    Rectangle { width: 24; height: 5; radius: 2.5; color: root.stageAccent }
                                    Rectangle { width: 12; height: 5; radius: 2.5; color: root.stagePalette?.functionalAccents?.media ?? root.stageGreen }
                                    Rectangle { width: 12; height: 5; radius: 2.5; color: root.stagePalette?.functionalAccents?.notifications ?? root.themeColors.yellow }
                                    Rectangle {
                                        visible: Boolean(root.stagePalette?.functionalAccents?.clock)
                                        width: 10; height: 5; radius: 2.5
                                        color: root.stagePalette?.functionalAccents?.clock ?? root.themeColors.yellow
                                    }
                                }
                            }

                            Rectangle {
                                width: 64
                                height: 24
                                radius: 12
                                color: root.stageAccent
                                Text {
                                    anchors.centerIn: parent
                                    text: "Ativo"
                                    color: root.themeColors.primaryForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: Font.Bold
                                }
                            }
                        }
                    }
                }

            // =================================================================
            // 2. CARD DE APARÊNCIA (ESTILO + TOM DO CHAMELEON + TRANSPARÊNCIA)
            // =================================================================
            Rectangle {
                id: insetAppearanceGroup
                width: parent.width
                height: appearanceGroupColumn.implicitHeight + 24
                radius: root.themeColors.radiusLg
                color: root.themeColors.adaptiveCardSurface
                border.width: (root.kbZone === "variant" || root.kbZone === "colors" || root.kbZone === "glass") ? 2 : 1
                border.color: (root.kbZone === "variant" || root.kbZone === "colors" || root.kbZone === "glass")
                              ? root.cAccent : root.themeColors.adaptiveCardBorder

                Column {
                    id: appearanceGroupColumn
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 12
                    spacing: root.themeColors.spacingTokens.sm

                    RowLayout {
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.sm

                        Text {
                            text: "APARÊNCIA & PALETA"
                            color: (root.kbZone === "variant" || root.kbZone === "colors") ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            font.weight: Font.Bold
                            font.letterSpacing: 0.6
                            Layout.fillWidth: true
                        }

                        Row {
                            visible: !root.isChameleonActive
                            spacing: 5
                            Repeater {
                                model: [
                                    root.cAccent,
                                    root.themeColors.green,
                                    root.themeColors.yellow,
                                    root.themeColors.pink,
                                    root.themeColors.red
                                ]
                                delegate: Rectangle {
                                    required property var modelData
                                    width: 10
                                    height: 10
                                    radius: 5
                                    color: modelData
                                    border.width: 1
                                    border.color: root.themeColors.withAlpha(root.cBorder, 0.45)
                                }
                            }
                        }
                    }

                    // Linha 1: Segmented Control (Escuro / Claro / OLED) + Tom
                    RowLayout {
                        width: parent.width
                        spacing: root.themeColors.spacingTokens.md

                        Row {
                            spacing: root.themeColors.spacingTokens.sm

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: root.appearanceVariants().length > 0
                                      ? "Estilo"
                                      : (ThemeState.currentPalette?.name ?? ThemeState.currentTheme)
                                color: root.kbZone === "variant" ? root.cAccent : root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.body
                                font.weight: Font.DemiBold
                            }

                            Rectangle {
                                visible: root.appearanceVariants().length > 0
                                anchors.verticalCenter: parent.verticalCenter
                                width: segmentedVariantsRow.implicitWidth + 6
                                height: 28
                                radius: 14
                                color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.42)
                                border.width: root.kbZone === "variant" ? 1 : 0
                                border.color: root.cAccent

                                Row {
                                    id: segmentedVariantsRow
                                    anchors.centerIn: parent
                                    spacing: 2

                                    Repeater {
                                        model: root.appearanceVariants()
                                        delegate: Rectangle {
                                            id: segVariantBtn
                                            required property var modelData
                                            required property int index
                                            readonly property bool selected: ThemeState.currentTheme === modelData.id
                                            width: segVariantText.implicitWidth + 18
                                            height: 22
                                            radius: 11
                                            color: selected
                                                   ? root.themeColors.surfaceElevated
                                                   : (segVarHov.hovered ? root.cCardHover : "transparent")
                                            border.width: selected ? 1 : 0
                                            border.color: root.themeColors.glassBorderSubtle

                                            Text {
                                                id: segVariantText
                                                anchors.centerIn: parent
                                                text: segVariantBtn.modelData.label
                                                color: segVariantBtn.selected ? root.cForeground : root.cSecondary
                                                font.family: root.themeColors.fontFamily
                                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                                font.weight: segVariantBtn.selected ? Font.DemiBold : Font.Medium
                                            }

                                            HoverHandler { id: segVarHov; cursorShape: Qt.PointingHandCursor }
                                            TapHandler {
                                                onTapped: {
                                                    root.appearanceVariantIndex = segVariantBtn.index
                                                    root.kbZone = "variant"
                                                    if (root.isChameleonActive)
                                                        root.applyChameleonChoice(root.selectedSourceColor, segVariantBtn.modelData.id)
                                                    else
                                                        ThemeState.setTheme(segVariantBtn.modelData.id)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Item { Layout.fillWidth: true }

                        Row {
                            visible: root.isChameleonActive
                            spacing: 8

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: root.colorBusy ? "Aplicando…" : "Tom"
                                color: root.kbZone === "colors" ? root.cAccent : root.cMuted
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                font.weight: root.kbZone === "colors" ? Font.DemiBold : Font.Medium
                            }

                            Repeater {
                                model: ["auto"].concat(root.wallpaperColors)
                                delegate: Rectangle {
                                    id: accentDot
                                    required property var modelData
                                    required property int index
                                    readonly property bool isAuto: index === 0
                                    readonly property bool isSelected: root.selectedSourceColor === String(modelData)
                                    readonly property bool isFocused: root.kbZone === "colors" && root.colorIndex === index

                                    anchors.verticalCenter: parent.verticalCenter
                                    width: isAuto ? autoDotText.implicitWidth + 16 : 20
                                    height: 20
                                    radius: 10
                                    color: isAuto ? root.themeColors.surfaceElevated : String(modelData)
                                    border.width: isSelected || isFocused ? 2 : 1
                                    border.color: isSelected || isFocused ? root.cForeground : root.themeColors.adaptiveCardBorder
                                    scale: dotHov.hovered || isFocused ? 1.12 : 1.0

                                    Behavior on scale {
                                        enabled: root.themeColors.qmlAnimationsEnabled
                                        NumberAnimation { duration: root.themeColors.motionFast; easing.type: root.themeColors.motionEasing }
                                    }

                                    Text {
                                        id: autoDotText
                                        anchors.centerIn: parent
                                        visible: accentDot.isAuto
                                        text: "Auto"
                                        color: root.cForeground
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: accentDot.isSelected ? Font.Bold : Font.Medium
                                    }

                                    Rectangle {
                                        visible: accentDot.isSelected && !accentDot.isAuto
                                        anchors.centerIn: parent
                                        width: 6
                                        height: 6
                                        radius: 3
                                        color: root.cForeground
                                    }

                                    HoverHandler { id: dotHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        enabled: !colorApplyProc.running
                                        onTapped: {
                                            root.colorIndex = accentDot.index
                                            root.kbZone = "colors"
                                            root.applyChameleonChoice(String(accentDot.modelData), ThemeState.currentTheme)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Divisor hairline interno
                    Rectangle {
                        width: parent.width
                        height: 1
                        color: root.themeColors.adaptiveCardBorder
                        opacity: 0.75
                    }

                    // Disclosure recolhível para transparência (expande ao clicar ou navegar via Tab para glass)
                    Item {
                        width: parent.width
                        height: 26

                        Text {
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            text: ((root.glassExpanded || root.kbZone === "glass") ? "▾ " : "▸ ") + "Transparência das superfícies"
                            color: root.kbZone === "glass" ? root.cAccent : root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }

                        Text {
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            text: root.themeColors.labwcSession
                                  ? "Indisponível no labwc"
                                  : (Math.round(GlassState.alpha * 100) + "% opacidade")
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: root.glassExpanded = !root.glassExpanded }
                    }

                    Row {
                        visible: root.glassExpanded || root.kbZone === "glass"
                        width: parent.width
                        height: 36
                        spacing: root.themeColors.spacingTokens.md

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Vidro"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        SliderRow {
                            id: glassSlider
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.max(120, parent.width - 170)
                            height: 34
                            theme: root.themeColors
                            showIcon: false
                            showValue: false
                            minimum: 0.35
                            maximum: 0.90
                            value: GlassState.alpha
                            accent: root.cAccent
                            available: !root.themeColors.labwcSession
                            thumbAlwaysVisible: true
                            onValueRequested: function(value) { GlassState.setAlpha(value) }
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Fosco"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Padrão"
                            color: resetHover.hovered ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta

                            HoverHandler { id: resetHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: GlassState.setAlpha(0.68) }
                        }
                    }
                }
            }

            Text {
                visible: root.themeColors.labwcSession || GlassState.error.length > 0
                width: parent.width
                text: GlassState.error.length > 0
                      ? GlassState.error
                      : "O labwc mantém as superfícies mais opacas porque não aplica desfoque."
                color: GlassState.error.length > 0 ? root.themeColors.red : root.cMuted
                font.family: root.themeColors.fontFamily
                font.pixelSize: root.themeColors.typeTokens.meta
                wrapMode: Text.Wrap
            }

            // =================================================================
            // GRADE DE PALETAS ENVOLTA EM CARD AGRUPADO
            // =================================================================
            Rectangle {
                width: parent.width
                height: catalogCardCol.implicitHeight + 24
                radius: root.themeColors.radiusLg
                color: root.themeColors.adaptiveCardSurface
                border.width: root.kbZone === "catalog" ? 2 : 1
                border.color: root.kbZone === "catalog" ? root.cAccent : root.themeColors.adaptiveCardBorder

                Column {
                    id: catalogCardCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 12
                    spacing: root.themeColors.spacingTokens.sm

                    RowLayout {
                        width: parent.width
                        Text {
                            text: "CATÁLOGO DE TEMAS"
                            color: root.kbZone === "catalog" ? root.cAccent : root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            font.weight: Font.Bold
                            font.letterSpacing: 0.6
                            Layout.fillWidth: true
                        }
                        Text {
                            text: root.catEntries().length + " estilos"
                            color: root.cMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }
                    }

                    Rectangle {
                        visible: root.pendingRemoveThemeId.length > 0
                        width: parent.width
                        height: confirmRemoveCol.implicitHeight + 16
                        radius: root.themeColors.radiusSm
                        color: root.themeColors.withAlpha(root.themeColors.red, 0.12)
                        border.width: 1
                        border.color: root.themeColors.withAlpha(root.themeColors.red, 0.45)

                        Column {
                            id: confirmRemoveCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 8
                            spacing: 6

                            Text {
                                width: parent.width
                                wrapMode: Text.WordWrap
                                text: "Remover o tema comunitário ativo '" + root.pendingRemoveThemeId + "'? O tema voltará para Lume Original."
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.spotlightKeycapFontSize
                            }

                            Row {
                                spacing: 8

                                Rectangle {
                                    width: cancelRemTxt.implicitWidth + 16
                                    height: 24
                                    radius: root.themeColors.radiusSm
                                    color: root.themeColors.surfaceElevated
                                    border.width: 1
                                    border.color: root.themeColors.adaptiveCardBorder
                                    Text {
                                        id: cancelRemTxt
                                        anchors.centerIn: parent
                                        text: "Cancelar"
                                        color: root.cSecondary
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: root.pendingRemoveThemeId = "" }
                                }

                                Rectangle {
                                    width: okRemTxt.implicitWidth + 16
                                    height: 24
                                    radius: root.themeColors.radiusSm
                                    color: root.themeColors.red
                                    Text {
                                        id: okRemTxt
                                        anchors.centerIn: parent
                                        text: "Confirmar remoção"
                                        color: root.themeColors.backgroundOpaque
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            const id = root.pendingRemoveThemeId
                                            root.pendingRemoveThemeId = ""
                                            ThemeState.removeUserTheme(id)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Flickable {
                        id: themesFlick
                        activeFocusOnTab: false
                        width: parent.width
                        height: Math.min(240, themesFlow.implicitHeight)
                        contentWidth: width
                        contentHeight: themesFlow.implicitHeight
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds

                        WheelKinetic { scrollTarget: themesFlick }

                        Flow {
                            id: themesFlow
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.sm

                            Repeater {
                                model: root.catEntries()

                                delegate: Rectangle {
                                    id: paletteCard
                                    required property var modelData
                                    required property int index
                                    readonly property bool isSelected: root.entryContainsTheme(modelData, ThemeState.currentTheme)
                                    readonly property bool kbCursor: root.kbZone === "catalog" && index === root.catIndex
                                    readonly property var entryPalette: root.paletteForEntry(modelData)

                                    width: (themesFlow.width - themesFlow.spacing * 2) / 3
                                    height: 62
                                    radius: root.themeColors.radiusMd
                                    color: paletteCard.isSelected
                                        ? root.themeColors.withAlpha(root.cAccent, 0.14)
                                        : (kbCursor || thHov.hovered ? root.themeColors.glassHoverSurface : root.themeColors.glassCardSurface)
                                    border.width: kbCursor ? 2 : 1
                                    border.color: kbCursor
                                        ? root.cAccent
                                        : (paletteCard.isSelected ? root.cAccent : root.themeColors.adaptiveCardBorder)

                            Row {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10
                                spacing: 10

                                // Miniatura realista da janela do tema (barra + janela interna + accent)
                                Rectangle {
                                    width: 52
                                    height: 40
                                    radius: root.themeColors.radiusSm
                                    anchors.verticalCenter: parent.verticalCenter
                                    color: paletteCard.entryPalette?.backgroundOpaque ?? root.themeColors.backgroundOpaque
                                    border.width: 1
                                    border.color: root.themeColors.withAlpha(root.cForeground, 0.18)
                                    clip: true

                                    // Micro-barra no topo do card
                                    Rectangle {
                                        anchors.top: parent.top
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.margins: 4
                                        height: 5
                                        radius: 2.5
                                        color: paletteCard.entryPalette?.surface ?? root.themeColors.surface
                                        Rectangle {
                                            width: 14; height: 5; radius: 2.5
                                            color: paletteCard.entryPalette?.accent ?? (paletteCard.modelData.accent ?? root.cAccent)
                                        }
                                    }

                                    // Micro-janela interna com texto e botão accent
                                    Rectangle {
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.bottom: parent.bottom
                                        anchors.margins: 4
                                        height: 22
                                        radius: 3
                                        color: paletteCard.entryPalette?.surface ?? root.themeColors.surface

                                        Rectangle {
                                            anchors.top: parent.top
                                            anchors.left: parent.left
                                            anchors.margins: 4
                                            width: 22; height: 3; radius: 1.5
                                            color: paletteCard.entryPalette?.foreground ?? root.cForeground
                                        }
                                        Row {
                                            anchors.bottom: parent.bottom
                                            anchors.left: parent.left
                                            anchors.margins: 4
                                            spacing: 3
                                            Rectangle {
                                                width: 10; height: 4; radius: 2
                                                color: paletteCard.entryPalette?.accent ?? (paletteCard.modelData.accent ?? root.cAccent)
                                            }
                                            Rectangle {
                                                width: 5; height: 4; radius: 2
                                                color: paletteCard.entryPalette?.green ?? root.themeColors.green
                                            }
                                            Rectangle {
                                                width: 5; height: 4; radius: 2
                                                color: paletteCard.entryPalette?.red ?? root.themeColors.red
                                            }
                                        }
                                    }
                                }

                                // Nome + subtítulo do tema
                                Column {
                                    width: Math.max(40, parent.width - (paletteCard.isSelected ? 96 : 78))
                                    anchors.verticalCenter: parent.verticalCenter
                                    spacing: 2

                                    Text {
                                        width: parent.width
                                        text: paletteCard.modelData.displayName ?? paletteCard.modelData.name
                                        color: paletteCard.isSelected ? root.cForeground : root.cSecondary
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightLabelFontSize
                                        font.weight: paletteCard.isSelected ? Font.Bold : Font.DemiBold
                                        elide: Text.ElideRight
                                    }

                                    Text {
                                        width: parent.width
                                        text: root.subtitleForEntry(paletteCard.modelData)
                                        color: root.cMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        elide: Text.ElideRight
                                    }
                                }

                                Text {
                                    visible: paletteCard.modelData.origin === "user"
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "×"
                                    color: removeHov.hovered ? root.themeColors.red : root.cMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                    font.weight: Font.Bold

                                    HoverHandler { id: removeHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            const targetId = paletteCard.modelData.catalogKind === "family"
                                                             ? (paletteCard.modelData.familyId ?? paletteCard.modelData.defaultId)
                                                             : paletteCard.modelData.id
                                            if (paletteCard.isSelected) {
                                                root.pendingRemoveThemeId = String(targetId)
                                            } else {
                                                root.pendingRemoveThemeId = ""
                                                ThemeState.removeUserTheme(targetId)
                                            }
                                        }
                                    }
                                    Accessible.role: Accessible.Button
                                    Accessible.name: "Remover tema comunitário " + String(paletteCard.modelData.name ?? "")
                                }

                                Text {
                                    visible: paletteCard.isSelected
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "✓"
                                    color: root.cAccent
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                    font.weight: Font.Bold
                                }
                            }

                            HoverHandler { id: thHov; cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    root.kbZone = "catalog"
                                    root.studioSection = "themes"
                                    root.activateCatalogEntry(paletteCard.modelData)
                                }
                            }
                            MouseArea {
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.NoButton
                                onContainsMouseChanged: {
                                    if (containsMouse)
                                        root.catIndex = paletteCard.index
                                }
                            }
                        }
                    }
                }
                    }
                }
            }
            }

            ThemeIntegrationsSection {
                id: integrationsSection
                visible: root.studioSection === "integrations"
                themeColors: root.themeColors
            }

            // =================================================================
            // 3. ABA BARRA (ESTILO + LAYOUT + WORKSPACES)
            // =================================================================
            Column {
                id: barSectionColumn
                visible: root.studioSection === "bar"
                width: parent.width
                spacing: root.themeColors.spacingTokens.md

                // Card de Estilo da Barra
                Rectangle {
                    width: parent.width
                    height: barSurfaceColumn.implicitHeight + 24
                    radius: root.themeColors.radiusLg
                    color: root.themeColors.adaptiveCardSurface
                    border.width: root.kbZone === "barStyle" ? 2 : 1
                    border.color: root.kbZone === "barStyle"
                                  ? root.cAccent : root.themeColors.adaptiveCardBorder

                    Column {
                        id: barSurfaceColumn
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 12
                        spacing: root.themeColors.spacingTokens.sm

                        RowLayout {
                            width: parent.width
                            Text {
                                text: root.kbZone === "barStyle" ? "ESTILO DA BARRA · ◀ ▶" : "ESTILO DA BARRA"
                                color: root.kbZone === "barStyle" ? root.cAccent : root.cMuted
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: Font.Bold
                                font.letterSpacing: 0.6
                            }
                            Item { Layout.fillWidth: true }
                            Text {
                                text: BarPreferenceState.styleSpec.docked
                                      ? "Fixa no topo · Monospace"
                                      : (!BarPreferenceState.styleSpec.hasBarBackdrop && !BarPreferenceState.styleSpec.usesIslands
                                         ? "Sem fundo · Flutuante"
                                         : (BarPreferenceState.styleSpec.usesIslands ? "Cápsulas separadas" : "Barra contínua"))
                                color: root.cMuted
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                            }
                        }

                        Row {
                            id: barThumbRow
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.sm

                            Repeater {
                                model: BarPreferenceState.modes

                                delegate: Item {
                                    id: barThumb
                                    required property var modelData
                                    readonly property var spec: BarPreferenceState.specFor(modelData.id)
                                    readonly property bool selected: BarPreferenceState.surface === modelData.id

                                    enabled: BarPreferenceState.loaded
                                    width: Math.floor((barThumbRow.width - barThumbRow.spacing * 4) / 5)
                                    height: 62

                                    Column {
                                        anchors.fill: parent
                                        spacing: 4

                                        Rectangle {
                                            width: parent.width
                                            height: 42
                                            radius: root.themeColors.radiusSm
                                            clip: true
                                            color: root.themeColors.heroBackdropCenter
                                            border.width: barThumb.selected ? (root.kbZone === "barStyle" ? 3 : 2) : 1
                                            border.color: barThumb.selected
                                                          ? root.cAccent
                                                          : (barThumbHover.hovered ? root.themeColors.glassBorder : root.themeColors.glassBorderSubtle)

                                            Image {
                                                anchors.fill: parent
                                                visible: root.miniDesktopWallpaperUrl.length > 0
                                                source: root.miniDesktopWallpaperUrl
                                                sourceSize.width: 180
                                                sourceSize.height: 100
                                                fillMode: Image.PreserveAspectCrop
                                                asynchronous: true
                                                opacity: barThumb.selected ? 0.96 : 0.72
                                            }

                                            Row {
                                                anchors.left: parent.left
                                                anchors.right: parent.right
                                                anchors.bottom: parent.bottom
                                                anchors.margins: 6
                                                anchors.bottomMargin: 4
                                                height: 18
                                                spacing: 4
                                                Rectangle {
                                                    width: parent.width * 0.56
                                                    height: parent.height
                                                    radius: 3
                                                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                                                    border.width: 1
                                                    border.color: root.themeColors.glassBorderSubtle
                                                }
                                                Rectangle {
                                                    width: parent.width * 0.44 - 4
                                                    height: parent.height
                                                    radius: 3
                                                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.42)
                                                    border.width: 1
                                                    border.color: root.themeColors.glassBorderSubtle
                                                }
                                            }

                                            Item {
                                                anchors.top: parent.top
                                                anchors.left: parent.left
                                                anchors.right: parent.right
                                                anchors.margins: barThumb.spec.docked ? 0 : 4
                                                height: barThumb.spec.docked ? 10 : 11

                                                Rectangle {
                                                    anchors.fill: parent
                                                    visible: barThumb.spec.hasBarBackdrop
                                                    radius: barThumb.spec.docked ? 0 : (barThumb.spec.cornerRadius >= 10 ? 5.5 : 2)
                                                    color: barThumb.spec.docked
                                                           ? root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.96)
                                                           : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.84)
                                                    border.width: barThumb.spec.bottomHairlineOnly ? 0 : 1
                                                    border.color: root.themeColors.glassBorder

                                                    Rectangle {
                                                        visible: barThumb.spec.bottomHairlineOnly
                                                        anchors.left: parent.left
                                                        anchors.right: parent.right
                                                        anchors.bottom: parent.bottom
                                                        height: 1
                                                        color: root.themeColors.borderSubtle
                                                    }
                                                }

                                                Row {
                                                    anchors.fill: parent
                                                    visible: barThumb.spec.usesIslands
                                                    spacing: 3

                                                    Rectangle {
                                                        width: parent.width * 0.30
                                                        height: parent.height
                                                        radius: 5.5
                                                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.86)
                                                        border.width: 1
                                                        border.color: root.themeColors.glassBorder
                                                    }
                                                    Item { width: Math.max(2, parent.width * 0.10); height: 1 }
                                                    Rectangle {
                                                        width: parent.width * 0.22
                                                        height: parent.height
                                                        radius: 5.5
                                                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.86)
                                                        border.width: 1
                                                        border.color: root.themeColors.glassBorder
                                                    }
                                                    Item { width: Math.max(2, parent.width * 0.08); height: 1 }
                                                    Rectangle {
                                                        width: Math.max(18, parent.width * 0.30 - 12)
                                                        height: parent.height
                                                        radius: 5.5
                                                        color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.86)
                                                        border.width: 1
                                                        border.color: root.themeColors.glassBorder
                                                    }
                                                }

                                                Row {
                                                    anchors.left: parent.left
                                                    anchors.leftMargin: barThumb.spec.docked ? 4 : 3
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    spacing: 2
                                                    Rectangle {
                                                        width: 7
                                                        height: 4
                                                        radius: barThumb.spec.itemRadius > 0 ? 2 : 0
                                                        color: barThumb.spec.underlineActiveWorkspace ? "transparent" : root.cAccent
                                                        Rectangle {
                                                            visible: barThumb.spec.underlineActiveWorkspace
                                                            anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                                                            height: 1.5; color: root.cAccent
                                                        }
                                                    }
                                                    Rectangle { width: 4; height: 4; radius: barThumb.spec.itemRadius > 0 ? 2 : 0; color: root.cForeground; opacity: 0.75 }
                                                }
                                                Rectangle {
                                                    anchors.centerIn: parent
                                                    width: 12; height: 4; radius: 2
                                                    color: root.cForeground; opacity: 0.85
                                                }
                                                Row {
                                                    anchors.right: parent.right
                                                    anchors.rightMargin: barThumb.spec.docked ? 4 : 3
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    spacing: 2
                                                    Rectangle { width: 4; height: 4; radius: 2; color: root.cForeground; opacity: 0.75 }
                                                    Rectangle { width: 6; height: 4; radius: 2; color: root.cForeground; opacity: 0.85 }
                                                }
                                            }
                                        }

                                        Text {
                                            width: parent.width
                                            horizontalAlignment: Text.AlignHCenter
                                            text: barThumb.modelData.label
                                            color: barThumb.selected ? root.cForeground : root.cMuted
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.meta
                                            font.weight: barThumb.selected ? Font.DemiBold : Font.Medium
                                            elide: Text.ElideRight
                                        }
                                    }

                                    HoverHandler { id: barThumbHover; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            root.kbZone = "barStyle"
                                            BarPreferenceState.setSurface(barThumb.modelData.id)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                BarLayoutSection {
                    id: barLayoutSection
                    width: parent.width
                    themeColors: root.themeColors
                    kbZone: root.kbZone
                    onZoneSelected: function(zone) { root.kbZone = zone }
                }

                WorkspaceCustomizerSection {
                    id: workspaceSection
                    width: parent.width
                    themeColors: root.themeColors
                    kbZone: root.kbZone
                    onZoneSelected: function(zone) { root.kbZone = zone }
                    onCustomIconFocusReleased: root.onlineKeywordFocusReleased()
                }
            }
        }
    }
}

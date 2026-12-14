import QtQuick
import QtQuick.Window
import QtTest
import "../../launcher" as Launcher

TestCase {
    id: testCase
    name: "WallpaperOnlinePanel"
    when: windowShown

    property string requestedSource: ""
    property string requestedQuery: ""
    property int requestedPage: 0
    property string requestedKeyword: ""
    property string requestedZone: ""
    property int requestedIndex: -1

    readonly property var testTheme: ({
        accent: "#89b4fa",
        backgroundOpaque: "#1e1e2e",
        glassHoverSurface: "#45475a",
        glassBorderSubtle: "#585b70",
        surfaceElevated: "#45475a",
        foreground: "#cdd6f4",
        textMuted: "#a6adc8",
        primaryForeground: "#1e1e2e",
        surface: "#313244",
        green: "#a6e3a1",
        red: "#f38ba8",
        fontFamily: "Sans",
        nerdFontFamily: "Sans",
        spotlightKeycapFontSize: 10,
        spotlightBodyFontSize: 12,
        spotlightTitleFontSize: 14,
        radiusMd: 10,
        typeTokens: ({meta: 10}),
        spacingTokens: ({xs: 4}),
        withAlpha: function(color, alpha) { return color }
    })

    QtObject {
        id: wallpaperStateFixture
        property string onlineSource: "wallhaven"
        property string onlineQuery: ""
        property int onlinePage: 1
        property var onlineItems: [
            { thumbUrl: "", fullUrl: "https://example.invalid/a.jpg", filename: "a.jpg", resolution: "1920x1080", downloaded: false }
        ]
        property string onlineError: ""
        property bool onlineLoading: false
        property bool isWorking: false
        property string pendingKind: ""
        property int applyCalls: 0
        property int saveCalls: 0

        function applyOnline(url, filename) { applyCalls++ }
        function saveOnline(url, filename) { saveCalls++ }
    }

    Window {
        width: 520
        height: 240
        visible: true

        Launcher.WallpaperOnlinePanel {
            id: panel
            anchors.fill: parent
            themeColors: testCase.testTheme
            wallpaperState: wallpaperStateFixture
            galleryTab: "online"
            onlinePresets: [
                { id: "", label: "Em alta" },
                { id: "minimal", label: "Minimal" }
            ]
            onFilterRequested: function(source, query, page) {
                testCase.requestedSource = source
                testCase.requestedQuery = query
                testCase.requestedPage = page
            }
            onKeywordRequested: function(query) { testCase.requestedKeyword = query }
            onKeyboardZoneRequested: function(zone) { testCase.requestedZone = zone }
            onSelectedIndexRequested: function(index) { testCase.requestedIndex = index }
        }
    }

    function test_providerAndPresetRequestFilters() {
        const bing = findChild(panel, "online-source-bing")
        verify(bing !== null)
        mouseClick(bing, bing.width / 2, bing.height / 2)
        compare(requestedSource, "bing")
        compare(requestedQuery, "")
        compare(requestedPage, 1)

        const preset = findChild(panel, "online-preset-minimal")
        verify(preset !== null)
        mouseClick(preset, preset.width / 2, preset.height / 2)
        compare(requestedSource, "wallhaven")
        compare(requestedQuery, "minimal")
    }

    function test_searchAndWallpaperActions() {
        const search = findChild(panel, "online-keyword-search")
        verify(search !== null)
        search.text = "mountains"
        wait(550)
        compare(requestedKeyword, "mountains")

        const tile = findChild(panel, "online-wallpaper-0")
        verify(tile !== null)
        mouseClick(tile, tile.width / 2, tile.height / 2)
        compare(wallpaperStateFixture.applyCalls, 1)
        compare(requestedIndex, 0)
        compare(requestedZone, "gallery")

        const save = findChild(panel, "online-wallpaper-save-0")
        verify(save !== null)
        mouseClick(save, save.width / 2, save.height / 2)
        compare(wallpaperStateFixture.saveCalls, 1)
    }

    function test_programmaticKeywordSyncAndScrollHelpers() {
        const search = findChild(panel, "online-keyword-search")
        verify(search !== null)
        requestedKeyword = ""
        panel.setKeywordText("nebula")
        compare(search.text, "nebula")
        wait(550)
        compare(requestedKeyword, "")

        panel.focusKeywordSearch()
        verify(search.focus || panel.keywordInputFocused)

        panel.ensureTileVisible(0)
        panel.resetScroll()
    }
}

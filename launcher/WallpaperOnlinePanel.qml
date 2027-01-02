pragma ComponentBehavior: Bound

// shared-ui-guard: allow — image results need thumbnail overlays, active state and preview actions.

import QtQuick
import qs.components
import "../services/i18n/I18nLogic.js" as I18nLogic

Item {
    id: root

    required property var themeColors
    property string language: "pt_BR"
    function tr(key, params) { return I18nLogic.translate(root.language, key, params) }
    required property var wallpaperState
    property string galleryTab: "local"
    property int selectedIndex: 0
    property string kbZone: "gallery"
    property var onlinePresets: []
    readonly property bool keywordInputFocused: onlineKeywordInput.activeFocus

    signal selectedIndexRequested(int index)
    signal keyboardZoneRequested(string zone)
    signal toggleKeyboardZoneRequested(bool backwards)
    signal keywordFocusReleased()
    signal filterRequested(string source, string query, int page)
    signal keywordRequested(string query)

    function focusKeywordSearch() {
        onlineKeywordInput.forceActiveFocus()
        onlineKeywordInput.selectAll()
    }

    function setKeywordText(value) {
        onlineKeywordInput.setTextSilently(value)
    }

    function resetScroll() {
        onlineFlick.contentY = 0
    }

    function ensureTileVisible(index) {
        const items = root.wallpaperState.onlineItems ?? []
        if (index < 0 || index >= items.length)
            return
        const rowH = 112 + root.themeColors.spacingTokens.xs
        const y = Math.floor(index / 3) * rowH
        if (y < onlineFlick.contentY)
            onlineFlick.contentY = y
        else if (y + rowH > onlineFlick.contentY + onlineFlick.height)
            onlineFlick.contentY = Math.min(
                y + rowH - onlineFlick.height,
                Math.max(0, onlineFlick.contentHeight - onlineFlick.height)
            )
    }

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
                            border.color: root.themeColors.accent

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
                                        objectName: "online-source-" + modelData.id
                                        required property var modelData
                                        readonly property bool selected: root.wallpaperState.onlineSource === modelData.id
                                        width: onlineSrcLabel.implicitWidth + 14
                                        height: 22
                                        radius: 11
                                        color: selected
                                               ? root.themeColors.surfaceElevated
                                               : (onlineSrcHov.hovered ? root.themeColors.glassHoverSurface : "transparent")
                                        border.width: selected ? 1 : 0
                                        border.color: root.themeColors.glassBorderSubtle

                                        Text {
                                            id: onlineSrcLabel
                                            anchors.centerIn: parent
                                            text: onlineSrcBtn.modelData.label
                                            color: onlineSrcBtn.selected ? root.themeColors.foreground : root.themeColors.textMuted
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                            font.weight: onlineSrcBtn.selected ? Font.DemiBold : Font.Medium
                                        }
                                        HoverHandler { id: onlineSrcHov; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: root.filterRequested(onlineSrcBtn.modelData.id, "", 1)
                                        }
                                    }
                                }
                            }
                        }

                        // Chips de categoria do Wallhaven
                        Row {
                            id: onlinePresetsRow
                            visible: root.wallpaperState.onlineSource === "wallhaven"
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 4

                            Repeater {
                                model: root.onlinePresets
                                delegate: Rectangle {
                                    id: onlineTagBtn
                                    objectName: "online-preset-" + modelData.id
                                    required property var modelData
                                    readonly property bool selected: root.wallpaperState.onlineQuery === modelData.id
                                    width: onlineTagText.implicitWidth + 12
                                    height: 22
                                    radius: 11
                                    color: selected
                                           ? root.themeColors.withAlpha(root.themeColors.accent, 0.22)
                                           : (onlineTagHov.hovered ? root.themeColors.glassHoverSurface : "transparent")
                                    border.width: selected ? 1 : 0
                                    border.color: root.themeColors.accent

                                    Text {
                                        id: onlineTagText
                                        anchors.centerIn: parent
                                        text: onlineTagBtn.modelData.label
                                        color: onlineTagBtn.selected ? root.themeColors.foreground : root.themeColors.textMuted
                                        font.family: root.themeColors.fontFamily
                                        font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                        font.weight: onlineTagBtn.selected ? Font.DemiBold : Font.Medium
                                    }
                                    HoverHandler { id: onlineTagHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            onlineKeywordInput.setTextSilently("")
                                            root.filterRequested("wallhaven", onlineTagBtn.modelData.id, 1)
                                        }
                                    }
                                }
                            }
                        }

                        // Campo de busca por palavra-chave (keyword) no Wallhaven
                        Rectangle {
                            id: onlineKeywordBox
                            visible: root.wallpaperState.onlineSource === "wallhaven"
                            width: Math.max(120, topOnlineBar.width - onlineSrcSwitch.width - onlinePresetsRow.width - 12)
                            height: 26
                            radius: 13
                            color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                            border.width: (onlineKeywordInput.activeFocus || root.kbZone === "onlineSearch") ? 2 : 1
                            border.color: (onlineKeywordInput.activeFocus || root.kbZone === "onlineSearch")
                                          ? root.themeColors.accent : root.themeColors.glassBorderSubtle

                            Row {
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 6
                                spacing: 5

                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "󰍉"
                                    color: onlineKeywordInput.activeFocus ? root.themeColors.accent : root.themeColors.textMuted
                                    font.family: root.themeColors.nerdFontFamily
                                    font.pixelSize: root.themeColors.spotlightBodyFontSize
                                }

                                    SearchField {
                                    id: onlineKeywordInput
                                    objectName: "online-keyword-search"
                                    theme: root.themeColors
                                    activeFocusOnTab: false
                                    width: Math.max(40, parent.width - (clearKeywordBtn.visible ? 36 : 20))
                                    height: parent.height
                                    verticalAlignment: TextInput.AlignVCenter
                                    placeholderText: root.tr("wallpaper.filter_keyword")
                                    placeholderColor: root.themeColors.textMuted
                                    color: root.themeColors.foreground
                                    selectionColor: root.themeColors.accent
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    debounceInterval: 500
                                    clip: true

                                    onQueryChanged: function(q) {
                                        if (root.galleryTab === "online"
                                                && root.wallpaperState.onlineSource === "wallhaven") {
                                            root.keywordRequested(q)
                                        }
                                    }

                                    Keys.onReturnPressed: function(event) {
                                        root.keywordRequested(onlineKeywordInput.text)
                                        root.keyboardZoneRequested("gallery")
                                        root.keywordFocusReleased()
                                        event.accepted = true
                                    }
                                    Keys.onEnterPressed: function(event) {
                                        root.keywordRequested(onlineKeywordInput.text)
                                        root.keyboardZoneRequested("gallery")
                                        root.keywordFocusReleased()
                                        event.accepted = true
                                    }
                                    Keys.onTabPressed: function(event) {
                                        root.keywordFocusReleased()
                                        root.toggleKeyboardZoneRequested(false)
                                        event.accepted = true
                                    }
                                    Keys.onBacktabPressed: function(event) {
                                        root.keywordFocusReleased()
                                        root.toggleKeyboardZoneRequested(true)
                                        event.accepted = true
                                    }
                                    Keys.onDownPressed: function(event) {
                                        root.keyboardZoneRequested("gallery")
                                        root.keywordFocusReleased()
                                        event.accepted = true
                                    }
                                    Keys.onEscapePressed: function(event) {
                                        if (onlineKeywordInput.text.length > 0) {
                                            onlineKeywordInput.text = ""
                                            root.filterRequested("wallhaven", "", 1)
                                        } else {
                                            root.keyboardZoneRequested("gallery")
                                            root.keywordFocusReleased()
                                        }
                                        event.accepted = true
                                    }
                                }

                                Text {
                                    id: clearKeywordBtn
                                    visible: onlineKeywordInput.text.length > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "×"
                                    color: clearKwHov.hovered ? root.themeColors.accent : root.themeColors.textMuted
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightTitleFontSize
                                    font.weight: Font.Bold

                                    HoverHandler { id: clearKwHov; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            onlineKeywordInput.setTextSilently("")
                                            root.filterRequested("wallhaven", "", 1)
                                        }
                                    }
                                }
                            }

                            MouseArea {
                                anchors.fill: parent
                                z: -1
                                cursorShape: Qt.IBeamCursor
                                onClicked: {
                                    root.keyboardZoneRequested("onlineSearch")
                                    onlineKeywordInput.forceActiveFocus()
                                }
                            }
                        }

                        Text {
                            visible: root.wallpaperState.onlineSource === "bing"
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Foto do Dia · 1080p sem chave"
                            color: root.themeColors.textMuted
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
                            visible: !root.wallpaperState.onlineLoading && root.wallpaperState.onlineError.length === 0 && (root.wallpaperState.onlineItems ?? []).length > 0

                            WheelKinetic { scrollTarget: onlineFlick }

                            Flow {
                                id: onlineFlow
                                width: parent.width
                                spacing: root.themeColors.spacingTokens.xs

                                Repeater {
                                    model: root.wallpaperState.onlineItems

                                    delegate: Rectangle {
                                        id: onlineTile
                                        objectName: "online-wallpaper-" + index
                                        required property var modelData
                                        required property int index
                                        readonly property bool focused: root.kbZone === "gallery" && index === root.selectedIndex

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
                                                   ? root.themeColors.withAlpha(root.themeColors.accent, 0.88)
                                                   : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.72)

                                            Text {
                                                anchors.fill: parent
                                                anchors.leftMargin: 6
                                                anchors.rightMargin: 6
                                                verticalAlignment: Text.AlignVCenter
                                                text: String(onlineTile.modelData.source === "bing"
                                                             ? (onlineTile.modelData.title ?? "Bing")
                                                             : (onlineTile.modelData.resolution ?? ""))
                                                color: onlineTile.focused ? root.themeColors.primaryForeground : root.themeColors.foreground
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
                                                          ? root.themeColors.accent
                                                          : root.themeColors.withAlpha(root.themeColors.green, 0.7)
                                        }

                                        MouseArea {
                                            id: onlineTileMouse
                                            anchors.fill: parent
                                            hoverEnabled: true
                                            enabled: !root.wallpaperState.isWorking
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: {
                                                root.keyboardZoneRequested("gallery")
                                                root.selectedIndexRequested(onlineTile.index)
                                                root.keywordFocusReleased()
                                                root.wallpaperState.applyOnline(onlineTile.modelData.fullUrl, onlineTile.modelData.filename)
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
                                                   : (saveTileMouse.containsMouse ? root.themeColors.accent : root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.85))
                                            opacity: onlineTile.modelData.downloaded || onlineTileMouse.containsMouse || saveTileMouse.containsMouse || onlineTile.focused ? 1.0 : 0.72
                                            border.width: 1
                                            border.color: onlineTile.modelData.downloaded
                                                          ? root.themeColors.withAlpha(root.themeColors.green, 0.7)
                                                          : (saveTileMouse.containsMouse ? root.themeColors.accent : root.themeColors.glassBorderSubtle)

                                            Text {
                                                anchors.centerIn: parent
                                                text: onlineTile.modelData.downloaded ? "✓" : "󰇚"
                                                color: onlineTile.modelData.downloaded
                                                       ? root.themeColors.green
                                                       : (saveTileMouse.containsMouse ? root.themeColors.primaryForeground : root.themeColors.foreground)
                                                font.family: root.themeColors.nerdFontFamily
                                                font.pixelSize: 10
                                                font.weight: Font.Bold
                                            }

                                            MouseArea {
                                                id: saveTileMouse
                                                objectName: "online-wallpaper-save-" + onlineTile.index
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                enabled: !root.wallpaperState.isWorking && !onlineTile.modelData.downloaded
                                                cursorShape: onlineTile.modelData.downloaded ? Qt.ArrowCursor : Qt.PointingHandCursor
                                                onClicked: {
                                                    root.keyboardZoneRequested("gallery")
                                                    root.selectedIndexRequested(onlineTile.index)
                                                    root.wallpaperState.saveOnline(onlineTile.modelData.fullUrl, onlineTile.modelData.filename)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Text {
                            anchors.centerIn: parent
                            visible: root.wallpaperState.onlineLoading || root.wallpaperState.isWorking
                            text: root.wallpaperState.isWorking
                                  ? (root.wallpaperState.pendingKind === "online-save"
                                     ? root.tr("wallpaper.saving")
                                     : root.tr("wallpaper.downloading"))
                                  : root.tr("wallpaper.searching_source", { source: root.wallpaperState.onlineSource === "bing" ? "Bing" : "Wallhaven" })
                            color: root.themeColors.offWhite ?? root.themeColors.textMuted
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                        }

                        Column {
                            anchors.centerIn: parent
                            spacing: 6
                            visible: !root.wallpaperState.onlineLoading && root.wallpaperState.onlineError.length > 0

                            Text {
                                anchors.horizontalCenter: parent.horizontalCenter
                                text: root.wallpaperState.onlineError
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
                                border.color: root.themeColors.accent
                                Text {
                                    id: retryLabel
                                    anchors.centerIn: parent
                                    text: root.tr("common.retry")
                                    color: root.themeColors.foreground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: root.filterRequested(root.wallpaperState.onlineSource, root.wallpaperState.onlineQuery, root.wallpaperState.onlinePage)
                                }
                            }
                        }
                    }
                }
            }

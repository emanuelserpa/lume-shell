pragma ComponentBehavior: Bound
// shared-ui-guard: allow — bespoke split-pane settings view mirroring ThemePreviewPane

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.UPower
import qs.components
import qs.controlcenter
import qs.services

Item {
    id: root

    required property var themeColors
    property bool active: false
    property string filterText: ""
    property string studioSection: "display"
    property bool advancedExpanded: false
    readonly property bool wideLayout: width >= 840

    readonly property real preferredHeight: studioColumn.implicitHeight + 4

    readonly property var bat: UPower.displayDevice
    readonly property real pct: bat?.ready ? bat.percentage * 100 : 0
    readonly property bool charging: bat?.state === UPowerDeviceState.Charging
    readonly property bool plugged: charging
        || bat?.state === UPowerDeviceState.FullyCharged
        || bat?.state === UPowerDeviceState.PendingCharge
    readonly property real watts: bat?.ready ? Math.abs(bat.changeRate) : 0
    readonly property real secondsRemaining:
        !bat?.ready ? 0 : (charging ? bat.timeToFull : bat.timeToEmpty)
    readonly property bool nativeHealthAvailable: Boolean(bat?.ready && bat.healthSupported)
    readonly property bool healthAvailable:
        nativeHealthAvailable || Boolean(batteryHealthState.result.data?.available)
    readonly property real healthPercentage:
        nativeHealthAvailable
        ? Number(bat.healthPercentage)
        : Number(batteryHealthState.result.data?.health_percentage ?? 0)
    readonly property bool healthVisible:
        root.healthAvailable && Number.isFinite(root.healthPercentage) && root.healthPercentage > 0

    readonly property color cForeground: root.themeColors.surfaceForeground
    readonly property color cSecondary: root.themeColors.surfaceVariantForeground
    readonly property color cAccent: root.themeColors.accent ?? root.themeColors.primary
    readonly property color cGreen: root.themeColors.green
    readonly property color cYellow: root.themeColors.yellow
    readonly property color cRed: root.themeColors.red
    readonly property color cCard: root.themeColors.adaptiveCardSurface
    readonly property color cCardHover: root.themeColors.adaptiveCardHoverSurface
    readonly property color cBorder: root.themeColors.adaptiveCardBorder

    readonly property bool brightnessAvailable: Boolean(brightnessState.result.data?.available)
    readonly property int brightnessValue: Math.round(Number(brightnessState.result.data?.brightness ?? 100))

    function formatRemaining(sec) {
        if (!sec || sec <= 0)
            return root.plugged ? "Completa" : "Calculando…"
        const h = Math.floor(sec / 3600)
        const m = Math.floor((sec % 3600) / 60)
        return h > 0 ? h + "h " + m + "m" : m + " min"
    }

    function selectSectionFromQuery(text) {
        const lower = String(text ?? "").trim().toLowerCase()
        if (lower.startsWith(":energia") || lower.startsWith(":power") || lower.startsWith(":bateria") || lower.startsWith(":battery"))
            root.studioSection = "energy"
        else if (lower.startsWith(":tela") || lower.startsWith(":screen") || lower.startsWith(":luz") || lower.startsWith(":night") || lower.startsWith(":display"))
            root.studioSection = "display"
    }

    function switchSection(section) {
        root.studioSection = section === "energy" ? "energy" : "display"
    }

    function cycleSection() {
        root.switchSection(root.studioSection === "display" ? "energy" : "display")
    }

    function refreshAll() {
        PowerProfileState.refresh()
        NightLightState.refresh()
        if (DisplayProjectionState.supported)
            DisplayProjectionState.refresh()
        brightnessState.refresh()
        cpuBoostState.refresh()
        chargeLimitState.refresh()
        if (!root.nativeHealthAvailable)
            batteryHealthState.refresh()
    }

    onActiveChanged: {
        if (active) {
            selectSectionFromQuery(root.filterText)
            refreshAll()
        }
    }

    onFilterTextChanged: {
        if (root.active)
            selectSectionFromQuery(root.filterText)
    }

    CommandJson {
        id: brightnessState
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "brightness-status"]
        interval: 0
        autoStart: false
    }

    CommandAction {
        id: brightnessAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "brightness-action"]
        fallbackError: "Não foi possível alterar o brilho."
        refreshTarget: brightnessState
    }

    CommandJson {
        id: batteryHealthState
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "battery-health"]
        interval: 0
        autoStart: false
    }

    CommandJson {
        id: cpuBoostState
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "cpu-boost-status"]
        interval: 0
        autoStart: false
    }

    CommandAction {
        id: cpuBoostAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "cpu-boost"]
        fallbackError: "Falha ao alterar o boost do processador."
        refreshTarget: cpuBoostState
    }

    CommandJson {
        id: chargeLimitState
        command: [Quickshell.shellDir + "/scripts/session-daemon.sh", "battery-charge-limit-status"]
        interval: 0
        autoStart: false
    }

    CommandAction {
        id: chargeLimitAction
        baseCommand: [Quickshell.shellDir + "/scripts/session-daemon.sh", "battery-charge-limit"]
        fallbackError: "Falha ao alterar o limite de carga."
        refreshTarget: chargeLimitState
    }

    function applyScreenTimeoutMinutes(minutes) {
        const current = IdlePowerState.config
        if (minutes <= 0) {
            IdlePowerState.saveConfig({
                enabled: current.enabled,
                dimSeconds: 0,
                dimPercent: current.dimPercent,
                lockSeconds: 0,
                dpmsSeconds: 0,
                suspendBatterySeconds: current.suspendBatterySeconds
            })
            return
        }
        const total = minutes * 60
        IdlePowerState.saveConfig({
            enabled: current.enabled,
            dimSeconds: Math.max(10, total - 30),
            dimPercent: current.dimPercent,
            lockSeconds: total,
            dpmsSeconds: total + 5,
            suspendBatterySeconds: current.suspendBatterySeconds
        })
    }

    function selectedScreenTimeoutMinutes() {
        const dpms = Number(IdlePowerState.config.dpmsSeconds ?? 0)
        if (dpms <= 0) return 0
        if (dpms <= 150) return 2
        if (dpms <= 360) return 5
        if (dpms <= 720) return 10
        return 15
    }

    function applyBatterySuspendMinutes(minutes) {
        const current = IdlePowerState.config
        IdlePowerState.saveConfig({
            enabled: current.enabled,
            dimSeconds: current.dimSeconds,
            dimPercent: current.dimPercent,
            lockSeconds: current.lockSeconds,
            dpmsSeconds: current.dpmsSeconds,
            suspendBatterySeconds: minutes > 0 ? minutes * 60 : 0
        })
    }

    function selectedBatterySuspendMinutes() {
        const sec = Number(IdlePowerState.config.suspendBatterySeconds ?? 0)
        if (sec <= 0) return 0
        if (sec <= 600) return 7
        if (sec <= 1200) return 15
        return 30
    }

    Flickable {
        id: paneScroll
        anchors.fill: parent
        clip: true
        contentWidth: width
        contentHeight: studioColumn.implicitHeight + 16

        WheelKinetic { scrollTarget: paneScroll }

        Column {
            id: studioColumn
            width: parent.width
            spacing: root.themeColors.spacingTokens.xl

            // Header segmented pill + live status pill
            RowLayout {
                width: parent.width
                height: 32
                spacing: root.themeColors.spacingTokens.sm

                Rectangle {
                    Layout.preferredWidth: tabRow.implicitWidth + 6
                    Layout.preferredHeight: 30
                    radius: 15
                    color: root.themeColors.withAlpha(root.themeColors.backgroundOpaque, 0.56)
                    border.width: 1
                    border.color: root.themeColors.glassBorderSubtle

                    Row {
                        id: tabRow
                        anchors.centerIn: parent
                        spacing: 2

                        Repeater {
                            model: [
                                { id: "display", label: I18n.t("display_energy.tab.display") },
                                { id: "energy", label: I18n.t("display_energy.tab.energy") }
                            ]
                            delegate: Rectangle {
                                id: tabBtn
                                required property var modelData
                                readonly property bool selected: root.studioSection === modelData.id
                                width: tabLbl.implicitWidth + 18
                                height: 24
                                radius: 12
                                color: selected
                                       ? root.themeColors.surfaceElevated
                                       : (tabHover.hovered ? root.cCardHover : "transparent")
                                border.width: selected ? 1 : 0
                                border.color: root.themeColors.glassBorderSubtle

                                Text {
                                    id: tabLbl
                                    anchors.centerIn: parent
                                    text: tabBtn.modelData.label
                                    color: tabBtn.selected ? root.cForeground : root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.spotlightKeycapFontSize
                                    font.weight: tabBtn.selected ? Font.DemiBold : Font.Medium
                                }

                                HoverHandler { id: tabHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: root.switchSection(tabBtn.modelData.id) }
                            }
                        }
                    }
                }

                Item { Layout.fillWidth: true }

                Rectangle {
                    visible: root.bat?.ready === true
                    Layout.preferredWidth: statusBadgeRow.implicitWidth + 18
                    Layout.preferredHeight: 28
                    radius: 14
                    color: root.cCard
                    border.width: 1
                    border.color: root.cBorder

                    Row {
                        id: statusBadgeRow
                        anchors.centerIn: parent
                        spacing: 6

                        TablerIcon {
                            width: 14
                            height: 14
                            anchors.verticalCenter: parent.verticalCenter
                            iconName: root.charging ? "bolt" : (PowerProfileState.isExtraLowPower ? "leaf" : "battery")
                            iconColor: root.charging ? root.cGreen : (root.pct <= 15 ? root.cRed : root.cAccent)
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: Math.round(root.pct) + "% · " + PowerProfileState.activeLabel
                            color: root.cForeground
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            font.weight: Font.DemiBold
                        }
                    }
                }
            }

            // =================================================================
            // ABA 1: TELA & CONFORTO
            // =================================================================
            GridLayout {
                visible: root.studioSection === "display"
                width: parent.width
                columns: root.wideLayout ? 2 : 1
                columnSpacing: root.themeColors.spacingTokens.xxl
                rowSpacing: root.themeColors.spacingTokens.xl

                Column {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.alignment: Qt.AlignTop
                    spacing: root.themeColors.spacingTokens.xl

                    // Card: Brilho & Luz Noturna
                    Rectangle {
                        width: parent.width
                        height: displaySectionCol.implicitHeight + 32
                        radius: root.themeColors.radiusLg
                        color: root.cCard
                        border.width: 1
                        border.color: root.cBorder

                        Column {
                            id: displaySectionCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 16
                            spacing: root.themeColors.spacingTokens.lg

                            Text {
                                text: I18n.t("display_energy.brightness_night")
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: Font.Bold
                                font.letterSpacing: 0.6
                            }

                            SliderRow {
                                visible: root.brightnessAvailable
                                width: parent.width
                                theme: root.themeColors
                                tablerIcon: "sun"
                                minimum: 1
                                maximum: 100
                                dragMaximum: 100
                                value: root.brightnessValue
                                valueText: root.brightnessValue + "%"
                                available: root.brightnessAvailable && !brightnessAction.busy
                                onValueRequested: function(v) {
                                    brightnessAction.run(["set", String(Math.round(v))])
                                }
                            }

                            SettingToggleRow {
                                width: parent.width
                                theme: root.themeColors
                                showSurface: false
                                tablerIcon: "bar-moon"
                                iconColor: NightLightState.nightLightEnabled ? root.cYellow : root.cSecondary
                                title: I18n.t("display_energy.night_light")
                                description: NightLightState.nightLightEnabled
                                    ? ("Ativa agora (" + NightLightState.currentTemp + "K) · Pôr do sol " + NightLightState.sunset)
                                    : ("Desligada · Próximo pôr às " + NightLightState.sunset)
                                checked: NightLightState.nightLightEnabled
                                onToggleRequested: function(val) { NightLightState.setEnabled(val) }
                            }
                        }
                    }

                    // Card: Projeção / Monitores (Hyprland)
                    Rectangle {
                        visible: DisplayProjectionState.supported && DisplayProjectionState.options.length > 0
                        width: parent.width
                        height: projCol.implicitHeight + 32
                        radius: root.themeColors.radiusLg
                        color: root.cCard
                        border.width: 1
                        border.color: root.cBorder

                        Column {
                            id: projCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 16
                            spacing: root.themeColors.spacingTokens.lg

                            Text {
                                text: I18n.t("display_energy.projection")
                                color: root.cSecondary
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.meta
                                font.weight: Font.Bold
                                font.letterSpacing: 0.6
                            }

                            Row {
                                width: parent.width
                                spacing: root.themeColors.spacingTokens.sm

                                Repeater {
                                    model: DisplayProjectionState.options
                                    delegate: Rectangle {
                                        id: projBtn
                                        required property var modelData
                                        readonly property bool selected: Boolean(modelData.selected)
                                        width: (parent.width - root.themeColors.spacingTokens.sm * (Math.max(1, DisplayProjectionState.options.length) - 1)) / Math.max(1, DisplayProjectionState.options.length)
                                        height: 36
                                        radius: root.themeColors.radiusMd
                                        color: selected
                                               ? root.themeColors.withAlpha(root.cAccent, 0.16)
                                               : (projHov.hovered ? root.themeColors.glassHoverSurface : root.themeColors.glassCardSurface)
                                        border.width: 1
                                        border.color: selected ? root.cAccent : root.themeColors.borderRegular

                                        Text {
                                            anchors.centerIn: parent
                                            width: parent.width - 12
                                            horizontalAlignment: Text.AlignHCenter
                                            text: String(projBtn.modelData.title ?? "")
                                            color: projBtn.selected ? root.cForeground : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.caption
                                            font.weight: projBtn.selected ? Font.DemiBold : Font.Medium
                                            elide: Text.ElideRight
                                        }

                                        HoverHandler { id: projHov; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            enabled: !DisplayProjectionState.busy
                                            onTapped: DisplayProjectionState.applyMode(projBtn.modelData.id)
                                        }
                                    }
                                }
                            }

                            Text {
                                visible: DisplayProjectionState.error.length > 0
                                width: parent.width
                                text: DisplayProjectionState.error
                                color: root.cRed
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                elide: Text.ElideRight
                            }
                        }
                    }
                }

                // Card: Inatividade & Suspensão automática
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.alignment: Qt.AlignTop
                    height: idleCol.implicitHeight + 32
                    radius: root.themeColors.radiusLg
                    color: root.cCard
                    border.width: 1
                    border.color: root.cBorder

                    Column {
                        id: idleCol
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 16
                        spacing: root.themeColors.spacingTokens.lg

                        Text {
                            text: I18n.t("display_energy.idle_lock")
                            color: root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            font.weight: Font.Bold
                            font.letterSpacing: 0.6
                        }

                        SettingToggleRow {
                            width: parent.width
                            theme: root.themeColors
                            showSurface: false
                            tablerIcon: "clock"
                            title: I18n.t("display_energy.manage_idle")
                            description: I18n.t("display_energy.manage_idle_desc")
                            checked: Boolean(IdlePowerState.config.enabled)
                            onToggleRequested: function(val) {
                                const cur = IdlePowerState.config
                                IdlePowerState.saveConfig({
                                    enabled: val,
                                    dimSeconds: cur.dimSeconds,
                                    dimPercent: cur.dimPercent,
                                    lockSeconds: cur.lockSeconds,
                                    dpmsSeconds: cur.dpmsSeconds,
                                    suspendBatterySeconds: cur.suspendBatterySeconds
                                })
                            }
                        }

                        RowLayout {
                            visible: Boolean(IdlePowerState.config.enabled)
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.sm

                            Text {
                                text: I18n.t("display_energy.lock_dpms")
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.body
                                Layout.fillWidth: true
                            }

                            Row {
                                spacing: 4
                                Repeater {
                                    model: [
                                        { min: 0, label: I18n.t("common.never") },
                                        { min: 2, label: "2m" },
                                        { min: 5, label: "5m" },
                                        { min: 10, label: "10m" },
                                        { min: 15, label: "15m" }
                                    ]
                                    delegate: Rectangle {
                                        id: screenChoice
                                        required property var modelData
                                        readonly property bool selected: root.selectedScreenTimeoutMinutes() === modelData.min
                                        width: screenChoiceLbl.implicitWidth + 16
                                        height: 26
                                        radius: 13
                                        color: selected
                                               ? root.themeColors.withAlpha(root.cAccent, 0.18)
                                               : (scHov.hovered ? root.themeColors.glassHoverSurface : root.themeColors.glassCardSurface)
                                        border.width: 1
                                        border.color: selected ? root.cAccent : root.themeColors.borderRegular

                                        Text {
                                            id: screenChoiceLbl
                                            anchors.centerIn: parent
                                            text: screenChoice.modelData.label
                                            color: screenChoice.selected ? root.cForeground : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.caption
                                            font.weight: screenChoice.selected ? Font.DemiBold : Font.Medium
                                        }

                                        HoverHandler { id: scHov; cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: root.applyScreenTimeoutMinutes(screenChoice.modelData.min) }
                                    }
                                }
                            }
                        }

                        RowLayout {
                            visible: Boolean(IdlePowerState.config.enabled)
                            width: parent.width
                            spacing: root.themeColors.spacingTokens.sm

                            Text {
                                text: I18n.t("display_energy.suspend_battery")
                                color: root.cForeground
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.body
                                Layout.fillWidth: true
                            }

                            Row {
                                spacing: 4
                                Repeater {
                                    model: [
                                        { min: 0, label: I18n.t("common.never") },
                                        { min: 7, label: "7m" },
                                        { min: 15, label: "15m" },
                                        { min: 30, label: "30m" }
                                    ]
                                    delegate: Rectangle {
                                        id: suspendChoice
                                        required property var modelData
                                        readonly property bool selected: root.selectedBatterySuspendMinutes() === modelData.min
                                        width: suspChoiceLbl.implicitWidth + 16
                                        height: 26
                                        radius: 13
                                        color: selected
                                               ? root.themeColors.withAlpha(root.cAccent, 0.18)
                                               : (suHov.hovered ? root.themeColors.glassHoverSurface : root.themeColors.glassCardSurface)
                                        border.width: 1
                                        border.color: selected ? root.cAccent : root.themeColors.borderRegular

                                        Text {
                                            id: suspChoiceLbl
                                            anchors.centerIn: parent
                                            text: suspendChoice.modelData.label
                                            color: suspendChoice.selected ? root.cForeground : root.cSecondary
                                            font.family: root.themeColors.fontFamily
                                            font.pixelSize: root.themeColors.typeTokens.caption
                                            font.weight: suspendChoice.selected ? Font.DemiBold : Font.Medium
                                        }

                                        HoverHandler { id: suHov; cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: root.applyBatterySuspendMinutes(suspendChoice.modelData.min) }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // =================================================================
            // ABA 2: ENERGIA & AUTOMAÇÕES OPT-IN
            // =================================================================
            GridLayout {
                visible: root.studioSection === "energy"
                width: parent.width
                columns: root.wideLayout ? 2 : 1
                columnSpacing: root.themeColors.spacingTokens.xxl
                rowSpacing: root.themeColors.spacingTokens.xl

                Column {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.alignment: Qt.AlignTop
                    spacing: root.themeColors.spacingTokens.xl

                    // Card 1: Controles imediatos (Perfil, CPU Boost, Limite manual)
                    Rectangle {
                        width: parent.width
                        height: directEnergyCol.implicitHeight + 32
                        radius: root.themeColors.radiusLg
                        color: root.cCard
                        border.width: 1
                        border.color: root.cBorder

                        Column {
                            id: directEnergyCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 16
                            spacing: root.themeColors.spacingTokens.lg

                            RowLayout {
                                width: parent.width
                                spacing: root.themeColors.spacingTokens.sm

                                Text {
                                    text: I18n.t("display_energy.perf_battery")
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                    font.weight: Font.Bold
                                    font.letterSpacing: 0.6
                                }

                                Item { Layout.fillWidth: true }

                                Text {
                                    visible: root.bat?.ready === true
                                    text: (root.watts > 0 ? root.watts.toFixed(1) + " W · " : "")
                                          + root.formatRemaining(root.secondsRemaining)
                                          + (root.healthVisible ? (" · Saúde " + Math.round(root.healthPercentage) + "%") : "")
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                }
                            }

                            PowerProfileSelector {
                                width: parent.width
                                theme: root.themeColors
                                profiles: PowerProfileState.profiles
                                activeProfile: PowerProfileState.activeProfile
                                available: PowerProfileState.available
                                busy: PowerProfileState.busy
                                onProfileRequested: function(p) { PowerProfileState.setProfile(p) }
                            }

                            SettingToggleRow {
                                visible: Boolean(cpuBoostState.result.data?.available)
                                width: parent.width
                                theme: root.themeColors
                                showSurface: false
                                tablerIcon: "bolt"
                                iconColor: Boolean(cpuBoostState.result.data?.enabled) ? root.cAccent : root.cSecondary
                                title: I18n.t("display_energy.cpu_boost_now")
                                description: Boolean(cpuBoostState.result.data?.enabled)
                                    ? "Turbo ativo para picos de processamento"
                                    : "Turbo desativado (menos calor e consumo)"
                                checked: Boolean(cpuBoostState.result.data?.enabled)
                                onToggleRequested: function(enabled) {
                                    cpuBoostAction.run(["set", enabled ? "on" : "off"])
                                }
                            }

                            Column {
                                visible: Boolean(chargeLimitState.result.data?.available)
                                width: parent.width
                                spacing: root.themeColors.spacingTokens.xs

                                Text {
                                    text: I18n.t("display_energy.manual_charge_limit")
                                    color: root.cForeground
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.body
                                    font.weight: Font.DemiBold
                                }

                                PowerProfileSelector {
                                    width: parent.width
                                    theme: root.themeColors
                                    profiles: [
                                        { id: "80", label: I18n.t("battery.limit_eco"), icon: "network-shield" },
                                        { id: "100", label: I18n.t("battery.limit_travel"), icon: "bolt" }
                                    ]
                                    activeProfile: String(chargeLimitState.result.data?.limit ?? "")
                                    available: Boolean(chargeLimitState.result.data?.available ?? true)
                                    busy: chargeLimitAction.busy
                                    onProfileRequested: function(mode) {
                                        chargeLimitAction.run(["set", mode])
                                    }
                                }
                            }

                            Text {
                                visible: PowerProfileState.error.length > 0 || cpuBoostAction.error.length > 0 || chargeLimitAction.error.length > 0
                                width: parent.width
                                text: PowerProfileState.error || cpuBoostAction.error || chargeLimitAction.error
                                color: root.cRed
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                wrapMode: Text.WordWrap
                            }
                        }
                    }

                    // Card 3: Avançado (Suspensão profunda deep sleep, recolhido por padrão)
                    Rectangle {
                        visible: PowerProfileState.memSleepSupported
                        width: parent.width
                        height: advCol.implicitHeight + 28
                        radius: root.themeColors.radiusLg
                        color: root.cCard
                        border.width: 1
                        border.color: root.cBorder

                        Column {
                            id: advCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 14
                            spacing: root.themeColors.spacingTokens.sm

                            Item {
                                width: parent.width
                                height: 28

                                Text {
                                    anchors.left: parent.left
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: (root.advancedExpanded ? "▾ " : "▸ ") + "Avançado (kernel / suspensão)"
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.caption
                                    font.weight: Font.DemiBold
                                }

                                Text {
                                    anchors.right: parent.right
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: PowerProfileState.memSleepActive.length > 0
                                          ? ("Ativo: " + PowerProfileState.memSleepActive)
                                          : ""
                                    color: root.cSecondary
                                    font.family: root.themeColors.fontFamily
                                    font.pixelSize: root.themeColors.typeTokens.meta
                                }

                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: root.advancedExpanded = !root.advancedExpanded }
                            }

                            SettingToggleRow {
                                visible: root.advancedExpanded || PowerProfileState.preferDeepSleep
                                width: parent.width
                                theme: root.themeColors
                                showSurface: false
                                enabled: !PowerProfileState.policyBusy
                                tablerIcon: "power-sleep"
                                iconColor: PowerProfileState.preferDeepSleep ? root.cYellow : root.cSecondary
                                title: I18n.t("display_energy.prefer_deep")
                                description: "Economiza mais bateria em repouso, mas pode falhar ao despertar em alguns hardwares"
                                checked: PowerProfileState.preferDeepSleep
                                onToggleRequested: function(enabled) {
                                    PowerProfileState.setSystemPolicy(
                                        PowerProfileState.acProfileSwitch,
                                        PowerProfileState.restoreChargeLimit80,
                                        enabled
                                    )
                                }
                            }
                        }
                    }
                }

                // Card 2: Automações opt-in
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.alignment: Qt.AlignTop
                    implicitHeight: autoEnergyCol.implicitHeight + 32
                    height: autoEnergyCol.implicitHeight + 32
                    radius: root.themeColors.radiusLg
                    color: root.cCard
                    border.width: 1
                    border.color: root.cBorder

                    Column {
                        id: autoEnergyCol
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 16
                        spacing: root.themeColors.spacingTokens.sm

                        Text {
                            text: I18n.t("display_energy.automations")
                            color: root.cSecondary
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.meta
                            font.weight: Font.Bold
                            font.letterSpacing: 0.6
                        }

                        Rectangle {
                            visible: PowerProfileState.conflictService.length > 0
                            width: parent.width
                            height: conflictText.implicitHeight + 14
                            radius: root.themeColors.radiusMd
                            color: root.themeColors.withAlpha(root.cYellow, 0.14)
                            border.width: 1
                            border.color: root.themeColors.withAlpha(root.cYellow, 0.45)

                            Text {
                                id: conflictText
                                anchors.fill: parent
                                anchors.margins: 7
                                text: PowerProfileState.conflictService + " detectado: automações de AC/bateria aqui podem conflitar com ele."
                                color: root.cYellow
                                font.family: root.themeColors.fontFamily
                                font.pixelSize: root.themeColors.typeTokens.caption
                                wrapMode: Text.WordWrap
                            }
                        }

                        SettingToggleRow {
                            width: parent.width
                            theme: root.themeColors
                            showSurface: false
                            enabled: !PowerProfileState.policyBusy
                            tablerIcon: "bolt"
                            title: I18n.t("display_energy.auto_profile")
                            description: "Economia fora da tomada e Equilibrado ao conectar (serviço do sistema)"
                            checked: PowerProfileState.acProfileSwitch
                            onToggleRequested: function(enabled) {
                                PowerProfileState.setSystemPolicy(
                                    enabled,
                                    PowerProfileState.restoreChargeLimit80,
                                    PowerProfileState.preferDeepSleep
                                )
                            }
                        }

                        SettingToggleRow {
                            width: parent.width
                            theme: root.themeColors
                            showSurface: false
                            enabled: !PowerProfileState.policyBusy
                            tablerIcon: "leaf"
                            iconColor: PowerProfileState.autoUltraEcoEnabled ? root.cGreen : root.cSecondary
                            title: I18n.t("display_energy.auto_ultra_eco")
                            description: "Limita CPU/GPU, reduz blur/animações e ajusta brilho para 40% em bateria crítica"
                            checked: PowerProfileState.autoUltraEcoEnabled
                            onToggleRequested: function(enabled) {
                                PowerProfileState.setUserAutomation(
                                    enabled,
                                    PowerProfileState.restoreCpuBoostOnLogin
                                )
                            }
                        }

                        SettingToggleRow {
                            visible: PowerProfileState.chargeLimitSupported
                            width: parent.width
                            theme: root.themeColors
                            showSurface: false
                            enabled: !PowerProfileState.policyBusy
                            tablerIcon: "network-shield"
                            title: I18n.t("display_energy.auto_restore_limit")
                            description: "Retorna para 75–80% após desconectar de uma carga 100%"
                            checked: PowerProfileState.restoreChargeLimit80
                            onToggleRequested: function(enabled) {
                                PowerProfileState.setSystemPolicy(
                                    PowerProfileState.acProfileSwitch,
                                    enabled,
                                    PowerProfileState.preferDeepSleep
                                )
                            }
                        }

                        SettingToggleRow {
                            visible: Boolean(cpuBoostState.result.data?.available)
                            width: parent.width
                            theme: root.themeColors
                            showSurface: false
                            enabled: !PowerProfileState.policyBusy
                            tablerIcon: "gauge"
                            title: I18n.t("display_energy.auto_restore_boost")
                            description: "Reaplica sua última preferência de boost no login"
                            checked: PowerProfileState.restoreCpuBoostOnLogin
                            onToggleRequested: function(enabled) {
                                PowerProfileState.setUserAutomation(
                                    PowerProfileState.autoUltraEcoEnabled,
                                    enabled
                                )
                            }
                        }

                        Text {
                            visible: PowerProfileState.anySystemPolicyEnabled
                                && !PowerProfileState.powerServiceActive
                                && !PowerProfileState.policyBusy
                                && PowerProfileState.policyError.length === 0
                            width: parent.width
                            text: I18n.t("display_energy.policy_service_warning")
                            color: root.cYellow
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            wrapMode: Text.WordWrap
                        }

                        Text {
                            visible: PowerProfileState.policyError.length > 0
                            width: parent.width
                            text: PowerProfileState.policyError
                            color: root.cRed
                            font.family: root.themeColors.fontFamily
                            font.pixelSize: root.themeColors.typeTokens.caption
                            wrapMode: Text.WordWrap
                        }
                    }
                }
            }
        }
    }
}

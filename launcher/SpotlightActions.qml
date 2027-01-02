import QtQuick
import Quickshell
import qs.services

// Etapa 1 do fatiamento do Spotlight: construção das ações de `:`.
// O Spotlight continua dono da janela, da consulta, da filtragem,
// da seleção, da execução e dos atalhos; este módulo só monta os itens.
QtObject {
    id: root

    required property var palette

    readonly property color cPink: palette.pink
    readonly property color cYellow: palette.yellow
    readonly property color cGreen: palette.green
    readonly property color cCyan: palette.cyan
    readonly property color cOrange: palette.orange
    readonly property color cRed: palette.red
    readonly property color cSecondary: palette.offWhite

    function configCategories() {
        const themeName = ThemeState.currentPalette?.name ?? ThemeState.currentTheme
        const nlStatus = NightLightState.nightLightEnabled
            ? (NightLightState.active ? I18n.t("spotlight.action.nl_active", { temp: NightLightState.currentTemp }) : I18n.t("spotlight.action.nl_auto_day"))
            : I18n.t("spotlight.action.nl_off")
        const activeProfileId = String(PowerProfileState.activeProfile ?? "")
        const pLabel = activeProfileId === "performance" ? I18n.t("spotlight.action.perf")
            : activeProfileId === "balanced" ? I18n.t("spotlight.action.balanced")
            : activeProfileId === "power-saver" ? I18n.t("spotlight.action.saver")
            : activeProfileId === "extra-low-power" ? I18n.t("spotlight.action.ultra_eco")
            : (PowerProfileState.activeLabel || I18n.t("spotlight.action.balanced"))
        const idleStatus = IdleState.inhibited ? I18n.t("spotlight.action.idle_inhibited") : I18n.t("spotlight.action.idle_default")

        return [
            {
                kind: "config_category",
                prefix: ":tema ",
                section: I18n.t("spotlight.action.sec_studio"),
                title: I18n.t("spotlight.action.cat_theme"),
                subtitle: I18n.t("spotlight.action.cat_theme_sub", { theme: themeName }),
                aliases: ["tema", "theme", "barra", "bar", "workspaces", "cores", "colors", "wallpaper"],
                icon: "󰔎",
                tablerIcon: "palette",
                color: root.cPink
            },
            {
                kind: "config_category",
                prefix: ":tela ",
                section: I18n.t("spotlight.action.sec_studio"),
                title: I18n.t("spotlight.action.cat_display"),
                subtitle: I18n.t("spotlight.action.cat_display_sub", { nl: nlStatus, profile: pLabel, idle: idleStatus }),
                aliases: ["tela", "screen", "display", "luz", "nightlight", "energia", "energy", "bateria", "battery", "brilho", "brightness", "eco"],
                icon: "󰛨",
                tablerIcon: "bar-sun",
                color: root.cYellow
            },
            {
                kind: "config_category",
                prefix: ":containers ",
                section: I18n.t("spotlight.action.sec_studio"),
                title: I18n.t("spotlight.action.cat_containers"),
                subtitle: I18n.t("spotlight.action.cat_containers_sub"),
                aliases: ["containers", "container", "distrobox", "podman", "docker", "box"],
                icon: "󰆦",
                tablerIcon: "package",
                color: root.cCyan
            },
            {
                kind: "config_category",
                prefix: ":captura ",
                section: I18n.t("spotlight.action.sec_utilities"),
                title: I18n.t("spotlight.action.cat_capture"),
                subtitle: I18n.t("spotlight.action.cat_capture_sub"),
                aliases: ["captura", "capture", "screenshot", "print", "gravar", "record", "qr"],
                icon: "󰄡",
                tablerIcon: "crop",
                color: root.cCyan
            },
            {
                kind: "config_category",
                prefix: ":conectividade ",
                section: I18n.t("spotlight.action.sec_utilities"),
                title: I18n.t("spotlight.action.cat_connectivity"),
                subtitle: I18n.t("spotlight.action.cat_connectivity_sub"),
                aliases: ["connectivity", "conectividade", "conexoes", "bluetooth", "bt", "rede", "network", "wifi", "vpn", "parear", "pair", "dispositivos bluetooth"],
                icon: "󰂯",
                tablerIcon: "bluetooth",
                color: root.cCyan
            },
            {
                kind: "config_category",
                prefix: ":sistema ",
                section: I18n.t("spotlight.action.sec_system"),
                title: I18n.t("spotlight.action.cat_system"),
                subtitle: I18n.t("spotlight.action.cat_system_sub"),
                aliases: ["sistema", "system", "sessao", "session", "bloquear", "lock", "suspender", "suspend", "desligar", "poweroff", "reiniciar", "reboot"],
                icon: "󰒓",
                tablerIcon: "bar-settings",
                color: root.cOrange
            }
        ]
    }

    function themeActions() {
        const wpPickItem = {
            kind: "wp_pick",
            title: I18n.t("spotlight.action.wp_pick"),
            subtitle: I18n.t("spotlight.action.wp_pick_sub"),
            icon: "󰈔",
            tablerIcon: "photo",
            color: root.cPink
        }
        const wpRandomItem = {
            kind: "wp_random",
            title: I18n.t("spotlight.action.wp_random"),
            subtitle: I18n.t("spotlight.action.wp_random_sub"),
            icon: "",
            tablerIcon: "bar-refresh",
            color: root.cGreen
        }
        const cycleItem = {
            kind: "theme_cycle",
            title: I18n.t("spotlight.action.theme_cycle"),
            subtitle: I18n.t("spotlight.action.theme_cycle_sub", { name: ThemeState.currentPalette?.name ?? ThemeState.currentTheme }),
            icon: "󰔎",
            tablerIcon: "palette",
            color: root.cPink
        }
        const sortedList = (ThemeState.themesList ?? []).slice().sort((a, b) => (a.name ?? "").localeCompare(b.name ?? "", undefined, { sensitivity: "base" }))
        const themeList = sortedList.map(t => {
            const isCurrent = (t.id === ThemeState.currentTheme)
            let sub = t.category === "light" ? I18n.t("spotlight.action.theme_light") : I18n.t("spotlight.action.theme_dark")
            if (isCurrent) {
                const adapters = ThemeState.syncedAdapters ?? {}
                const kitty = adapters.kitty ? "Kitty ✓" : "Kitty –"
                const hl = adapters.hyprland ? "Hyprland ✓" : "Hyprland –"
                const lk = adapters.hyprlock ? "Hyprlock ✓" : "Hyprlock –"
                sub += I18n.t("spotlight.action.theme_active_meta", { kitty: kitty, hl: hl, lk: lk })
            } else {
                sub += I18n.t("spotlight.action.theme_apply_meta")
            }
            return {
                kind: "theme_select",
                themeId: t.id,
                accent: t.accent,
                title: t.name + (isCurrent ? "  ✓" : ""),
                subtitle: sub,
                icon: "󰔎",
                tablerIcon: "palette",
                color: t.accent ?? root.cPink
            }
        })
        return [wpPickItem, wpRandomItem, cycleItem].concat(themeList)
    }

    function nightlightActions() {
        return [
            {
                kind: "nightlight_toggle",
                title: NightLightState.nightLightEnabled ? I18n.t("spotlight.action.nl_turn_off") : I18n.t("spotlight.action.nl_turn_on"),
                subtitle: NightLightState.nightLightEnabled
                    ? I18n.t("spotlight.action.nl_on_sub", { city: NightLightState.city.length > 0 ? NightLightState.city : I18n.t("spotlight.action.nl_solar"), temp: NightLightState.currentTemp })
                    : I18n.t("spotlight.action.nl_off_sub", { city: NightLightState.city.length > 0 ? NightLightState.city : I18n.t("spotlight.action.nl_climate"), sunset: NightLightState.sunset }),
                icon: NightLightState.nightLightEnabled ? "󰛨" : "󰛩",
                tablerIcon: "bar-moon",
                color: root.cYellow
            },
            {
                kind: "nightlight_set",
                val: true,
                title: I18n.t("spotlight.action.nl_on_now"),
                subtitle: I18n.t("spotlight.action.nl_on_now_sub"),
                icon: "󰛨",
                tablerIcon: "bar-moon",
                color: root.cYellow
            },
            {
                kind: "nightlight_set",
                val: false,
                title: I18n.t("spotlight.action.nl_turn_off"),
                subtitle: I18n.t("spotlight.action.nl_turn_off_sub"),
                icon: "󰛩",
                tablerIcon: "bar-sun",
                color: root.cYellow
            }
        ]
    }

    function energyActions() {
        const curProfile = PowerProfileState.activeProfile
        const activeSuffix = I18n.t("spotlight.action.active_suffix")
        return [
            {
                kind: "idle_toggle",
                title: IdleState.inhibited ? I18n.t("spotlight.action.idle_allow") : I18n.t("spotlight.action.idle_inhibit"),
                subtitle: IdleState.inhibited
                    ? I18n.t("spotlight.action.idle_allow_sub")
                    : I18n.t("spotlight.action.idle_inhibit_sub"),
                icon: IdleState.inhibited ? "󰅶" : "󰾪",
                tablerIcon: "bar-coffee",
                color: IdleState.inhibited ? root.cGreen : root.cSecondary
            },
            {
                kind: "power_profile",
                profile: "performance",
                title: I18n.t("spotlight.action.perf") + (curProfile === "performance" ? "  ✓" : ""),
                subtitle: I18n.t("spotlight.action.perf_sub") + (curProfile === "performance" ? activeSuffix : ""),
                icon: "󰓅",
                tablerIcon: "bolt",
                color: root.cGreen
            },
            {
                kind: "power_profile",
                profile: "balanced",
                title: I18n.t("spotlight.action.balanced") + (curProfile === "balanced" ? "  ✓" : ""),
                subtitle: I18n.t("spotlight.action.balanced_sub") + (curProfile === "balanced" ? activeSuffix : ""),
                icon: "󰾆",
                tablerIcon: "gauge",
                color: root.cGreen
            },
            {
                kind: "power_profile",
                profile: "power-saver",
                title: I18n.t("spotlight.action.saver") + (curProfile === "power-saver" ? "  ✓" : ""),
                subtitle: I18n.t("spotlight.action.saver_sub") + (curProfile === "power-saver" ? activeSuffix : ""),
                icon: "󰌪",
                tablerIcon: "leaf",
                color: root.cGreen
            },
            {
                kind: "power_profile",
                profile: "extra-low-power",
                title: I18n.t("spotlight.action.ultra_eco") + (curProfile === "extra-low-power" ? "  ✓" : ""),
                subtitle: I18n.t("spotlight.action.ultra_eco_sub") + (curProfile === "extra-low-power" ? activeSuffix : ""),
                icon: "󰌪",
                tablerIcon: "leaf",
                color: root.cGreen
            }
        ]
    }

    function connectionActions() {
        void I18n.language
        return [
            {
                kind: "config_category",
                prefix: ":conectividade ",
                title: I18n.t("spotlight.action.bt_title"),
                subtitle: I18n.t("spotlight.action.bt_subtitle"),
                aliases: ["Bluetooth", "Configurações Bluetooth", "Dispositivos Bluetooth", "Parear dispositivo", "Bluetooth settings", "Bluetooth devices", "Pair device", "Connectivity", "Conectividade"],
                icon: "󰂯",
                tablerIcon: "bluetooth",
                color: root.cCyan
            },
            {
                kind: "app_exec",
                command: ["pwvucontrol"],
                title: I18n.t("spotlight.action.audio_mixer"),
                subtitle: I18n.t("spotlight.action.audio_mixer_sub"),
                icon: "󰕾",
                tablerIcon: "bar-volume",
                color: root.cCyan
            }
        ]
    }

    function systemActionsList() {
        return [
            {
                kind: "system_info",
                title: I18n.t("spotlight.action.sysinfo"),
                subtitle: I18n.t("spotlight.action.sysinfo_sub"),
                icon: "󰍹",
                tablerIcon: "device-desktop",
                color: root.cOrange
            },
            {
                kind: "restart_quickshell",
                title: I18n.t("spotlight.action.restart_qs"),
                subtitle: I18n.t("spotlight.action.restart_qs_sub"),
                icon: "󰑓",
                tablerIcon: "bar-refresh",
                color: root.cOrange
            },
            {
                kind: "app_exec",
                command: [Quickshell.shellDir + "/scripts/open-terminal.sh", "--", "htop"],
                title: I18n.t("spotlight.action.sysmon"),
                subtitle: I18n.t("spotlight.action.sysmon_sub"),
                icon: "󰍹",
                tablerIcon: "bar-cpu",
                color: root.cOrange
            }
        ]
    }

    function captureActions() {
        const items = [
            {
                kind: "system",
                title: I18n.t("spotlight.action.capture_area"),
                subtitle: I18n.t("spotlight.action.capture_area_sub"),
                icon: "󰹑",
                tablerIcon: "crop",
                color: root.cCyan,
                command: [Quickshell.shellDir + "/scripts/screenshot.sh", "area"]
            },
            {
                kind: "system",
                title: I18n.t("spotlight.action.capture_area_edit"),
                subtitle: I18n.t("spotlight.action.capture_area_edit_sub"),
                icon: "󰏫",
                tablerIcon: "bar-tool",
                color: root.cCyan,
                command: [Quickshell.shellDir + "/scripts/screenshot-edit.sh", "area"]
            },
            {
                kind: "system",
                title: I18n.t("spotlight.action.edit_last_shot"),
                subtitle: I18n.t("spotlight.action.edit_last_shot_sub"),
                icon: "󰋩",
                tablerIcon: "photo",
                color: root.cCyan,
                command: [Quickshell.shellDir + "/scripts/screenshot-edit.sh", "last"]
            }
        ]
        if (ScreenRecordingState.recording) {
            const elapsed = ScreenRecordingState.elapsedText.length > 0
                ? ScreenRecordingState.elapsedText
                : "0:00"
            items.push({
                kind: "screen_recording_stop",
                title: I18n.t("spotlight.action.record_stop"),
                subtitle: I18n.t("spotlight.action.record_stop_sub", { elapsed: elapsed }),
                icon: "󰓛",
                tablerIcon: "player-stop",
                color: root.cRed
            })
        } else {
            items.push(
                {
                    kind: "system",
                    title: I18n.t("spotlight.action.record_screen"),
                    subtitle: I18n.t("spotlight.action.record_screen_sub"),
                    icon: "󰕧",
                    tablerIcon: "bar-record",
                    color: root.cCyan,
                    command: ["python3", "-B", Quickshell.shellDir + "/scripts/screen-recording.py", "start", "screen"]
                },
                {
                    kind: "system",
                    title: I18n.t("spotlight.action.record_audio"),
                    subtitle: I18n.t("spotlight.action.record_audio_sub"),
                    icon: "󰕾",
                    tablerIcon: "microphone",
                    color: root.cCyan,
                    command: ["python3", "-B", Quickshell.shellDir + "/scripts/screen-recording.py", "start", "screen", "--audio"]
                }
            )
        }
        items.push({
            kind: "system",
            title: I18n.t("spotlight.action.qr_scan"),
            subtitle: I18n.t("spotlight.action.qr_scan_sub"),
            icon: "󰄡",
            tablerIcon: "network-qr",
            color: root.cCyan,
            command: [Quickshell.shellDir + "/scripts/scan-qr.sh"]
        })
        return items
    }

    function sessionActions() {
        return [
            {
                kind: "system",
                title: I18n.t("spotlight.action.lock"),
                subtitle: I18n.t("spotlight.action.lock_sub"),
                icon: "󰌾",
                tablerIcon: "bar-lock",
                color: root.cRed,
                command: [Quickshell.shellDir + "/scripts/session-action.sh", "lock"]
            },
            {
                kind: "system",
                title: I18n.t("spotlight.action.suspend"),
                subtitle: I18n.t("spotlight.action.suspend_sub"),
                icon: "󰤄",
                tablerIcon: "bar-moon",
                color: root.cRed,
                command: [Quickshell.shellDir + "/scripts/session-action.sh", "suspend"]
            },
            {
                kind: "system",
                title: I18n.t("spotlight.action.logout"),
                subtitle: I18n.t("spotlight.action.logout_sub"),
                icon: "󰗼",
                tablerIcon: "logout",
                color: root.cRed,
                command: [Quickshell.shellDir + "/scripts/session-action.sh", "logout"]
            },
            {
                kind: "system",
                title: I18n.t("spotlight.action.reboot"),
                subtitle: I18n.t("spotlight.action.reboot_sub"),
                icon: "󰜉",
                tablerIcon: "bar-refresh",
                color: root.cRed,
                command: [Quickshell.shellDir + "/scripts/session-action.sh", "reboot"]
            },
            {
                kind: "system",
                title: I18n.t("spotlight.action.poweroff"),
                subtitle: I18n.t("spotlight.action.poweroff_sub"),
                icon: "󰐥",
                tablerIcon: "power",
                color: root.cRed,
                command: [Quickshell.shellDir + "/scripts/session-action.sh", "poweroff"]
            }
        ]
    }

    function containerShortcutActions() {
        return [
            {
                kind: "spotlight_route",
                prefix: ":containers ",
                title: I18n.t("spotlight.action.containers_route"),
                subtitle: I18n.t("spotlight.action.containers_route_sub"),
                aliases: ["container", "containers", "distrobox", "podman", "docker", "distroshelf", "box"],
                icon: "󰆦",
                tablerIcon: "package",
                color: root.cCyan
            }
        ]
    }

    function withSection(items, sectionName) {
        return (items ?? []).map(function(item) {
            return Object.assign({ section: sectionName }, item)
        })
    }

    function allSettingsActions() {
        return [].concat(
            withSection(themeActions(), I18n.t("spotlight.action.sec_appearance")),
            withSection(nightlightActions(), I18n.t("spotlight.action.sec_nightlight")),
            withSection(energyActions(), I18n.t("spotlight.action.sec_energy")),
            withSection(connectionActions(), I18n.t("spotlight.action.sec_connections")),
            withSection(captureActions(), I18n.t("spotlight.action.sec_capture")),
            withSection(systemActionsList(), I18n.t("spotlight.action.sec_system")),
            withSection(sessionActions(), I18n.t("spotlight.action.sec_session")),
            withSection(containerShortcutActions(), I18n.t("spotlight.action.sec_containers"))
        )
    }
}

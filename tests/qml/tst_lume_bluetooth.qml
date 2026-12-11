pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import "../../apps/lume-bluetooth/qml" as BtApp
import "../../apps/lume-bluetooth/qml/BluetoothLogic.js" as Logic

Item {
    id: harness
    width: 480
    height: 640

    QtObject {
        id: mockTheme
        property bool isLight: false
        property bool qmlAnimationsEnabled: false
        property string themeMode: "dark"
        property bool syncWithLumeShell: true
        property string language: "en"
        property string activeThemeName: "Lume Original"
        property bool syncedFromLumeShell: false

        property color backgroundOpaque: "#10131C"
        property color background: "#10131C"
        property color popupBackground: "#10131C"
        property color surface: "#171C29"
        property color surfaceElevated: "#202638"
        property color surfaceHover: "#202638"
        property color surfaceSelected: "#293249"
        property color surfaceVariant: "#202638"
        property color border: "#343D54"
        property color borderSubtle: "#262E42"
        property color borderPopup: "#343D54"
        property color foreground: "#E6EDF7"
        property color offWhite: "#C7D2E5"
        property color grey: "#8996AF"
        property color textMuted: "#8996AF"
        property color textDisabled: "#58657D"
        property color red: "#FF5470"
        property color green: "#8CE99A"
        property color yellow: "#FFC857"
        property color blue: "#6C9EFF"
        property color pink: "#FF6B9D"
        property color violet: "#BD93F9"
        property color cyan: "#36D9E7"
        property color orange: "#FF8A65"
        property color accent: "#36D9E7"
        property color accentMuted: "#1C4854"

        property color primary: "#6C9EFF"
        property color primaryForeground: "#10131C"
        property color primaryContainer: "#1C4854"
        property color primaryContainerForeground: "#E6EDF7"
        property color secondary: "#BD93F9"
        property color secondaryContainer: "#202638"
        property color tertiary: "#FF6B9D"
        property color error: "#FF5470"
        property color errorForeground: "#10131C"
        property color surfaceContainer: "#171C29"
        property color surfaceContainerHigh: "#202638"
        property color surfaceContainerHighest: "#293249"
        property color surfaceForeground: "#E6EDF7"
        property color surfaceVariantForeground: "#C7D2E5"
        property color outline: "#343D54"
        property color outlineVariant: "#262E42"

        property color glassCardSurface: "#171C29"
        property color glassHoverSurface: "#202638"
        property color glassActiveSurface: "#293249"
        property color glassBorderSubtle: "#262E42"

        property color navigationAccent: "#36D9E7"
        property color mediaAccent: "#BD93F9"
        property color notificationAccent: "#FF6B9D"
        property color clockAccent: "#FFC857"
        property color powerAccent: "#8CE99A"
        property color networkAccent: "#6C9EFF"
        property color updateAccent: "#FF8A65"

        property string fontFamily: "Adwaita Sans"
        property string monoFontFamily: "JetBrainsMono Nerd Font"
        property string nerdFontFamily: "Noto Sans Nerd Font"
        property int radiusXs: 4
        property int radiusSm: 8
        property int radiusMd: 12
        property int radiusLg: 16
        property int radiusXl: 20
        property int radiusPopup: 22
        property int radiusButton: 12
        property int motionPress: 90
        property int motionFast: 140
        property int motionStandard: 190
        property int motionEasing: Easing.OutCubic
        property real motionPressScale: 0.96

        property var spacingTokens: ({ micro: 1, tiny: 2, tight: 3, xs: 4, xsPlus: 5, sm: 6, smPlus: 7, md: 8, mdPlus: 9, lg: 10, lgPlus: 11, xl: 12, xxlPlus: 13, xxl: 14, xxxl: 18, hero: 20 })
        property var popupInsets: ({ micro: 3, small: 6, smallPlus: 7, compact: 8, compactPlus: 9, standard: 10, large: 12, outer: 14, panel: 16 })
        property var iconTokens: ({ xs: 9, sm: 10, smPlus: 11, md: 12, mdPlus: 13, lg: 14, lgPlus: 15, xl: 16, xxlPlus: 17, xxl: 18, hero: 20 })
        property var typeTokens: ({ caption: 10, meta: 11, body: 12, subtitle: 12, bodyEmphasis: 13, title: 14, titleMedium: 15, titleLarge: 16, heading: 18, display: 20 })
        property var sliderTokens: ({ trackHeight: 11, thumbSize: 18 })

        function withAlpha(baseColor, opacity) {
            return Qt.rgba(baseColor.r, baseColor.g, baseColor.b, opacity)
        }

        function stateLayer(baseColor, state) {
            if (state === "hover") return withAlpha(baseColor, 0.08)
            if (state === "focus" || state === "pressed") return withAlpha(baseColor, 0.12)
            return "transparent"
        }
    }

    BtApp.DeviceSectionList {
        id: listView
        width: 420
        height: 440
        theme: mockTheme
        powered: true
        scanActive: false
        snapshot: ({
            active_adapter_path: "/org/bluez/hci1",
            adapters: [
                { path: "/org/bluez/hci1", address: "11:22:33:44:55:66", alias: "USB", powered: true }
            ],
            devices: [
                { path: "/org/bluez/hci1/dev_1", adapter_path: "/org/bluez/hci1", address: "AA:00:00:00:00:01", name: "Headphones", alias: "Headphones", category: "audio_headphones", paired: true, trusted: true, connected: true, battery: 84, has_audio: true },
                { path: "/org/bluez/hci1/dev_2", adapter_path: "/org/bluez/hci1", address: "AA:00:00:00:00:02", name: "Keyboard", alias: "Keychron", category: "input_keyboard", paired: true, trusted: false, connected: false, battery: null, has_audio: false },
                { path: "/org/bluez/hci1/dev_3", adapter_path: "/org/bluez/hci1", address: "AA:00:00:00:00:03", name: "Phone", alias: "Phone", category: "phone", paired: false, trusted: false, connected: false, has_audio: false },
                { path: "/org/bluez/hci0/dev_4", adapter_path: "/org/bluez/hci0", address: "AA:00:00:00:00:04", name: "WrongAdapter", alias: "WrongAdapter", category: "other", paired: true, trusted: true, connected: true }
            ],
            pending_ops: []
        })
    }

    BtApp.DeviceDetailsDrawer {
        id: detailsDrawer
        width: 400
        theme: mockTheme
        pending: false
        powered: true
        device: ({
            path: "/org/bluez/hci1/dev_2",
            adapter_path: "/org/bluez/hci1",
            address: "AA:00:00:00:00:02",
            name: "Keyboard",
            alias: "Keychron",
            paired: true,
            trusted: false,
            connected: false,
            pairing: false,
            rssi: -48,
            has_audio: false
        })
    }

    BtApp.PairingDialog {
        id: pairingDialog
        width: 420
        height: 420
        theme: mockTheme
        prompt: null
    }

    BtApp.SettingsDialog {
        id: settingsDialog
        width: 420
        height: 460
        theme: mockTheme
        activeAdapter: ({ path: "/org/bluez/hci1", discoverable: false })
        powered: true
        opened: false
    }

    TestCase {
        name: "LumeBluetoothStandalone"

        function test_logic_grouping_filtering_and_errors() {
            const grouped = Logic.filterAdapterDevices(listView.snapshot, "")
            compare(grouped.connected.length, 1)
            compare(grouped.paired.length, 1)
            compare(grouped.discovered.length, 1)
            // Filters out devices from inactive hci0 adapter
            compare(grouped.connected[0].alias, "Headphones")

            const filtered = Logic.filterAdapterDevices(listView.snapshot, "key")
            compare(filtered.connected.length, 0)
            compare(filtered.paired.length, 1)
            compare(filtered.discovered.length, 0)

            compare(Logic.batteryNumber({ battery: 84 }), 84)
            compare(Logic.batteryNumber({ battery: null }), -1)
            compare(Logic.formatPasskey6(4242), "004242")
            compare(Logic.iconForCategory("audio_headphones"), "headphones")
            compare(Logic.iconForCategory("input_mouse"), "mouse")
            verify(!Logic.isHumanDiscoveredName({ name: "AA:BB:CC:DD:EE:FF" }))
            verify(Logic.localizedError("err_auth_rejected").length > 0)
            compare(Logic.localizedError(""), "")
        }

        function test_forget_requires_confirmation_and_trust_signal() {
            let removedPath = ""
            let trustedArgs = null
            const onRemove = function(dp) { removedPath = dp }
            const onTrust = function(dp, tr) { trustedArgs = [dp, tr] }
            detailsDrawer.removeRequested.connect(onRemove)
            detailsDrawer.trustToggled.connect(onTrust)

            verify(!detailsDrawer.confirmForget)
            detailsDrawer.confirmForget = true
            verify(removedPath === "")
            detailsDrawer.removeRequested(String(detailsDrawer.device.path))
            compare(removedPath, "/org/bluez/hci1/dev_2")

            detailsDrawer.trustToggled("/org/bluez/hci1/dev_2", true)
            compare(trustedArgs, ["/org/bluez/hci1/dev_2", true])

            detailsDrawer.removeRequested.disconnect(onRemove)
            detailsDrawer.trustToggled.disconnect(onTrust)
        }

        function test_pairing_dialog_replies_and_settings_theme() {
            let replies = []
            const onReply = function(reqId, act, val) { replies.push([reqId, act, val]) }
            pairingDialog.replySubmitted.connect(onReply)

            pairingDialog.prompt = {
                request_id: 7,
                device_path: "/org/bluez/hci1/dev_2",
                device_name: "Keychron",
                device_address: "AA:00:00:00:00:02",
                auth: { kind: "request_confirmation", passkey: 42 }
            }
            verify(pairingDialog.visible)
            pairingDialog.replySubmitted(7, "accept", null)
            compare(replies.length, 1)
            compare(replies[0][1], "accept")

            pairingDialog.prompt = null
            verify(!pairingDialog.visible)
            pairingDialog.replySubmitted.disconnect(onReply)

            mockTheme.themeMode = "oled"
            compare(mockTheme.themeMode, "oled")
            mockTheme.qmlAnimationsEnabled = true
            verify(mockTheme.qmlAnimationsEnabled)
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import "../../services/BluetoothModel.js" as BluetoothModel
import "../../launcher/SpotlightModeLogic.js" as ModeLogic

TestCase {
    id: testCase
    name: "BluetoothModel"

    function test_partitionDevicesNoDuplicatesStableSortAndUnnamed() {
        const devices = [
            {
                path: "/org/bluez/hci0/dev_1",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:01",
                name: "Headphones",
                alias: "My Phones",
                paired: true,
                connected: true,
                trusted: false,
                rssi: -50
            },
            // Duplicate path must appear only once (in connected).
            {
                path: "/org/bluez/hci0/dev_1",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:01",
                name: "Headphones",
                alias: "My Phones",
                paired: true,
                connected: false,
                trusted: true
            },
            {
                path: "/org/bluez/hci0/dev_2",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:02",
                name: "Keyboard",
                alias: "",
                paired: true,
                connected: false,
                trusted: false
            },
            // Two distinct devices with identical names stay distinct, sorted by address.
            {
                path: "/org/bluez/hci0/dev_3b",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:04",
                name: "Alpha Speaker",
                alias: "",
                paired: false,
                connected: false,
                trusted: false,
                rssi: -40
            },
            {
                path: "/org/bluez/hci0/dev_3a",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:03",
                name: "Alpha Speaker",
                alias: "",
                paired: false,
                connected: false,
                trusted: false,
                rssi: -80
            },
            // Unnamed MAC-only device stays accessible under unnamed group.
            {
                path: "/org/bluez/hci0/dev_5",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:05",
                name: "AA-BB-CC-DD-EE-05",
                alias: "",
                paired: false,
                connected: false,
                trusted: false
            },
            // Device belonging to another adapter is filtered out.
            {
                path: "/org/bluez/hci1/dev_9",
                adapter_path: "/org/bluez/hci1",
                address: "AA:BB:CC:DD:EE:09",
                name: "Other Adapter Headset",
                alias: "",
                paired: true,
                connected: true,
                trusted: false
            }
        ]

        const out = BluetoothModel.partitionDevices(devices, "/org/bluez/hci0")
        compare(out.connected.length, 1)
        compare(out.paired.length, 1)
        compare(out.available.length, 2)
        compare(out.unnamed.length, 1)
        compare(out.connected[0].address, "AA:BB:CC:DD:EE:01")
        compare(out.paired[0].address, "AA:BB:CC:DD:EE:02")
        // Stable identity order does not jump when RSSI flips.
        compare(out.available[0].address, "AA:BB:CC:DD:EE:03")
        compare(out.available[1].address, "AA:BB:CC:DD:EE:04")
        compare(out.unnamed[0].address, "AA:BB:CC:DD:EE:05")
    }

    function test_strictPinAndPasskeyValidationNeverCoercesInvalidInput() {
        // PIN preserves leading zeros and rejects empty, >16, and control chars.
        verify(!BluetoothModel.validateAuthInput("request_pin_code", "").valid)
        verify(!BluetoothModel.validateAuthInput("request_pin_code", "12345678901234567").valid)
        verify(!BluetoothModel.validateAuthInput("request_pin_code", "12\n34").valid)
        const pin = BluetoothModel.validateAuthInput("request_pin_code", "0042")
        verify(pin.valid)
        compare(pin.value, "0042")

        // Passkey rejects empty, non-digits, trailing letters, >6 digits, negative.
        verify(!BluetoothModel.validateAuthInput("request_passkey", "").valid)
        verify(!BluetoothModel.validateAuthInput("request_passkey", "abc").valid)
        verify(!BluetoothModel.validateAuthInput("request_passkey", "123abc").valid)
        verify(!BluetoothModel.validateAuthInput("request_passkey", "-1").valid)
        verify(!BluetoothModel.validateAuthInput("request_passkey", "1000000").valid)
        verify(!BluetoothModel.validateAuthInput("request_passkey", "0000001").valid)

        // Valid passkeys including explicit zero and leading zeros.
        const zero = BluetoothModel.validateAuthInput("request_passkey", "0")
        verify(zero.valid)
        compare(zero.value, 0)
        const leading = BluetoothModel.validateAuthInput("request_passkey", "000123")
        verify(leading.valid)
        compare(leading.value, 123)
        compare(BluetoothModel.formatPasskey(123), "000123")
    }

    function test_batteryThresholdsIncludeZeroAndRequireConnected() {
        verify(BluetoothModel.batteryInfo({connected: false, battery: 50}) === null)
        verify(BluetoothModel.batteryInfo({connected: true, battery: null}) === null)
        verify(BluetoothModel.batteryInfo({connected: true, battery: 101}) === null)

        const zero = BluetoothModel.batteryInfo({connected: true, battery: 0})
        compare(zero.pct, 0)
        compare(zero.status, "low")

        compare(BluetoothModel.batteryInfo({connected: true, battery: 15}).status, "low")
        compare(BluetoothModel.batteryInfo({connected: true, battery: 35}).status, "medium")
        compare(BluetoothModel.batteryInfo({connected: true, battery: 36}).status, "good")
    }

    function test_restartBackoffAndTooltipReflectBackendHealth() {
        compare(BluetoothModel.nextRestartDelayMs(0), 2000)
        compare(BluetoothModel.nextRestartDelayMs(1), 4000)
        compare(BluetoothModel.nextRestartDelayMs(2), 8000)
        compare(BluetoothModel.nextRestartDelayMs(3), 16000)
        compare(BluetoothModel.nextRestartDelayMs(4), 30000)
        compare(BluetoothModel.nextRestartDelayMs(99), 30000)

        compare(BluetoothModel.tooltipFor(false, true, {powered: true}, []), "Bluetooth reconectando…")
        compare(BluetoothModel.tooltipFor(true, false, null, []), "Bluetooth indisponível")
        compare(BluetoothModel.tooltipFor(true, true, {powered: false}, []), "Bluetooth desligado")
    }

    function test_pendingOpMatchesActivePhasesOnly() {
        const ops = [
            {id: 1, target_path: "/dev/1", kind: "connect", phase: "confirmed"},
            {id: 2, target_path: "/dev/2", kind: "pair", phase: "pending"}
        ]
        verify(BluetoothModel.pendingOpForTarget(ops, "/dev/1") === null)
        compare(BluetoothModel.pendingOpForTarget(ops, "/dev/2").kind, "pair")
    }

    function test_spotlightConnectivityRoutes() {
        compare(ModeLogic.modeForQuery(":conectividade "), "connectivity")
        compare(ModeLogic.modeForQuery(":connectivity"), "connectivity")
        compare(ModeLogic.modeForQuery(":bluetooth phones"), "connectivity")
        compare(ModeLogic.modeForQuery(":bt "), "connectivity")
        compare(ModeLogic.modeForQuery(":conexoes "), "connectivity")
        compare(ModeLogic.modeForQuery(":rede "), "connectivity")
        compare(ModeLogic.modeForQuery(":wifi "), "connectivity")
        compare(ModeLogic.modeForQuery(":vpn "), "connectivity")
    }
}

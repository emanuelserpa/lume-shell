pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import "../../services/BluetoothModel.js" as BluetoothModel
import "../../launcher/SpotlightModeLogic.js" as ModeLogic

TestCase {
    id: testCase
    name: "BluetoothModel"

    function test_partitionDevicesNoDuplicatesAndAdapterScoped() {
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
            {
                path: "/org/bluez/hci0/dev_3",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:03",
                name: "Weak Speaker",
                alias: "",
                paired: false,
                connected: false,
                trusted: false,
                rssi: -80
            },
            {
                path: "/org/bluez/hci0/dev_4",
                adapter_path: "/org/bluez/hci0",
                address: "AA:BB:CC:DD:EE:04",
                name: "Strong Mouse",
                alias: "",
                paired: false,
                connected: false,
                trusted: false,
                rssi: -45
            },
            // Unnamed MAC-only device is hidden from discovery list.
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
        compare(out.connected[0].address, "AA:BB:CC:DD:EE:01")
        compare(out.paired[0].address, "AA:BB:CC:DD:EE:02")
        // Available sorted by RSSI descending.
        compare(out.available[0].address, "AA:BB:CC:DD:EE:04")
        compare(out.available[1].address, "AA:BB:CC:DD:EE:03")
    }

    function test_batteryThresholdsIncludeZeroAndRequireConnected() {
        verify(BluetoothModel.batteryInfo({connected: false, battery: 50}) === null)
        verify(BluetoothModel.batteryInfo({connected: true, battery: null}) === null)
        verify(BluetoothModel.batteryInfo({connected: true, battery: 101}) === null)

        const zero = BluetoothModel.batteryInfo({connected: true, battery: 0})
        compare(zero.pct, 0)
        compare(zero.status, "low")

        const low = BluetoothModel.batteryInfo({connected: true, battery: 15})
        compare(low.status, "low")

        const med = BluetoothModel.batteryInfo({connected: true, battery: 35})
        compare(med.status, "medium")

        const good = BluetoothModel.batteryInfo({connected: true, battery: 36})
        compare(good.status, "good")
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
        compare(ModeLogic.modeForQuery(":rede "), "actions")
    }
}

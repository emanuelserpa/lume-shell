import QtQuick
import QtTest
import Quickshell.Io
import NetworkStateUnderTest 1.0

TestCase {
    id: testCase
    name: "NetworkState"
    property var statusQuery
    property var scanQuery

    function init() {
        statusQuery = findChild(NetworkState, "network-state-query")
        scanQuery = findChild(NetworkState, "network-scan-query")
        verify(statusQuery !== null && scanQuery !== null)
        statusQuery.cancel()
        scanQuery.cancel()
        wait(10)
        NetworkState.activeHolders = ({})
        NetworkState.wifiScanLoading = false
        ProcessFixtureState.networkStartupFailure = false
        ProcessFixtureState.networkStatusExitCode = 0
        statusQuery.startupTimeoutMs = 2000
        ProcessFixtureState.networkStatusResponse = { ok: true, wifi_enabled: true, active_type: "none" }
        ProcessFixtureState.networkScanResponse = { ok: true, networks: [] }
        ProcessFixtureState.networkStatusRequests = 0
        ProcessFixtureState.networkScanRequests = 0
    }

    function cleanup() {
        statusQuery.cancel()
        scanQuery.cancel()
        NetworkState.activeHolders = ({})
        ProcessFixtureState.networkStartupFailure = false
    }

    function test_statusFailureAndRecovery_data() {
        return [{ tag: "NetworkManager unavailable", response: { ok: false, error: "D-Bus unavailable" } },
                { tag: "invalid JSON", response: "invalid" },
                { tag: "bounded query timed out", response: "", exitCode: 124 }]
    }

    function test_statusFailureAndRecovery(data) {
        ProcessFixtureState.networkStatusResponse = data.response
        ProcessFixtureState.networkStatusExitCode = data.exitCode ?? 0
        NetworkState.refreshState()
        tryCompare(statusQuery, "running", false)
        verify(!NetworkState.wifiStateReady)
        verify(NetworkState.statusError.length > 0)
        compare(NetworkState.popupData.status, "error")
        ProcessFixtureState.networkStatusResponse = { ok: true, wifi_enabled: true }
        ProcessFixtureState.networkStatusExitCode = 0
        NetworkState.refreshState()
        tryCompare(statusQuery, "running", false)
        verify(NetworkState.wifiStateReady)
        compare(NetworkState.statusError, "")
        verify(NetworkState.wifiEnabled)
    }

    function test_failedStartupIsReportedAndCanRecover() {
        ProcessFixtureState.networkStartupFailure = true
        statusQuery.startupTimeoutMs = 40
        NetworkState.refreshState()
        tryCompare(statusQuery, "running", false)
        verify(!NetworkState.wifiStateReady)
        verify(NetworkState.statusError.length > 0)
        ProcessFixtureState.networkStartupFailure = false
        NetworkState.refreshState()
        tryCompare(statusQuery, "running", false)
        verify(NetworkState.wifiStateReady)
    }

    function test_scanFailureEndsLoadingAndCanRecover() {
        ProcessFixtureState.networkScanResponse = { ok: false, error: "Scan failed" }
        NetworkState.refreshScan()
        verify(NetworkState.wifiScanLoading)
        tryCompare(NetworkState, "wifiScanLoading", false)
        verify(NetworkState.scanError.length > 0)
        ProcessFixtureState.networkScanResponse = { ok: true, networks: [{ ssid: "A" }] }
        NetworkState.refreshScan()
        tryCompare(NetworkState, "wifiScanLoading", false)
        compare(NetworkState.scanError, "")
        compare(NetworkState.networks.length, 1)
    }

    function test_sharedHoldersChangePollingWithoutScanning() {
        compare(statusQuery.interval, 8000)
        NetworkState.setActiveHolder("popup", true)
        NetworkState.setActiveHolder("spotlight", true)
        compare(statusQuery.interval, 2000)
        NetworkState.setActiveHolder("popup", false)
        compare(statusQuery.interval, 2000)
        NetworkState.refreshState()
        tryCompare(statusQuery, "running", false)
        compare(ProcessFixtureState.networkScanRequests, 0)
        NetworkState.setActiveHolder("spotlight", false)
        compare(statusQuery.interval, 8000)
        NetworkState.refreshScan()
        tryCompare(scanQuery, "running", false)
        compare(ProcessFixtureState.networkScanRequests, 1)
    }
}

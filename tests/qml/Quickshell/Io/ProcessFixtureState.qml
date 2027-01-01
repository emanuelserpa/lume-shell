pragma Singleton
import QtQuick

QtObject {
    property var lastWorkspaceSave: null
    property var networkStatusResponse: ({ ok: true, wifi_enabled: true, active_type: "none" })
    property var networkScanResponse: ({ ok: true, networks: [] })
    property bool networkStartupFailure: false
    property int networkStatusExitCode: 0
    property int networkStatusRequests: 0
    property int networkScanRequests: 0
    property real glassAlpha: 0.68
    property bool glassBlur: true
    property var glassCommands: []
    property var shellBlurCalls: []
    property bool shellBlurFailure: false
    property int glassDelayMs: 30
}

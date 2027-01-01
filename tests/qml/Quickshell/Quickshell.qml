pragma Singleton
import QtQuick

QtObject {
    readonly property string shellDir: "/test-shell"
    property var lastProcessCommand: []
    property var environment: ({})
    function env(name) { return String(environment[name] ?? "") }
}

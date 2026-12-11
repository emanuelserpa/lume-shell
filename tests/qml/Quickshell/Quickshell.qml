pragma Singleton
import QtQuick

QtObject {
    readonly property string shellDir: "/test-shell"
    property var lastProcessCommand: []
}

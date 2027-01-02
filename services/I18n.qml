pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import "i18n/I18nLogic.js" as I18nLogic

Item {
    id: root
    visible: false
    width: 0
    height: 0

    readonly property string stateFilePath: ShellPaths.stateFile("language.json")
    readonly property string systemLocaleName: Qt.locale().name

    property string preference: "auto"
    property string persistedPreference: ""
    property string savingValue: ""
    property string pendingSaveValue: ""
    property bool loaded: false
    property string error: ""

    readonly property string language: I18nLogic.resolveLanguage(root.preference, root.systemLocaleName)
    readonly property var locale: Qt.locale(root.language)
    readonly property var options: [
        { id: "auto", label: root.t("settings.language.auto") },
        { id: "pt_BR", label: root.t("settings.language.pt_BR") },
        { id: "en_US", label: root.t("settings.language.en_US") }
    ]

    function t(key, params) {
        return I18nLogic.translate(root.language, key, params)
    }

    function applyConfigText(raw) {
        let next = "auto"
        try {
            const parsed = JSON.parse(String(raw ?? ""))
            if (parsed && typeof parsed === "object")
                next = I18nLogic.normalizePreference(parsed.language)
        } catch (err) {
            next = "auto"
        }
        root.preference = next
        root.persistedPreference = next
        root.loaded = true
    }

    function setPreference(value) {
        const next = I18nLogic.normalizePreference(value)
        const settled = root.loaded
            && !saveProc.running
            && root.pendingSaveValue.length === 0
            && root.error.length === 0
            && root.persistedPreference === next
        if (settled)
            return
        root.preference = next
        root.error = ""
        root.pendingSaveValue = next
        if (!saveProc.running)
            root.flushSave()
    }

    function flushSave() {
        const value = root.pendingSaveValue
        if (value.length === 0)
            return
        root.pendingSaveValue = ""
        root.savingValue = value
        saveProc.command = [
            "python3", "-B", "-c",
            "import json, os, sys; p, v = sys.argv[1], sys.argv[2]; "
            + "os.makedirs(os.path.dirname(p), exist_ok=True); "
            + "tmp = p + '.tmp'\n"
            + "with open(tmp, 'w', encoding='utf-8') as f:\n"
            + "    json.dump({'language': v}, f)\n"
            + "    f.write('\\n')\n"
            + "    f.flush()\n"
            + "    os.fsync(f.fileno())\n"
            + "os.replace(tmp, p)",
            root.stateFilePath,
            value
        ]
        saveProc.running = true
    }

    FileView {
        id: configFile
        path: root.stateFilePath
        watchChanges: true
        printErrors: false
        onLoaded: {
            if (saveProc.running || root.pendingSaveValue.length > 0)
                return
            root.applyConfigText(configFile.text())
        }
        onLoadFailed: {
            if (!saveProc.running && root.pendingSaveValue.length === 0)
                root.persistedPreference = root.preference
            root.loaded = true
        }
        onFileChanged: {
            if (saveProc.running || root.pendingSaveValue.length > 0)
                return
            configFile.reload()
        }
    }

    Process {
        id: saveProc
        onExited: function(exitCode) {
            const written = root.savingValue
            root.savingValue = ""
            if (exitCode === 0) {
                root.persistedPreference = written
                root.error = ""
            } else {
                root.error = root.t("settings.language.save_error")
            }
            if (root.pendingSaveValue.length > 0)
                Qt.callLater(root.flushSave)
        }
    }
}

pragma ComponentBehavior: Bound

import QtQuick
import QtTest
import "../../launcher" as Launcher

TestCase {
    id: testCase
    name: "SpotlightRanking"

    Component {
        id: rankingFactory
        Launcher.SpotlightRanking {}
    }

    function test_matchingAppsAndActionsPrecedeMatchingWindows() {
        const ranking = rankingFactory.createObject(testCase)
        const apps = [{id: "app:firefox", kind: "app", provider: "apps", title: "Firefox"}]
        const windows = [{id: "window:firefox", kind: "window", provider: "windows", title: "Firefox"}]
        const actions = [{id: "action:firefox", kind: "system", provider: "commands", title: "Firefox"}]

        const results = ranking.merge("firefox", apps, windows, actions)

        compare(results.length, 3)
        compare(results[0].kind, "app")
        compare(results[1].kind, "system")
        compare(results[2].kind, "window")
        ranking.destroy()
    }

    function testLocalizedBluetoothAliasFindsSettingsAction() {
        const ranking = rankingFactory.createObject(testCase)
        const bluetooth = {
            id: "config_category::conectividade ",
            kind: "config_category",
            prefix: ":conectividade ",
            provider: "commands",
            title: "Conectividade",
            subtitle: "Bluetooth, adaptadores, pareamento e gerenciamento de dispositivos",
            aliases: ["Bluetooth", "Bluetooth settings", "Bluetooth devices", "Pair device", "Configurações Bluetooth", "Dispositivos Bluetooth", "Parear dispositivo", "Connectivity", "Conectividade"]
        }
        const results = ranking.merge("Parear dispositivo", [], [], [bluetooth])
        compare(results.length, 1)
        compare(results[0].id, "config_category::conectividade ")
        ranking.destroy()
    }
}

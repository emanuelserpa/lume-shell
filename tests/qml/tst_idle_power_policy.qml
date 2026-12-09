import QtQuick
import QtTest
import "../../services/IdlePowerPolicy.js" as IdlePolicy

TestCase {
    name: "IdlePowerPolicy"

    function test_defaultsAndNormalizationClampValuesCleanly() {
        const defaults = IdlePolicy.parseConfigText("")
        compare(defaults.enabled, true)
        compare(defaults.dimSeconds, 270)
        compare(defaults.dimPercent, 10)
        compare(defaults.lockSeconds, 300)
        compare(defaults.dpmsSeconds, 305)
        compare(defaults.suspendBatterySeconds, 420)

        const custom = IdlePolicy.parseConfigText(JSON.stringify({
            enabled: false,
            dimSeconds: 0,
            dimPercent: 180,
            lockSeconds: 3,
            dpmsSeconds: -10,
            suspendBatterySeconds: 600
        }))
        compare(custom.enabled, false)
        compare(custom.dimSeconds, 0)
        compare(custom.dimPercent, 100)
        compare(custom.lockSeconds, 10)
        compare(custom.dpmsSeconds, 305)
        compare(custom.suspendBatterySeconds, 600)
    }

    function test_inhibitAndBatterySuspendRules() {
        compare(IdlePolicy.effectiveInhibited(false, false), false)
        compare(IdlePolicy.effectiveInhibited(true, false), true)
        compare(IdlePolicy.effectiveInhibited(false, true), true)

        compare(IdlePolicy.isPluggedPower(true, false, true), false)
        compare(IdlePolicy.isPluggedPower(true, true, false), true)
        compare(IdlePolicy.isPluggedPower(false, false, true), true)

        const cfg = IdlePolicy.parseConfigText("")
        compare(IdlePolicy.shouldSuspendOnIdle(cfg, true), false)
        compare(IdlePolicy.shouldSuspendOnIdle(cfg, false), true)

        const noSuspend = IdlePolicy.parseConfigText('{"suspendBatterySeconds":0}')
        compare(IdlePolicy.shouldSuspendOnIdle(noSuspend, false), false)
    }

    function test_parsesDaemonJsonLinesSafely() {
        compare(IdlePolicy.parseDaemonEvent(""), null)
        compare(IdlePolicy.parseDaemonEvent("not-json"), null)
        compare(IdlePolicy.parseDaemonEvent("{}"), null)

        const evt = IdlePolicy.parseDaemonEvent('{"type":"screensaver_inhibit","active":true,"count":2}')
        compare(evt.type, "screensaver_inhibit")
        compare(evt.active, true)
        compare(evt.count, 2)
    }

    function test_formatsAndDeduplicatesOomKillNotices() {
        compare(IdlePolicy.formatOomKillNotice(null), null)
        compare(IdlePolicy.formatOomKillNotice({ type: "usage" }), null)

        const oomd = IdlePolicy.formatOomKillNotice({
            type: "oom_kill",
            source: "systemd-oomd",
            target: "Stremio",
            reason: "memory-high"
        })
        compare(oomd.appName, "Memória")
        compare(oomd.summary, "Falta de memória evitada")
        verify(oomd.body.indexOf("Stremio") >= 0)
        verify(oomd.body.indexOf("systemd-oomd") >= 0)
        compare(oomd.dedupKey, "stremio")

        const early = IdlePolicy.formatOomKillNotice({
            type: "oom_kill",
            source: "earlyoom",
            target: "Firefox",
            reason: "Low memory"
        })
        verify(early.body.indexOf("Firefox") >= 0)
        verify(early.body.indexOf("earlyoom") >= 0)

        verify(IdlePolicy.isDuplicateOomKill("stremio", 1000, "stremio", 3500))
        verify(!IdlePolicy.isDuplicateOomKill("stremio", 1000, "stremio", 6000))
        verify(!IdlePolicy.isDuplicateOomKill("stremio", 1000, "firefox", 2000))
    }
}

import QtQuick
import QtTest
import "../../services/WorkspacePreferences.js" as WorkspacePrefs

TestCase {
    name: "WorkspacePreferences"

    function test_defaultsAndNormalization() {
        const cfg = WorkspacePrefs.normalizeConfig(null)
        compare(cfg.order, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
        compare(cfg.numberMode, "auto")
        compare(cfg.barPosition, "left")
        compare(cfg.workspaceCount, 10)
        verify(cfg.occupiedOnly)

        const dirty = WorkspacePrefs.normalizeConfig({
            order: [4, 2, 4, "bad", true, 99],
            icons: { "1": "    ", "2": "", "12": "bad" },
            numberMode: "wrong",
            barPosition: "top",
            workspaceCount: 0,
            occupiedOnly: 1
        })
        compare(dirty.order, [4, 2, 1, 3, 5, 6, 7, 8, 9, 10])
        compare(dirty.icons["1"], "")
        verify(dirty.icons["2"] === undefined)
        compare(dirty.numberMode, "auto")
        compare(dirty.barPosition, "left")
        compare(dirty.workspaceCount, 1)
        verify(dirty.occupiedOnly)
    }

    function test_startupEditsMergeWithoutReplacingUnrelatedPreferences() {
        const persisted = {
            order: [4, 3, 2, 1, 5, 6, 7, 8, 9, 10],
            icons: { "1": "" },
            numberMode: "plain",
            barPosition: "right",
            workspaceCount: 6,
            occupiedOnly: false
        }
        const merged = WorkspacePrefs.mergeConfigEdits(persisted, {
            barPosition: "center"
        })
        compare(merged.barPosition, "center")
        compare(merged.order, persisted.order)
        compare(merged.icons, persisted.icons)
        compare(merged.numberMode, persisted.numberMode)
        compare(merged.workspaceCount, persisted.workspaceCount)
        compare(merged.occupiedOnly, persisted.occupiedOnly)
    }

    function test_moveVisibleIdRespectsVisibleBounds() {
        let order = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
        order = WorkspacePrefs.moveVisibleId(order, 5, 1, -1)
        compare(order.slice(0, 5), [1, 2, 3, 4, 5])

        order = WorkspacePrefs.moveVisibleId(order, 5, 5, 1)
        compare(order.slice(0, 5), [1, 2, 3, 4, 5])

        order = WorkspacePrefs.moveVisibleId(order, 5, 2, -1)
        compare(order.slice(0, 5), [2, 1, 3, 4, 5])

        order = WorkspacePrefs.moveVisibleId(order, 5, 2, 1)
        compare(order.slice(0, 5), [1, 2, 3, 4, 5])
    }

    function test_formatLabelAllModes() {
        const base = WorkspacePrefs.defaultConfig()
        compare(WorkspacePrefs.formatLabel(base, 1, "󰖟 ₁"), "󰖟 ₁")
        compare(WorkspacePrefs.formatLabel(base, 7, ""), "7")

        const customAuto = WorkspacePrefs.normalizeConfig({
            icons: { "1": "", "2": "DEV 2" },
            numberMode: "auto"
        })
        compare(WorkspacePrefs.formatLabel(customAuto, 1, "󰖟 ₁"), " ₁")
        compare(WorkspacePrefs.formatLabel(customAuto, 2, " ₂"), "DEV 2")

        const iconOnly = WorkspacePrefs.normalizeConfig({
            icons: { "1": "" },
            numberMode: "icon_only"
        })
        compare(WorkspacePrefs.formatLabel(iconOnly, 1, "󰖟 ₁"), "")
        compare(WorkspacePrefs.formatLabel(iconOnly, 3, "󰭹 ₃"), "󰭹")

        const plainMode = WorkspacePrefs.normalizeConfig({
            icons: { "1": "" },
            numberMode: "plain"
        })
        compare(WorkspacePrefs.formatLabel(plainMode, 1, "󰖟 ₁"), " 1")
    }

    function test_sortWorkspacesAndAdjacentWrap() {
        const ordered = WorkspacePrefs.sortWorkspacesByOrder(
            [{ id: 3 }, { id: 1 }, { id: 2 }, { id: "special" }],
            [2, 3, 1, 4, 5, 6, 7, 8, 9, 10],
            10
        )
        compare(ordered.map(w => w.id), [2, 3, 1, "special"])

        const slots = [{ id: 2 }, { id: 5 }, { id: 1 }]
        compare(WorkspacePrefs.adjacentSlotId(slots, 2, -1), 1)
        compare(WorkspacePrefs.adjacentSlotId(slots, 1, 1), 2)
    }
}

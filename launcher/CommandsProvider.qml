import QtQuick

QtObject {
    function searchShell(command, logic, resultModel, catalog) {
        return resultModel.normalizeAll(logic.commandResult(command), "commands", catalog)
    }

    function scoreActionMatch(item, q, logic, baseScore) {
        const title = logic.normalize(item.title)
        const subtitle = logic.normalize(item.subtitle)
        const prefix = logic.normalize(item.prefix)
        const aliases = (item.aliases ?? []).map(alias => logic.normalize(alias))

        if (prefix.length > 0 && prefix.replace(/^:/, "") === q)
            return baseScore + 300
        if (title === q)
            return baseScore + 260
        if (title.startsWith(q))
            return baseScore + 200
        if (aliases.some(alias => alias === q || alias.startsWith(q)))
            return baseScore + 160
        if (title.includes(q))
            return baseScore + 120
        if (aliases.some(alias => alias.includes(q)))
            return baseScore + 90
        if (subtitle.includes(q) || prefix.includes(q))
            return baseScore + 50
        return 0
    }

    function searchActions(query, actionCatalog, logic, resultModel, catalog) {
        const q = logic.normalize(query)
        if (q.length === 0)
            return resultModel.normalizeAll(actionCatalog.configCategories(), "commands", catalog)
        const ranked = []
        for (const cat of actionCatalog.configCategories()) {
            const score = scoreActionMatch(cat, q, logic, 1000)
            if (score > 0)
                ranked.push({ item: cat, score: score })
        }
        for (const act of actionCatalog.allSettingsActions()) {
            const score = scoreActionMatch(act, q, logic, 100)
            if (score > 0)
                ranked.push({ item: act, score: score })
        }
        ranked.sort((a, b) => b.score - a.score)
        return resultModel.normalizeAll(ranked.map(entry => entry.item), "commands", catalog)
    }
}

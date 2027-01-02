.pragma library

.import "I18nLogic.js" as I18nLogic

var CONDITION_KEYS = {
    "Céu limpo": "weather.cond.clear",
    "Predominantemente limpo": "weather.cond.mainly_clear",
    "Parcialmente nublado": "weather.cond.partly_cloudy",
    "Nublado": "weather.cond.overcast",
    "Nevoeiro": "weather.cond.fog",
    "Nevoeiro com geada": "weather.cond.rime_fog",
    "Garoa fraca": "weather.cond.drizzle_light",
    "Garoa moderada": "weather.cond.drizzle_moderate",
    "Garoa intensa": "weather.cond.drizzle_dense",
    "Garoa congelante fraca": "weather.cond.freezing_drizzle_light",
    "Garoa congelante intensa": "weather.cond.freezing_drizzle_dense",
    "Chuva fraca": "weather.cond.rain_slight",
    "Chuva moderada": "weather.cond.rain_moderate",
    "Chuva forte": "weather.cond.rain_heavy",
    "Chuva congelante fraca": "weather.cond.freezing_rain_light",
    "Chuva congelante forte": "weather.cond.freezing_rain_heavy",
    "Neve fraca": "weather.cond.snow_slight",
    "Neve moderada": "weather.cond.snow_moderate",
    "Neve forte": "weather.cond.snow_heavy",
    "Grãos de neve": "weather.cond.snow_grains",
    "Pancadas de chuva fracas": "weather.cond.rain_showers_slight",
    "Pancadas de chuva": "weather.cond.rain_showers_moderate",
    "Pancadas de chuva fortes": "weather.cond.rain_showers_violent",
    "Pancadas de neve fracas": "weather.cond.snow_showers_slight",
    "Pancadas de neve fortes": "weather.cond.snow_showers_heavy",
    "Trovoadas": "weather.cond.thunderstorm",
    "Trovoadas com granizo": "weather.cond.thunderstorm_hail",
    "Trovoadas fortes com granizo": "weather.cond.thunderstorm_heavy_hail",
    "Condição desconhecida": "weather.cond.unknown",
    "Previsão indisponível": "weather.unavailable"
}

function translateCondition(lang, rawDescription) {
    var desc = String(rawDescription === undefined || rawDescription === null ? "" : rawDescription).trim()
    if (desc.length === 0)
        return I18nLogic.translate(lang, "weather.unavailable")
    var key = CONDITION_KEYS[desc]
    return key ? I18nLogic.translate(lang, key) : desc
}

function formatDayLabel(lang, item, index) {
    if (index === 0)
        return I18nLogic.translate(lang, "weather.today")
    if (index === 1)
        return I18nLogic.translate(lang, "weather.tomorrow")

    var dateStr = String(item && item.date ? item.date : "")
    var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateStr)
    if (m) {
        var dt = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]))
        return I18nLogic.translate(lang, "weather.day_with_date", {
            weekday: I18nLogic.translate(lang, "weather.weekday_" + dt.getDay()),
            day: m[3],
            month: m[2]
        })
    }

    var rawLabel = String(item && item.label ? item.label : "")
    if (rawLabel === "Hoje")
        return I18nLogic.translate(lang, "weather.today")
    if (rawLabel === "Amanhã")
        return I18nLogic.translate(lang, "weather.tomorrow")
    return rawLabel
}

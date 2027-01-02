.pragma library

.import "pt_BR.js" as PtBr
.import "en_US.js" as EnUs

var VALID_PREFERENCES = ["auto", "pt_BR", "en_US"]

function normalizePreference(value) {
    const clean = String(value ?? "").trim()
    return VALID_PREFERENCES.indexOf(clean) >= 0 ? clean : "auto"
}

function resolveLanguage(preference, systemLocaleName) {
    const normalized = normalizePreference(preference)
    if (normalized === "pt_BR" || normalized === "en_US")
        return normalized
    const sys = String(systemLocaleName ?? "").trim().toLowerCase().replace("-", "_")
    return sys.indexOf("pt") === 0 ? "pt_BR" : "en_US"
}

function catalogFor(lang) {
    return lang === "en_US" ? EnUs.STRINGS : PtBr.STRINGS
}

function translate(lang, key, params) {
    const lookupKey = String(key ?? "")
    const primary = catalogFor(lang)
    let text = Object.prototype.hasOwnProperty.call(primary, lookupKey)
        ? primary[lookupKey]
        : (Object.prototype.hasOwnProperty.call(EnUs.STRINGS, lookupKey)
           ? EnUs.STRINGS[lookupKey]
           : (Object.prototype.hasOwnProperty.call(PtBr.STRINGS, lookupKey)
              ? PtBr.STRINGS[lookupKey]
              : lookupKey))
    if (params && typeof params === "object") {
        const keys = Object.keys(params)
        for (let i = 0; i < keys.length; i++) {
            const name = keys[i]
            text = text.split("{" + name + "}").join(String(params[name]))
        }
    }
    return text
}

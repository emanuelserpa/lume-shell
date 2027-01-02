import QtQuick
import QtTest
import "../../services/i18n/I18nLogic.js" as I18nLogic
import "../../services/i18n/WeatherI18n.js" as WeatherI18n

TestCase {
    id: testCase
    name: "I18nLogic"

    function test_normalizePreference() {
        compare(I18nLogic.normalizePreference("auto"), "auto")
        compare(I18nLogic.normalizePreference("pt_BR"), "pt_BR")
        compare(I18nLogic.normalizePreference("en_US"), "en_US")
        compare(I18nLogic.normalizePreference(" en_US "), "en_US")
        compare(I18nLogic.normalizePreference("fr_FR"), "auto")
        compare(I18nLogic.normalizePreference(""), "auto")
        compare(I18nLogic.normalizePreference(null), "auto")
        compare(I18nLogic.normalizePreference(undefined), "auto")
    }

    function test_resolveLanguage() {
        compare(I18nLogic.resolveLanguage("pt_BR", "en_US"), "pt_BR")
        compare(I18nLogic.resolveLanguage("en_US", "pt_BR"), "en_US")
        compare(I18nLogic.resolveLanguage("auto", "pt_BR"), "pt_BR")
        compare(I18nLogic.resolveLanguage("auto", "pt-PT"), "pt_BR")
        compare(I18nLogic.resolveLanguage("auto", "en_GB"), "en_US")
        compare(I18nLogic.resolveLanguage("auto", "fr_FR"), "en_US")
        compare(I18nLogic.resolveLanguage("invalid", "pt_BR"), "pt_BR")
        compare(I18nLogic.resolveLanguage("invalid", "en_US"), "en_US")
    }

    function test_translateAndFallback() {
        compare(I18nLogic.translate("pt_BR", "session.title"), "Sessão")
        compare(I18nLogic.translate("en_US", "session.title"), "Session")
        compare(I18nLogic.translate("pt_BR", "clock.idle_inhibited"), "Tela mantida acesa")
        compare(I18nLogic.translate("en_US", "clock.idle_inhibited"), "Screen kept awake")
        compare(I18nLogic.translate("en_US", "missing.key.example"), "missing.key.example")
        compare(I18nLogic.translate("pt_BR", "missing.key.example"), "missing.key.example")
    }

    function test_interpolation() {
        compare(I18nLogic.translate("en_US", "Hello {name}", { name: "Lume" }), "Hello Lume")
        compare(I18nLogic.translate("pt_BR", "{a} + {a} = {b}", { a: 2, b: 4 }), "2 + 2 = 4")
    }

    function test_weatherI18n() {
        compare(WeatherI18n.translateCondition("pt_BR", "Céu limpo"), "Céu limpo")
        compare(WeatherI18n.translateCondition("en_US", "Céu limpo"), "Clear sky")
        compare(WeatherI18n.translateCondition("en_US", "Previsão indisponível"), "Forecast unavailable")
        compare(WeatherI18n.translateCondition("en_US", ""), "Forecast unavailable")
        compare(WeatherI18n.translateCondition("en_US", "Custom"), "Custom")

        compare(WeatherI18n.formatDayLabel("pt_BR", { date: "2027-01-03" }, 0), "Hoje")
        compare(WeatherI18n.formatDayLabel("en_US", { date: "2027-01-03" }, 0), "Today")
        compare(WeatherI18n.formatDayLabel("en_US", { date: "2027-01-04" }, 1), "Tomorrow")
        compare(WeatherI18n.formatDayLabel("pt_BR", { date: "2027-01-03" }, 2), "Domingo (03/01)")
        compare(WeatherI18n.formatDayLabel("en_US", { date: "2027-01-03" }, 2), "Sunday (01/03)")
        compare(WeatherI18n.formatDayLabel("en_US", { label: "Hoje" }, 2), "Today")
    }
}

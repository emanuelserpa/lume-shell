import QtQuick
import QtTest
import "../../services/i18n/I18nLogic.js" as I18nLogic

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
}

#!/usr/bin/env python3
"""Regression checks for DisplayEnergyPane Spotlight aliases and i18n keys."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DISPLAY_ENERGY_PANE = ROOT / "launcher" / "DisplayEnergyPane.qml"
SPOTLIGHT_ACTIONS = ROOT / "launcher" / "SpotlightActions.qml"
LOCKSCREEN_ISLAND = ROOT / "lockscreen" / "LockscreenIsland.qml"
LOCK_AUTH = ROOT / "lockscreen" / "LockAuth.qml"
LOCK_SURFACE = ROOT / "lockscreen" / "LockSurface.qml"
OSD = ROOT / "osd" / "Osd.qml"
PRINTER = ROOT / "bar" / "Printer.qml"
PRINTER_POPUP = ROOT / "bar" / "PrinterPopup.qml"
WEATHER_CARD = ROOT / "bar" / "WeatherCard.qml"


class TestCodeRabbitI18nFollowups(unittest.TestCase):
    def test_display_energy_aliases_in_select_section(self):
        text = DISPLAY_ENERGY_PANE.read_text(encoding="utf-8")
        match = re.search(
            r"function selectSectionFromQuery\(text\)\s*\{(.*?)\n    \}",
            text,
            re.DOTALL,
        )
        self.assertIsNotNone(match)
        body = match.group(1)
        for alias in (":energia", ":power", ":bateria", ":battery"):
            self.assertIn(f'lower.startsWith("{alias}")', body)
        for alias in (":tela", ":screen", ":luz", ":night", ":display"):
            self.assertIn(f'lower.startsWith("{alias}")', body)

    def test_spotlight_profile_label_uses_active_profile_id(self):
        text = SPOTLIGHT_ACTIONS.read_text(encoding="utf-8")
        self.assertIn("PowerProfileState.activeProfile", text)
        self.assertIn('I18n.t("spotlight.action.balanced")', text)

    def test_lockscreen_island_accessible_name_translated(self):
        text = LOCKSCREEN_ISLAND.read_text(encoding="utf-8")
        self.assertIn('Accessible.name: I18n.t("lock.open_power_options_aria")', text)

    def test_lock_auth_exposes_status_key_without_pt_startswith(self):
        auth_text = LOCK_AUTH.read_text(encoding="utf-8")
        surface_text = LOCK_SURFACE.read_text(encoding="utf-8")
        self.assertIn("property string statusKey:", auth_text)
        self.assertIn("property bool statusIsError:", auth_text)
        self.assertNotIn("startsWith(\"Digital não reconhecida\")", surface_text)
        self.assertIn("I18n.t(root.auth.statusKey)", surface_text)

    def test_osd_stores_label_key_for_live_language_switch(self):
        text = OSD.read_text(encoding="utf-8")
        self.assertIn("property string osdLabelKey:", text)
        self.assertIn("readonly property string osdLabel:", text)
        self.assertIn("I18n.t(root.osdLabelKey)", text)

    def test_printer_translates_structured_states_and_tooltip(self):
        printer_text = PRINTER.read_text(encoding="utf-8")
        popup_text = PRINTER_POPUP.read_text(encoding="utf-8")
        self.assertIn("function buildTooltip(data)", printer_text)
        self.assertIn("graceUnavailable: true", printer_text)
        self.assertIn('I18n.t("bar.printer.state.ready")', popup_text)
        self.assertIn('I18n.t("bar.printer.state.printing")', popup_text)

    def test_weather_card_maps_auto_location_sentinel(self):
        text = WEATHER_CARD.read_text(encoding="utf-8")
        self.assertIn('city === "Localização automática"', text)
        self.assertIn('I18n.t("weather.auto_location")', text)


if __name__ == "__main__":
    unittest.main()

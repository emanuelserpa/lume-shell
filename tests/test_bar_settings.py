import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT_PATH = Path(__file__).resolve().parents[1] / "scripts" / "bar-settings.py"
SPEC = importlib.util.spec_from_file_location("bar_settings", SCRIPT_PATH)
bar_settings = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(bar_settings)


class TestBarSettings(unittest.TestCase):
    def setUp(self):
        self.tempdir = tempfile.TemporaryDirectory()
        self.directory = Path(self.tempdir.name)
        self.file = self.directory / "bar.json"
        self.dir_patch = patch.object(bar_settings, "CONFIG_DIR", self.directory)
        self.file_patch = patch.object(bar_settings, "CONFIG_FILE", self.file)
        self.dir_patch.start()
        self.file_patch.start()

    def tearDown(self):
        self.file_patch.stop()
        self.dir_patch.stop()
        self.tempdir.cleanup()

    def test_default_islands_and_invalid_values_fall_back(self):
        self.assertEqual(bar_settings.read_mode(), "islands")
        self.file.write_text('{"version": 1, "surface": "unknown"}', encoding="utf-8")
        self.assertEqual(bar_settings.read_mode(), "islands")

    def test_all_supported_modes_round_trip(self):
        for mode in ("islands", "continuous", "omarchy", "transparent", "flat"):
            with self.subTest(mode=mode):
                bar_settings.write_mode(mode)
                self.assertEqual(bar_settings.read_mode(), mode)
                self.assertEqual(__import__("json").loads(self.file.read_text()),
                                 {"version": 1, "surface": mode})

    def test_rejects_unknown_mode(self):
        with self.assertRaises(ValueError):
            bar_settings.write_mode("free-layout")

    def test_layout_persistence_and_reset_preserves_surface(self):
        bar_settings.write_mode("omarchy")
        saved = bar_settings.write_layout({
            "left": ["clock", "start"],
            "center": ["workspaces"],
            "right": ["audio", "battery"],
        })
        self.assertEqual(saved["left"][:2], ["clock", "start"])
        self.assertEqual(saved["center"][0], "workspaces")
        self.assertEqual(bar_settings.read_mode(), "omarchy")
        self.assertEqual(bar_settings.read_layout(), saved)

        bar_settings.reset_layout()
        self.assertEqual(bar_settings.read_mode(), "omarchy")
        self.assertEqual(bar_settings.read_layout(), bar_settings.default_layout())

    def test_hidden_modules_and_clock_preferences_round_trip(self):
        layout = bar_settings.write_layout({
            "left": ["start", "workspaces"],
            "center": ["clock"],
            "right": ["audio"],
            "hidden": ["weather", "printer"],
        })
        self.assertIn("weather", layout["hidden"])
        self.assertIn("printer", layout["hidden"])

        saved_clock = bar_settings.write_clock({
            "format24h": False,
            "showSeconds": True,
            "showDate": True,
            "dateFormat": "ddd, dd MMM",
            "showIcons": False,
        })
        self.assertEqual(bar_settings.read_clock(), saved_clock)
        self.assertEqual(bar_settings.read_layout(), layout)

        bar_settings.reset_clock()
        self.assertEqual(bar_settings.read_clock(), bar_settings.default_clock())
        self.assertEqual(bar_settings.read_layout(), layout)


if __name__ == "__main__":
    unittest.main()

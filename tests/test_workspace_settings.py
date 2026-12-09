import importlib.util
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT_PATH = Path(__file__).resolve().parents[1] / "scripts" / "workspace-settings.py"
SPEC = importlib.util.spec_from_file_location("workspace_settings", SCRIPT_PATH)
workspace_settings = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(workspace_settings)


class TestWorkspaceSettings(unittest.TestCase):
    def setUp(self):
        self.tempdir = tempfile.TemporaryDirectory()
        self.directory = Path(self.tempdir.name)
        self.file = self.directory / "workspaces.json"
        self.dir_patch = patch.object(workspace_settings, "CONFIG_DIR", self.directory)
        self.file_patch = patch.object(workspace_settings, "CONFIG_FILE", self.file)
        self.dir_patch.start()
        self.file_patch.start()

    def tearDown(self):
        self.file_patch.stop()
        self.dir_patch.stop()
        self.tempdir.cleanup()

    def test_defaults_when_missing_or_corrupt(self):
        cfg = workspace_settings.read_config()
        self.assertEqual(cfg["order"], list(range(1, 11)))
        self.assertEqual(cfg["icons"], {})
        self.assertEqual(cfg["numberMode"], "auto")
        self.assertEqual(cfg["barPosition"], "left")
        self.assertEqual(cfg["workspaceCount"], 10)
        self.assertTrue(cfg["occupiedOnly"])

        self.file.write_text("{corrupt json", encoding="utf-8")
        self.assertEqual(workspace_settings.read_config(), cfg)

    def test_normalization_sanitizes_duplicates_bounds_and_invalid_enum(self):
        saved = workspace_settings.write_config({
            "order": [3, 1, 3, "bad", True, 99, 0],
            "icons": {"1": "    ", "2": "", "11": "x", "3": "A" * 40},
            "numberMode": "invalid",
            "barPosition": "bottom",
            "workspaceCount": 42,
            "occupiedOnly": 1,
        })

        self.assertEqual(saved["order"], [3, 1, 2, 4, 5, 6, 7, 8, 9, 10])
        self.assertEqual(saved["icons"], {"1": "", "3": "A" * 24})
        self.assertEqual(saved["numberMode"], "auto")
        self.assertEqual(saved["barPosition"], "left")
        self.assertEqual(saved["workspaceCount"], 10)
        self.assertTrue(saved["occupiedOnly"])

        loaded = workspace_settings.read_config()
        self.assertEqual(loaded, saved)
        raw_disk = json.loads(self.file.read_text(encoding="utf-8"))
        self.assertEqual(raw_disk["version"], 1)

    def test_valid_settings_round_trip_and_reset(self):
        for position in ("left", "center", "right"):
            for mode in ("auto", "subscript", "plain", "icon_only"):
                with self.subTest(position=position, mode=mode):
                    workspace_settings.write_config({
                        "order": [2, 1, 3, 4, 5, 6, 7, 8, 9, 10],
                        "icons": {"2": ""},
                        "numberMode": mode,
                        "barPosition": position,
                        "workspaceCount": 6,
                        "occupiedOnly": True,
                    })
                    loaded = workspace_settings.read_config()
                    self.assertEqual(loaded["barPosition"], position)
                    self.assertEqual(loaded["numberMode"], mode)
                    self.assertEqual(loaded["workspaceCount"], 6)
                    self.assertTrue(loaded["occupiedOnly"])
                    self.assertEqual(loaded["icons"], {"2": ""})

        defaults = workspace_settings.reset_config()
        self.assertFalse(self.file.exists())
        self.assertEqual(defaults["barPosition"], "left")
        self.assertEqual(defaults["icons"], {})


if __name__ == "__main__":
    unittest.main()

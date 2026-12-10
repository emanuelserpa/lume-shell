import json
import os
import tempfile
import unittest
from pathlib import Path

from tests.helpers import run_session_json


class TestWorkspaceSettingsRust(unittest.TestCase):
    def setUp(self):
        self.tempdir = tempfile.TemporaryDirectory()
        root = Path(self.tempdir.name)
        self.env = os.environ.copy()
        self.env.update({
            "HOME": str(root / "home"),
            "XDG_CONFIG_HOME": str(root / "cfg"),
            "XDG_STATE_HOME": str(root / "state"),
            "XDG_DATA_HOME": str(root / "data"),
            "XDG_CACHE_HOME": str(root / "cache"),
        })
        self.file = root / "cfg" / "lume-shell" / "workspaces.json"

    def tearDown(self):
        self.tempdir.cleanup()

    def test_defaults_when_missing_or_corrupt(self):
        rc, cfg, _ = run_session_json("workspace-settings", "get", env=self.env)
        self.assertEqual(rc, 0)
        self.assertEqual(cfg["order"], list(range(1, 11)))
        self.assertEqual(cfg["icons"], {})
        self.assertEqual(cfg["numberMode"], "auto")
        self.assertEqual(cfg["barPosition"], "left")
        self.assertEqual(cfg["workspaceCount"], 10)
        self.assertTrue(cfg["occupiedOnly"])

        self.file.parent.mkdir(parents=True, exist_ok=True)
        self.file.write_text("{corrupt json", encoding="utf-8")
        _, cfg2, _ = run_session_json("workspace-settings", "get", env=self.env)
        self.assertEqual(cfg2, cfg)

    def test_normalization_sanitizes_duplicates_bounds_and_invalid_enum(self):
        rc, saved, _ = run_session_json(
            "workspace-settings",
            "set",
            json.dumps({
                "order": [3, 1, 3, "bad", True, 99, 0],
                "icons": {"1": "    ", "2": "", "11": "x", "3": "A" * 40},
                "numberMode": "invalid",
                "barPosition": "bottom",
                "workspaceCount": 42,
                "occupiedOnly": 1,
            }),
            env=self.env,
        )
        self.assertEqual(rc, 0)
        self.assertEqual(saved["order"], [3, 1, 2, 4, 5, 6, 7, 8, 9, 10])
        self.assertEqual(saved["icons"], {"1": "", "3": "A" * 24})
        self.assertEqual(saved["numberMode"], "auto")
        self.assertEqual(saved["barPosition"], "left")
        self.assertEqual(saved["workspaceCount"], 10)
        self.assertTrue(saved["occupiedOnly"])

        raw_disk = json.loads(self.file.read_text(encoding="utf-8"))
        self.assertEqual(raw_disk["version"], 1)

        rc_rst, defaults, _ = run_session_json("workspace-settings", "reset", env=self.env)
        self.assertEqual(rc_rst, 0)
        self.assertFalse(self.file.exists())
        self.assertEqual(defaults["barPosition"], "left")
        self.assertEqual(defaults["icons"], {})


if __name__ == "__main__":
    unittest.main()

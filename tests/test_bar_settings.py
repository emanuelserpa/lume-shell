import json
import os
import tempfile
import unittest
from pathlib import Path

from tests.helpers import run_session_json


class TestBarSettingsRust(unittest.TestCase):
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
        self.file = root / "cfg" / "lume-shell" / "bar.json"

    def tearDown(self):
        self.tempdir.cleanup()

    def test_default_islands_and_invalid_values_fall_back(self):
        rc, res, _ = run_session_json("bar-settings", "get", env=self.env)
        self.assertEqual(rc, 0)
        self.assertEqual(res["surface"], "islands")
        self.file.parent.mkdir(parents=True, exist_ok=True)
        self.file.write_text('{"version": 1, "surface": "unknown"}', encoding="utf-8")
        _, res2, _ = run_session_json("bar-settings", "get", env=self.env)
        self.assertEqual(res2["surface"], "islands")

    def test_all_supported_modes_round_trip_and_reject_unknown(self):
        for mode in ("islands", "continuous", "omarchy", "transparent", "flat"):
            with self.subTest(mode=mode):
                rc, res, _ = run_session_json("bar-settings", "set", mode, env=self.env)
                self.assertEqual(rc, 0)
                self.assertTrue(res["ok"])
                self.assertEqual(res["surface"], mode)
                self.assertEqual(json.loads(self.file.read_text()), {"version": 1, "surface": mode})

        rc_bad, bad, _ = run_session_json("bar-settings", "set", "free-layout", env=self.env)
        self.assertEqual(rc_bad, 1)
        self.assertFalse(bad["ok"])

    def test_layout_hidden_clock_and_glass_and_migrate_paths_round_trip(self):
        run_session_json("bar-settings", "set", "omarchy", env=self.env)
        # Legacy flat layout migrates to nested islands preserving module order and defaults.
        rc, res, _ = run_session_json(
            "bar-settings",
            "set-layout",
            json.dumps({
                "left": ["clock", "start"],
                "center": ["media", "workspaces"],
                "right": ["audio", "battery"],
                "hidden": ["weather", "printer"],
            }),
            env=self.env,
        )
        self.assertEqual(rc, 0)
        self.assertEqual(res["layout"]["left"], [["clock", "start"]])
        self.assertEqual(res["layout"]["center"], [["media"], ["workspaces"]])
        self.assertIn("weather", res["layout"]["hidden"])

        # Nested multi-island layout + configurable spacing round-trip.
        rc_n, res_n, _ = run_session_json(
            "bar-settings",
            "set-layout",
            json.dumps({
                "left": [["start"], ["workspaces"], []],
                "center": [["weather", "clock"]],
                "right": [["network", "bluetooth"], ["battery", "audio"], ["notifications"]],
                "hidden": [],
            }),
            env=self.env,
        )
        self.assertEqual(rc_n, 0)
        self.assertEqual(res_n["layout"]["left"], [["start"], ["workspaces"], []])
        self.assertEqual(res_n["layout"]["right"][:2], [["network", "bluetooth"], ["battery", "audio"]])

        rc_sp, res_sp, _ = run_session_json("bar-settings", "set-island-spacing", "12", env=self.env)
        self.assertEqual(rc_sp, 0)
        self.assertEqual(res_sp["islandSpacing"], 12)
        rc_sp_bad, bad_sp, _ = run_session_json("bar-settings", "set-island-spacing", "abc", env=self.env)
        self.assertEqual(rc_sp_bad, 1)
        self.assertFalse(bad_sp["ok"])

        rc_c, res_c, _ = run_session_json(
            "bar-settings",
            "set-clock",
            json.dumps({"format24h": False, "showSeconds": True, "showDate": True, "dateFormat": "ddd, dd MMM", "showIcons": False}),
            env=self.env,
        )
        self.assertEqual(rc_c, 0)
        self.assertFalse(res_c["clock"]["format24h"])
        self.assertTrue(res_c["clock"]["showSeconds"])
        self.assertEqual(res_c["clock"]["dateFormat"], "ddd, dd MMM")

        rc_rl, res_rl, _ = run_session_json("bar-settings", "reset-layout", env=self.env)
        self.assertEqual(rc_rl, 0)
        self.assertEqual(res_rl["surface"], "omarchy")
        self.assertEqual(res_rl["islandSpacing"], 6)
        self.assertEqual(res_rl["layout"]["left"], [["start", "workspaces"]])
        self.assertEqual(res_rl["layout"]["hidden"], [])

        rc_rc, res_rc, _ = run_session_json("bar-settings", "reset-clock", env=self.env)
        self.assertEqual(rc_rc, 0)
        self.assertTrue(res_rc["clock"]["format24h"])

        # Glass settings, font settings & migrate-paths smoke contract
        rc_g, res_g, _ = run_session_json("glass-settings", "set", "0.99", env=self.env)
        self.assertEqual(rc_g, 0)
        self.assertEqual(res_g["alpha"], 0.9)
        _, res_gg, _ = run_session_json("glass-settings", "get", env=self.env)
        self.assertEqual(res_gg["alpha"], 0.9)

        rc_f, res_f, _ = run_session_json(
            "font-settings",
            "set",
            json.dumps({"uiFont": "Noto Sans", "monoFont": "Adwaita Mono", "scale": 1.15}),
            env=self.env,
        )
        self.assertEqual(rc_f, 0)
        self.assertEqual(res_f["uiFont"], "Noto Sans")
        self.assertEqual(res_f["monoFont"], "Adwaita Mono")
        self.assertEqual(res_f["scale"], 1.15)
        rc_fr, res_fr, _ = run_session_json("font-settings", "reset", env=self.env)
        self.assertEqual(rc_fr, 0)
        self.assertEqual(res_fr["scale"], 1.0)

        rc_m, res_m, _ = run_session_json("migrate-paths", env=self.env)
        self.assertEqual(rc_m, 0)
        self.assertTrue(res_m["ok"])
        self.assertIn("migrated", res_m["data"])


if __name__ == "__main__":
    unittest.main()

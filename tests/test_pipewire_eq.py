import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPT_PATH = Path(__file__).resolve().parent.parent / "scripts" / "pipewire-eq.py"


def load_module():
    spec = importlib.util.spec_from_file_location("pipewire_eq", SCRIPT_PATH)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


class PipeWireEqTests(unittest.TestCase):
    def setUp(self):
        self.mod = load_module()
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        (self.base / "eq-mega5est.txt").write_text("Preamp: -2.4 dB\n", encoding="utf-8")
        (self.base / "eq-moondrop-aria.txt").write_text("Preamp: -2.9 dB\n", encoding="utf-8")
        (self.base / "eq-thinkpad-speakers.txt").write_text("Preamp: -2.5 dB\n", encoding="utf-8")
        (self.base / "eq-custom-iem.txt").write_text("Preamp: -1.0 dB\n", encoding="utf-8")
        (self.base / "eq-backup.txt.bak").write_text("ignored\n", encoding="utf-8")

    def tearDown(self):
        self.tmp.cleanup()

    def test_discover_presets_excludes_thinkpad_and_backups(self):
        presets = self.mod.discover_presets(self.base)
        self.assertEqual(
            [(p["id"], p["label"]) for p in presets],
            [
                ("custom-iem", "Custom Iem"),
                ("mega5est", "Mega5EST"),
                ("moondrop-aria", "Moondrop Aria"),
            ],
        )

    def test_render_config_uses_smart_filter_and_linger(self):
        cfg = self.mod.render_config(
            "/home/user/.config/pipewire/eq-mega5est.txt",
            "Mega5EST",
            "alsa_output.pci-0000_07_00.6.HiFi__Headphones__sink",
        )
        self.assertIn('equalizer.filepath    = "/home/user/.config/pipewire/eq-mega5est.txt"', cfg)
        self.assertIn('equalizer.description = "EQ · Mega5EST"', cfg)
        self.assertIn("filter.smart        = true", cfg)
        self.assertIn("node.linger         = true", cfg)
        self.assertIn('node.name           = "effect_input.eq_headphones"', cfg)

    def test_apply_preset_writes_config_and_starts_service(self):
        with mock.patch.object(self.mod, "service_active", side_effect=[False, True]), \
             mock.patch.object(self.mod, "run_systemctl") as run_sc, \
             mock.patch.object(self.mod, "detect_headphone_sink", return_value="sink.hp"), \
             mock.patch.object(self.mod.shutil, "which", return_value="/usr/bin/systemctl"):
            status = self.mod.apply_preset("mega5est", self.base)

        run_sc.assert_called_once_with("enable", "--now", "filter-chain.service")
        self.assertTrue(status["enabled"])
        self.assertEqual(status["active"], "mega5est")
        self.assertEqual(status["active_label"], "Mega5EST")
        self.assertTrue(self.mod.conf_file(self.base).is_file())
        self.assertEqual(self.mod.read_last_preset(self.base), "mega5est")

    def test_disable_eq_removes_config_and_preserves_last_preset(self):
        cfg = self.mod.conf_file(self.base)
        cfg.parent.mkdir(parents=True, exist_ok=True)
        cfg.write_text(
            self.mod.render_config(str(self.base / "eq-moondrop-aria.txt"), "Moondrop Aria", "sink.hp"),
            encoding="utf-8",
        )
        with mock.patch.object(self.mod, "service_active", side_effect=[True, False]), \
             mock.patch.object(self.mod, "run_systemctl") as run_sc, \
             mock.patch.object(self.mod, "detect_headphone_sink", return_value="sink.hp"), \
             mock.patch.object(self.mod.shutil, "which", return_value="/usr/bin/systemctl"):
            status = self.mod.disable_eq(self.base)

        run_sc.assert_called_once_with("stop", "filter-chain.service")
        self.assertFalse(cfg.exists())
        self.assertFalse(status["enabled"])
        self.assertEqual(status["active"], "")
        self.assertEqual(status["last_preset"], "moondrop-aria")

    def test_apply_preset_rejects_unknown_or_speaker_preset(self):
        with self.assertRaises(ValueError):
            self.mod.apply_preset("thinkpad-speakers", self.base)
        with self.assertRaises(ValueError):
            self.mod.apply_preset("../eq-mega5est", self.base)


if __name__ == "__main__":
    unittest.main()

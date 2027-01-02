#!/usr/bin/env python3
"""Unit tests for managed Qt environment detection and environment.d drop-in."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

from theme_system.ownership import get_ownership_record
from theme_system.qt_adapters import QT_ENV_DROPIN_NAME, sync_qt_environment_dropin
from theme_system.qt_environment import detect_qt_environment


class TestQtEnvironment(unittest.TestCase):
    def test_detect_recommended_platformtheme_prefers_qtengine(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            plugins = Path(tmp) / "plugins"
            (plugins / "platformthemes").mkdir(parents=True)
            (plugins / "platformthemes" / "libqt6engine-plugin.so").write_text("", encoding="utf-8")
            (plugins / "platformthemes" / "libqt6ct.so").write_text("", encoding="utf-8")
            (cfg / "qtengine").mkdir(parents=True)
            (cfg / "qtengine" / "config.json").write_text("{}", encoding="utf-8")
            (cfg / "qt6ct").mkdir(parents=True)
            (cfg / "qt6ct" / "qt6ct.conf").write_text("[Appearance]\nstyle=Fusion\n", encoding="utf-8")

            with mock.patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([plugins], [])), \
                 mock.patch("theme_system.qt_environment._read_systemd_user_qt_env", return_value={}):
                info = detect_qt_environment(config_home=cfg)

            self.assertEqual(info["installed_plugins"], ["qtengine", "qt6ct"])
            self.assertEqual(info["recommended_platformtheme"], "qtengine")

    def test_detect_recommended_platformtheme_falls_back_to_qt6ct(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            plugins = Path(tmp) / "plugins"
            (plugins / "platformthemes").mkdir(parents=True)
            (plugins / "platformthemes" / "libqt6ct.so").write_text("", encoding="utf-8")
            (cfg / "qt6ct").mkdir(parents=True)
            (cfg / "qt6ct" / "qt6ct.conf").write_text("[Appearance]\nstyle=Fusion\n", encoding="utf-8")

            with mock.patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([plugins], [])), \
                 mock.patch("theme_system.qt_environment._read_systemd_user_qt_env", return_value={}):
                info = detect_qt_environment(config_home=cfg)

            self.assertEqual(info["installed_plugins"], ["qt6ct"])
            self.assertEqual(info["recommended_platformtheme"], "qt6ct")

    def test_sync_dropin_creates_and_updates_owned_file_without_touching_live_env(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            state = Path(tmp) / "state"
            with mock.patch("theme_system.qt_adapters.subprocess.run") as run_mock:
                ok, err = sync_qt_environment_dropin(
                    cfg, "qtengine", state_dir=state, current_platformtheme="", apply_live=False
                )
            self.assertTrue(ok)
            self.assertIsNone(err)
            run_mock.assert_not_called()

            dropin = cfg / "environment.d" / QT_ENV_DROPIN_NAME
            self.assertTrue(dropin.is_file())
            self.assertIn("QT_QPA_PLATFORMTHEME=qtengine\n", dropin.read_text(encoding="utf-8"))
            self.assertIsNotNone(get_ownership_record(state, "qt", dropin))

            # Owned file can be updated even if current_platformtheme reflects previous value.
            ok, err = sync_qt_environment_dropin(
                cfg, "qt6ct", state_dir=state, current_platformtheme="qtengine", apply_live=False
            )
            self.assertTrue(ok)
            self.assertIsNone(err)
            self.assertIn("QT_QPA_PLATFORMTHEME=qt6ct\n", dropin.read_text(encoding="utf-8"))

    def test_sync_dropin_respects_external_platformtheme_and_unowned_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            state = Path(tmp) / "state"
            ok, err = sync_qt_environment_dropin(
                cfg, "qtengine", state_dir=state, current_platformtheme="kde", apply_live=False
            )
            self.assertFalse(ok)
            self.assertIn("kde", err or "")
            self.assertFalse((cfg / "environment.d" / QT_ENV_DROPIN_NAME).exists())

            dropin = cfg / "environment.d" / QT_ENV_DROPIN_NAME
            dropin.parent.mkdir(parents=True, exist_ok=True)
            dropin.write_text("QT_QPA_PLATFORMTHEME=qt6ct\n", encoding="utf-8")
            ok, err = sync_qt_environment_dropin(
                cfg, "qtengine", state_dir=state, current_platformtheme="", apply_live=False
            )
            self.assertFalse(ok)
            self.assertIsNotNone(err)
            self.assertEqual(dropin.read_text(encoding="utf-8"), "QT_QPA_PLATFORMTHEME=qt6ct\n")


if __name__ == "__main__":
    unittest.main()

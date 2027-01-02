#!/usr/bin/env python3
"""Unit tests for managed Qt environment detection and environment.d drop-in."""
import importlib.util
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

from theme_system.ownership import get_ownership_record
from theme_system.qt_adapters import QT_ENV_DROPIN_NAME, restore_qt_live_environment, sync_qt_environment_dropin
from theme_system.qt_environment import detect_qt_environment


def _load_theme_manager():
    spec = importlib.util.spec_from_file_location("theme_manager_qt_env_test", SCRIPTS / "theme-manager.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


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
            rec = get_ownership_record(state, "qt", dropin)
            self.assertIsNotNone(rec)
            self.assertEqual(rec["appliedValues"]["QT_QPA_PLATFORMTHEME"], "qtengine")

            # Owned file can be updated when current_platformtheme matches Lume's last applied value.
            ok, err = sync_qt_environment_dropin(
                cfg, "qt6ct", state_dir=state, current_platformtheme="qtengine", apply_live=False
            )
            self.assertTrue(ok)
            self.assertIsNone(err)
            self.assertIn("QT_QPA_PLATFORMTHEME=qt6ct\n", dropin.read_text(encoding="utf-8"))
            rec = get_ownership_record(state, "qt", dropin)
            self.assertEqual(rec["appliedValues"]["QT_QPA_PLATFORMTHEME"], "qt6ct")

    def test_sync_dropin_preserves_external_platformtheme_even_when_file_owned(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            state = Path(tmp) / "state"
            ok, err = sync_qt_environment_dropin(
                cfg, "qtengine", state_dir=state, current_platformtheme="", apply_live=False
            )
            self.assertTrue(ok)
            self.assertIsNone(err)

            dropin = cfg / "environment.d" / QT_ENV_DROPIN_NAME
            original = dropin.read_text(encoding="utf-8")

            with mock.patch("theme_system.qt_adapters.subprocess.run") as run_mock:
                ok, err = sync_qt_environment_dropin(
                    cfg, "qt6ct", state_dir=state, current_platformtheme="kde", apply_live=True
                )
            self.assertFalse(ok)
            self.assertIn("kde", err or "")
            self.assertEqual(dropin.read_text(encoding="utf-8"), original)
            run_mock.assert_not_called()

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

    def test_sync_dropin_reports_live_apply_failures(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            state = Path(tmp) / "state"
            failed = subprocess.CompletedProcess(args=[], returncode=1, stdout="", stderr="boom")
            with mock.patch("theme_system.qt_adapters.shutil.which", side_effect=lambda name: f"/usr/bin/{name}"), \
                 mock.patch("theme_system.qt_adapters.subprocess.run", return_value=failed):
                ok, err = sync_qt_environment_dropin(
                    cfg, "qtengine", state_dir=state, current_platformtheme="", apply_live=True
                )
            self.assertFalse(ok)
            self.assertIn("dbus-update-activation-environment", err or "")
            self.assertIn("systemctl", err or "")
            self.assertTrue((cfg / "environment.d" / QT_ENV_DROPIN_NAME).is_file())

            with mock.patch("theme_system.qt_adapters.shutil.which", side_effect=lambda name: f"/usr/bin/{name}"), \
                 mock.patch("theme_system.qt_adapters.subprocess.run", side_effect=OSError("no bus")):
                ok, err = sync_qt_environment_dropin(
                    cfg, "qtengine", state_dir=state, current_platformtheme="", apply_live=True
                )
            self.assertFalse(ok)
            self.assertIn("no bus", err or "")

    def test_sync_qt_theme_bootstraps_clean_install_and_restores_cleanly(self):
        tm = _load_theme_manager()
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            data = Path(tmp) / "data"
            state = Path(tmp) / "state"
            plugins = Path(tmp) / "plugins"
            (plugins / "platformthemes").mkdir(parents=True)
            (plugins / "platformthemes" / "libqt6engine-plugin.so").write_text("", encoding="utf-8")
            palette = {
                "id": "chameleon",
                "name": "Chameleon",
                "category": "dark",
                "colors": {
                    "background": "#1f1a1f",
                    "foreground": "#ebdfe6",
                    "surface": "#292429",
                    "accent": "#ecb4eb",
                },
            }
            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.object(tm, "record_adapter"), \
                 mock.patch.dict(os.environ, {"QT_QPA_PLATFORMTHEME": "", "LUMESHELL_NO_LIVE_ENV": "1"}), \
                 mock.patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([plugins], [])), \
                 mock.patch("theme_system.qt_environment._read_systemd_user_qt_env", return_value={}):
                ok = tm.sync_qt_theme("chameleon", palette, config_home=cfg, data_home=data, apply_live=False)
                self.assertTrue(ok)
                # Second sync must preserve operation="create_file".
                ok2 = tm.sync_qt_theme("chameleon", palette, config_home=cfg, data_home=data, apply_live=False)
                self.assertTrue(ok2)

            qte_conf = cfg / "qtengine" / "config.json"
            dropin = cfg / "environment.d" / QT_ENV_DROPIN_NAME
            self.assertTrue(qte_conf.is_file())
            self.assertTrue((cfg / "qtengine" / "lume.colors").is_file())
            self.assertTrue((cfg / "kdeglobals").is_file())
            self.assertTrue(dropin.is_file())
            self.assertEqual(get_ownership_record(state, "qt", qte_conf)["operation"], "create_file")

            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.dict(os.environ, {"LUMESHELL_NO_LIVE_ENV": "1", "XDG_DATA_HOME": str(data)}):
                tm.restore_adapter_config("qt", config_home=cfg)
            self.assertFalse(qte_conf.exists())
            self.assertFalse(dropin.exists())

    def test_sync_qt_theme_bootstraps_qt6ct_clean_install_and_avoids_mismatched_dropin(self):
        tm = _load_theme_manager()
        palette = {
            "id": "chameleon",
            "name": "Chameleon",
            "category": "dark",
            "colors": {"background": "#1f1a1f", "foreground": "#ebdfe6", "surface": "#292429", "accent": "#ecb4eb"},
        }
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            data = Path(tmp) / "data"
            state = Path(tmp) / "state"
            plugins = Path(tmp) / "plugins"
            (plugins / "platformthemes").mkdir(parents=True)
            (plugins / "platformthemes" / "libqt6ct.so").write_text("", encoding="utf-8")
            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.object(tm, "record_adapter"), \
                 mock.patch.dict(os.environ, {"QT_QPA_PLATFORMTHEME": "", "LUMESHELL_NO_LIVE_ENV": "1"}), \
                 mock.patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([plugins], [])), \
                 mock.patch("theme_system.qt_environment._read_systemd_user_qt_env", return_value={}):
                ok = tm.sync_qt_theme("chameleon", palette, config_home=cfg, data_home=data, apply_live=False)
                self.assertTrue(ok)
                # Second sync must preserve operation="create_file".
                ok2 = tm.sync_qt_theme("chameleon", palette, config_home=cfg, data_home=data, apply_live=False)
                self.assertTrue(ok2)

            qt6_conf = cfg / "qt6ct" / "qt6ct.conf"
            dropin = cfg / "environment.d" / QT_ENV_DROPIN_NAME
            self.assertTrue(qt6_conf.is_file())
            self.assertTrue((cfg / "qt6ct" / "colors" / "Chameleon.colors").is_file())
            self.assertEqual(get_ownership_record(state, "qt", qt6_conf)["operation"], "create_file")
            self.assertIn("QT_QPA_PLATFORMTHEME=qt6ct\n", dropin.read_text(encoding="utf-8"))

            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.dict(os.environ, {"LUMESHELL_NO_LIVE_ENV": "1", "XDG_DATA_HOME": str(data)}):
                tm.restore_adapter_config("qt", config_home=cfg)
            self.assertFalse(qt6_conf.exists())
            self.assertFalse(dropin.exists())

        # Existing qtengine config with only qt6ct plugin must NOT point drop-in to unconfigured qt6ct.
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            data = Path(tmp) / "data"
            state = Path(tmp) / "state"
            plugins = Path(tmp) / "plugins"
            (plugins / "platformthemes").mkdir(parents=True)
            (plugins / "platformthemes" / "libqt6ct.so").write_text("", encoding="utf-8")
            (cfg / "qtengine").mkdir(parents=True)
            (cfg / "qtengine" / "config.json").write_text("{}", encoding="utf-8")
            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.object(tm, "record_adapter"), \
                 mock.patch.dict(os.environ, {"QT_QPA_PLATFORMTHEME": "", "LUMESHELL_NO_LIVE_ENV": "1"}), \
                 mock.patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([plugins], [])), \
                 mock.patch("theme_system.qt_environment._read_systemd_user_qt_env", return_value={}):
                tm.sync_qt_theme("chameleon", palette, config_home=cfg, data_home=data, apply_live=False)

            self.assertFalse((cfg / "environment.d" / QT_ENV_DROPIN_NAME).exists())

    def test_restore_qt_live_environment_only_unsets_matching_value(self):
        with mock.patch("theme_system.qt_adapters.shutil.which", return_value="/usr/bin/systemctl"), \
             mock.patch("theme_system.qt_adapters.subprocess.run") as run_mock:
            run_mock.side_effect = [
                subprocess.CompletedProcess([], 0, stdout="QT_QPA_PLATFORMTHEME=kde\n", stderr=""),
            ]
            ok, err = restore_qt_live_environment("qtengine")
            self.assertTrue(ok)
            self.assertIsNone(err)
            self.assertEqual(run_mock.call_count, 1)

            run_mock.reset_mock()
            run_mock.side_effect = [
                subprocess.CompletedProcess([], 0, stdout="QT_QPA_PLATFORMTHEME=qtengine\n", stderr=""),
                subprocess.CompletedProcess([], 0, stdout="", stderr=""),
            ]
            ok, err = restore_qt_live_environment("qtengine")
            self.assertTrue(ok)
            self.assertIsNone(err)
            self.assertEqual(run_mock.call_count, 2)
            self.assertEqual(run_mock.call_args_list[1].args[0], ["systemctl", "--user", "unset-environment", "QT_QPA_PLATFORMTHEME"])

            # Non-zero exit code, OSError, TimeoutExpired, and missing systemctl must fail closed.
            for effect in (
                [subprocess.CompletedProcess([], 1, stdout="", stderr="bus error")],
                OSError("no session bus"),
                subprocess.TimeoutExpired(["systemctl"], 2),
            ):
                run_mock.reset_mock()
                run_mock.side_effect = effect
                ok, err = restore_qt_live_environment("qtengine")
                self.assertFalse(ok)
                self.assertIsNotNone(err)
                self.assertEqual(run_mock.call_count, 1)

        with mock.patch("theme_system.qt_adapters.shutil.which", return_value=None):
            ok, err = restore_qt_live_environment("qtengine")
            self.assertFalse(ok)
            self.assertIn("systemctl", err or "")

    def test_restore_adapter_keeps_dropin_when_live_env_query_fails(self):
        tm = _load_theme_manager()
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            data = Path(tmp) / "data"
            state = Path(tmp) / "state"
            ok, err = sync_qt_environment_dropin(
                cfg, "qtengine", state_dir=state, current_platformtheme="", apply_live=False
            )
            self.assertTrue(ok)
            self.assertIsNone(err)
            dropin = cfg / "environment.d" / QT_ENV_DROPIN_NAME
            self.assertTrue(dropin.is_file())

            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.dict(os.environ, {"XDG_CONFIG_HOME": str(cfg), "XDG_DATA_HOME": str(data)}, clear=False), \
                 mock.patch.object(tm, "_restore_qt_live_environment", return_value=(False, "show-environment failed")):
                os.environ.pop("LUMESHELL_NO_LIVE_ENV", None)
                res = tm.restore_adapter_config("qt", config_home=cfg)

            self.assertFalse(res["ok"])
            self.assertTrue(dropin.is_file())
            self.assertIsNotNone(get_ownership_record(state, "qt", dropin))

    def test_sync_qt_theme_clean_install_without_plugins_stays_unconfigured(self):
        tm = _load_theme_manager()
        with tempfile.TemporaryDirectory() as tmp:
            cfg = Path(tmp) / "config"
            data = Path(tmp) / "data"
            state = Path(tmp) / "state"
            palette = {"id": "chameleon", "category": "dark", "colors": {"background": "#1f1a1f"}}
            with mock.patch.object(tm, "STATE_DIR", state), \
                 mock.patch.object(tm, "record_adapter"), \
                 mock.patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([], [])), \
                 mock.patch("theme_system.qt_environment._read_systemd_user_qt_env", return_value={}):
                ok = tm.sync_qt_theme("chameleon", palette, config_home=cfg, data_home=data)

            self.assertFalse(ok)
            self.assertFalse((cfg / "qtengine").exists())
            self.assertFalse((cfg / "environment.d").exists())


if __name__ == "__main__":
    unittest.main()

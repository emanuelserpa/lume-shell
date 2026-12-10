import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from tests.helpers import run_session_json, session_bin


class CpuBoostRustTests(unittest.TestCase):
    def _isolated_env(self, root: Path) -> dict[str, str]:
        env = os.environ.copy()
        env.update({
            "HOME": str(root / "home"),
            "XDG_CONFIG_HOME": str(root / "cfg"),
            "XDG_STATE_HOME": str(root / "state"),
            "XDG_DATA_HOME": str(root / "data"),
            "XDG_CACHE_HOME": str(root / "cache"),
        })
        return env

    def test_first_install_default_is_off_and_preserves_existing_choice(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = self._isolated_env(root)
            pref = root / "cfg" / "lume-shell" / "power" / "cpu-boost.json"

            rc, first, _ = run_session_json("cpu-boost", "initialize-default", env=env)
            self.assertEqual(rc, 0)
            self.assertTrue(first["ok"])
            self.assertTrue(first["saved"])
            self.assertFalse(first["enabled"])
            self.assertEqual(pref.stat().st_mode & 0o777, 0o600)

            pref.write_text(json.dumps({"version": 1, "enabled": True}), encoding="utf-8")
            rc2, second, _ = run_session_json("cpu-boost", "initialize-default", env=env)
            self.assertEqual(rc2, 0)
            self.assertFalse(second["saved"])
            self.assertTrue(second["enabled"])

    def test_restore_does_not_prompt_when_not_opted_in_or_missing_pref(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = self._isolated_env(root)
            rc, res, _ = run_session_json("cpu-boost", "restore", env=env)
            self.assertEqual(rc, 0)
            self.assertTrue(res["ok"])
            self.assertFalse(res["restored"])

            pref = root / "cfg" / "lume-shell" / "power" / "cpu-boost.json"
            pref.parent.mkdir(parents=True, exist_ok=True)
            pref.write_text(json.dumps({"version": 1, "enabled": False}), encoding="utf-8")
            rc2, res2, _ = run_session_json("cpu-boost", "restore", env=env)
            self.assertEqual(rc2, 0)
            self.assertTrue(res2["ok"])
            self.assertFalse(res2["restored"])

    def test_cpu_boost_privileged_rejects_invalid_args(self):
        proc = subprocess.run(
            ["lumeshell-cpu-boost", "bogus"],
            executable=session_bin(),
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("invalid boost state", proc.stderr)

    def test_migrates_legacy_quickshell_cpu_boost_pref_without_overwriting(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = self._isolated_env(root)
            legacy_pref = root / "cfg" / "quickshell" / "power" / "cpu-boost.json"
            legacy_pref.parent.mkdir(parents=True, exist_ok=True)
            legacy_pref.write_text(json.dumps({"version": 1, "enabled": True}), encoding="utf-8")

            rc, res, _ = run_session_json("cpu-boost", "initialize-default", env=env)
            self.assertEqual(rc, 0)
            self.assertTrue(res["ok"])
            self.assertFalse(res["saved"])
            self.assertTrue(res["enabled"])

            new_pref = root / "cfg" / "lume-shell" / "power" / "cpu-boost.json"
            self.assertTrue(new_pref.is_file())
            self.assertEqual(json.loads(new_pref.read_text(encoding="utf-8"))["enabled"], True)


if __name__ == "__main__":
    unittest.main()

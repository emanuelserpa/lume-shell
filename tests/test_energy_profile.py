import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from tests.helpers import run_session_json, session_bin


class EnergyProfileRustTests(unittest.TestCase):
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

    def test_energy_profile_status_and_invalid_set_contract(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = self._isolated_env(Path(tmp))
            rc, status, _ = run_session_json("energy-profile", "status", env=env)
            self.assertEqual(rc, 0)
            self.assertEqual(status["version"], 1)
            self.assertIn("ok", status)
            self.assertIn("available", status)
            self.assertIn("backend", status)
            self.assertIn("profiles", status)

            rc_bad, bad, _ = run_session_json("energy-profile", "set", "bogus", env=env)
            self.assertEqual(rc_bad, 2)
            self.assertFalse(bad["ok"])
            self.assertIn("inválido", bad["error"])

    def test_power_profile_privileged_rejects_invalid_args_before_touching_sysfs(self):
        cases = [
            (["lumeshell-power-profile", "apply", "skip", "cap-1600000", "invalid-boost"], "invalid boost mode"),
            (["lumeshell-power-profile", "apply", "invalid-plat", "keep", "keep"], "invalid platform profile"),
            (["lumeshell-power-profile", "apply", "skip", "cap-bogus", "keep"], "invalid cpu cap mode"),
        ]
        for argv, expected_msg in cases:
            proc = subprocess.run(
                argv,
                executable=session_bin(),
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2)
            self.assertIn(expected_msg, proc.stderr)


if __name__ == "__main__":
    unittest.main()

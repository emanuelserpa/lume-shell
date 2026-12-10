import os
import tempfile
import unittest
from pathlib import Path

from tests.helpers import run_session_json


class BatteryChargeLimitRustTests(unittest.TestCase):
    def test_status_and_invalid_set_contract(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = os.environ.copy()
            env.update({"HOME": str(root), "XDG_CONFIG_HOME": str(root / "cfg")})
            rc, status, _ = run_session_json("battery-charge-limit", "status", env=env)
            self.assertEqual(rc, 0)
            self.assertEqual(status["version"], 1)
            self.assertIn("on_ac", status)
            self.assertIn("limit", status)

            rc_bad, payload, _ = run_session_json("battery-charge-limit", "set", "90", env=env)
            self.assertEqual(rc_bad, 2)
            self.assertFalse(payload["ok"])
            self.assertIn("80", payload["error"])


if __name__ == "__main__":
    unittest.main()

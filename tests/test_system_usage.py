#!/usr/bin/env python3
import unittest

from tests.helpers import run_session_json


class TestSystemUsage(unittest.TestCase):
    def test_first_and_follow_up_usage_snapshots_follow_contract(self):
        rc1, first, _ = run_session_json("usage")
        self.assertEqual(rc1, 0)
        self.assertTrue(first["ok"])
        self.assertEqual(first["version"], 1)
        self.assertIsNone(first["cpu"]["percent"])
        self.assertIsInstance(first["cpu"]["total_ticks"], int)
        self.assertIsInstance(first["cpu"]["idle_ticks"], int)
        self.assertIsInstance(first["memory"]["used_mb"], float)
        self.assertIsInstance(first["memory"]["total_mb"], float)
        self.assertIsInstance(first["memory"]["percent"], int)

        rc2, second, _ = run_session_json(
            "usage",
            str(max(0, first["cpu"]["total_ticks"] - 100)),
            str(max(0, first["cpu"]["idle_ticks"] - 30)),
        )
        self.assertEqual(rc2, 0)
        self.assertTrue(second["ok"])
        self.assertEqual(second["version"], 1)
        self.assertIsInstance(second["cpu"]["percent"], int)
        self.assertTrue(0 <= second["cpu"]["percent"] <= 100)


if __name__ == "__main__":
    unittest.main()

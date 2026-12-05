#!/usr/bin/env python3
import sys
sys.dont_write_bytecode = True
import unittest

from tests.helpers import run_session_json


class TestBrightnessContracts(unittest.TestCase):
    def test_status_cli_contract(self):
        rc, result, _ = run_session_json("brightness-status")
        self.assertEqual(rc, 0)
        self.assertEqual(result["version"], 1)
        self.assertIsInstance(result["ok"], bool)
        self.assertIsInstance(result["available"], bool)
        self.assertIsInstance(result["brightness"], int)
        self.assertIsInstance(result["device"], str)
        if result["ok"]:
            self.assertIsNone(result["error"])
            self.assertTrue(0 <= result["brightness"] <= 100)
        else:
            self.assertIsInstance(result["error"], str)

    def test_action_validates_range_and_usage(self):
        for args in (("set", "0"), ("dim", "101"), ("set", "abc"), ("bogus",)):
            rc, result, _ = run_session_json("brightness-action", *args)
            self.assertEqual(rc, 2)
            self.assertEqual(result["version"], 1)
            self.assertFalse(result["ok"])
            self.assertIsInstance(result["error"], str)


if __name__ == "__main__":
    unittest.main()

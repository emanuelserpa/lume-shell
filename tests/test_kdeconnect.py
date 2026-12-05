#!/usr/bin/env python3
import sys
sys.dont_write_bytecode = True
import unittest
from unittest.mock import patch
from tests.helpers import run_session_json
from command_utils import run_command


class TestKDEConnectContracts(unittest.TestCase):
    def test_shared_command_runner_strips_output(self):
        completed = type("Completed", (), {
            "returncode": 0, "stdout": " output\n", "stderr": " warning\n"
        })()
        with patch("command_utils.subprocess.run", return_value=completed):
            self.assertEqual(run_command(["example"]), (0, "output", "warning"))

    def test_shared_command_runner_reports_timeout(self):
        import subprocess

        with patch("command_utils.subprocess.run", side_effect=subprocess.TimeoutExpired("example", 1)):
            self.assertEqual(run_command(["example"]), (124, "", "tempo esgotado"))

    def test_kdeconnect_status_cli_contract(self):
        rc, payload, _ = run_session_json("kdeconnect-status")
        self.assertEqual(rc, 0)
        self.assertEqual(payload["version"], 1)
        self.assertIsInstance(payload["ok"], bool)
        self.assertIsInstance(payload["available"], bool)
        self.assertIsInstance(payload["daemon"], bool)
        self.assertIsInstance(payload["visible"], bool)
        self.assertIsInstance(payload["reachable_count"], int)
        self.assertIsInstance(payload["devices"], list)
        self.assertIsInstance(payload["text"], str)
        self.assertIsInstance(payload["tooltip"], str)


if __name__ == "__main__":
    unittest.main()

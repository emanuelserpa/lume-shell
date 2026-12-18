#!/usr/bin/env python3
import re
import sys
import unittest
from pathlib import Path

sys.dont_write_bytecode = True

from tests.helpers import REPO_ROOT, run_session_json


class TestContainers(unittest.TestCase):
    def test_containers_status_contract(self):
        rc, payload, _ = run_session_json("containers", "status")
        self.assertEqual(rc, 0)
        self.assertEqual(payload["version"], 1)
        self.assertIn("ok", payload)
        self.assertIn("available", payload)
        self.assertIn("runtime", payload)
        self.assertIn("distrobox", payload)
        self.assertIn("containers", payload)
        self.assertIsInstance(payload["containers"], list)
        self.assertIn("downloadedImages", payload)
        self.assertIsInstance(payload["downloadedImages"], list)
        self.assertIn("recommendedDistros", payload)
        self.assertGreater(len(payload["recommendedDistros"]), 0)
        self.assertIn("compatibleImages", payload)
        self.assertIsInstance(payload["compatibleImages"], list)
        images = [item["image"] for item in payload["recommendedDistros"]]
        self.assertIn("quay.io/fedora/fedora-toolbox:latest", images)
        self.assertIn("quay.io/toolbx/ubuntu-toolbox:latest", images)
        dbx = payload["distrobox"]
        self.assertIn("available", dbx)
        self.assertIn("source", dbx)
        self.assertIn("bundledPath", dbx)

    def test_containers_rejects_invalid_names(self):
        for action in ("start", "stop", "restart", "remove", "exports"):
            rc, payload, _ = run_session_json("containers", action, "-bad;name")
            self.assertEqual(rc, 1)
            self.assertFalse(payload["ok"])
            self.assertEqual(payload["version"], 1)
            self.assertIsInstance(payload["error"], str)
            self.assertGreater(len(payload["error"]), 0)

    def test_spotlight_registers_containers_route(self):
        actions_qml = (Path(REPO_ROOT) / "launcher" / "SpotlightActions.qml").read_text(encoding="utf-8")
        self.assertIn('prefix: ":containers "', actions_qml)
        self.assertIn("containerShortcutActions", actions_qml)
        mode_js = (Path(REPO_ROOT) / "launcher" / "SpotlightModeLogic.js").read_text(encoding="utf-8")
        self.assertRegex(mode_js, r'id:\s*"containers"')
        self.assertIn('if (routeId === "containers")', mode_js)


if __name__ == "__main__":
    unittest.main()

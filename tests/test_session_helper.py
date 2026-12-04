#!/usr/bin/env python3
import sys
sys.dont_write_bytecode = True
import shutil
import subprocess
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MANIFEST = REPO_ROOT / "system" / "lumeshell-session" / "Cargo.toml"


class TestLumeshellSessionHelper(unittest.TestCase):
    def test_cargo_unit_tests_pass(self):
        cargo = shutil.which("cargo")
        if cargo is None:
            self.skipTest("cargo is not installed in this environment")
        result = subprocess.run(
            [cargo, "test", "--manifest-path", str(MANIFEST), "--offline"],
            capture_output=True,
            text=True,
            timeout=120,
        )
        self.assertEqual(
            result.returncode,
            0,
            msg=f"cargo test failed:\n{result.stdout}\n{result.stderr}",
        )

#!/usr/bin/env python3
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from tests.helpers import import_script

command_utils = import_script("command_utils", "command_utils.py")
run_command = command_utils.run_command
detect_current_wallpaper = command_utils.detect_current_wallpaper


class TestRunCommand(unittest.TestCase):
    def test_output_can_be_preserved_or_stripped(self):
        completed = subprocess.CompletedProcess(
            args=["example"], returncode=0, stdout=" output\n", stderr=" warning\n"
        )
        with patch("command_utils.subprocess.run", return_value=completed):
            self.assertEqual(run_command(["example"]), (0, "output", "warning"))
            self.assertEqual(
                run_command(["example"], strip_output=False),
                (0, " output\n", " warning\n"),
            )

    def test_timeout_result_is_configurable(self):
        timeout = subprocess.TimeoutExpired("example", 1)
        with patch("command_utils.subprocess.run", side_effect=timeout):
            self.assertEqual(run_command(["example"]), (124, "", "tempo esgotado"))
            self.assertEqual(run_command(["example"], error_code=127, timeout_code=None)[0], 127)

    def test_execution_error_uses_callers_exit_code(self):
        with patch("command_utils.subprocess.run", side_effect=OSError("missing")):
            self.assertEqual(run_command(["example"], error_code=127), (127, "", "missing"))


class TestDetectCurrentWallpaper(unittest.TestCase):
    def test_live_wayland_queries_awww_before_fallbacks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sock = root / "wayland-1"
            sock.write_text("", encoding="utf-8")
            img = root / "wall.png"
            img.write_bytes(b"img")

            env = {"XDG_RUNTIME_DIR": str(root), "WAYLAND_DISPLAY": "wayland-1"}
            with patch.dict(os.environ, env, clear=True), \
                 patch.object(command_utils.shutil, "which", side_effect=lambda b: f"/usr/bin/{b}" if b == "awww" else None), \
                 patch.object(command_utils, "run_command", return_value=(0, f": DP-1: currently displaying: image: {img}", "")) as rc:
                detected = detect_current_wallpaper(root / "current_wallpaper")

            self.assertEqual(detected, str(img))
            rc.assert_called_once_with(["awww", "query"], timeout=1)

    def test_headless_skips_wayland_daemons_and_uses_hyprpaper_then_state_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            hp_img = root / "hypr.png"
            hp_img.write_bytes(b"hp")
            saved_img = root / "saved.png"
            saved_img.write_bytes(b"saved")
            cache_file = root / "current_wallpaper"
            cache_file.write_bytes(b"cache")
            state_file = root / "wallpaper.json"
            state_file.write_text(json.dumps({"wallpaper": str(saved_img)}), encoding="utf-8")

            with patch.dict(os.environ, {"HYPRLAND_INSTANCE_SIGNATURE": "sig"}, clear=True), \
                 patch.object(command_utils.shutil, "which", return_value="/usr/bin/hyprctl"), \
                 patch.object(command_utils, "run_command", return_value=(0, f"DP-1 = {hp_img}", "")) as rc:
                self.assertEqual(detect_current_wallpaper(cache_file, state_file), str(hp_img))
            rc.assert_called_once_with(["hyprctl", "hyprpaper", "listactive"], timeout=1)

            with patch.dict(os.environ, {}, clear=True), \
                 patch.object(command_utils.shutil, "which", return_value="/usr/bin/awww"), \
                 patch.object(command_utils, "run_command") as rc_none:
                self.assertEqual(detect_current_wallpaper(cache_file, state_file), str(saved_img))
                state_file.write_text("[]", encoding="utf-8")
                self.assertEqual(detect_current_wallpaper(cache_file, state_file), str(cache_file))
                state_file.write_text("{broken", encoding="utf-8")
                self.assertEqual(detect_current_wallpaper(cache_file, state_file), str(cache_file))
            rc_none.assert_not_called()


if __name__ == "__main__":
    unittest.main()

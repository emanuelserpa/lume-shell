#!/usr/bin/env python3
import os
import json
import sys
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
DISPATCH = ROOT / "scripts" / "compositor-dispatch.sh"


class TestMangoDispatch(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp_dir.cleanup)
        self.temp_path = Path(self.temp_dir.name)
        self.capture = self.temp_path / "mmsg-args"
        fake_mmsg = self.temp_path / "mmsg"
        fake_mmsg.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$MMSG_CAPTURE"\n')
        fake_mmsg.chmod(0o755)
        self.env = os.environ.copy()
        self.env.update({
            "PATH": f"{self.temp_path}:{self.env.get('PATH', '')}",
            "XDG_CURRENT_DESKTOP": "Mango:Wayland",
            "MANGO_INSTANCE_SIGNATURE": "/tmp/mango-test.sock",
            "MMSG_CAPTURE": str(self.capture),
        })

    def test_switches_the_requested_output_tag(self):
        result = subprocess.run(
            [str(DISPATCH), "workspace", "4", "eDP-1"],
            env=self.env, capture_output=True, text=True, check=False,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.capture.read_text().splitlines(), [
            "dispatch", "viewcrossmon,4,eDP-1",
        ])

    def test_rejects_invalid_tag_and_monitor_without_ipc(self):
        invalid_tag = subprocess.run(
            [str(DISPATCH), "workspace", "10", "eDP-1"],
            env=self.env, capture_output=True, text=True, check=False,
        )
        invalid_monitor = subprocess.run(
            [str(DISPATCH), "workspace", "2", "eDP-1,HDMI-A-1"],
            env=self.env, capture_output=True, text=True, check=False,
        )

        self.assertNotEqual(invalid_tag.returncode, 0)
        self.assertNotEqual(invalid_monitor.returncode, 0)
        self.assertFalse(self.capture.exists())


class TestHyprlandDispatch(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp_dir.cleanup)
        self.temp_path = Path(self.temp_dir.name)
        self.capture = self.temp_path / "hyprctl-args"
        self.python_capture = self.temp_path / "python3-args"
        fake_hyprctl = self.temp_path / "hyprctl"
        fake_hyprctl.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$HYPRCTL_CAPTURE"\n')
        fake_hyprctl.chmod(0o755)
        fake_python = self.temp_path / "python3"
        fake_python.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$PYTHON_CAPTURE"\n')
        fake_python.chmod(0o755)
        self.env = os.environ.copy()
        self.env.update({
            "PATH": f"{self.temp_path}:{self.env.get('PATH', '')}",
            "XDG_CURRENT_DESKTOP": "Hyprland:Wayland",
            "HYPRCTL_CAPTURE": str(self.capture),
            "PYTHON_CAPTURE": str(self.python_capture),
        })

    def test_reads_modal_submap_through_dispatcher(self):
        result = subprocess.run(
            [str(DISPATCH), "submap"],
            env=self.env, capture_output=True, text=True, check=False,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.capture.read_text().splitlines(), ["submap"])

    def test_routes_display_projection_to_the_hyprland_helper(self):
        result = subprocess.run(
            [str(DISPATCH), "display-projection", "duplicate"],
            env=self.env, capture_output=True, text=True, check=False,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.python_capture.read_text().splitlines(), [
            "-B",
            str(ROOT / "scripts" / "display-projection.py"),
            "apply",
            "duplicate",
        ])

    def test_rejects_unknown_display_projection_modes(self):
        result = subprocess.run(
            [str(DISPATCH), "display-projection", "disable-everything"],
            env=self.env, capture_output=True, text=True, check=False,
        )

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("invalid display projection mode", result.stderr)
        self.assertFalse(self.python_capture.exists())

    def test_accepts_valid_hyprland_targets(self):
        for args, expected_sub in [
            (["workspace", "3"], "workspace = \"3\""),
            (["workspace", "e+1"], "workspace = \"e+1\""),
            (["workspace", "special:scratch"], "workspace = \"special:scratch\""),
            (["window", "0x55aa11", "2"], "address:0x55aa11"),
            (["close-window", "0x55aa11"], "address:0x55aa11"),
        ]:
            if self.capture.exists():
                self.capture.unlink()
            result = subprocess.run(
                [str(DISPATCH), *args],
                env=self.env, capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 0, f"{args}: {result.stderr}")
            self.assertTrue(self.capture.exists())
            self.assertIn(expected_sub, self.capture.read_text())

    def test_rejects_malicious_or_invalid_hyprland_targets_before_ipc(self):
        invalid_invocations = [
            ["workspace", '1" }) os.execute("id") --'],
            ["workspace", "1; rm -rf /"],
            ["workspace", "1 2"],
            ["workspace", "../2"],
            ["window", '0x1" }) os.execute("id") --', "1"],
            ["window", "0x1234", '2" }) os.execute("id") --'],
            ["window", "not-hex", "1"],
            ["close-window", "0x12; echo pwn"],
            ["close-window", ""],
        ]
        for args in invalid_invocations:
            if self.capture.exists():
                self.capture.unlink()
            result = subprocess.run(
                [str(DISPATCH), *args],
                env=self.env, capture_output=True, text=True, check=False,
            )
            self.assertNotEqual(result.returncode, 0, f"Unexpectedly succeeded: {args}")
            self.assertFalse(self.capture.exists(), f"hyprctl called for invalid args: {args}")


class TestShellBlurDispatch(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp_dir.cleanup)
        self.temp_path = Path(self.temp_dir.name)
        self.capture = self.temp_path / "swaymsg.jsonl"
        fake_swaymsg = self.temp_path / "swaymsg"
        fake_swaymsg.write_text(
            f"#!{sys.executable}\n"
            "import json, os, sys\n"
            "with open(os.environ['SWAY_CAPTURE'], 'a') as target:\n"
            "    target.write(json.dumps(sys.argv[1:]) + '\\n')\n"
            "print(os.environ.get('SWAY_REPLY', '[{\"success\":true}]'))\n"
            "sys.exit(int(os.environ.get('SWAY_EXIT', '0')))\n"
        )
        fake_swaymsg.chmod(0o755)
        self.env = os.environ.copy()
        self.env.update({
            "PATH": f"{self.temp_path}:{self.env.get('PATH', '')}",
            "XDG_CURRENT_DESKTOP": "swayfx:Wayland",
            "SWAYSOCK": "/fake-sway.sock",
            "SWAY_CAPTURE": str(self.capture),
        })

    def run_blur(self, state):
        result = subprocess.run([str(DISPATCH), "shell-blur", state],
                                env=self.env, capture_output=True, text=True, check=False)
        return result, json.loads(result.stdout)

    def commands(self):
        return [json.loads(line)[-1] for line in self.capture.read_text().splitlines()]

    def test_disables_only_shell_layers(self):
        result, payload = self.run_blur("off")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(payload["blur"])
        self.assertEqual(self.commands(), [
            'layer_effects "quickshell" blur disable',
            'layer_effects "lume-shell-transparent-bar" blur disable',
        ])

    def test_enables_popup_blur_without_blurring_transparent_scrim(self):
        result, payload = self.run_blur("on")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(payload["blur"])
        self.assertEqual(self.commands(), [
            'layer_effects "quickshell" blur_ignore_transparent enable',
            'layer_effects "quickshell" blur enable',
            'layer_effects "lume-shell-transparent-bar" blur disable',
        ])

    def test_detects_sway_socket_without_desktop_name(self):
        self.env["XDG_CURRENT_DESKTOP"] = ""
        result, payload = self.run_blur("off")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(payload["ok"])

    def test_rejects_invalid_state_without_ipc(self):
        result, payload = self.run_blur("off; blur disable")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(payload["ok"])
        self.assertFalse(self.capture.exists())

    def test_rejects_unsupported_desktop_without_ipc(self):
        self.env["XDG_CURRENT_DESKTOP"] = "labwc"
        self.env.pop("SWAYSOCK", None)
        result, payload = self.run_blur("off")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(payload["ok"])
        self.assertFalse(self.capture.exists())

    def test_reports_rejected_malformed_and_failed_ipc(self):
        for reply, exit_code in (("[{\"success\":false}]", "0"),
                                 ("invalid JSON", "0"), ("[]", "0"),
                                 ("[{\"success\":true}]", "1")):
            with self.subTest(reply=reply, exit_code=exit_code):
                self.env.update(SWAY_REPLY=reply, SWAY_EXIT=exit_code)
                result, payload = self.run_blur("off")
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(payload["ok"])


if __name__ == "__main__":
    unittest.main()

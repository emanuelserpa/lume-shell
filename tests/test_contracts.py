#!/usr/bin/env python3
import io
import json
import os
import sys
from unittest.mock import MagicMock, patch
sys.dont_write_bytecode = True
import unittest

from tests.helpers import SCRIPT_DIR, import_script, run_session_json

net_action_mod = import_script("network_action", "network-action.py")
printer_status_mod = import_script("printer_status", "printer-status.py")
printer_action_mod = import_script("printer_action", "printer-action.py")
weather_cities_mod = import_script("weather_cities", "weather-cities.py")
screen_rec_mod = import_script("screen_recording", "screen-recording.py")


class TestContracts(unittest.TestCase):
    """Regression tests verifying standardized JSON helper envelopes ({"ok": bool, "error": str | None, ...})."""

    def test_energy_profile_contract(self):
        rc, state, _ = run_session_json("energy-profile", "status")
        self.assertEqual(rc, 0)
        self.assertIn("ok", state)
        self.assertIsInstance(state["ok"], bool)
        self.assertEqual(state["version"], 1)
        self.assertIn("error", state)
        if state["ok"]:
            self.assertIsNone(state["error"])
        else:
            self.assertIsInstance(state["error"], str)
        self.assertIn("available", state)
        self.assertIn("profiles", state)
        self.assertIsInstance(state["profiles"], list)
        self.assertIn("active", state)
        self.assertIn("backend", state)

    def test_battery_charge_limit_contract(self):
        rc, state, _ = run_session_json("battery-charge-limit", "status")
        self.assertEqual(rc, 0)
        self.assertIn("ok", state)
        self.assertIsInstance(state["ok"], bool)
        self.assertIn("error", state)
        self.assertEqual(state["version"], 1)
        self.assertIn("available", state)
        self.assertIn("limit", state)
        self.assertIsInstance(state["limit"], int)
        self.assertIn("on_ac", state)
        if state["ok"]:
            self.assertIsNone(state["error"])
        else:
            self.assertIsInstance(state["error"], str)

        # Invalid set argument envelope (no side effects)
        code, payload, _ = run_session_json("battery-charge-limit", "set", "90")
        self.assertEqual(code, 2)
        self.assertFalse(payload["ok"])
        self.assertIn("80", payload["error"])

    def test_battery_health_cli_contract(self):
        rc, state, _ = run_session_json("battery-health")
        self.assertEqual(rc, 0)
        self.assertTrue(state["ok"])
        self.assertEqual(state["version"], 1)
        self.assertIsInstance(state["available"], bool)
        self.assertIsInstance(state["health_percentage"], (int, float))
        self.assertIsNone(state["error"])

    def test_printer_status_contract(self):
        # Model one reachable printer; never probe configured host printers.
        with patch.object(printer_status_mod.shutil, "which",
                          side_effect=lambda name: "/usr/bin/lpstat" if name == "lpstat" else None), \
             patch.object(printer_status_mod, "device_uri_for", return_value="usb://printer"), \
             patch.object(printer_status_mod, "uri_reachable", return_value=True), \
             patch.object(printer_status_mod, "run", side_effect=[
                 (0, "scheduler is running", ""),
                 (0, "OfficePrinter\n", ""),
                 (0, "system default destination: OfficePrinter", ""),
                 (0, "", ""),
                 (0, "printer OfficePrinter is idle. enabled since today", ""),
             ]):
            status = printer_status_mod.get_status()
        self.assertIn("ok", status)
        self.assertIsInstance(status["ok"], bool)
        self.assertIn("error", status)
        if status["ok"]:
            self.assertIsNone(status["error"])
        else:
            self.assertIsInstance(status["error"], str)
        self.assertIn("available", status)
        self.assertIn("visible", status)
        self.assertIn("printers", status)
        self.assertIsInstance(status["printers"], list)
        self.assertIn("jobs", status)
        self.assertIsInstance(status["jobs"], list)
        self.assertIn("job_count", status)
        self.assertIsInstance(status["job_count"], int)
        self.assertIn("tooltip", status)

        with patch("shutil.which", return_value=None):
            missing = printer_status_mod.get_status()
        self.assertFalse(missing["ok"])
        self.assertFalse(missing["available"])
        self.assertFalse(missing["visible"])
        self.assertEqual(missing["printers"], [])
        self.assertEqual(missing["jobs"], [])
        self.assertEqual(missing["job_count"], 0)
        self.assertEqual(missing["error"], "CUPS/lpstat não encontrado")

    def test_printer_failed_probe_preserves_pending_jobs(self):
        for state, expected in (("now printing OfficePrinter-164", "printing"),
                                ("is idle", "unknown"),
                                ("disabled", "stopped")):
            with self.subTest(state=state), \
                 patch.object(printer_status_mod.shutil, "which",
                              side_effect=lambda name: "/usr/bin/" + name), \
                 patch.object(printer_status_mod, "device_uri_for", return_value="lpd://192.0.2.1/auto"), \
                 patch.object(printer_status_mod, "uri_reachable", return_value=False), \
                 patch.object(printer_status_mod, "run", side_effect=[
                     (0, "scheduler is running", ""),
                     (0, "OfficePrinter\n", ""),
                     (0, "system default destination: OfficePrinter", ""),
                     (0, "OfficePrinter-164 emanuel 1024 Wed Oct 21", ""),
                     (0, "printer OfficePrinter " + state, ""),
                     (0, "active emanuel 164 Document.pdf 1024 bytes", ""),
                 ]):
                result = printer_status_mod.get_status()
            self.assertTrue(result["visible"])
            self.assertEqual(result["job_count"], 1)
            self.assertEqual(result["jobs"][0]["title"], "Document.pdf")
            self.assertEqual(result["printers"][0]["state"], expected)
            self.assertFalse(result["printers"][0]["reachable"])

    def test_printer_failed_probe_without_jobs_stays_hidden(self):
        with patch.object(printer_status_mod.shutil, "which", return_value="/usr/bin/lpstat"), \
             patch.object(printer_status_mod, "device_uri_for", return_value="lpd://192.0.2.1/auto"), \
             patch.object(printer_status_mod, "uri_reachable", return_value=False), \
             patch.object(printer_status_mod, "run", side_effect=[
                 (0, "scheduler is running", ""),
                 (0, "OfficePrinter\n", ""),
                 (0, "system default destination: OfficePrinter", ""),
                 (0, "", ""),
             ]):
            result = printer_status_mod.get_status()
        self.assertFalse(result["visible"])
        self.assertEqual(result["jobs"], [])

    def test_printer_status_reports_stopped_cups_as_error(self):
        with patch.object(printer_status_mod.shutil, "which", return_value="/usr/bin/lpstat"), \
             patch.object(printer_status_mod, "run", return_value=(0, "scheduler is not running", "")):
            status = printer_status_mod.get_status()
        self.assertFalse(status["ok"])
        self.assertFalse(status["available"])
        self.assertFalse(status["visible"])
        self.assertEqual(status["error"], "scheduler is not running")

    def test_bluetooth_status_contract(self):
        rc, res, _ = run_session_json("bluetooth-status")
        self.assertEqual(rc, 0)
        self.assertEqual(res["version"], 1)
        self.assertIsInstance(res["ok"], bool)
        self.assertIsInstance(res["available"], bool)
        self.assertIsInstance(res["powered"], bool)
        self.assertIsInstance(res["connected"], list)
        self.assertIsInstance(res["paired_devices"], list)
        self.assertIsInstance(res["discovered"], list)
        self.assertIsInstance(res["text"], str)
        self.assertIsInstance(res["tooltip"], str)
        if res["ok"]:
            self.assertIsNone(res["error"])
        else:
            self.assertIsInstance(res["error"], str)

    def test_network_status_contract(self):
        rc, data, _ = run_session_json("network-status")
        self.assertEqual(rc, 0)
        self.assertEqual(data["version"], 1)
        self.assertIsInstance(data["ok"], bool)
        self.assertIsInstance(data["wifi_enabled"], bool)
        self.assertIn(data["status"], ("ok", "error"))
        self.assertIsInstance(data["networks"], list)
        self.assertIsInstance(data["vpns"], list)
        self.assertIsInstance(data["text"], str)
        self.assertIsInstance(data["tooltip"], str)
        if data["ok"]:
            self.assertIsNone(data["error"])
        else:
            self.assertIsInstance(data["error"], str)

    def test_bluetooth_action_contract(self):
        rc, payload, _ = run_session_json("bluetooth-action", "connect", "bad-mac")
        self.assertEqual(rc, 1)
        self.assertEqual(payload["version"], 1)
        self.assertFalse(payload["ok"])
        self.assertEqual(payload["action"], "connect")
        self.assertEqual(payload["error"], "Dispositivo inválido.")

        rc_unknown, unknown_payload, _ = run_session_json("bluetooth-action", "probe")
        self.assertEqual(rc_unknown, 1)
        self.assertEqual(unknown_payload["version"], 1)
        self.assertFalse(unknown_payload["ok"])
        self.assertEqual(unknown_payload["action"], "probe")
        self.assertEqual(unknown_payload["error"], "Ação Bluetooth desconhecida.")

    def test_network_action_contract(self):
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            code = net_action_mod.result(True, "wifi-on")
        self.assertEqual(code, 0)
        payload = json.loads(buf.getvalue())
        self.assertIn("ok", payload)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["action"], "wifi-on")
        self.assertIsNone(payload["error"])

        buf_err = io.StringIO()
        with patch("sys.stdout", buf_err):
            code = net_action_mod.result(False, "wifi-on", "A operação de rede expirou.", "timeout")
        self.assertEqual(code, 1)
        payload_err = json.loads(buf_err.getvalue())
        self.assertFalse(payload_err["ok"])
        self.assertEqual(payload_err["error"], "A operação de rede expirou.")
        self.assertEqual(payload_err["detail"], "timeout")

    def test_printer_action_contract(self):
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            printer_action_mod.out(True)
        payload = json.loads(buf.getvalue())
        self.assertTrue(payload["ok"])
        self.assertIsNone(payload["error"])

        buf_err = io.StringIO()
        with patch("sys.stdout", buf_err):
            printer_action_mod.out(False, "ID do trabalho ausente.")
        payload_err = json.loads(buf_err.getvalue())
        self.assertFalse(payload_err["ok"])
        self.assertEqual(payload_err["error"], "ID do trabalho ausente.")

    def test_weather_cities_contract(self):
        # 1. public_state envelope
        mock_state = {
            "selected": "auto",
            "cities": [
                {
                    "id": "tururu-cear-brasil--3.581--39.437",
                    "name": "Tururu",
                    "region": "Ceará",
                    "country": "Brasil",
                    "latitude": -3.58083,
                    "longitude": -39.43722,
                }
            ]
        }
        pub = weather_cities_mod.public_state(mock_state)
        self.assertIn("ok", pub)
        self.assertTrue(pub["ok"])
        self.assertIsNone(pub["error"])
        self.assertEqual(pub["selected"], "auto")
        self.assertEqual(pub["count"], 2)  # auto + 1 city
        self.assertEqual(len(pub["cities"]), 2)

        # 2. cmd_search short query
        buf = io.StringIO()
        with patch("sys.stdout", buf):
            args = MagicMock()
            args.query = "a"
            weather_cities_mod.cmd_search(args)
        res = json.loads(buf.getvalue())
        self.assertTrue(res["ok"])
        self.assertEqual(res["results"], [])
        self.assertIsNone(res["error"])

        # 3. cmd_search network failure envelope
        import urllib.error

        buf_err = io.StringIO()
        with patch("urllib.request.urlopen", side_effect=urllib.error.URLError("ConnError")), \
             patch("sys.stdout", buf_err), \
             self.assertRaises(SystemExit):
            args = MagicMock()
            args.query = "Fortaleza"
            weather_cities_mod.cmd_search(args)
        res_err = json.loads(buf_err.getvalue())
        self.assertFalse(res_err["ok"])
        self.assertEqual(res_err["results"], [])
        self.assertIn("URLError", res_err["error"])

    def test_game_status_contract(self):
        import tempfile

        def query_fake(proc_dir, apps_dir):
            env = os.environ.copy()
            env["QSGAME_PROC"] = proc_dir
            env["QSGAME_STEAMAPPS"] = apps_dir
            rc, payload, _ = run_session_json("game-status", env=env)
            self.assertEqual(rc, 0)
            return payload

        # 1. No games: empty envelope, inactive
        with tempfile.TemporaryDirectory() as proc_dir, \
             tempfile.TemporaryDirectory() as apps_dir:
            idle = query_fake(proc_dir, apps_dir)
            self.assertTrue(idle["ok"])
            self.assertFalse(idle["active"])
            self.assertEqual(idle["count"], 0)
            self.assertEqual(idle["games"], [])
            self.assertIsNone(idle["error"])

        # 2. Fake game process + manifest resolves the display name
        with tempfile.TemporaryDirectory() as proc_dir, \
             tempfile.TemporaryDirectory() as apps_dir:
            pid_dir = os.path.join(proc_dir, "4242")
            os.mkdir(pid_dir)
            with open(os.path.join(pid_dir, "cmdline"), "wb") as fh:
                fh.write(b"/home/u/.local/share/Steam/ubuntu12_32/reaper\0SteamLaunch\0AppId=228980\0steam_app_228980\0")
            with open(os.path.join(apps_dir, "appmanifest_228980.acf"), "w") as fh:
                fh.write('\t"name"\t\t"Pinball FX"\n')
            busy = query_fake(proc_dir, apps_dir)
            self.assertTrue(busy["ok"])
            self.assertTrue(busy["active"])
            self.assertEqual(busy["count"], 1)
            self.assertEqual(busy["games"][0]["app_id"], "228980")
            self.assertEqual(busy["games"][0]["name"], "Pinball FX")

        # 3. Unknown app id falls back to a generic label
        with tempfile.TemporaryDirectory() as proc_dir, \
             tempfile.TemporaryDirectory() as apps_dir:
            pid_dir = os.path.join(proc_dir, "9001")
            os.mkdir(pid_dir)
            with open(os.path.join(pid_dir, "cmdline"), "wb") as fh:
                fh.write(b"steam_app_999999\0")
            unknown = query_fake(proc_dir, apps_dir)
            self.assertTrue(unknown["active"])
            self.assertEqual(unknown["games"][0]["name"], "App 999999")

    def test_screen_recording_contract(self):
        st = screen_rec_mod.status()
        self.assertIn("ok", st)
        self.assertIsInstance(st["ok"], bool)
        self.assertIn("active", st)
        self.assertIsInstance(st["active"], bool)

    def test_compositor_dispatch_contract(self):
        script_path = os.path.join(SCRIPT_DIR, "compositor-dispatch.sh")
        self.assertTrue(os.path.isfile(script_path))
        self.assertTrue(os.access(script_path, os.X_OK))

        import subprocess
        import tempfile
        from pathlib import Path
        res = subprocess.run([script_path], capture_output=True, text=True)
        self.assertEqual(res.returncode, 1)
        self.assertIn("Usage:", res.stderr)

        with tempfile.TemporaryDirectory() as tmp:
            fake_hyprctl = Path(tmp) / "hyprctl"
            fake_hyprctl.write_text("#!/bin/sh\nexit 0\n")
            fake_hyprctl.chmod(0o755)
            env = os.environ.copy()
            env["PATH"] = f"{tmp}:{env.get('PATH', '')}"
            env["XDG_CURRENT_DESKTOP"] = "Hyprland"
            res_invalid = subprocess.run(
                [script_path, "nonexistent_action"],
                env=env, capture_output=True, text=True,
            )
            self.assertEqual(res_invalid.returncode, 1)
            self.assertIn("Unknown action", res_invalid.stderr)

    def test_session_action_contract(self):
        script_path = os.path.join(SCRIPT_DIR, "session-action.sh")
        self.assertTrue(os.path.isfile(script_path))
        self.assertTrue(os.access(script_path, os.X_OK))

        import subprocess
        res = subprocess.run([script_path], capture_output=True, text=True)
        self.assertEqual(res.returncode, 1)
        self.assertIn("Usage:", res.stderr)

        res_invalid = subprocess.run([script_path, "nonexistent_action"], capture_output=True, text=True)
        self.assertEqual(res_invalid.returncode, 1)
        self.assertIn("Unknown session action", res_invalid.stderr)


    def test_envelope_version_field(self):
        # Todo envelope {"ok": ...} carrega version == 1 (regra de contrato).
        import contextlib

        for argv in (
            ("sensors",),
            ("energy-profile", "status"),
            ("cpu-boost", "status"),
            ("battery-charge-limit", "status"),
            ("bar-settings", "get"),
            ("workspace-settings", "get"),
            ("glass-settings", "get"),
            ("font-settings", "get"),
            ("migrate-paths",),
        ):
            _, payload, _ = run_session_json(*argv)
            self.assertEqual(payload.get("version"), 1, argv)

        _, bt_action_payload, _ = run_session_json("bluetooth-action")
        self.assertEqual(bt_action_payload.get("version"), 1)

        pr_action_mod = import_script("printer_action", "printer-action.py")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            pr_action_mod.out(False, "probe")
        self.assertEqual(json.loads(buf.getvalue())["version"], 1)

        timeout_buf = io.StringIO()
        with patch.object(pr_action_mod.shutil, "which", return_value="/usr/bin/cancel"), \
             patch.object(pr_action_mod, "run_command", return_value=(124, "", "Tempo esgotado ao cancelar trabalho de impressão.")) as pr_rc, \
             contextlib.redirect_stdout(timeout_buf):
            exit_code = pr_action_mod.main(["cancel", "42"])
        self.assertEqual(exit_code, 124)
        self.assertEqual(pr_rc.call_args.kwargs.get("timeout"), 10)
        self.assertFalse(json.loads(timeout_buf.getvalue())["ok"])

    def test_qml_process_imports_and_qtobject_children(self):
        import pathlib
        import re

        root = pathlib.Path(SCRIPT_DIR).parent
        for qml in sorted(root.rglob("*.qml")):
            if "tests" in qml.relative_to(root).parts:
                continue
            text = qml.read_text(encoding="utf-8")
            if re.search(r"^\s*Process\s*\{", text, re.MULTILINE):
                self.assertIn("import Quickshell.Io", text, str(qml))
                self.assertNotRegex(
                    text,
                    r"(?ms)^QtObject\s*\{.*?\n\s{4}Process\s*\{",
                    f"{qml}: unnamed Process child inside QtObject root",
                )

    def test_qml_script_and_daemon_references_exist(self):
        import pathlib
        import re

        root = pathlib.Path(SCRIPT_DIR).parent
        script_pat = re.compile(r'scripts/([A-Za-z0-9_./-]+\.(?:py|sh))')
        daemon_pat = re.compile(r'session-daemon\.sh["\']\s*,\s*["\']([a-z0-9-]+)["\']')
        main_rs = (root / "system/lumeshell-session/src/main.rs").read_text(encoding="utf-8")

        missing_scripts = []
        missing_commands = []
        for qml in sorted(root.rglob("*.qml")):
            rel_parts = qml.relative_to(root).parts
            if any(part in ("tests", "packaging") for part in rel_parts):
                continue
            text = qml.read_text(encoding="utf-8")
            rel = str(qml.relative_to(root))
            for m in script_pat.finditer(text):
                target = root / "scripts" / m.group(1)
                if not target.is_file():
                    missing_scripts.append(f"{rel}: scripts/{m.group(1)}")
            for m in daemon_pat.finditer(text):
                cmd = m.group(1)
                if f'"{cmd}"' not in main_rs:
                    missing_commands.append(f"{rel}: {cmd}")

        self.assertEqual(missing_scripts, [], f"Missing script references in QML: {missing_scripts}")
        self.assertEqual(missing_commands, [], f"Unknown session-daemon subcommands in QML: {missing_commands}")


if __name__ == "__main__":
    unittest.main()

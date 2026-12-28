import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "update-notify.py"
SPEC = importlib.util.spec_from_file_location("update_notify", SCRIPT)
un = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(un)


class TestUpdateNotify(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.env = {"XDG_CACHE_HOME": str(self.root / "cache")}

    def tearDown(self):
        self.tmp.cleanup()

    def test_check_and_notify_dedupes_same_snapshot_and_flags_critical(self):
        payload = {
            "repo": {"count": 2, "items": ["linux 6.12.1 -> 6.12.2", "vim 9.1 -> 9.2"]},
            "aur": {"count": 1, "items": ["lume-shell 0.3.0 -> 0.3.1"]},
            "flatpak": {"count": 0, "items": []},
            "brew": {"count": 0, "items": []},
            "appimage": {"count": 0, "items": []},
        }
        calls = []

        def fake_send(summary, body, **kwargs):
            calls.append((summary, body, kwargs))
            return True

        with patch.object(un, "send_notification", side_effect=fake_send):
            first = un.check_and_notify(payload, env=self.env)
            second = un.check_and_notify(payload, env=self.env)

        self.assertTrue(first["data"]["notified"])
        self.assertFalse(second["data"]["notified"])
        self.assertEqual(len(calls), 1)
        self.assertIn("3 atualizações disponíveis", calls[0][0])
        self.assertIn("2 Repo, 1 AUR", calls[0][1])
        self.assertIn("linux", first["data"]["critical"])
        self.assertIn("lume-shell", first["data"]["critical"])

        # Clearing updates resets snapshot so the same batch notifies again later.
        empty = {"repo": {"count": 0, "items": []}}
        with patch.object(un, "send_notification", side_effect=fake_send):
            cleared = un.check_and_notify(empty, env=self.env)
            third = un.check_and_notify(payload, env=self.env)
        self.assertFalse(cleared["data"]["notified"])
        self.assertTrue(third["data"]["notified"])
        self.assertEqual(len(calls), 2)

    def test_post_status_detects_reboot_required(self):
        mod_dir = self.root / "modules"
        kernel_dir = mod_dir / "6.12.2-arch1-1"
        kernel_dir.mkdir(parents=True)
        (kernel_dir / "modules.dep").write_text("", encoding="utf-8")
        # Stale empty dir should be ignored.
        (mod_dir / "6.12.0-leftover").mkdir(parents=True)

        req = un.post_status(modules_dir=mod_dir, running_kernel="6.12.1-arch1-1")
        self.assertTrue(req["data"]["reboot_required"])
        self.assertEqual(req["data"]["installed_kernels"], ["6.12.2-arch1-1"])

        ok = un.post_status(modules_dir=mod_dir, running_kernel="6.12.2-arch1-1")
        self.assertFalse(ok["data"]["reboot_required"])

        # Missing/empty modules dir should not trigger false positive.
        empty_dir = self.root / "empty-modules"
        empty_dir.mkdir()
        self.assertFalse(un.post_status(modules_dir=empty_dir, running_kernel="6.12.1-arch1-1")["data"]["reboot_required"])

    def test_notify_done_sets_urgency_and_reboot_hint(self):
        calls = []

        def fake_send(summary, body, **kwargs):
            calls.append((summary, body, kwargs))
            return True

        with patch.object(un, "send_notification", side_effect=fake_send):
            un.notify_done(True, "Atualização concluída.", reboot_required=True)
            un.notify_done(False, "Falhou.", reboot_required=False)

        self.assertEqual(calls[0][2]["urgency"], "normal")
        self.assertIn("Reinício pendente", calls[0][1])
        self.assertEqual(calls[1][2]["urgency"], "critical")
        self.assertIn("Falha na atualização", calls[1][0])

    def test_build_terminal_command_modes(self):
        with patch.object(un.shutil, "which", return_value="/usr/bin/yay"):
            cmd = un.build_terminal_command("repo")
            self.assertIn("sudo pacman -Syu", cmd)
            self.assertIn("read -r _", cmd)
            self.assertIn("yay -Syu --aur", un.build_terminal_command("aur"))
            self.assertIn("flatpak update", un.build_terminal_command("flatpak"))
            self.assertIn("brew upgrade", un.build_terminal_command("brew"))
            self.assertIn("gearlever", un.build_terminal_command("appimage"))
            self.assertIn("yay -Syu", un.build_terminal_command("all"))

    def test_main_check_and_notify_rejects_invalid_and_nondict_json(self):
        with patch("sys.stdout", new_callable=io.StringIO) as out:
            rc = un.main(["update-notify.py", "check-and-notify", "[]"])
        self.assertEqual(rc, 2)
        self.assertFalse(json.loads(out.getvalue())["ok"])

        with patch("sys.stdout", new_callable=io.StringIO) as out:
            rc = un.main(["update-notify.py", "check-and-notify", "{bad"])
        self.assertEqual(rc, 2)
        self.assertFalse(json.loads(out.getvalue())["ok"])

        with patch.dict("os.environ", self.env, clear=False), \
             patch.object(un, "send_notification", return_value=True), \
             patch("sys.stdout", new_callable=io.StringIO) as out:
            rc = un.main([
                "update-notify.py", "check-and-notify",
                json.dumps({"repo": {"count": 1, "items": ["linux-zen-headers 6.12"]}}),
            ])
        self.assertEqual(rc, 0)
        data = json.loads(out.getvalue())["data"]
        self.assertTrue(data["notified"])
        self.assertIn("linux-zen-headers", data["critical"])


if __name__ == "__main__":
    unittest.main()

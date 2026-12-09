import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from tests.helpers import REPO_ROOT, session_bin


class NotificationStoreTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = Path(tempfile.mkdtemp(prefix="qs_notification_rust_test_"))
        self.env = os.environ.copy()
        self.env["XDG_DATA_HOME"] = str(self.temp_dir / "data")

    def tearDown(self):
        shutil.rmtree(self.temp_dir, ignore_errors=True)

    @staticmethod
    def notification(received_at, summary="Mensagem"):
        return {
            "receivedAt": received_at,
            "appName": "Elecwhat",
            "desktopEntry": "elecwhat",
            "appIcon": "elecwhat",
            "image": "",
            "summary": summary,
            "body": "Conteúdo da notificação",
            "urgency": 1,
            "hints": {"image-path": "/tmp/avatar.png"},
        }

    def _run_requests(self, requests):
        payload = "".join(json.dumps(req, ensure_ascii=False) + "\n" for req in requests)
        proc = subprocess.run(
            [session_bin(), "notification-store"],
            input=payload,
            text=True,
            capture_output=True,
            env=self.env,
            timeout=10,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        return [json.loads(line) for line in proc.stdout.splitlines() if line.strip()]

    def test_load_append_dedup_delete_and_clear(self):
        responses = self._run_requests([
            {"op": "append", "notification": self.notification(10000, "Antiga")},
            {"op": "append", "notification": self.notification(11000, "Antiga")},
            {"op": "append", "notification": self.notification(15000, "Nova")},
            {"op": "load", "limit": 10},
        ])
        self.assertTrue(responses[0]["inserted"])
        self.assertFalse(responses[1]["inserted"])
        self.assertEqual(responses[1]["item"]["id"], responses[0]["item"]["id"])
        self.assertTrue(responses[2]["inserted"])

        items = responses[3]["items"]
        self.assertEqual(
            [it["id"] for it in items],
            [responses[2]["item"]["id"], responses[0]["item"]["id"]],
        )
        self.assertTrue(items[0]["archived"])

        responses2 = self._run_requests([
            {"op": "delete", "id": responses[0]["item"]["id"]},
            {"op": "delete_group", "groupKey": "desktop:elecwhat"},
            {"op": "load", "limit": 10},
        ])
        self.assertTrue(responses2[0]["deleted"])
        self.assertEqual(responses2[1]["deleted"], 1)
        self.assertEqual(responses2[2]["items"], [])

    def test_ignores_battery_and_updates_image(self):
        bat = self.notification(20000, "Bateria")
        bat["appName"] = "Battery"

        img_dir = self.temp_dir / "data" / "lume-shell" / "notifications" / "images"
        img_dir.mkdir(parents=True, exist_ok=True)
        archived_img = img_dir / "notification-1.png"
        archived_img.write_bytes(b"pngdata")

        responses = self._run_requests([
            {"op": "append", "notification": bat},
            {"op": "append", "notification": self.notification(30000, "Foto")},
            {
                "op": "update_image",
                "notification": {
                    "receivedAt": 30000,
                    "appName": "Elecwhat",
                    "summary": "Foto",
                    "body": "Conteúdo da notificação",
                    "sourceImage": "",
                    "image": str(archived_img),
                },
            },
            {"op": "clear"},
            {"op": "load", "limit": 10},
        ])
        self.assertFalse(responses[0]["inserted"])
        self.assertIsNone(responses[0]["item"])
        self.assertTrue(responses[2]["updated"])
        self.assertEqual(responses[2]["item"]["image"], str(archived_img))
        self.assertEqual(responses[3]["type"], "cleared")
        self.assertEqual(responses[4]["items"], [])

    def test_notification_image_archiving_avoids_grab_to_image(self):
        repo_root = Path(REPO_ROOT)
        for folder in ("bar", "components", "notifications", "services"):
            for qml_file in (repo_root / folder).rglob("*.qml"):
                content = qml_file.read_text(encoding="utf-8")
                self.assertNotIn(
                    "grabToImage(",
                    content,
                    f"Unexpected grabToImage() call in {qml_file}",
                )

        card_qml = (repo_root / "components" / "NotificationCardContent.qml").read_text(encoding="utf-8")
        self.assertNotIn("archiveNotificationImage", card_qml)
        self.assertNotIn("captureWindow", card_qml)

        bar_qml = (repo_root / "bar" / "Bar.qml").read_text(encoding="utf-8")
        self.assertIn("NotificationImageArchiver", bar_qml)


if __name__ == "__main__":
    unittest.main()

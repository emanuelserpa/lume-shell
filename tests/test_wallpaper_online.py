import importlib.util
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

SCRIPTS_DIR = Path(__file__).resolve().parents[1] / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import wallpaper_online


class TestWallpaperOnline(unittest.TestCase):
    def test_sanitize_filename_and_url_allowlist(self):
        self.assertEqual(wallpaper_online.sanitize_filename("../../evil name!.png"), "evil-name.png")
        self.assertEqual(wallpaper_online.sanitize_filename("noext", ".webp"), "noext.webp")

        self.assertEqual(
            wallpaper_online.validate_download_url("https://w.wallhaven.cc/full/9o/wallhaven-9oe8yd.jpg"),
            "https://w.wallhaven.cc/full/9o/wallhaven-9oe8yd.jpg",
        )
        with self.assertRaises(ValueError):
            wallpaper_online.validate_download_url("http://w.wallhaven.cc/full/9o/a.jpg")
        with self.assertRaises(ValueError):
            wallpaper_online.validate_download_url("https://evil.example.com/a.jpg")

    def test_parse_wallhaven_and_bing_payloads(self):
        with tempfile.TemporaryDirectory() as tmp:
            dl = Path(tmp)
            existing = dl / "wallhaven-abc123.png"
            existing.write_bytes(b"pngdata")

            wh_items = wallpaper_online.parse_wallhaven_items({
                "data": [
                    {
                        "id": "abc123",
                        "path": "https://w.wallhaven.cc/full/ab/wallhaven-abc123.png",
                        "resolution": "1920x1080",
                        "category": "general",
                        "thumbs": {"large": "https://th.wallhaven.cc/lg/ab/abc123.jpg"},
                    }
                ]
            }, dl)
            self.assertEqual(len(wh_items), 1)
            self.assertTrue(wh_items[0]["downloaded"])
            self.assertEqual(wh_items[0]["filename"], "wallhaven-abc123.png")

            bing_items = wallpaper_online.parse_bing_items({
                "images": [
                    {
                        "startdate": "20261207",
                        "hsh": "deadbeef1234",
                        "urlbase": "/th?id=OHR.Test_PT-BR",
                        "title": "Nascer do sol",
                    }
                ]
            }, dl)
            self.assertEqual(len(bing_items), 1)
            self.assertFalse(bing_items[0]["downloaded"])
            self.assertEqual(bing_items[0]["fullUrl"], "https://www.bing.com/th?id=OHR.Test_PT-BR_1920x1080.jpg")
            self.assertEqual(bing_items[0]["filename"], "bing-20261207-deadbeef.jpg")

    def test_download_wallpaper_streams_and_rejects_non_image(self):
        with tempfile.TemporaryDirectory() as tmp:
            dl = Path(tmp)

            fake_resp = MagicMock()
            fake_resp.headers = {"content-type": "image/jpeg"}
            fake_resp.iter_content.return_value = [b"\xff\xd8\xff", b"jpegdata"]
            fake_resp.__enter__.return_value = fake_resp

            with patch.object(wallpaper_online.requests, "get", return_value=fake_resp) as get_mock:
                out = wallpaper_online.download_wallpaper(
                    "https://w.wallhaven.cc/full/9o/wallhaven-9oe8yd.jpg",
                    "wallhaven-9oe8yd.jpg",
                    dl,
                )
                self.assertEqual(out, dl / "wallhaven-9oe8yd.jpg")
                self.assertEqual(out.read_bytes(), b"\xff\xd8\xffjpegdata")

                # Re-running returns cached local file without second HTTP request.
                cached = wallpaper_online.download_wallpaper(
                    "https://w.wallhaven.cc/full/9o/wallhaven-9oe8yd.jpg",
                    "wallhaven-9oe8yd.jpg",
                    dl,
                )
                self.assertEqual(cached, out)
                self.assertEqual(get_mock.call_count, 1)

            bad_resp = MagicMock()
            bad_resp.headers = {"content-type": "text/html"}
            bad_resp.__enter__.return_value = bad_resp
            with patch.object(wallpaper_online.requests, "get", return_value=bad_resp):
                with self.assertRaises(ValueError):
                    wallpaper_online.download_wallpaper(
                        "https://www.bing.com/th?id=test.jpg",
                        "bing-test.jpg",
                        dl,
                    )

    def test_cmd_online_save_downloads_without_applying(self):
        action_spec = importlib.util.spec_from_file_location(
            "wallpaper_action_save_test", SCRIPTS_DIR / "wallpaper-action.py"
        )
        action_mod = importlib.util.module_from_spec(action_spec)
        action_spec.loader.exec_module(action_mod)

        with tempfile.TemporaryDirectory() as tmp:
            dl = Path(tmp)
            fake_file = dl / "wallhaven-save1.jpg"
            fake_file.write_bytes(b"img")
            with patch.object(action_mod, "resolve_download_dir", return_value=dl), \
                 patch.object(wallpaper_online, "download_wallpaper", return_value=fake_file), \
                 patch.object(action_mod, "apply_wallpaper") as apply_mock:
                rc = action_mod.cmd_online_save("https://w.wallhaven.cc/full/9o/wallhaven-save1.jpg", "wallhaven-save1.jpg")
            self.assertEqual(rc, 0)
            apply_mock.assert_not_called()


if __name__ == "__main__":
    unittest.main()

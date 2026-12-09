#!/usr/bin/env python3
import hashlib
import json
import os
import shutil
import sqlite3
import struct
import subprocess
import tempfile
import unittest
import zlib
from contextlib import closing
from pathlib import Path

from tests.helpers import run_session, run_session_json, session_bin


def _minimal_png_bytes(width=4, height=4):
    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack("!I", len(data)) + tag + data + struct.pack("!I", crc)

    raw_rows = b"".join(b"\x00" + (b"\x20\x80\xff" * width) for _ in range(height))
    ihdr = struct.pack("!IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw_rows))
        + chunk(b"IEND", b"")
    )


def _install_fake_wl_clipboard(bin_dir: Path, payload: bytes, mime: str, out_capture: Path):
    payload_file = bin_dir / "payload.bin"
    payload_file.write_bytes(payload)

    wl_paste = bin_dir / "wl-paste"
    wl_paste.write_text(
        f"#!/bin/sh\n"
        f"if [ \"$1\" = \"--list-types\" ]; then\n"
        f"  printf '%s\\n' '{mime}'\n"
        f"  exit 0\n"
        f"fi\n"
        f"cat '{payload_file}'\n",
        encoding="utf-8",
    )
    wl_paste.chmod(0o755)

    wl_copy = bin_dir / "wl-copy"
    wl_copy.write_text(
        f"#!/bin/sh\n"
        f"printf '%s\\n' \"$*\" > '{out_capture}.args'\n"
        f"cat > '{out_capture}'\n",
        encoding="utf-8",
    )
    wl_copy.chmod(0o755)


class ClipboardCliIntegrationTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="qs_clip_rust_int_"))
        self.data_home = self.root / "data"
        self.state_home = self.root / "state"
        self.cache_home = self.root / "cache"
        self.fake_bin = self.root / "bin"
        self.fake_bin.mkdir(parents=True)
        self.restored_payload = self.root / "restored.bin"

        self.env = os.environ.copy()
        self.env["XDG_DATA_HOME"] = str(self.data_home)
        self.env["XDG_STATE_HOME"] = str(self.state_home)
        self.env["XDG_CACHE_HOME"] = str(self.cache_home)
        self.env["PATH"] = f"{self.fake_bin}:/usr/bin:/bin"

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def test_capture_snapshot_restore_and_remove_text(self):
        _install_fake_wl_clipboard(
            self.fake_bin, b"https://example.com\nline 2", "text/plain;charset=utf-8", self.restored_payload
        )
        proc = subprocess.run(
            [session_bin(), "clipboard-capture"],
            input=b"https://example.com\nline 2",
            env=self.env,
            capture_output=True,
            timeout=10,
        )
        self.assertEqual(proc.returncode, 0)

        rc, snap, _ = run_session_json("launcher", "clipboard-snapshot", "20", env=self.env)
        self.assertEqual(rc, 0)
        self.assertTrue(snap["available"])
        self.assertEqual(snap["backend"], "native")
        self.assertEqual(len(snap["items"]), 1)
        item = snap["items"][0]
        self.assertEqual(item["type"], "text")
        self.assertEqual(item["icon"], "󰌷")
        self.assertEqual(
            item["signature"],
            hashlib.sha256(b"https://example.com\nline 2").hexdigest(),
        )

        # Reject wrong signature on restore
        rc, bad, _ = run_session_json(
            "launcher", "clipboard-restore", item["id"], "wrong-sig", env=self.env
        )
        self.assertEqual(rc, 0)
        self.assertFalse(bad["ok"])

        # Restore with matching signature
        rc, good, _ = run_session_json(
            "launcher", "clipboard-restore", item["id"], item["signature"], env=self.env
        )
        self.assertEqual(rc, 0)
        self.assertTrue(good["ok"])
        self.assertEqual(self.restored_payload.read_bytes(), b"https://example.com\nline 2")

        # Remove item
        rc, removed, _ = run_session_json(
            "launcher", "clipboard-remove", item["id"], item["signature"], env=self.env
        )
        self.assertEqual(rc, 0)
        self.assertTrue(removed["ok"])
        rc, empty_snap, _ = run_session_json("launcher", "clipboard-snapshot", "20", env=self.env)
        self.assertEqual(empty_snap["items"], [])

    def test_restore_fails_when_wl_copy_exits_without_reading_stdin(self):
        large_text = b"A" * (1024 * 1024)
        _install_fake_wl_clipboard(self.fake_bin, large_text, "text/plain", self.restored_payload)
        subprocess.run(
            [session_bin(), "clipboard-capture"],
            input=large_text,
            env=self.env,
            capture_output=True,
            timeout=10,
            check=True,
        )
        rc, snap, _ = run_session_json("launcher", "clipboard-snapshot", "20", env=self.env)
        self.assertEqual(rc, 0)
        large_item = snap["items"][0]

        wl_copy = self.fake_bin / "wl-copy"
        wl_copy.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        wl_copy.chmod(0o755)
        rc, failed_restore, _ = run_session_json(
            "launcher", "clipboard-restore", large_item["id"], large_item["signature"], env=self.env
        )
        self.assertEqual(rc, 0)
        self.assertFalse(failed_restore["ok"])

    def test_capture_and_thumbnails_for_image(self):
        png = _minimal_png_bytes(800, 600)
        _install_fake_wl_clipboard(self.fake_bin, png, "image/png", self.restored_payload)
        proc = subprocess.run(
            [session_bin(), "clipboard-capture"],
            input=png,
            env=self.env,
            capture_output=True,
            timeout=10,
        )
        self.assertEqual(proc.returncode, 0)

        rc, snap, _ = run_session_json("launcher", "clipboard-snapshot", "20", env=self.env)
        self.assertEqual(rc, 0)
        item = snap["items"][0]
        self.assertEqual(item["type"], "image")

        rc, thumbs, _ = run_session_json(
            "launcher",
            "clipboard-thumbnails",
            json.dumps([{"id": item["id"], "mime": item["mime"]}]),
            env=self.env,
        )
        self.assertEqual(rc, 0)
        thumb_uri = thumbs["thumbnails"][item["id"]]
        self.assertTrue(thumb_uri.startswith("file://"))
        self.assertTrue(Path(thumb_uri.removeprefix("file://")).is_file())

    def test_pause_prevents_capture_and_db_creation(self):
        rc, state1, _ = run_session_json("launcher", "clipboard-capture-state", env=self.env)
        self.assertEqual(rc, 0)
        self.assertFalse(state1["paused"])

        rc, paused, _ = run_session_json("launcher", "clipboard-capture", "pause", env=self.env)
        self.assertEqual(rc, 0)
        self.assertTrue(paused["paused"])

        _install_fake_wl_clipboard(self.fake_bin, b"secret-when-paused", "text/plain", self.restored_payload)
        proc = subprocess.run(
            [session_bin(), "clipboard-capture"],
            input=b"secret-when-paused",
            env=self.env,
            capture_output=True,
            timeout=10,
        )
        self.assertEqual(proc.returncode, 0)
        db_file = self.data_home / "lume-shell" / "clipboard" / "clipboard.db"
        self.assertFalse(db_file.exists())

    def test_missing_wl_clipboard_returns_unavailable(self):
        no_wl_env = self.env.copy()
        no_wl_env["PATH"] = str(self.root / "empty-bin")
        (self.root / "empty-bin").mkdir()
        rc, snap, _ = run_session_json("launcher", "clipboard-snapshot", "10", env=no_wl_env)
        self.assertEqual(rc, 0)
        self.assertFalse(snap["available"])
        self.assertIn("wl-clipboard não disponível", snap["error"])

    def test_change_file_mode_is_private_and_stable(self):
        rc, _, _ = run_session_json("launcher", "clipboard-capture-state", env=self.env)
        self.assertEqual(rc, 0)
        # Ensure clipboard-status initializes change file with 0o600
        rc_s = run_session("clipboard-status", env=self.env)
        self.assertEqual(rc_s.returncode, 0)
        change_file = self.cache_home / "lume-shell" / "clipboard-change"
        self.assertEqual(change_file.stat().st_mode & 0o777, 0o600)


if __name__ == "__main__":
    unittest.main()

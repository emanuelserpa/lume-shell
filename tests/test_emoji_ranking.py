import json
import os
import tempfile
import unittest
from pathlib import Path

from tests.helpers import run_session_json


class EmojiRankingTests(unittest.TestCase):
    def test_empty_picker_shows_emoji_instead_of_catalog_punctuation(self):
        with tempfile.TemporaryDirectory() as state_home:
            env = os.environ.copy()
            env["XDG_STATE_HOME"] = state_home
            rc, data, _ = run_session_json("launcher", "emoji", "", env=env)
            self.assertEqual(rc, 0)
            items = data["items"]

            self.assertEqual(len(items), 40)
            chars = {item["char"] for item in items}
            self.assertIn("❤️", chars)
            self.assertTrue(chars.isdisjoint({"[", "]", "(", ")", ".", ","}))

    def test_search_does_not_return_punctuation_catalog_entries(self):
        with tempfile.TemporaryDirectory() as state_home:
            env = os.environ.copy()
            env["XDG_STATE_HOME"] = state_home
            rc, data, _ = run_session_json("launcher", "emoji", "abertura", env=env)
            self.assertEqual(rc, 0)
            chars = {item["char"] for item in data["items"]}
            self.assertIn("🪟", chars)
            self.assertNotIn("[", chars)

    def test_repeated_use_moves_emoji_to_top_of_popular_results(self):
        with tempfile.TemporaryDirectory() as state_home:
            env = os.environ.copy()
            env["XDG_STATE_HOME"] = state_home
            least_popular = "🪟"

            for _ in range(2):
                rc, _, _ = run_session_json("launcher", "emoji-mark", least_popular, env=env)
                self.assertEqual(rc, 0)

            rc, ranked, _ = run_session_json("launcher", "emoji", "", env=env)
            self.assertEqual(rc, 0)
            self.assertEqual(ranked["items"][0]["char"], least_popular)

    def test_popular_punctuation_is_filtered_before_ranking(self):
        with tempfile.TemporaryDirectory() as directory:
            catalog = Path(directory) / "emojis.json"
            catalog.write_text(json.dumps([
                {"char": "[", "name": "Abertura", "keywords": ["abertura"], "pop": 9999},
                {"char": "🏽", "name": "Pele morena", "keywords": ["abertura", "pele"], "pop": 8888},
                {"char": "🪟", "name": "Janela", "keywords": ["abertura"], "pop": 0},
            ]), encoding="utf-8")
            env = os.environ.copy()
            env["XDG_STATE_HOME"] = directory
            env["LUMESHELL_EMOJI_DB"] = str(catalog)
            for query in ("", "abertura"):
                with self.subTest(query=query):
                    rc, data, _ = run_session_json("launcher", "emoji", query, env=env)
                    self.assertEqual(rc, 0)
                    self.assertEqual([item["char"] for item in data["items"]], ["🪟"])


if __name__ == "__main__":
    unittest.main()

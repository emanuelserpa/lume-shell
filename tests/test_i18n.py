import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
I18N_DIR = ROOT / "services" / "i18n"


def _load_strings(path: Path) -> dict[str, str]:
    raw = path.read_text(encoding="utf-8")
    match = re.search(r"var\s+STRINGS\s*=\s*(\{.*\})\s*$", raw, re.DOTALL)
    assert match is not None, f"Could not find var STRINGS = {{...}} in {path}"
    data = json.loads(match.group(1))
    assert isinstance(data, dict), f"STRINGS must be a JSON object in {path}"
    return data


def _placeholders(value: str) -> set[str]:
    return set(re.findall(r"\{([a-zA-Z0-9_]+)\}", value))


class I18nCatalogTests(unittest.TestCase):
    def test_catalog_key_and_placeholder_parity(self):
        pt = _load_strings(I18N_DIR / "pt_BR.js")
        en = _load_strings(I18N_DIR / "en_US.js")

        self.assertGreater(len(pt), 0)
        self.assertEqual(set(pt.keys()), set(en.keys()))

        for key in sorted(pt.keys()):
            self.assertIsInstance(pt[key], str, key)
            self.assertIsInstance(en[key], str, key)
            self.assertTrue(pt[key].strip(), f"Empty pt_BR string for {key}")
            self.assertTrue(en[key].strip(), f"Empty en_US string for {key}")
            self.assertEqual(
                _placeholders(pt[key]),
                _placeholders(en[key]),
                f"Placeholder mismatch for {key}",
            )


if __name__ == "__main__":
    unittest.main()

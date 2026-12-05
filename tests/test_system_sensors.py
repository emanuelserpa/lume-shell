import unittest

from tests.helpers import run_session_json


class TestSystemSensors(unittest.TestCase):
    def test_sensors_cli_contract(self):
        rc, result, _ = run_session_json("sensors")
        self.assertEqual(rc, 0)
        self.assertTrue(result["ok"])
        self.assertEqual(result["version"], 1)
        self.assertIsNone(result["error"])
        self.assertIn("temperature", result)
        self.assertIsInstance(result["temperature"]["available"], bool)
        self.assertIsInstance(result["temperature"]["temp_c"], (int, float))
        self.assertIsInstance(result["temperature"]["sensor"], str)
        self.assertIn("fan", result)
        self.assertIsInstance(result["fan"]["available"], bool)
        self.assertIsInstance(result["fan"]["rpm"], int)
        self.assertIsInstance(result["fan"]["sensor"], str)


if __name__ == "__main__":
    unittest.main()

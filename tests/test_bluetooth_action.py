import unittest

from tests.helpers import run_session_json


class BluetoothActionContractTests(unittest.TestCase):
    def test_bluetooth_action_rejects_empty_unknown_and_invalid_mac_before_dbus(self):
        rc, empty_payload, _ = run_session_json("bluetooth-action")
        self.assertEqual(rc, 1)
        self.assertEqual(empty_payload["version"], 1)
        self.assertFalse(empty_payload["ok"])
        self.assertEqual(empty_payload["action"], "")
        self.assertEqual(empty_payload["error"], "Ação inválida.")

        rc, unknown_payload, _ = run_session_json("bluetooth-action", "invalid-op")
        self.assertEqual(rc, 1)
        self.assertEqual(unknown_payload["version"], 1)
        self.assertFalse(unknown_payload["ok"])
        self.assertEqual(unknown_payload["action"], "invalid-op")
        self.assertEqual(unknown_payload["error"], "Ação Bluetooth desconhecida.")

        for action in ("connect", "disconnect", "trust", "remove", "pair"):
            rc, bad_mac, _ = run_session_json("bluetooth-action", action, "not-a-mac")
            self.assertEqual(rc, 1)
            self.assertEqual(bad_mac["version"], 1)
            self.assertFalse(bad_mac["ok"])
            self.assertEqual(bad_mac["action"], action)
            self.assertEqual(bad_mac["error"], "Dispositivo inválido.")


if __name__ == "__main__":
    unittest.main()

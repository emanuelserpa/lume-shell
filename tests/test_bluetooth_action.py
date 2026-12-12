import contextlib
import io
import unittest
from unittest.mock import patch

from tests.helpers import import_script

bluetooth_action = import_script("bluetooth_action", "bluetooth-action.py")


class BluetoothTrustPolicyTests(unittest.TestCase):
    def _run(self, action):
        with patch.object(bluetooth_action.sys, "argv", ["bluetooth-action.py", action, "AA:BB:CC:DD:EE:FF"]), \
             patch.object(bluetooth_action, "run_bt", return_value=(0, "", "")) as run_bt, \
             contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(bluetooth_action.main(), 0)
        return run_bt

    def test_connect_never_implicitly_trusts_device(self):
        run_bt = self._run("connect")
        run_bt.assert_called_once_with(
            ["bluetoothctl", "connect", "AA:BB:CC:DD:EE:FF"], timeout=20
        )

    def test_pair_does_not_implicitly_trust_or_connect(self):
        run_bt = self._run("pair")
        run_bt.assert_called_once_with(
            ["bluetoothctl", "pair", "AA:BB:CC:DD:EE:FF"], timeout=35
        )


if __name__ == "__main__":
    unittest.main()

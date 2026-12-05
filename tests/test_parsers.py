#!/usr/bin/env python3
import sys
sys.dont_write_bytecode = True
import unittest
from unittest.mock import patch
from tests.helpers import import_script
from network_utils import prefer_ipv4_resolution

lp_mod = import_script("printer_status", "printer-status.py")


class TestNetworkUtilities(unittest.TestCase):
    def test_ipv4_preference_forces_address_family(self):
        import socket

        with patch("network_utils.socket.getaddrinfo") as original:
            prefer_ipv4_resolution()
            socket.getaddrinfo("example", 443, socket.AF_UNSPEC)

        self.assertEqual(original.call_args.args[:3], ("example", 443, socket.AF_INET))


class TestPrinterParsers(unittest.TestCase):
    # Real `lpq -P EPSON-L4150-Series` lines (pt-BR locale). Columns use
    # single spaces in places, so fixed 2-space splitting misaligned and
    # every title fell back to the job id.
    def test_parse_lpq_job_line(self):
        res = lp_mod.parse_lpq_line(
            "1st     emanuel 83      teste-nome-documento            1024 bytes")
        self.assertEqual(res, ("1st", "emanuel", "83", "teste-nome-documento"))

    def test_parse_lpq_active_line(self):
        res = lp_mod.parse_lpq_line(
            "active  emanuel 84      FICHA ACOMPANHAMENTO.pdf          500736 bytes")
        self.assertEqual(res, ("active", "emanuel", "84", "FICHA ACOMPANHAMENTO.pdf"))

    def test_parse_lpq_headers_rejected(self):
        self.assertIsNone(lp_mod.parse_lpq_line(
            "Ordem   Dono    Trab    Arquivo(s)                      Tamanho total"))
        self.assertIsNone(lp_mod.parse_lpq_line(
            "Rank   Owner   Job  File(s)                         Total size"))
        self.assertIsNone(lp_mod.parse_lpq_line(""))
        self.assertIsNone(lp_mod.parse_lpq_line("EPSON-L4150-Series está pronta"))


if __name__ == "__main__":
    unittest.main()

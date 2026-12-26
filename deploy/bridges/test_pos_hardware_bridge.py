#!/usr/bin/env python3
"""Unit and loopback integration tests for Statera POS Physical Hardware Bridge."""
import hashlib, hmac, json, os, socket, sys, threading, unittest, urllib.error, urllib.request
from http.server import ThreadingHTTPServer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pos_hardware_bridge as bridge  # noqa: E402

TEST_SECRET = "statera-pos-test-secret-2026-hmac"


def _sign(raw: bytes, secret: str = TEST_SECRET) -> str:
    return "sha256=" + hmac.new(secret.encode("utf-8"), raw, hashlib.sha256).hexdigest()


class PosHardwareEncodingTests(unittest.TestCase):
    def test_cp858_euro_and_german_umlauts_receipt(self) -> None:
        qr = "V0;TSE-DE-991;Kassenbeleg-V1;Beleg^42^1990;101;55;2026-12-26T18:30:00Z;SIGABC123"
        buf = bridge.encode_kassensichv_receipt_escpos({
            "org_name": "Gasthof Zur Brücke",
            "address": "Mühlenstraße 7",
            "city": "10115 Berlin",
            "vat_id": "DE123456789",
            "receipt_number": "42",
            "timestamp": "2026-12-26 19:30",
            "items": [
                {"name": "Käsespätzle", "qty": 1, "unit_minor": 1070, "vat_rate_bps": 700},
                {"name": "Weißbier 0,5l", "qty": 2, "unit_minor": 460, "vat_rate_bps": 1900},
            ],
            "tse_serial": "TSE-DE-991",
            "tse_tx_number": 101,
            "tse_sig_counter": 55,
            "tse_signature": "SIGABC123",
            "qr_data": qr,
            "open_drawer": True,
        })
        self.assertTrue(buf.startswith(b"\x1b\x40\x1b\x74\x13"))  # ESC @ + ESC t 19 (CP858)
        self.assertIn("Gasthof Zur Brücke".encode("cp858"), buf)
        self.assertIn("Käsespätzle".encode("cp858"), buf)
        self.assertIn("Weißbier".encode("cp858"), buf)
        self.assertIn(b"\xd5", buf)  # CP858 Euro symbol €
        # Exact 7% (10,70 -> 10,00 net + 0,70 VAT) and 19% (9,20 -> 7,73 net + 1,47 VAT)
        for txt in ("10,00 €", "0,70 €", "7,73 €", "1,47 €", "19,90 €"):
            self.assertIn(txt.encode("cp858"), buf)
        # Paper cut GS V 66 0 followed by cash drawer kick ESC p 0 25 250
        self.assertTrue(buf.endswith(b"\x1d\x56\x42\x00\x1b\x70\x00\x19\xfa"))

    def test_gs_paren_k_qr_code_length_framing(self) -> None:
        for qr_payload in (
            "V0;SN123456;Kassenbeleg-V1;Beleg^7^1250;10;11;2026-12-26T18:00:00Z;SIG",
            "V0;SN123456;Kassenbeleg-V1;" + ("X" * 300),  # exercises pH > 0 little-endian framing
        ):
            qr_bytes = bridge.encode_escpos_qr(qr_payload, module_size=5, ec_level=0x31)
            raw = qr_payload.encode("utf-8")
            store_len = len(raw) + 3
            expected_store = b"\x1d\x28\x6b" + bytes([store_len & 0xFF, (store_len >> 8) & 0xFF, 0x31, 0x50, 0x30]) + raw
            self.assertIn(b"\x1d\x28\x6b\x04\x00\x31\x41\x32\x00", qr_bytes)
            self.assertIn(b"\x1d\x28\x6b\x03\x00\x31\x43\x05", qr_bytes)
            self.assertIn(b"\x1d\x28\x6b\x03\x00\x31\x45\x31", qr_bytes)
            self.assertIn(expected_store, qr_bytes)
            self.assertTrue(qr_bytes.endswith(b"\x1d\x28\x6b\x03\x00\x31\x51\x30"))

    def test_kitchen_ticket_and_cash_drawer_bytes(self) -> None:
        ticket = bridge.encode_kitchen_ticket_escpos({
            "station": "Küche", "table": "14", "course": "Hauptgang",
            "items": [{"qty": 2, "name": "Rösti mit Öl", "modifiers": ["ohne Knoblauch"]}],
            "kitchen_note": "Allergie: Nüsse",
        })
        self.assertTrue(ticket.startswith(b"\x1b\x40\x1b\x74\x13"))
        for txt in ("KÜCHE", "Rösti mit Öl", "Nüsse"):
            self.assertIn(txt.encode("cp858"), ticket)
        self.assertTrue(ticket.endswith(b"\x1d\x56\x42\x00"))
        self.assertEqual(bridge.ESC_CASH_DRAWER_KICK, b"\x1b\x70\x00\x19\xfa")

    def test_zvt_bcd_exact_cent_encoding(self) -> None:
        frame = bridge.encode_zvt_authorization_frame(1250)
        self.assertEqual(frame, b"\x06\x01\x0a\x04\x00\x00\x00\x00\x12\x50\x49\x09\x78")
        self.assertEqual(frame[4:10].hex(), "000000001250")
        self.assertEqual(bridge.encode_zvt_authorization_frame(12345)[4:10], b"\x00\x00\x00\x01\x23\x45")
        for bad in (0, -50, True, "1250"):
            with self.assertRaises(ValueError):
                bridge.encode_zvt_authorization_frame(bad)  # type: ignore[arg-type]

    def test_ssrf_non_private_ip_and_bad_usb_rejected(self) -> None:
        for ip in ("127.0.0.1", "10.20.30.40", "172.16.5.9", "192.168.1.91", "::1"):
            self.assertEqual(bridge.validate_private_lan_target(ip, 9100), (ip, 9100))
        for bad_ip in ("8.8.8.8", "1.1.1.1", "169.254.169.254", "172.32.0.1", "printer.local", "0.0.0.0", "::ffff:8.8.8.8"):
            with self.assertRaises(ValueError):
                bridge.validate_private_lan_target(bad_ip, 9100)
        self.assertEqual(bridge.validate_usb_device("/dev/usb/lp0"), "/dev/usb/lp0")
        for bad_dev in ("/etc/passwd", "/dev/usb/lp0/../sda", "/tmp/lp0"):
            with self.assertRaises(ValueError):
                bridge.validate_usb_device(bad_dev)


class PosHardwareHttpServerTests(unittest.TestCase):
    def setUp(self) -> None:
        self._env_backup = {k: os.environ.get(k) for k in ("STATERA_WEBHOOK_SECRET", "STATERA_POS_BRIDGE_LIVE", "POS_BRIDGE_QUIET")}
        os.environ["STATERA_WEBHOOK_SECRET"] = TEST_SECRET
        os.environ["STATERA_POS_BRIDGE_LIVE"] = "0"
        os.environ["POS_BRIDGE_QUIET"] = "1"
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), bridge.PosHardwareHandler)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def tearDown(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        for k, v in self._env_backup.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    def _post(self, payload: dict, sig: str | None = None) -> tuple[int, dict]:
        raw = json.dumps(payload).encode("utf-8")
        headers = {"Content-Type": "application/json", "X-Statera-Signature": _sign(raw) if sig is None else sig}
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}/", data=raw, headers=headers, method="POST")
        try:
            with urllib.request.urlopen(req, timeout=5) as resp:
                return resp.status, json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as err:
            with err:
                return err.code, json.loads(err.read().decode("utf-8"))

    def test_health_hmac_403_and_startup_secret_guard(self) -> None:
        with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=5) as resp:
            self.assertEqual(resp.status, 200)
            body = json.loads(resp.read().decode("utf-8"))
            self.assertTrue(body["ok"] and body["secret_configured"] and not body["live_armed"])
        code, res = self._post({"action": "open_drawer", "host": "127.0.0.1"}, sig="sha256=deadbeef")
        self.assertEqual(code, 403)
        self.assertFalse(res["ok"])
        os.environ["STATERA_WEBHOOK_SECRET"] = "too-short"
        raw = json.dumps({"action": "open_drawer", "host": "127.0.0.1"}).encode("utf-8")
        code2, _ = self._post({"action": "open_drawer", "host": "127.0.0.1"}, sig=_sign(raw, "too-short"))
        self.assertEqual(code2, 403)
        with self.assertRaises(SystemExit):
            bridge.main()

    def test_ssrf_http_400_and_dry_run_vs_live_arming_gate(self) -> None:
        code_ssrf, res_ssrf = self._post({"action": "open_drawer", "host": "8.8.8.8"})
        self.assertEqual(code_ssrf, 400)
        self.assertIn("RFC1918", res_ssrf["error"])

        code_rec, res_rec = self._post({
            "action": "print_receipt", "host": "192.168.10.21", "org_name": "Bistro Süd",
            "items": [{"name": "Brötchen", "qty": 1, "unit_minor": 321, "vat_rate_bps": 700}],
            "tse_serial": "TSE-1", "tse_tx_number": 5, "tse_sig_counter": 9, "tse_signature": "ABCD",
        })
        self.assertEqual(code_rec, 200)
        self.assertEqual(res_rec["mode"], "dry_run")
        self.assertIn("1d286b", res_rec["payload_hex"])

        code_k, res_k = self._post({
            "action": "print_kitchen", "usb_device": "/dev/usb/lp0", "table": "5",
            "items": [{"qty": 1, "name": "Käseplatte"}],
        })
        self.assertEqual(code_k, 200)
        self.assertEqual(res_k["target"], "/dev/usb/lp0")

        code_z, res_z = self._post({"action": "zvt_authorize", "host": "192.168.10.50", "amount_minor": 1250})
        self.assertEqual(code_z, 200)
        self.assertEqual(res_z["bcd_amount_hex"], "000000001250")

        code_blk, res_blk = self._post({"action": "open_drawer", "host": "127.0.0.1", "dry_run": False})
        self.assertEqual(code_blk, 403)
        self.assertIn("STATERA_POS_BRIDGE_LIVE=1", res_blk["error"])

    def test_live_armed_escpos_and_zvt_loopback(self) -> None:
        os.environ["STATERA_POS_BRIDGE_LIVE"] = "1"
        received: list[bytes] = []

        def _printer_sink(srv: socket.socket) -> None:
            conn, _ = srv.accept()
            with conn:
                received.append(conn.recv(4096))

        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as psrv:
            psrv.bind(("127.0.0.1", 0))
            psrv.listen(1)
            t = threading.Thread(target=_printer_sink, args=(psrv,), daemon=True)
            t.start()
            code, res = self._post({"action": "open_drawer", "host": "127.0.0.1", "port": psrv.getsockname()[1], "dry_run": False})
            t.join(timeout=3)
            self.assertEqual((code, res["mode"], received[0]), (200, "live_sent", b"\x1b\x70\x00\x19\xfa"))

        def _zvt_mock(srv: socket.socket) -> None:
            conn, _ = srv.accept()
            with conn:
                received.append(conn.recv(64))
                conn.sendall(b"\x80\x00\x00\x04\xff\x01\x00\x06\x0f\x00")
                conn.recv(16)

        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as zsrv:
            zsrv.bind(("127.0.0.1", 0))
            zsrv.listen(1)
            t2 = threading.Thread(target=_zvt_mock, args=(zsrv,), daemon=True)
            t2.start()
            code_z, res_z = self._post({
                "action": "zvt_authorize", "host": "127.0.0.1", "port": zsrv.getsockname()[1],
                "amount_minor": 1250, "dry_run": False,
            })
            t2.join(timeout=3)
            self.assertEqual((code_z, res_z["mode"], res_z["approved"]), (200, "live_approved", True))
            self.assertEqual(received[1], b"\x06\x01\x0a\x04\x00\x00\x00\x00\x12\x50\x49\x09\x78")


if __name__ == "__main__":
    unittest.main()

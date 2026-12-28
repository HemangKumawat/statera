#!/usr/bin/env python3
"""Unit and live-loopback integration tests for Statera Edge Ops Hardware Bridge."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.error import HTTPError
from urllib.request import Request, urlopen
import hashlib, hmac, json, os, sys, threading, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import edge_ops_bridge as bridge  # noqa: E402

TEST_SECRET = "statera-edge-bridge-unit-test-secret-32bytes"


class _MockLanHardwareHandler(BaseHTTPRequestHandler):
    recorded: list[dict] = []

    def log_message(self, fmt, *args):
        return

    def _reply(self, code: int, body: bytes, ctype: str = "application/json") -> None:
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        self.recorded.append({"method": "GET", "path": self.path, "headers": dict(self.headers)})
        if self.path.startswith("/api/events"):
            self._reply(200, json.dumps([{"id": "1735000001.123-abc", "camera": "entrance", "label": "person"}]).encode())
        elif self.path == "/proxy/network/api/s/default/stat/health":
            self._reply(200, b'{"meta":{"rc":"ok"},"data":[{"subsystem":"wlan","status":"ok"}]}')
        elif self.path == "/api/info":
            self._reply(200, b'{"ok":true,"result":{"hw":{"platform":"pikvm-v4"},"atx":{"enabled":true}}}')
        elif self.path == "/redirect-ssrf/api/info":
            self.send_response(302)
            self.send_header("Location", "http://169.254.169.254/latest/meta-data/")
            self.end_headers()
        else:
            self._reply(404, b'{"ok":false}')

    def do_POST(self) -> None:
        raw = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.recorded.append({"method": "POST", "path": self.path, "headers": dict(self.headers), "body": raw.decode("utf-8", errors="replace")})
        if self.path == "/api/events/1735000001.123-abc/retain":
            self._reply(200, b'{"success":true,"message":"Event retained"}')
        elif self.path == "/upnp/control/wlanconfig3":
            if "GetInfo" in self.headers.get("SOAPAction", ""):
                xml = (
                    '<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">'
                    '<s:Body><u:GetInfoResponse xmlns:u="urn:dslforum-org:service:WLANConfiguration:3">'
                    '<NewEnable>1</NewEnable><NewStatus>Up</NewStatus><NewSSID>Guest-LAN</NewSSID>'
                    '</u:GetInfoResponse></s:Body></s:Envelope>'
                )
            else:
                xml = (
                    '<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">'
                    '<s:Body><u:SetEnableResponse xmlns:u="urn:dslforum-org:service:WLANConfiguration:3"/></s:Body></s:Envelope>'
                )
            self._reply(200, xml.encode("utf-8"), ctype='text/xml; charset="utf-8"')
        elif self.path.startswith("/api/atx/power?action="):
            self._reply(200, b'{"ok":true,"result":{}}')
        else:
            self._reply(404, b'{"ok":false}')

    def do_PUT(self) -> None:
        raw = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.recorded.append({"method": "PUT", "path": self.path, "headers": dict(self.headers), "body": raw.decode("utf-8", errors="replace")})
        if self.path == "/proxy/network/api/s/default/rest/wlanconf/65a1b2c3d4e5f607":
            self._reply(200, b'{"meta":{"rc":"ok"},"data":[{"enabled":false}]}')
        else:
            self._reply(404, b'{"ok":false}')


class EdgeOpsBridgeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        keys = ("STATERA_WEBHOOK_SECRET", "STATERA_EDGE_BRIDGE_LIVE", "STATERA_EDGE_KVM_POWER_ARMED", "EDGE_OPS_QUIET")
        cls._orig_env = {k: os.environ.get(k) for k in keys}
        os.environ["STATERA_WEBHOOK_SECRET"] = TEST_SECRET
        os.environ["EDGE_OPS_QUIET"] = "1"
        cls.mock_hw = ThreadingHTTPServer(("127.0.0.1", 0), _MockLanHardwareHandler)
        cls.hw_url = f"http://127.0.0.1:{cls.mock_hw.server_port}"
        threading.Thread(target=cls.mock_hw.serve_forever, daemon=True).start()
        cls.bridge_srv = ThreadingHTTPServer(("127.0.0.1", 0), bridge.EdgeOpsHandler)
        cls.bridge_url = f"http://127.0.0.1:{cls.bridge_srv.server_port}"
        threading.Thread(target=cls.bridge_srv.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls) -> None:
        cls.bridge_srv.shutdown()
        cls.bridge_srv.server_close()
        cls.mock_hw.shutdown()
        cls.mock_hw.server_close()
        for k, v in cls._orig_env.items():
            os.environ.pop(k, None) if v is None else os.environ.__setitem__(k, v)

    def setUp(self) -> None:
        _MockLanHardwareHandler.recorded.clear()
        os.environ["STATERA_WEBHOOK_SECRET"] = TEST_SECRET
        os.environ.pop("STATERA_EDGE_BRIDGE_LIVE", None)
        os.environ.pop("STATERA_EDGE_KVM_POWER_ARMED", None)

    def _post(self, payload: dict, sig: str | None = None) -> tuple[int, dict]:
        raw = json.dumps(payload).encode("utf-8")
        if sig is None:
            sig = "sha256=" + hmac.new(TEST_SECRET.encode("utf-8"), raw, hashlib.sha256).hexdigest()
        req = Request(f"{self.bridge_url}/", data=raw, method="POST")
        req.add_header("Content-Type", "application/json")
        if sig:
            req.add_header("X-Statera-Signature", sig)
        try:
            with urlopen(req, timeout=5) as resp:
                return resp.status, json.loads(resp.read().decode("utf-8"))
        except HTTPError as exc:
            try:
                return exc.code, json.loads(exc.read().decode("utf-8"))
            finally:
                exc.close()

    def test_health_and_hmac_rejection(self) -> None:
        with urlopen(f"{self.bridge_url}/health", timeout=5) as resp:
            self.assertEqual(resp.status, 200)
            self.assertEqual(json.loads(resp.read())["bridge"], "edge-ops")
        code, body = self._post({"action": "kvm_info", "base_url": self.hw_url}, sig="")
        self.assertEqual(code, 401)
        self.assertFalse(body["ok"])
        self.assertEqual(self._post({"action": "kvm_info", "base_url": self.hw_url}, sig="sha256=" + "0" * 64)[0], 401)
        self.assertFalse(bridge.verify_sig(b"{}", "sha256=" + "a" * 64, secret=b"too-short"))

    def test_ssrf_allowlist_and_redirect_blocking(self) -> None:
        for ok_url in ("http://127.0.0.1:5000", "http://10.10.0.5:5000", "https://172.16.12.4:8443", "http://192.168.178.1:49000", "https://100.64.0.12:443"):
            self.assertEqual(bridge.validate_lan_target_url(ok_url), ok_url)
        for bad_url in ("http://169.254.169.254/latest/meta-data/", "http://8.8.8.8/api/info", "https://1.1.1.1/api", "http://0.0.0.0:5000", "file:///etc/passwd", "http://user:pass@192.168.1.10/api"):
            with self.assertRaises(ValueError, msg=bad_url):
                bridge.validate_lan_target_url(bad_url)
        code, body = self._post({"action": "kvm_info", "base_url": "http://169.254.169.254"})
        self.assertEqual(code, 400)
        self.assertIn("outside allowed local-LAN", body["error"])
        code2, body2 = self._post({"action": "kvm_info", "base_url": f"{self.hw_url}/redirect-ssrf"})
        self.assertEqual(code2, 400)
        self.assertIn("redirects are blocked", body2["error"])

    def test_frigate_events_and_legal_hold_dry_run_vs_armed(self) -> None:
        code, body = self._post({"action": "frigate_events", "base_url": self.hw_url, "camera": "entrance", "limit": 5})
        self.assertEqual(code, 200)
        self.assertEqual((body["count"], body["events"][0]["id"]), (1, "1735000001.123-abc"))
        _MockLanHardwareHandler.recorded.clear()
        code, body = self._post({"action": "frigate_legal_hold", "base_url": self.hw_url, "event_id": "1735000001.123-abc"})
        self.assertEqual((code, body["mode"], len(_MockLanHardwareHandler.recorded)), (200, "dry_run", 0))
        self.assertEqual(self._post({"action": "frigate_legal_hold", "base_url": self.hw_url, "event_id": "1735000001.123-abc", "dry_run": False})[0], 403)
        os.environ["STATERA_EDGE_BRIDGE_LIVE"] = "1"
        code, body = self._post({"action": "frigate_legal_hold", "base_url": self.hw_url, "event_id": "1735000001.123-abc", "dry_run": False})
        self.assertEqual((code, body["mode"], _MockLanHardwareHandler.recorded[0]["path"]), (200, "live", "/api/events/1735000001.123-abc/retain"))
        self.assertEqual(self._post({"action": "frigate_legal_hold", "base_url": self.hw_url, "event_id": "../admin"})[0], 400)

    def test_unifi_health_and_guest_wifi(self) -> None:
        code, body = self._post({"action": "unifi_site_health", "base_url": self.hw_url, "site": "default"})
        self.assertEqual((code, body["subsystems"][0]["subsystem"]), (200, "wlan"))
        code, body = self._post({"action": "unifi_guest_wifi", "base_url": self.hw_url, "wlan_id": "65a1b2c3d4e5f607", "enabled": False})
        self.assertEqual((code, body["mode"]), (200, "dry_run"))
        os.environ["STATERA_EDGE_BRIDGE_LIVE"] = "1"
        code, body = self._post({"action": "unifi_guest_wifi", "base_url": self.hw_url, "wlan_id": "65a1b2c3d4e5f607", "enabled": False, "dry_run": False})
        self.assertEqual((code, body["mode"]), (200, "live"))

    def test_fritz_tr064_soap_framing_get_and_set(self) -> None:
        code, body = self._post({"action": "fritz_tr064_guest_wlan", "base_url": self.hw_url, "operation": "get_info"})
        self.assertEqual((code, body["fields"]["NewSSID"]), (200, "Guest-LAN"))
        self.assertIn("WLANConfiguration:3#GetInfo", body["soap_action"])
        code, body = self._post({"action": "fritz_tr064_guest_wlan", "base_url": self.hw_url, "operation": "set_enable", "enabled": False})
        self.assertEqual((code, body["mode"]), (200, "dry_run"))
        self.assertIn("<NewEnable>0</NewEnable>", body["soap_envelope"])
        os.environ["STATERA_EDGE_BRIDGE_LIVE"] = "1"
        code, body = self._post({"action": "fritz_tr064_guest_wlan", "base_url": self.hw_url, "operation": "set_enable", "enabled": True, "dry_run": False})
        self.assertEqual((code, body["mode"]), (200, "live"))
        last = _MockLanHardwareHandler.recorded[-1]
        self.assertEqual(last["path"], "/upnp/control/wlanconfig3")
        self.assertIn("WLANConfiguration:3#SetEnable", last["headers"]["Soapaction"])
        self.assertIn("<NewEnable>1</NewEnable>", last["body"])

    def test_kvm_info_and_atx_power_enum_and_arming_guards(self) -> None:
        code, body = self._post({"action": "kvm_info", "base_url": self.hw_url})
        self.assertEqual((code, body["info"]["result"]["hw"]["platform"]), (200, "pikvm-v4"))
        self.assertEqual(self._post({"action": "kvm_atx_power", "base_url": self.hw_url, "power_action": "reboot"})[0], 400)
        _MockLanHardwareHandler.recorded.clear()
        code, body = self._post({"action": "kvm_atx_power", "base_url": self.hw_url, "power_action": "reset_hard"})
        self.assertEqual((code, body["mode"], len(_MockLanHardwareHandler.recorded)), (200, "dry_run", 0))
        os.environ["STATERA_EDGE_BRIDGE_LIVE"] = "1"
        code, body = self._post({"action": "kvm_atx_power", "base_url": self.hw_url, "power_action": "reset_hard", "dry_run": False})
        self.assertEqual(code, 403)
        self.assertIn("STATERA_EDGE_KVM_POWER_ARMED", body["error"])
        os.environ["STATERA_EDGE_KVM_POWER_ARMED"] = "1"
        code, body = self._post({"action": "kvm_atx_power", "base_url": self.hw_url, "power_action": "reset_hard", "dry_run": False})
        self.assertEqual((code, body["mode"], _MockLanHardwareHandler.recorded[-1]["path"]), (200, "live", "/api/atx/power?action=reset_hard"))


if __name__ == "__main__":
    unittest.main()

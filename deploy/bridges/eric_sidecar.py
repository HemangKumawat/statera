#!/usr/bin/env python3
"""Statera Ring-3 Local ELSTER ERiC Sidecar Companion (`statera.thread/1`).

Zero external dependencies (Python 3 stdlib only). Binds 127.0.0.1:18491 by default,
verifies HMAC-SHA256 `X-Statera-Signature` (failing closed on empty secret), and
bridges `/eric/validate` and `/eric/transmit` to the operator's locally installed
German Finanzamt ERiC CLI (`ERIC_CLI_BIN`, e.g. official ERiC wrapper + `.pfx`
Elster certificate) without linking proprietary ERiC binaries into Ring-0 Rust.

Environment:
  STATERA_WEBHOOK_SECRET   Shared HMAC secret matching Statera server (REQUIRED)
  ERIC_SIDECAR_HOST        Bind address (default: 127.0.0.1)
  ERIC_SIDECAR_PORT        Bind port (default: 18491)
  ERIC_CLI_BIN             Path to local ERiC CLI wrapper accepting --action --datenart --xml [--cert] [--pin-file]
  ERIC_CERT_PATH           Path to ELSTER .pfx software certificate (0600)
  ERIC_PIN_FILE            Path to 0600 file containing ELSTER certificate PIN
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
import hashlib, hmac, json, os, re, subprocess, tempfile

SECRET = os.environ.get("STATERA_WEBHOOK_SECRET", "").encode("utf-8")
DATENART_RE = re.compile(r"^[A-Za-z0-9_.-]{2,48}$")


def verify_sig(raw: bytes, sig_hdr: str) -> bool:
    if not SECRET or not sig_hdr:
        return False
    clean = sig_hdr.strip().removeprefix("sha256=")
    expected = hmac.new(SECRET, raw, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, clean)


def run_eric(action: str, req: dict) -> tuple[int, dict]:
    datenart = str(req.get("datenart", "")).strip()
    xml_payload = str(req.get("xml_payload", "")).strip()
    test_mode = bool(req.get("test_mode", True))
    if not DATENART_RE.match(datenart) or not xml_payload.startswith("<"):
        return 400, {"ok": False, "error": "valid datenart and XML payload required"}
    cli_bin = os.environ.get("ERIC_CLI_BIN", "").strip()
    if not cli_bin:
        return 501, {
            "ok": False,
            "bridge": "eric-sidecar",
            "error": (
                "Official German Finanzamt ERiC SDK not configured on this host (set ERIC_CLI_BIN, "
                "ERIC_CERT_PATH, ERIC_PIN_FILE). Download the staged XML from Statera Tax Cockpit and "
                "upload via Mein ELSTER or your Steuerberater's DATEV portal."
            ),
        }
    with tempfile.TemporaryDirectory(prefix="statera-eric-") as td:
        xml_path = os.path.join(td, "filing.xml")
        with open(xml_path, "w", encoding="utf-8") as fh:
            fh.write(xml_payload)
        cmd = [cli_bin, f"--action={action}", f"--datenart={datenart}", f"--xml={xml_path}"]
        if test_mode:
            cmd.append("--test")
        cert = os.environ.get("ERIC_CERT_PATH", "").strip()
        pin_file = os.environ.get("ERIC_PIN_FILE", "").strip()
        if cert:
            cmd.append(f"--cert={cert}")
        if pin_file:
            cmd.append(f"--pin-file={pin_file}")
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
        if proc.returncode != 0:
            return 502, {"ok": False, "error": proc.stderr.strip() or proc.stdout.strip() or "ERiC CLI failed"}
        try:
            parsed = json.loads(proc.stdout.strip())
            if isinstance(parsed, dict):
                return 200, parsed
        except Exception:
            pass
        return 200, {"ok": True, "action": action, "raw_output": proc.stdout.strip()}


class Handler(BaseHTTPRequestHandler):
    def do_POST(self) -> None:
        action = "validate" if self.path.rstrip("/") == "/eric/validate" else (
            "transmit" if self.path.rstrip("/") == "/eric/transmit" else ""
        )
        if not action:
            self.send_response(404)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"ok":false,"error":"use /eric/validate or /eric/transmit"}')
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if length <= 0 or length > 4_000_000:
                raise ValueError("invalid Content-Length")
        except ValueError:
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"ok":false,"error":"invalid Content-Length header"}')
            return
        raw = self.rfile.read(length)
        if not verify_sig(raw, self.headers.get("X-Statera-Signature", "")):
            self.send_response(401)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"ok":false,"error":"invalid HMAC signature"}')
            return
        try:
            body = json.loads(raw.decode("utf-8"))
            status, res = run_eric(action, body)
        except Exception as exc:
            status, res = 400, {"ok": False, "error": str(exc)}
        out = json.dumps(res).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(out)


if __name__ == "__main__":
    if not SECRET:
        raise SystemExit("STATERA_WEBHOOK_SECRET is required (refusing to bind unsigned ERiC sidecar)")
    host = os.environ.get("ERIC_SIDECAR_HOST", "127.0.0.1")
    port = int(os.environ.get("ERIC_SIDECAR_PORT", "18491"))
    print(f"Statera Ring-3 ELSTER ERiC sidecar listening on http://{host}:{port}", flush=True)
    HTTPServer((host, port), Handler).serve_forever()

#!/usr/bin/env python3
"""Statera Ring-3 Local Banking Bridge (AqBanking CLI / Hibiscus companion).

Zero external dependencies (Python 3 stdlib only). Binds 127.0.0.1 by default,
verifies HMAC-SHA256 X-Statera-Signature (failing closed on empty secret),
and delegates real FinTS 3.0 photoTAN/pushTAN bank communication to system
`aqbanking-cli` without introducing GPL libraries into Statera's Ring-0 Rust binary.

Environment:
  STATERA_WEBHOOK_SECRET   Shared HMAC secret matching Statera server (REQUIRED)
  AQBANKING_BRIDGE_HOST    Bind address (default: 127.0.0.1)
  AQBANKING_BRIDGE_PORT    Bind port (default: 18490)
  AQBANKING_PINFILE        Optional path to AqBanking pinfile
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
import csv, hashlib, hmac, io, json, os, re, subprocess, tempfile

SECRET = os.environ.get("STATERA_WEBHOOK_SECRET", "").encode("utf-8")
BANK_CODE_RE = re.compile(r"^[0-9]{4,12}$")
IBAN_RE = re.compile(r"^[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30}$")


def verify_sig(raw: bytes, sig_hdr: str) -> bool:
    if not SECRET or not sig_hdr:
        return False
    clean = sig_hdr.strip().removeprefix("sha256=")
    expected = hmac.new(SECRET, raw, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, clean)


def run_aqbanking_fetch(req: dict) -> dict:
    bank_code = str(req.get("bank_code", "")).strip()
    iban = str(req.get("iban", "")).replace(" ", "").strip().upper()
    if not BANK_CODE_RE.match(bank_code) or not IBAN_RE.match(iban):
        raise ValueError("bank_code must be 4-12 digits and iban must match strict IBAN syntax")
    pinfile = os.environ.get("AQBANKING_PINFILE", "").strip()
    with tempfile.TemporaryDirectory(prefix="statera-aqb-") as td:
        ctx = os.path.join(td, "tx.ctx")
        out_csv = os.path.join(td, "tx.csv")
        cmd = ["aqbanking-cli", "request", f"--bank={bank_code}", f"--iban={iban}", "--transactions", f"--ctxfile={ctx}"]
        if pinfile:
            cmd.append(f"--pinfile={pinfile}")
        r1 = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
        if r1.returncode != 0:
            raise RuntimeError(f"aqbanking-cli request failed: {r1.stderr.strip() or r1.stdout.strip()}")
        r2 = subprocess.run(
            ["aqbanking-cli", "listtrans", f"--ctxfile={ctx}", "--exporter=csv", "--profile=default", f"--outfile={out_csv}"],
            capture_output=True, text=True, timeout=60,
        )
        if r2.returncode != 0:
            raise RuntimeError(f"aqbanking-cli listtrans failed: {r2.stderr.strip()}")
        booked = []
        with open(out_csv, "r", encoding="utf-8", errors="replace") as fh:
            for idx, row in enumerate(csv.DictReader(fh, delimiter=";")):
                amt = (row.get("value_value") or row.get("amount") or "0").replace(",", ".")
                dt = (row.get("date") or row.get("valutadate") or "").replace("/", "-")
                remit = " ".join(filter(None, [row.get("remoteName"), row.get("purpose"), row.get("purpose1")])).strip()
                ccy = (row.get("value_currency") or row.get("currency") or "EUR").strip().upper() or "EUR"
                booked.append({
                    "transactionId": row.get("transactionId") or f"aqb-{iban[-6:]}-{idx}",
                    "bookingDate": dt,
                    "transactionAmount": {"amount": amt, "currency": ccy},
                    "remittanceInformationUnstructured": remit,
                })
        return {"ok": True, "bridge": "aqbanking-cli", "transactions": {"booked": booked}}


class Handler(BaseHTTPRequestHandler):
    def do_POST(self) -> None:
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if length < 0 or length > 2_000_000:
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
            action = body.get("action", "fetch_transactions")
            if action == "fetch_transactions":
                res = run_aqbanking_fetch(body)
                status = 200
            elif action == "sepa_transfer":
                res = {
                    "ok": False,
                    "bridge": "aqbanking-cli",
                    "error": "Direct SEPA execution via AqBanking bridge is not implemented; upload the signed pain.001 XML in Hibiscus/AqBanking or your bank portal for photoTAN/pushTAN approval",
                }
                status = 501
            else:
                raise ValueError(f"unsupported action: {action}")
            out = json.dumps(res).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(out)
        except ValueError as exc:
            out = json.dumps({"ok": False, "error": str(exc)}).encode("utf-8")
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(out)
        except Exception as exc:
            out = json.dumps({"ok": False, "error": str(exc)}).encode("utf-8")
            self.send_response(502)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(out)


if __name__ == "__main__":
    if not SECRET:
        raise SystemExit("STATERA_WEBHOOK_SECRET must be set (fail-closed)")
    host = os.environ.get("AQBANKING_BRIDGE_HOST", "127.0.0.1")
    port = int(os.environ.get("AQBANKING_BRIDGE_PORT", "18490"))
    print(f"Statera Ring-3 AqBanking Bridge listening on http://{host}:{port}")
    HTTPServer((host, port), Handler).serve_forever()

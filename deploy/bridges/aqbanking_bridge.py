#!/usr/bin/env python3
"""Statera Local Banking Bridge (AqBanking CLI / Hibiscus companion).

Zero external dependencies (Python 3 stdlib only). Binds 127.0.0.1 by default,
verifies HMAC-SHA256 X-Statera-Signature (refusing to start on an empty secret),
and delegates real FinTS 3.0 photoTAN/pushTAN bank communication to system
`aqbanking-cli` without introducing GPL libraries into Statera's core Rust binary.

Environment:
  STATERA_WEBHOOK_SECRET   Shared HMAC secret matching Statera server (REQUIRED)
  AQBANKING_BRIDGE_HOST    Bind address (default: 127.0.0.1)
  AQBANKING_BRIDGE_PORT    Bind port (default: 18490)
  AQBANKING_PINFILE        Optional path to AqBanking pinfile
  AQBANKING_ALLOW_LIVE_SEPA  Set to '1' to arm live `aqbanking-cli sepatransfer`
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
import csv, hashlib, hmac, json, os, re, shutil, subprocess, tempfile

SECRET = os.environ.get("STATERA_WEBHOOK_SECRET", "").encode("utf-8")
BANK_CODE_RE = re.compile(r"^[0-9]{4,12}$")
IBAN_RE = re.compile(r"^[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30}$")
BIC_RE = re.compile(r"^[A-Z0-9]{8}([A-Z0-9]{3})?$")
SEPA_TEXT_RE = re.compile(r"^[A-Za-z0-9 /\-?:().,'+]{1,140}$")


def verify_sig(raw: bytes, sig_hdr: str) -> bool:
    if not SECRET or not sig_hdr:
        return False
    clean = sig_hdr.strip().removeprefix("sha256=")
    expected = hmac.new(SECRET, raw, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, clean)


def sanitize_sepa_field(raw: object, label: str, max_len: int) -> str:
    txt = " ".join(str(raw or "").strip().split())
    if not txt or len(txt) > max_len or txt.startswith("-"):
        raise ValueError(f"{label} must be 1..{max_len} safe SEPA characters and cannot start with '-'")
    if not SEPA_TEXT_RE.match(txt):
        raise ValueError(f"{label} contains unsupported SEPA characters (use EPC Latin charset)")
    return txt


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


def run_aqbanking_sepa_transfer(req: dict) -> tuple[int, dict]:
    if req.get("pain001_xml") and not (req.get("to_iban") or req.get("creditor_iban") or req.get("amount_minor")):
        return 501, {
            "ok": False,
            "bridge": "aqbanking-cli",
            "error": "Raw pain.001 XML upload requires Hibiscus/bank portal photoTAN; pass structured to_iban, recipient_name, purpose & amount_minor for aqbanking-cli sepatransfer",
        }
    from_iban = str(req.get("from_iban") or req.get("iban") or "").replace(" ", "").strip().upper()
    to_iban = str(req.get("to_iban") or req.get("creditor_iban") or "").replace(" ", "").strip().upper()
    to_bic = str(req.get("to_bic") or req.get("creditor_bic") or "").replace(" ", "").strip().upper()
    if not IBAN_RE.match(from_iban) or not IBAN_RE.match(to_iban):
        raise ValueError("from_iban and to_iban must match strict IBAN syntax")
    if to_bic and not BIC_RE.match(to_bic):
        raise ValueError("to_bic must be 8 or 11 alphanumeric characters when provided")
    rname = sanitize_sepa_field(req.get("recipient_name") or req.get("creditor_name"), "recipient_name", 70)
    purpose = sanitize_sepa_field(req.get("purpose") or req.get("remittance_info"), "purpose", 140)
    raw_minor = req.get("amount_minor")
    if not isinstance(raw_minor, int) or isinstance(raw_minor, bool) or raw_minor <= 0 or raw_minor > 10_000_000_00:
        raise ValueError("amount_minor must be a positive integer in euro cents (1..1000000000)")
    val_str = f"{raw_minor // 100}.{raw_minor % 100:02d}:EUR"
    dry_run = req.get("dry_run") is not False
    armed = os.environ.get("AQBANKING_ALLOW_LIVE_SEPA", "0").strip() == "1"
    aqb_bin = shutil.which("aqbanking-cli") or "aqbanking-cli"
    cmd = [
        aqb_bin, "sepatransfer",
        f"--iban={from_iban}",
        f"--riban={to_iban}",
        f"--rname={rname}",
        f"--value={val_str}",
        f"--purpose={purpose}",
    ]
    if to_bic:
        cmd.append(f"--rbic={to_bic}")
    pinfile = os.environ.get("AQBANKING_PINFILE", "").strip()
    if pinfile:
        cmd.append(f"--pinfile={pinfile}")
    if dry_run:
        return 200, {
            "ok": True,
            "bridge": "aqbanking-cli",
            "mode": "dry_run",
            "live_sepa_armed": armed,
            "aqbanking_installed": shutil.which("aqbanking-cli") is not None,
            "value": val_str,
            "from_iban": from_iban,
            "to_iban": to_iban,
            "recipient_name": rname,
            "purpose": purpose,
            "command_preview": [c for c in cmd if not c.startswith("--pinfile=")],
        }
    if not armed:
        return 403, {
            "ok": False,
            "bridge": "aqbanking-cli",
            "error": "Live SEPA transfer blocked: set AQBANKING_ALLOW_LIVE_SEPA=1 on the local bridge host to arm real photoTAN/pushTAN execution",
        }
    with tempfile.TemporaryDirectory(prefix="statera-sepa-") as td:
        ctx = os.path.join(td, "sepa.ctx")
        exec_cmd = cmd + [f"--ctxfile={ctx}"]
        res = subprocess.run(exec_cmd, capture_output=True, text=True, timeout=120)
        if res.returncode != 0:
            raise RuntimeError(f"aqbanking-cli sepatransfer failed: {res.stderr.strip() or res.stdout.strip()}")
        return 200, {
            "ok": True,
            "bridge": "aqbanking-cli",
            "mode": "live_submitted",
            "value": val_str,
            "to_iban": to_iban,
            "recipient_name": rname,
            "stdout": res.stdout.strip()[:1000],
        }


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
            if not isinstance(body, dict):
                raise ValueError("JSON body must be an object")
            action = body.get("action", "fetch_transactions")
            if action == "fetch_transactions":
                res = run_aqbanking_fetch(body)
                status = 200
            elif action == "sepa_transfer":
                status, res = run_aqbanking_sepa_transfer(body)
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
        raise SystemExit("STATERA_WEBHOOK_SECRET must be set")
    host = os.environ.get("AQBANKING_BRIDGE_HOST", "127.0.0.1")
    port = int(os.environ.get("AQBANKING_BRIDGE_PORT", "18490"))
    print(f"Statera Local AqBanking Bridge listening on http://{host}:{port}")
    HTTPServer((host, port), Handler).serve_forever()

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
from decimal import Decimal, InvalidOperation
from http.server import BaseHTTPRequestHandler, HTTPServer
import csv, hashlib, hmac, json, os, re, shutil, subprocess, tempfile
import xml.etree.ElementTree as ET

SECRET = os.environ.get("STATERA_WEBHOOK_SECRET", "").encode("utf-8")
MAX_PAIN001_XML_BYTES = 512 * 1024
BANK_CODE_RE = re.compile(r"^[0-9]{4,12}$")
IBAN_RE = re.compile(r"^[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30}$")
BIC_RE = re.compile(r"^[A-Z0-9]{8}([A-Z0-9]{3})?$")
SEPA_TEXT_RE = re.compile(r"^[A-Za-z0-9 /\-?:().,'+]{1,140}$")


def _local_tag(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def _find_child(elem: ET.Element | None, *path: str) -> ET.Element | None:
    cur = elem
    for name in path:
        if cur is None:
            return None
        nxt = None
        for ch in cur:
            if _local_tag(ch.tag) == name:
                nxt = ch
                break
        cur = nxt
    return cur


def _find_descendant(elem: ET.Element, target: str) -> ET.Element | None:
    for node in elem.iter():
        if _local_tag(node.tag) == target:
            return node
    return None


def parse_pain001_xml(raw_xml: str) -> dict:
    """Safely extract single-transfer SEPA fields from ISO 20022 pain.001 XML (XXE-defused)."""
    if not isinstance(raw_xml, str) or not raw_xml.strip():
        raise ValueError("pain001_xml must be a non-empty XML string")
    if len(raw_xml.encode("utf-8")) > MAX_PAIN001_XML_BYTES:
        raise ValueError("pain001_xml exceeds 512 KiB safety cap")
    upper = raw_xml.upper()
    if "<!DOCTYPE" in upper or "<!ENTITY" in upper:
        raise ValueError("XML DOCTYPE/ENTITY declarations are forbidden")
    try:
        root = ET.fromstring(raw_xml)
    except ET.ParseError as exc:
        raise ValueError(f"invalid pain001_xml: {exc}") from exc
    tx_nodes = [n for n in root.iter() if _local_tag(n.tag) == "CdtTrfTxInf"]
    if len(tx_nodes) != 1:
        raise ValueError(f"pain001_xml must contain exactly 1 CdtTrfTxInf transfer (found {len(tx_nodes)})")
    tx = tx_nodes[0]
    out: dict = {}
    dbtr_acct = _find_descendant(root, "DbtrAcct")
    dbtr_iban_el = _find_child(dbtr_acct, "Id", "IBAN")
    if dbtr_iban_el is not None and (dbtr_iban_el.text or "").strip():
        out["from_iban"] = dbtr_iban_el.text.replace(" ", "").strip().upper()
    cdtr_iban_el = _find_child(tx, "CdtrAcct", "Id", "IBAN")
    if cdtr_iban_el is not None and (cdtr_iban_el.text or "").strip():
        out["to_iban"] = cdtr_iban_el.text.replace(" ", "").strip().upper()
    cdtr_bic_el = _find_child(tx, "CdtrAgt", "FinInstnId", "BICFI") or _find_child(tx, "CdtrAgt", "FinInstnId", "BIC")
    if cdtr_bic_el is not None and (cdtr_bic_el.text or "").strip():
        out["to_bic"] = cdtr_bic_el.text.replace(" ", "").strip().upper()
    cdtr_nm_el = _find_child(tx, "Cdtr", "Nm")
    if cdtr_nm_el is not None and (cdtr_nm_el.text or "").strip():
        out["recipient_name"] = cdtr_nm_el.text.strip()
    ustrd_el = _find_child(tx, "RmtInf", "Ustrd")
    if ustrd_el is not None and (ustrd_el.text or "").strip():
        out["purpose"] = ustrd_el.text.strip()
    instd_amt = _find_child(tx, "Amt", "InstdAmt")
    if instd_amt is not None and (instd_amt.text or "").strip():
        ccy = (instd_amt.attrib.get("Ccy") or "EUR").strip().upper()
        if ccy != "EUR":
            raise ValueError(f"unsupported pain.001 currency '{ccy}' (only EUR supported)")
        try:
            dec = Decimal(instd_amt.text.strip())
            cents = dec * Decimal(100)
            if cents != cents.to_integral_value() or cents <= 0:
                raise ValueError("InstdAmt must be positive with at most 2 decimal places")
            out["amount_minor"] = int(cents)
        except InvalidOperation as exc:
            raise ValueError("invalid InstdAmt decimal in pain001_xml") from exc
    return out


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
    xml_fields = parse_pain001_xml(req["pain001_xml"]) if req.get("pain001_xml") else {}
    from_iban = str(req.get("from_iban") or req.get("iban") or xml_fields.get("from_iban") or "").replace(" ", "").strip().upper()
    to_iban = str(req.get("to_iban") or req.get("creditor_iban") or xml_fields.get("to_iban") or "").replace(" ", "").strip().upper()
    to_bic = str(req.get("to_bic") or req.get("creditor_bic") or xml_fields.get("to_bic") or "").replace(" ", "").strip().upper()
    if not IBAN_RE.match(from_iban) or not IBAN_RE.match(to_iban):
        raise ValueError("from_iban and to_iban must match strict IBAN syntax")
    if to_bic and not BIC_RE.match(to_bic):
        raise ValueError("to_bic must be 8 or 11 alphanumeric characters when provided")
    rname = sanitize_sepa_field(req.get("recipient_name") or req.get("creditor_name") or xml_fields.get("recipient_name"), "recipient_name", 70)
    purpose = sanitize_sepa_field(req.get("purpose") or req.get("remittance_info") or xml_fields.get("purpose"), "purpose", 140)
    raw_minor = req.get("amount_minor") if req.get("amount_minor") is not None else xml_fields.get("amount_minor")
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

#!/usr/bin/env python3
"""Statera Local POS Physical Hardware Bridge (ESC/POS Printers, Cash Drawer, ZVT EC Terminals).

Zero external dependencies (Python 3 stdlib only). Binds 127.0.0.1:9435 by default,
verifies constant-time HMAC-SHA256 X-Statera-Signature via STATERA_WEBHOOK_SECRET
(refusing to start when missing or < 16 chars), and restricts LAN sockets to
RFC1918 private or loopback IP addresses.

Environment:
  STATERA_WEBHOOK_SECRET   Shared HMAC secret (>= 16 chars, REQUIRED)
  POS_BRIDGE_HOST          Bind address (default: 127.0.0.1)
  POS_BRIDGE_PORT          Bind port (default: 9435)
  STATERA_POS_BRIDGE_LIVE  Set to '1' to arm physical printer/drawer/ZVT dispatch
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib, hmac, ipaddress, json, os, re, socket, stat

MIN_SECRET_LEN, MAX_BODY_BYTES = 16, 1_000_000
DEFAULT_PRINTER_PORT, DEFAULT_ZVT_PORT = 9100, 20007
DEFAULT_TCP_TIMEOUT_S, DEFAULT_ZVT_TIMEOUT_S = 5.0, 30.0
ESC_INIT, ESC_CP858 = b"\x1b\x40", b"\x1b\x74\x13"  # ESC @, ESC t 19 (CP858 Euro)
ESC_ALIGN_LEFT, ESC_ALIGN_CENTER = b"\x1b\x61\x00", b"\x1b\x61\x01"
ESC_BOLD_ON, ESC_BOLD_OFF = b"\x1b\x45\x01", b"\x1b\x45\x00"
GS_DOUBLE_HEIGHT, GS_DOUBLE_BOTH, GS_SIZE_NORMAL = b"\x1d\x21\x01", b"\x1d\x21\x11", b"\x1d\x21\x00"
GS_PARTIAL_CUT, ESC_CASH_DRAWER_KICK, ZVT_ACK = b"\x1d\x56\x42\x00", b"\x1b\x70\x00\x19\xfa", b"\x80\x00\x00"
ALLOWED_LAN_NETS = tuple(ipaddress.ip_network(c) for c in (
    "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "::1/128",
))
USB_DEVICE_RE = re.compile(r"^/dev/usb/lp[0-9]{1,2}$")
_CP858_MAP = str.maketrans({
    "\u2014": "-", "\u2013": "-", "\u00b7": "|", "\u2022": "*",
    "\u201e": '"', "\u201c": '"', "\u201d": '"', "\u201a": "'", "\u2019": "'",
})

def get_webhook_secret() -> bytes:
    return os.environ.get("STATERA_WEBHOOK_SECRET", "").strip().encode("utf-8")

def is_live_armed() -> bool:
    return os.environ.get("STATERA_POS_BRIDGE_LIVE", "0").strip() == "1"

def verify_sig(raw: bytes, sig_hdr: str, secret: bytes | None = None) -> bool:
    sec = get_webhook_secret() if secret is None else secret
    if len(sec) < MIN_SECRET_LEN or not sig_hdr:
        return False
    return hmac.compare_digest(hmac.new(sec, raw, hashlib.sha256).hexdigest(), sig_hdr.strip().removeprefix("sha256="))

def validate_private_lan_target(host: str, port: int) -> tuple[str, int]:
    try:
        ip = ipaddress.ip_address(str(host or "").strip())
    except ValueError as exc:
        raise ValueError("host must be a literal RFC1918 or loopback IP address") from exc
    if not any(ip in net for net in ALLOWED_LAN_NETS):
        raise ValueError(f"target IP {ip} rejected: only RFC1918 private LAN and loopback addresses are allowed")
    return str(ip), _parse_int(port, "port", 1, 65535)

def validate_usb_device(device: str) -> str:
    clean = str(device or "").strip()
    if not USB_DEVICE_RE.match(clean):
        raise ValueError("usb_device must match /dev/usb/lp<N>")
    return clean

def encode_cp858(text: str) -> bytes:
    return str(text).translate(_CP858_MAP).encode("cp858", errors="replace")

def fmt_eur(minor: int) -> str:
    return f"{'-' if minor < 0 else ''}{abs(minor) // 100},{abs(minor) % 100:02d} €"

def _lr(left: str, right: str, width: int) -> str:
    ltxt = left[:max(1, width - len(right) - 1)]
    return f"{ltxt}{' ' * max(1, width - len(ltxt) - len(right))}{right}"

def _parse_int(val: object, label: str, min_v: int | None = None, max_v: int | None = None) -> int:
    if not isinstance(val, int) or isinstance(val, bool):
        raise ValueError(f"{label} must be an integer")
    if (min_v is not None and val < min_v) or (max_v is not None and val > max_v):
        raise ValueError(f"{label} out of range ({min_v}..{max_v})")
    return val

def _item_vat_bps(item: dict, default_bps: int = 1900) -> int:
    if item.get("vat_rate_bps") is not None:
        return _parse_int(item["vat_rate_bps"], "vat_rate_bps", 0, 10000)
    if item.get("vat_rate_pct") is not None:
        return _parse_int(item["vat_rate_pct"], "vat_rate_pct", 0, 100) * 100
    return default_bps


def compute_vat_breakdown(
    items: list[dict], fallback_amount_minor: int | None = None, fallback_vat_bps: int = 1900,
) -> tuple[int, list[dict]]:
    buckets: dict[int, int] = {}
    if items:
        for idx, it in enumerate(items):
            if not isinstance(it, dict):
                raise ValueError(f"items[{idx}] must be an object")
            line_minor = (
                _parse_int(it["total_minor"], f"items[{idx}].total_minor") if it.get("total_minor") is not None
                else _parse_int(it.get("qty", 1), f"items[{idx}].qty", 1, 10000) * _parse_int(it.get("unit_minor", 0), f"items[{idx}].unit_minor")
            )
            bps = _item_vat_bps(it, fallback_vat_bps)
            buckets[bps] = buckets.get(bps, 0) + line_minor
    elif fallback_amount_minor is not None:
        buckets[_parse_int(fallback_vat_bps, "vat_rate_bps", 0, 10000)] = _parse_int(fallback_amount_minor, "amount_minor")
    else:
        raise ValueError("receipt requires either non-empty items or amount_minor")

    breakdown, total_gross = [], 0
    for bps in sorted(buckets.keys(), reverse=True):
        gross = buckets[bps]
        total_gross += gross
        denom = 10_000 + bps
        net = (-1 if gross < 0 else 1) * ((abs(gross) * 10_000 + denom // 2) // denom)
        breakdown.append({
            "vat_rate_bps": bps, "vat_rate_pct": bps // 100 if bps % 100 == 0 else round(bps / 100, 2),
            "gross_minor": gross, "net_minor": net, "vat_minor": gross - net,
        })
    return total_gross, breakdown


def encode_escpos_qr(qr_data: str, module_size: int = 4, ec_level: int = 0x31) -> bytes:
    """Encode native Epson ESC/POS GS ( k QR Code commands (Model 2)."""
    if not isinstance(qr_data, str) or not qr_data.strip():
        raise ValueError("qr_data must be a non-empty string")
    raw = qr_data.encode("utf-8")
    if len(raw) > 2048:
        raise ValueError("qr_data exceeds 2048-byte ESC/POS QR safety cap")
    if ec_level not in (0x30, 0x31, 0x32, 0x33):
        raise ValueError("ec_level must be 0x30 (L), 0x31 (M), 0x32 (Q), or 0x33 (H)")
    size = max(1, min(16, int(module_size)))
    store_len = len(raw) + 3
    return b"".join((
        b"\x1d\x28\x6b\x04\x00\x31\x41\x32\x00",  # Fn 165: Model 2
        b"\x1d\x28\x6b\x03\x00\x31\x43" + bytes([size]),  # Fn 167: module size
        b"\x1d\x28\x6b\x03\x00\x31\x45" + bytes([ec_level]),  # Fn 169: EC level
        b"\x1d\x28\x6b" + bytes([store_len & 0xFF, (store_len >> 8) & 0xFF, 0x31, 0x50, 0x30]) + raw,  # Fn 180
        b"\x1d\x28\x6b\x03\x00\x31\x51\x30",  # Fn 181: print QR
    ))


def _resolve_kassensichv_qr(receipt: dict, total_minor: int) -> str:
    explicit = str(receipt.get("qr_data") or "").strip()
    if explicit:
        return explicit
    serial = str(receipt.get("tse_serial") or "").strip()
    if not serial:
        return ""
    rec_no = str(receipt.get("receipt_number") or receipt.get("id") or "0").strip()
    tx_no, sig_ctr = str(receipt.get("tse_tx_number") or "0").strip(), str(receipt.get("tse_sig_counter") or "0").strip()
    ts = str(receipt.get("timestamp") or receipt.get("created_at") or "").strip()
    sig = str(receipt.get("tse_signature") or "").strip()[:48]
    return f"V0;{serial};Kassenbeleg-V1;Beleg^{rec_no}^{total_minor};{tx_no};{sig_ctr};{ts};{sig}"


def encode_kassensichv_receipt_escpos(receipt: dict) -> bytes:
    """Build a German KassenSichV 80mm ESC/POS thermal receipt buffer."""
    width = max(32, min(48, _parse_int(receipt.get("columns", 42), "columns")))
    items = receipt.get("items") or []
    if not isinstance(items, list):
        raise ValueError("items must be a list")
    total_minor, vat_rows = compute_vat_breakdown(
        items, receipt.get("amount_minor"), _parse_int(receipt.get("vat_rate_bps", 1900), "vat_rate_bps", 0, 10000),
    )
    hr = "-" * width
    buf = bytearray(ESC_INIT + ESC_CP858)
    org = str(receipt.get("org_name") or receipt.get("company_name") or "Statera POS").strip()
    buf += ESC_ALIGN_CENTER + ESC_BOLD_ON + GS_DOUBLE_HEIGHT + encode_cp858(org + "\n") + GS_SIZE_NORMAL + ESC_BOLD_OFF
    for key in ("address", "city"):
        val = str(receipt.get(key) or "").strip()
        if val:
            buf += encode_cp858(val + "\n")
    if str(receipt.get("vat_id") or "").strip():
        buf += encode_cp858(f"USt-IdNr: {str(receipt['vat_id']).strip()}\n")
    buf += ESC_ALIGN_LEFT + encode_cp858(hr + "\n")
    for label, key in (("Beleg-Nr.", "receipt_number"), ("Datum", "timestamp"), ("Tisch", "table"), ("Zahlung", "payment_method")):
        val = str(receipt.get(key) or "").strip()
        if val:
            buf += encode_cp858(_lr(label, val, width) + "\n")
    buf += encode_cp858(hr + "\n")
    for it in items:
        qty = _parse_int(it.get("qty", 1), "qty", 1, 10000)
        line_minor = _parse_int(it["total_minor"], "total_minor") if it.get("total_minor") is not None else qty * _parse_int(it.get("unit_minor", 0), "unit_minor")
        bps = _item_vat_bps(it)
        tag = "A" if bps == 1900 else ("B" if bps == 700 else f"{bps // 100}%")
        buf += encode_cp858(_lr(f"{qty}x {str(it.get('name') or 'Position').strip()}", f"{fmt_eur(line_minor)} {tag}", width) + "\n")
    buf += encode_cp858(hr + "\n") + ESC_BOLD_ON + GS_DOUBLE_HEIGHT
    buf += encode_cp858(_lr("SUMME", fmt_eur(total_minor), width) + "\n") + GS_SIZE_NORMAL + ESC_BOLD_OFF
    buf += encode_cp858(hr + "\n" + f"{'MwSt':<6}{'Netto':>11}{'MwSt':>11}{'Brutto':>14}"[:width] + "\n")
    for r in vat_rows:
        row_txt = f"{str(r['vat_rate_pct']) + '%':<6}{fmt_eur(r['net_minor']):>11}{fmt_eur(r['vat_minor']):>11}{fmt_eur(r['gross_minor']):>14}"
        buf += encode_cp858(row_txt[:width] + "\n")
    tse_serial, tse_sig = str(receipt.get("tse_serial") or "").strip(), str(receipt.get("tse_signature") or "").strip()
    tse_tx, tse_ctr = receipt.get("tse_tx_number"), receipt.get("tse_sig_counter")
    if tse_serial or tse_tx is not None or tse_sig:
        buf += encode_cp858(hr + "\n")
        if tse_serial:
            buf += encode_cp858(f"TSE-Seriennr.: {tse_serial}\n")
        if tse_tx is not None or tse_ctr is not None:
            buf += encode_cp858(f"TSE-Tx: {tse_tx or '-'}  Zähler: {tse_ctr or '-'}\n")
        for key, lbl in (("tse_start", "TSE-Start"), ("tse_end", "TSE-Ende")):
            if str(receipt.get(key) or "").strip():
                buf += encode_cp858(f"{lbl}: {str(receipt[key]).strip()}\n")
        step = max(8, width - 10)
        for idx in range(0, len(tse_sig), step):
            buf += encode_cp858(("Signatur: " if idx == 0 else "          ") + tse_sig[idx:idx + step] + "\n")
    qr_str = _resolve_kassensichv_qr(receipt, total_minor)
    if qr_str:
        buf += ESC_ALIGN_CENTER + b"\n" + encode_escpos_qr(qr_str, int(receipt.get("qr_module_size", 4))) + b"\n"
    footer = str(receipt.get("footer_note") or "Vielen Dank für Ihren Besuch!").strip()
    buf += ESC_ALIGN_CENTER + encode_cp858(footer + "\n\n\n") + ESC_ALIGN_LEFT + GS_PARTIAL_CUT
    if receipt.get("open_drawer") is True:
        buf += ESC_CASH_DRAWER_KICK
    return bytes(buf)


def encode_kitchen_ticket_escpos(ticket: dict) -> bytes:
    """Build an 80mm ESC/POS kitchen / bar preparation ticket."""
    width = max(32, min(48, _parse_int(ticket.get("columns", 42), "columns")))
    items = ticket.get("items") or []
    if not isinstance(items, list) or not items:
        raise ValueError("kitchen ticket requires a non-empty items list")
    hr = "=" * width
    buf = bytearray(ESC_INIT + ESC_CP858)
    station = str(ticket.get("station") or "KÜCHE").strip().upper()
    table = str(ticket.get("table") or "THEKE").strip()
    buf += ESC_ALIGN_CENTER + ESC_BOLD_ON + GS_DOUBLE_BOTH + encode_cp858(f"{station}\nTISCH {table}\n")
    buf += GS_SIZE_NORMAL + ESC_BOLD_OFF + ESC_ALIGN_LEFT + encode_cp858(hr + "\n")
    for lbl, key in (("Bon-Nr.", "ticket_number"), ("Gang", "course"), ("Service", "server"), ("Zeit", "timestamp")):
        val = str(ticket.get(key) or "").strip()
        if val:
            buf += encode_cp858(_lr(lbl, val, width) + "\n")
    if ticket.get("priority"):
        buf += ESC_BOLD_ON + encode_cp858(f"*** {str(ticket['priority']).strip().upper()} ***\n") + ESC_BOLD_OFF
    buf += encode_cp858(hr + "\n")
    for idx, it in enumerate(items):
        if not isinstance(it, dict):
            raise ValueError(f"items[{idx}] must be an object")
        qty = _parse_int(it.get("qty", 1), f"items[{idx}].qty", 1, 1000)
        buf += ESC_BOLD_ON + GS_DOUBLE_HEIGHT + encode_cp858(f"{qty}x {str(it.get('name') or 'Gericht').strip()}\n")
        buf += GS_SIZE_NORMAL + ESC_BOLD_OFF
        for mod in it.get("modifiers") or []:
            buf += encode_cp858(f"   -> {str(mod).strip()}\n")
        if str(it.get("note") or "").strip():
            buf += encode_cp858(f"   Hinweis: {str(it['note']).strip()}\n")
    if str(ticket.get("kitchen_note") or "").strip():
        buf += encode_cp858(hr + "\n") + ESC_BOLD_ON + encode_cp858(f"NOTIZ: {str(ticket['kitchen_note']).strip()}\n") + ESC_BOLD_OFF
    return bytes(buf + encode_cp858("\n\n\n") + GS_PARTIAL_CUT)


def encode_zvt_authorization_frame(amount_minor: int) -> bytes:
    """Build ZVT 06 01 Authorization APDU (6-byte BCD Euro cents + EUR 0978)."""
    amt = _parse_int(amount_minor, "amount_minor", 1, 999_999_999_999)
    return b"\x06\x01\x0a\x04" + bytes.fromhex(f"{amt:012d}") + b"\x49\x09\x78"


def _recv_exact(sock: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n and (part := sock.recv(n - len(buf))):
        buf += part
    return bytes(buf)

def _read_zvt_apdu(sock: socket.socket) -> tuple[bytes, bytes]:
    hdr = _recv_exact(sock, 3)
    if len(hdr) < 3:
        return b"", b""
    ctrl, length = hdr[:2], hdr[2]
    if length == 0xFF:
        ext = _recv_exact(sock, 2)
        if len(ext) < 2:
            return ctrl, b""
        length = ext[0] | (ext[1] << 8)
    return ctrl, (_recv_exact(sock, length) if length else b"")


def send_escpos_payload(
    payload: bytes, *, host: str = "", port: int = DEFAULT_PRINTER_PORT, usb_device: str = "",
    transport: str = "tcp", dry_run: bool = True, timeout: float = DEFAULT_TCP_TIMEOUT_S,
) -> dict:
    mode_t = str(transport or "tcp").strip().lower()
    if mode_t == "tcp":
        ip, tcp_port = validate_private_lan_target(host, port)
        target = f"tcp://{ip}:{tcp_port}"
    elif mode_t == "usb":
        dev = validate_usb_device(usb_device)
        target = dev
    else:
        raise ValueError("transport must be 'tcp' or 'usb'")
    armed = is_live_armed()
    if dry_run is not False:
        return {
            "ok": True, "bridge": "pos-hardware", "mode": "dry_run", "live_armed": armed,
            "transport": mode_t, "target": target, "bytes_len": len(payload), "payload_hex": payload.hex(),
        }
    if not armed:
        raise PermissionError("Live POS dispatch blocked: set STATERA_POS_BRIDGE_LIVE=1 to arm physical hardware")
    if mode_t == "tcp":
        with socket.create_connection((ip, tcp_port), timeout=timeout) as sock:
            sock.sendall(payload)
    else:
        if os.path.realpath(dev) != dev or not stat.S_ISCHR(os.stat(dev).st_mode):
            raise ValueError("usb_device must be a direct character device (symlinks rejected)")
        fd = os.open(dev, os.O_WRONLY | os.O_NOFOLLOW)
        try:
            view = memoryview(payload)
            while view:
                view = view[os.write(fd, view):]
        finally:
            os.close(fd)
    return {"ok": True, "bridge": "pos-hardware", "mode": "live_sent", "live_armed": True, "transport": mode_t, "target": target, "bytes_len": len(payload)}


def send_zvt_payment(
    amount_minor: int, *, host: str, port: int = DEFAULT_ZVT_PORT,
    dry_run: bool = True, timeout: float = DEFAULT_ZVT_TIMEOUT_S,
) -> dict:
    apdu = encode_zvt_authorization_frame(amount_minor)
    ip, tcp_port = validate_private_lan_target(host, port)
    armed = is_live_armed()
    base = {
        "bridge": "pos-hardware", "target": f"tcp://{ip}:{tcp_port}", "amount_minor": amount_minor,
        "bcd_amount_hex": apdu[4:10].hex(), "apdu_hex": apdu.hex(), "live_armed": armed,
    }
    if dry_run is not False:
        return {"ok": True, "mode": "dry_run", **base}
    if not armed:
        raise PermissionError("Live ZVT payment blocked: set STATERA_POS_BRIDGE_LIVE=1 to arm EC card terminals")
    events: list[str] = []
    with socket.create_connection((ip, tcp_port), timeout=timeout) as sock:
        sock.settimeout(timeout)
        sock.sendall(apdu)
        for _ in range(32):
            ctrl, data = _read_zvt_apdu(sock)
            if not ctrl:
                break
            events.append(ctrl.hex())
            if ctrl == b"\x80\x00":
                continue
            if ctrl in (b"\x04\x0f", b"\x04\xff"):
                sock.sendall(ZVT_ACK)
                continue
            if ctrl == b"\x06\x0f":
                sock.sendall(ZVT_ACK)
                return {"ok": True, "mode": "live_approved", "approved": True, "zvt_events": events, **base}
            if ctrl == b"\x06\x1e" or ctrl[:1] == b"\x84":
                if ctrl == b"\x06\x1e":
                    sock.sendall(ZVT_ACK)
                code = data[:1].hex() if data else ctrl[1:2].hex()
                return {"ok": False, "mode": "live_declined", "approved": False, "zvt_error_hex": code, "zvt_events": events, **base}
    return {"ok": True, "mode": "live_acked", "approved": False, "zvt_events": events, **base}


def dispatch_action(body: dict) -> tuple[int, dict]:
    action = str(body.get("action") or "").strip()
    dry_run = body.get("dry_run") is not False
    transport = str(body.get("transport") or ("usb" if body.get("usb_device") else "tcp")).strip().lower()
    host = str(body.get("printer_host") or body.get("terminal_host") or body.get("host") or "").strip()
    usb_device = str(body.get("usb_device") or "").strip()
    if action in ("print_receipt", "print_kitchen", "open_drawer"):
        payload = (
            encode_kassensichv_receipt_escpos(body) if action == "print_receipt" else
            encode_kitchen_ticket_escpos(body) if action == "print_kitchen" else ESC_CASH_DRAWER_KICK
        )
        port = _parse_int(body.get("printer_port", body.get("port", DEFAULT_PRINTER_PORT)), "port", 1, 65535)
        res = send_escpos_payload(payload, host=host, port=port, usb_device=usb_device, transport=transport, dry_run=dry_run)
        return 200, {"action": action, **res}
    if action == "zvt_authorize":
        port = _parse_int(body.get("terminal_port", body.get("port", DEFAULT_ZVT_PORT)), "port", 1, 65535)
        return 200, {"action": action, **send_zvt_payment(body.get("amount_minor"), host=host, port=port, dry_run=dry_run)}
    raise ValueError(f"unsupported action: {action!r}")


class PosHardwareHandler(BaseHTTPRequestHandler):
    def _send_json(self, status: int, payload: dict) -> None:
        raw = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self) -> None:
        if self.path.rstrip("/") == "/health":
            self._send_json(200, {
                "ok": True, "bridge": "pos-hardware", "live_armed": is_live_armed(),
                "secret_configured": len(get_webhook_secret()) >= MIN_SECRET_LEN,
                "actions": ["print_receipt", "print_kitchen", "open_drawer", "zvt_authorize"],
            })
            return
        self._send_json(404, {"ok": False, "error": "not found"})

    def do_POST(self) -> None:
        if self.path.rstrip("/") not in ("", "/"):
            self._send_json(404, {"ok": False, "error": "POST actions to /"})
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not (0 < length <= MAX_BODY_BYTES):
                raise ValueError("invalid Content-Length")
        except ValueError:
            self._send_json(400, {"ok": False, "error": "invalid Content-Length header"})
            return
        raw = self.rfile.read(length)
        if not verify_sig(raw, self.headers.get("X-Statera-Signature", "")):
            self._send_json(403, {"ok": False, "error": "invalid HMAC signature"})
            return
        try:
            body = json.loads(raw.decode("utf-8"))
            if not isinstance(body, dict):
                raise ValueError("JSON body must be an object")
            self._send_json(*dispatch_action(body))
        except PermissionError as exc:
            self._send_json(403, {"ok": False, "error": str(exc)})
        except ValueError as exc:
            self._send_json(400, {"ok": False, "error": str(exc)})
        except OSError as exc:
            self._send_json(502, {"ok": False, "error": f"hardware transport error: {exc}"})

    def log_message(self, fmt: str, *args: object) -> None:
        if os.environ.get("POS_BRIDGE_QUIET", "0") != "1":
            super().log_message(fmt, *args)


def main() -> None:
    if len(get_webhook_secret()) < MIN_SECRET_LEN:
        raise SystemExit(f"STATERA_WEBHOOK_SECRET must be set (>= {MIN_SECRET_LEN} characters)")
    host, port = os.environ.get("POS_BRIDGE_HOST", "127.0.0.1"), int(os.environ.get("POS_BRIDGE_PORT", "9435"))
    print(f"Statera POS Hardware Bridge listening on http://{host}:{port} (live_armed={is_live_armed()})", flush=True)
    ThreadingHTTPServer((host, port), PosHardwareHandler).serve_forever()


if __name__ == "__main__":
    main()

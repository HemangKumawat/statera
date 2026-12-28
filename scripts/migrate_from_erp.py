#!/usr/bin/env python3
"""1-command legacy ERP CSV migrator for Statera (Python 3 stdlib only, dry-run default)."""
from __future__ import annotations

import argparse, csv, datetime as dt, hashlib, io, json, re, sys, urllib.parse, urllib.request
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
from pathlib import Path

CHUNK_SIZE = 200
FORMULA_PREFIXES = ("=", "+", "-", "@", "\t", "\r")
PHONE_SAFE_RE = re.compile(r"^[0-9+\-(). /]+$")
NUM_RE = re.compile(r"-?\d+(?:[.,]\d+)?")


def decode_bytes(raw: bytes) -> tuple[str, str]:
    if raw.startswith(b"\xef\xbb\xbf"): return raw.decode("utf-8-sig"), "utf-8-sig"
    try: return raw.decode("utf-8"), "utf-8"
    except UnicodeDecodeError: return raw.decode("cp1252"), "cp1252"

def norm_header(raw: str) -> str:
    s = raw.strip().strip('"').lower()
    for a, b in (("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss")): s = s.replace(a, b)
    return re.sub(r"[\s\-]+", "_", s)

def detect_delimiter(text: str) -> str:
    first = next((ln for ln in text.splitlines() if ln.strip()), "")
    counts = {d: first.count(d) for d in (";", ",", "\t")}
    best = max(counts, key=counts.get)
    return best if counts[best] > 0 else ","

def sanitize_cell(val: str) -> tuple[str, bool]:
    s = (val or "").replace("\x00", "").strip()
    if not s: return "", False
    cleaned = re.sub(r"[\r\n\t]+", " ", s).strip()
    flagged = s.startswith(FORMULA_PREFIXES) or cleaned.startswith(FORMULA_PREFIXES)
    while cleaned and cleaned[0] in ("=", "+", "-", "@"): cleaned = cleaned[1:].lstrip()
    return cleaned, flagged

def normalize_phone(raw: str, default_cc: str = "49") -> tuple[str, bool]:
    s = (raw or "").replace("\x00", "").strip()
    if not s: return "", False
    if s.startswith(("=", "@", "\t", "\r")) or not PHONE_SAFE_RE.match(s): return "", True
    compact = re.sub(r"[\s\-().\/]+", "", re.sub(r"\(\s*0\s*\)", "", s))
    if compact.startswith("+"): digits = compact[1:]
    elif compact.startswith("00"): digits = compact[2:]
    elif compact.startswith("0"): digits = f"{default_cc}{compact[1:]}"
    else: digits = f"{default_cc}{compact}" if len(compact) >= 7 else compact
    return (f"+{digits}", False) if digits.isdigit() and 7 <= len(digits) <= 15 else ("", False)

def parse_minor_cents(raw: str) -> int | None:
    s = (raw or "").strip().strip('"')
    if not s or s.startswith(("=", "@")): return None
    s = re.sub(r"[€\u00a0 ]|(?i:eur)", "", s)
    neg = s.startswith("-") or s.endswith("-")
    s = s.strip("+-")
    ci, di = s.rfind(","), s.rfind(".")
    if ci != -1 and di != -1: s = s.replace(".", "").replace(",", ".") if ci > di else s.replace(",", "")
    elif ci != -1: s = s.replace(",", ".")
    try: dec = Decimal(s)
    except InvalidOperation: return None
    if not dec.is_finite(): return None
    cents = int((dec * Decimal(100)).to_integral_value(rounding=ROUND_HALF_UP))
    return -cents if neg else cents

def normalize_vat_bps(raw: str) -> tuple[int, str | None]:
    s = (raw or "").strip().lower()
    if not s or any(k in s for k in ("exempt", "steuerfrei", "zero", "none")): return 0, None
    m = NUM_RE.search(s)
    if not m:
        return (700, None) if any(k in s for k in ("reduced", "ermaessigt", "ermäßigt")) else (1900, f"unrecognized VAT '{raw}', defaulted to 1900 bps")
    val = Decimal(m.group(0).replace(",", "."))
    if val <= 0: return 0, None
    if val in (Decimal("7"), Decimal("0.07"), Decimal("700")): return 700, None
    if val in (Decimal("19"), Decimal("0.19"), Decimal("1900")): return 1900, None
    pct = val * Decimal(100) if val < 1 else (val / Decimal(100) if val >= 100 else val)
    tier = 700 if pct <= Decimal("10") else 1900
    return tier, f"non-standard VAT '{raw}' mapped to {tier} bps"

def normalize_date(raw: str) -> str | None:
    s = (raw or "").strip().strip('"').split("T")[0].split(" ")[0]
    for fmt in ("%Y-%m-%d", "%d.%m.%Y", "%d.%m.%y", "%d/%m/%Y"):
        try: return dt.datetime.strptime(s, fmt).date().isoformat()
        except ValueError: continue
    return None


def load_csv(path: Path) -> tuple[list[dict[str, str]], str, str]:
    text, enc = decode_bytes(path.read_bytes())
    delim = detect_delimiter(text)
    reader = csv.reader(io.StringIO(text), delimiter=delim)
    headers = [norm_header(h) for h in next(reader, [])]
    rows = [{headers[i]: rec[i] if i < len(rec) else "" for i in range(len(headers)) if headers[i]}
            for rec in reader if any(c.strip() for c in rec)]
    return rows, enc, delim


def pick(row: dict[str, str], keys: tuple[str, ...]) -> str:
    return next((row[k] for k in keys if k in row and row[k].strip()), "")


def stage_item(batch_key: str, src: str, key: str, domain: str, title: str, summary: str,
               conf: int, reason: str, payload: dict, excerpt: str) -> dict:
    return {"batch_key": batch_key, "source_kind": "erp_csv", "source_path": src,
            "source_sha3_256": hashlib.sha3_256(key.encode("utf-8")).hexdigest(),
            "target_domain": domain, "title": title, "summary": summary, "confidence_bps": conf,
            "reasoning": reason, "proposed_payload": payload, "raw_excerpt": excerpt}


def build_migration(
    partners_path: Path | None, products_path: Path | None, invoices_path: Path | None,
    *, product_domain: str = "document", venue: str = "Main Venue", default_cc: str = "49", batch_key: str = "erp-csv-migration",
) -> tuple[list[dict], dict]:
    items: list[dict] = []
    warnings: list[str] = []
    stats = {"partners": 0, "products": 0, "invoices": 0, "duplicates_skipped": 0, "formula_cells_sanitized": 0,
             "invoice_net_total_minor": 0, "product_price_total_minor": 0, "files": {}}

    def clean(val: str) -> str:
        c, f = sanitize_cell(val)
        stats["formula_cells_sanitized"] += int(f)
        return c

    if partners_path:
        rows, enc, delim = load_csv(partners_path)
        stats["files"]["partners"] = {"encoding": enc, "delimiter": delim, "rows": len(rows)}
        seen: set[str] = set()
        for r in rows:
            name = clean(pick(r, ("name", "display_name", "partner_name", "firma", "kunde", "company_name")))
            email = clean(pick(r, ("email", "e_mail", "mail"))).lower()
            phone, pf = normalize_phone(pick(r, ("phone", "mobile", "telefon", "mobil", "tel")), default_cc)
            stats["formula_cells_sanitized"] += int(pf)
            vat_id = clean(pick(r, ("vat", "vat_id", "ust_id", "ust_idnr")))
            if not name and not email: continue
            dedup = f"e:{email}" if email else f"n:{name.lower()}|{phone}"
            if dedup in seen: stats["duplicates_skipped"] += 1; continue
            seen.add(dedup)
            payload = {"name": name or email, "email": email, "phone": phone, "source_utm": "erp_migration", "vat_id": vat_id}
            items.append(stage_item(batch_key, partners_path.name, f"partner|{dedup}", "contact", payload["name"],
                                    f"ERP contact {email or phone}".strip(), 9200, "Normalized legacy ERP partner CSV row",
                                    payload, f"{payload['name']} <{email}> {phone}".strip()))
            stats["partners"] += 1

    if products_path:
        rows, enc, delim = load_csv(products_path)
        stats["files"]["products"] = {"encoding": enc, "delimiter": delim, "rows": len(rows)}
        seen_p: set[str] = set()
        for r in rows:
            sku = clean(pick(r, ("sku", "default_code", "artikelnummer", "code", "ref"))).upper()
            name = clean(pick(r, ("name", "product_name", "bezeichnung", "title")))
            if not name and not sku: continue
            dedup = f"sku:{sku}" if sku else f"name:{name.lower()}"
            if dedup in seen_p: stats["duplicates_skipped"] += 1; continue
            seen_p.add(dedup)
            price_minor = parse_minor_cents(pick(r, ("price", "list_price", "unit_price", "preis", "net_price"))) or 0
            if price_minor < 0: warnings.append(f"product '{sku or name}' negative price clamped to 0"); price_minor = 0
            vat_bps, vw = normalize_vat_bps(pick(r, ("vat", "vat_rate", "taxes", "mwst", "ust", "tax")))
            if vw: warnings.append(f"product '{sku or name}': {vw}")
            cat = clean(pick(r, ("category", "kategorie", "categ_id"))) or "Catalog"
            stats["product_price_total_minor"] += price_minor
            if product_domain == "menu_item":
                payload = {"venue_name": venue, "category": cat, "name": name or sku, "price_minor": price_minor,
                           "dining_mode": "takeaway" if vat_bps == 700 else "dine_in", "allergens": clean(pick(r, ("allergens", "allergene")))}
            else:
                text = f"SKU: {sku}\nName: {name}\nCategory: {cat}\nUnitPriceMinor: {price_minor}\nVatRateBps: {vat_bps}\n"
                payload = {"original_filename": f"product-{sku or stats['products'] + 1}.txt", "content_text": text,
                           "sku": sku, "name": name or sku, "unit_price_minor": price_minor, "vat_rate_bps": vat_bps,
                           "hint": {"category": "catalog", "doc_ref": sku or None, "summary": f"{name} ({price_minor} ct, {vat_bps} bps)"}}
            items.append(stage_item(batch_key, products_path.name, f"product|{dedup}", product_domain, f"{sku} {name}".strip(),
                                    f"SKU {sku or '-'} · {price_minor} ct · {vat_bps} bps", 9000,
                                    "Normalized legacy ERP product CSV row", payload, f"{sku} {name} {price_minor}ct {vat_bps}bps".strip()))
            stats["products"] += 1

    if invoices_path:
        rows, enc, delim = load_csv(invoices_path)
        stats["files"]["invoices"] = {"encoding": enc, "delimiter": delim, "rows": len(rows)}
        seen_i: set[str] = set()
        for r in rows:
            ref = clean(pick(r, ("invoice_ref", "reference", "number", "name", "ref", "rechnungsnummer", "belegnummer")))
            supplier = clean(pick(r, ("supplier", "supplier_name", "partner", "vendor", "lieferant", "kunde"))) or "Unknown Counterparty"
            bdate = normalize_date(pick(r, ("invoice_date", "bill_date", "date", "datum", "belegdatum")))
            ddate = normalize_date(pick(r, ("due_date", "date_due", "faelligkeit"))) or bdate
            vat_bps, vw = normalize_vat_bps(pick(r, ("vat", "vat_rate", "mwst", "ust", "tax")))
            if vw: warnings.append(f"invoice '{ref or supplier}': {vw}")
            net_minor = parse_minor_cents(pick(r, ("net", "amount_untaxed", "netto", "net_amount", "net_minor")))
            if net_minor is None:
                gross = parse_minor_cents(pick(r, ("gross", "amount_total", "brutto", "total", "amount")))
                if gross is not None:
                    net_minor = int((Decimal(abs(gross)) * Decimal(10000) / Decimal(10000 + vat_bps)).to_integral_value(rounding=ROUND_HALF_UP))
            if not bdate or net_minor is None or net_minor <= 0:
                warnings.append(f"skipped invalid invoice row '{ref or supplier}'"); continue
            dedup = f"ref:{ref.upper()}" if ref else f"inv:{supplier.lower()}|{bdate}|{net_minor}"
            if dedup in seen_i: stats["duplicates_skipped"] += 1; continue
            seen_i.add(dedup)
            payload = {"reference": ref or f"IMP-{bdate}-{stats['invoices'] + 1}", "supplier_name": supplier,
                       "venue_name": clean(pick(r, ("venue", "venue_name", "standort"))) or venue,
                       "bill_date": bdate, "due_date": ddate, "net_minor": net_minor, "vat_rate_bps": vat_bps}
            stats["invoice_net_total_minor"] += net_minor
            items.append(stage_item(batch_key, invoices_path.name, f"invoice|{dedup}", "vendor_bill",
                                    f"{payload['reference']} — {supplier}", f"{bdate} · {net_minor} ct net ({vat_bps} bps)",
                                    8800, "Normalized legacy ERP invoice CSV row for review", payload,
                                    f"{payload['reference']} {supplier} {bdate} {net_minor}ct"))
            stats["invoices"] += 1

    return items, {"ok": True, "mode": "dry_run", "total_staged_items": len(items),
                   "chunks_required": (len(items) + CHUNK_SIZE - 1) // CHUNK_SIZE, "stats": stats, "warnings": warnings}


def post_json(base_url: str, path: str, body: dict, *, cookie: str = "", token: str = "") -> dict:
    parsed = urllib.parse.urlparse(base_url.rstrip("/"))
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        raise ValueError(f"invalid --url '{base_url}'")
    headers = {"Content-Type": "application/json", "Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token.strip()}"
    elif cookie:
        cval = cookie.strip()
        headers["Cookie"] = cval if "=" in cval else f"statera_session={cval}"
        headers["Origin"] = f"{parsed.scheme}://{parsed.netloc}"
    req = urllib.request.Request(f"{base_url.rstrip('/')}{path}", data=json.dumps(body).encode("utf-8"), headers=headers, method="POST")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Migrate legacy ERP CSV exports (partners, products, invoices) into Statera.")
    ap.add_argument("--partners", type=Path); ap.add_argument("--products", type=Path); ap.add_argument("--invoices", type=Path)
    ap.add_argument("--product-domain", choices=("document", "menu_item"), default="document")
    ap.add_argument("--venue", default="Main Venue"); ap.add_argument("--country-code", default="49")
    ap.add_argument("--batch-key", default="erp-csv-migration"); ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--apply", action="store_true"); ap.add_argument("--url", default="")
    ap.add_argument("--cookie", default=""); ap.add_argument("--token", default=""); ap.add_argument("--company", type=int, default=None)
    args = ap.parse_args(argv)
    if not any((args.partners, args.products, args.invoices)):
        ap.error("provide at least one of --partners, --products, or --invoices")
    items, summary = build_migration(args.partners, args.products, args.invoices, product_domain=args.product_domain,
                                     venue=args.venue, default_cc=args.country_code, batch_key=args.batch_key)
    if args.apply:
        if not args.url or not (args.cookie or args.token):
            ap.error("--apply requires --url and either --cookie or --token")
        if args.company is not None:
            post_json(args.url, "/api/v3/auth/switch-company", {"company_id": args.company}, cookie=args.cookie, token=args.token)
        summary["mode"] = "apply"
        summary["apply_batches"] = [post_json(args.url, "/api/v3/intake/stage", {"items": items[i : i + CHUNK_SIZE], "dry_run": False},
                                              cookie=args.cookie, token=args.token) for i in range(0, len(items), CHUNK_SIZE)]
    print(json.dumps(summary, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""1-command German DATEV EXTF & bank statement CSV migrator for Statera (stdlib only, dry-run default)."""
from __future__ import annotations

import argparse, csv, datetime as dt, hashlib, io, json, re, sys, urllib.parse, urllib.request
from collections import OrderedDict
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
from pathlib import Path

CHUNK_SIZE = 200
FORMULA_PREFIXES = ("=", "+", "-", "@", "\t", "\r")


def decode_bytes(raw: bytes) -> tuple[str, str]:
    if raw.startswith(b"\xef\xbb\xbf"): return raw.decode("utf-8-sig"), "utf-8-sig"
    try: return raw.decode("utf-8"), "utf-8"
    except UnicodeDecodeError: return raw.decode("cp1252"), "cp1252"

def norm_header(raw: str) -> str:
    s = raw.strip().strip('"').lower()
    for a, b in (("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss")): s = s.replace(a, b)
    return s

def sanitize_cell(val: str) -> tuple[str, bool]:
    s = (val or "").replace("\x00", "").strip()
    if not s: return "", False
    cleaned = re.sub(r"[\r\n\t]+", " ", s).strip()
    flagged = s.startswith(FORMULA_PREFIXES) or cleaned.startswith(FORMULA_PREFIXES)
    while cleaned and cleaned[0] in ("=", "+", "-", "@"): cleaned = cleaned[1:].lstrip()
    return cleaned, flagged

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

def fmt_de_minor(signed_minor: int) -> str:
    return f"{'-' if signed_minor < 0 else ''}{abs(signed_minor) // 100},{abs(signed_minor) % 100:02d}"

def normalize_date(raw: str) -> str | None:
    s = (raw or "").strip().strip('"').split("T")[0].split(" ")[0]
    for fmt in ("%Y-%m-%d", "%d.%m.%Y", "%d.%m.%y", "%d/%m/%Y"):
        try: return dt.datetime.strptime(s, fmt).date().isoformat()
        except ValueError: continue
    return None

def parse_datev_date(raw: str, fiscal_year: int) -> str | None:
    s = (raw or "").strip().strip('"')
    if re.fullmatch(r"\d{3,4}", s):
        s = s.zfill(4)
        try: return dt.date(fiscal_year, int(s[2:4]), int(s[0:2])).isoformat()
        except ValueError: return None
    if re.fullmatch(r"\d{8}", s):
        for fmt in ("%Y%m%d", "%d%m%Y"):
            try: return dt.datetime.strptime(s, fmt).date().isoformat()
            except ValueError: continue
    return normalize_date(s)

def detect_mode(text: str) -> str:
    first = next((ln.strip() for ln in text.splitlines() if ln.strip()), "")
    return "datev" if first.startswith(('"EXTF";', "EXTF;")) else "bank"

def detect_delimiter(line: str) -> str:
    counts = {d: line.count(d) for d in (";", ",", "\t")}
    best = max(counts, key=counts.get)
    return best if counts[best] > 0 else ";"


def parse_datev_extf(
    text: str, source_name: str, *, venue: str = "Main Venue", batch_key: str = "datev-extf-migration",
) -> tuple[list[dict], dict]:
    reader = csv.reader(io.StringIO(text), delimiter=";")
    meta = next(reader, [])
    headers = [norm_header(h) for h in next(reader, [])]
    if not meta or meta[0].strip().strip('"') != "EXTF":
        raise ValueError("not a DATEV EXTF file (missing EXTF header)")
    mget = lambda idx, d="": (meta[idx].strip() if len(meta) > idx else d) or d
    fmt_ver, wj_raw, von_raw, bis_raw, currency, skr = mget(1), mget(12), mget(14), mget(15), mget(21, "EUR"), mget(26)
    label, _ = sanitize_cell(mget(16))
    fy = int(wj_raw[:4]) if re.fullmatch(r"\d{8}", wj_raw) else (int(von_raw[:4]) if re.fullmatch(r"\d{8}", von_raw) else dt.date.today().year)
    d_from, d_to = (parse_datev_date(von_raw, fy) if von_raw else None), (parse_datev_date(bis_raw, fy) if bis_raw else None)

    cfind = lambda pred, fb: next((i for i, h in enumerate(headers) if pred(h)), fb)
    i_amt = cfind(lambda h: h.startswith("umsatz"), 0)
    i_sh = cfind(lambda h: h.startswith("soll/haben"), 1)
    i_konto = cfind(lambda h: h == "konto", 6)
    i_gegen = cfind(lambda h: h.startswith("gegenkonto"), 7)
    i_date = cfind(lambda h: "belegdatum" in h, 9)
    i_ref = cfind(lambda h: "belegfeld 1" in h, 10)
    i_text = cfind(lambda h: "buchungstext" in h, 13)
    i_kost1 = cfind(lambda h: "kost1" in h, -1)

    groups: OrderedDict[tuple[str, str], list[dict]] = OrderedDict()
    soll = haben = bad_rows = bad_dates = oor = sanitized = 0
    dates, warnings = [], []
    for rno, row in enumerate(reader, start=3):
        if not any(c.strip() for c in row): continue
        rget = lambda i: row[i] if 0 <= i < len(row) else ""
        amt, sh, iso = parse_minor_cents(rget(i_amt)), rget(i_sh).strip().upper(), parse_datev_date(rget(i_date), fy)
        if amt is None or amt <= 0 or sh not in ("S", "H"):
            bad_rows += 1; warnings.append(f"line {rno}: invalid amount or Soll/Haben"); continue
        if not iso:
            bad_dates += 1; warnings.append(f"line {rno}: invalid Belegdatum"); continue
        if (d_from and iso < d_from) or (d_to and iso > d_to):
            oor += 1; warnings.append(f"line {rno}: date {iso} outside {d_from}..{d_to}")
        dates.append(iso)
        soll, haben = (soll + amt, haben) if sh == "S" else (soll, haben + amt)
        ref, f1 = sanitize_cell(rget(i_ref)); btxt, f2 = sanitize_cell(rget(i_text)); kost, f3 = sanitize_cell(rget(i_kost1))
        sanitized += int(f1) + int(f2) + int(f3)
        groups.setdefault((ref or f"ROW-{rno}", iso), []).append({
            "amount_minor": amt, "sh": sh, "konto": rget(i_konto).strip(), "gegenkonto": rget(i_gegen).strip(), "text": btxt, "kost1": kost,
        })

    items: list[dict] = []
    bills = docs = 0
    for (ref, iso), lines in groups.items():
        first_txt = lines[0]["text"] or ref
        vat_m = sum(ln["amount_minor"] for ln in lines if ln["konto"] in ("1571", "1576", "1401", "1406"))
        base_m = sum(ln["amount_minor"] for ln in lines if ln["konto"] not in ("1571", "1576", "1401", "1406"))
        is_bill = all(ln["sh"] == "S" for ln in lines) and (ref.upper().startswith("ER") or any(ln["gegenkonto"] in ("1600", "3300") for ln in lines)) and base_m > 0
        digest = hashlib.sha3_256(f"datev|{source_name}|{ref}|{iso}|{base_m}|{vat_m}".encode("utf-8")).hexdigest()
        if is_bill:
            ratio = (Decimal(vat_m) * Decimal(10000) / Decimal(base_m)) if vat_m else Decimal(0)
            vat_bps = 1900 if ratio >= Decimal(1300) else (700 if ratio >= Decimal(300) else 0)
            payload = {"reference": ref, "supplier_name": first_txt[:80], "venue_name": lines[0]["kost1"] or venue,
                       "bill_date": iso, "due_date": iso, "net_minor": base_m, "vat_rate_bps": vat_bps}
            dom, summ, conf, reason = "vendor_bill", f"DATEV EXTF bill {iso} · {base_m} ct net ({vat_bps} bps)", 8800, f"Grouped {len(lines)} DATEV S-line(s) for {ref}"
            excerpt = "; ".join(f"{l['konto']}/{l['gegenkonto']} {l['amount_minor']}ct {l['text']}" for l in lines)
            bills += 1
        else:
            body = "\n".join(f"{iso} | {l['sh']} | Konto {l['konto']} vs {l['gegenkonto']} | {fmt_de_minor(l['amount_minor'])} {currency} | {l['text']}" for l in lines)
            payload = {"original_filename": f"datev-{ref}.txt", "content_text": body,
                       "hint": {"category": "bookkeeping", "doc_date": iso, "doc_ref": ref, "summary": first_txt[:120]}}
            dom, summ, conf, reason, excerpt = "document", f"DATEV EXTF voucher {iso} · {len(lines)} line(s)", 9000, f"DATEV EXTF v{fmt_ver} SKR{skr} voucher summary", body[:500]
            docs += 1
        items.append({"batch_key": batch_key, "source_kind": "datev_extf", "source_path": source_name, "source_sha3_256": digest,
                      "target_domain": dom, "title": f"{ref} — {first_txt[:60]}", "summary": summ, "confidence_bps": conf,
                      "reasoning": reason, "proposed_payload": payload, "raw_excerpt": excerpt})

    return items, {"ok": True, "mode": "dry_run", "detected_kind": "datev_extf", "format_version": fmt_ver, "skr": skr,
                   "currency": currency, "label": label, "fiscal_year": fy, "row_count": len(dates), "grouped_vouchers": len(items),
                   "vendor_bills": bills, "documents": docs, "soll_total_minor": soll, "haben_total_minor": haben,
                   "date_min": min(dates) if dates else None, "date_max": max(dates) if dates else None,
                   "invalid_rows": bad_rows, "invalid_dates": bad_dates, "out_of_range_dates": oor,
                   "formula_cells_sanitized": sanitized, "chunks_required": (len(items) + CHUNK_SIZE - 1) // CHUNK_SIZE, "warnings": warnings}


def parse_bank_csv(text: str) -> tuple[str, dict]:
    lines = [ln for ln in text.splitlines() if ln.strip()]
    h_idx = delim = None
    cols: dict[str, int | None] = {}
    for idx, ln in enumerate(lines[:25]):
        d = detect_delimiter(ln)
        hdrs = [norm_header(c) for c in next(csv.reader([ln], delimiter=d))]
        find = lambda pats: next((i for i, h in enumerate(hdrs) if any(h == p or p in h for p in pats)), None)
        di = find(("buchungstag", "buchungsdatum", "valutadatum", "wertstellung", "booking date", "date", "datum"))
        ai = find(("betrag", "umsatz", "amount", "summe", "value"))
        if di is not None and ai is not None:
            h_idx, delim = idx, d
            cols = {"date": di, "amt": ai, "payee": find(("beguenstigter", "zahlungspflichtiger", "empfaenger", "auftraggeber", "payee", "counterparty", "name")),
                    "remit": find(("verwendungszweck", "buchungstext", "payment reference", "reference", "remittance", "purpose", "description")),
                    "dir": find(("soll/haben", "soll_haben", "direction", "credit/debit")),
                    "tx_id": find(("transaktions-id", "transaction id", "tx_id", "end-to-end", "kundenreferenz"))}
            break
    if h_idx is None or delim is None:
        raise ValueError("could not detect bank CSV date & amount columns")
    out = io.StringIO()
    w = csv.writer(out, delimiter=";", lineterminator="\n")
    w.writerow(["Buchungstag", "Beguenstigter", "Verwendungszweck", "Betrag", "Transaktions-ID"])
    credits = debits = invalid = sanitized = count = 0
    dates: list[str] = []
    for row in csv.reader(io.StringIO("\n".join(lines[h_idx + 1 :])), delimiter=delim):
        if not any(c.strip() for c in row): continue
        get = lambda k: row[cols[k]] if cols[k] is not None and cols[k] < len(row) else ""
        bdate, amt = normalize_date(get("date")), parse_minor_cents(get("amt"))
        if not bdate or amt is None or amt == 0: invalid += 1; continue
        dval = get("dir").strip().upper()
        if (dval in ("S", "SOLL", "D", "DBIT", "DEBIT") and amt > 0) or (dval in ("H", "HABEN", "C", "CRDT", "CREDIT") and amt < 0):
            amt = -amt
        payee, f1 = sanitize_cell(get("payee")); remit, f2 = sanitize_cell(get("remit")); tx_id, f3 = sanitize_cell(get("tx_id"))
        sanitized += int(f1) + int(f2) + int(f3)
        w.writerow([bdate, payee, remit, fmt_de_minor(amt), tx_id])
        dates.append(bdate); count += 1
        credits, debits = (credits + amt, debits) if amt > 0 else (credits, debits - amt)
    if count == 0:
        raise ValueError("no valid bank transactions found in CSV")
    return out.getvalue(), {"ok": True, "mode": "dry_run", "detected_kind": "bank_csv", "detected_delimiter": delim,
                            "row_count": count, "credits_minor": credits, "debits_minor": debits, "net_minor": credits - debits,
                            "date_min": min(dates), "date_max": max(dates), "invalid_rows": invalid, "formula_cells_sanitized": sanitized, "warnings": []}


def post_json(base_url: str, path: str, body: dict, *, cookie: str = "", token: str = "") -> dict:
    parsed = urllib.parse.urlparse(base_url.rstrip("/"))
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        raise ValueError(f"invalid --url '{base_url}'")
    headers = {"Content-Type": "application/json", "Accept": "application/json"}
    if token: headers["Authorization"] = f"Bearer {token.strip()}"
    elif cookie:
        cval = cookie.strip()
        headers["Cookie"] = cval if "=" in cval else f"statera_session={cval}"
        headers["Origin"] = f"{parsed.scheme}://{parsed.netloc}"
    req = urllib.request.Request(f"{base_url.rstrip('/')}{path}", data=json.dumps(body).encode("utf-8"), headers=headers, method="POST")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Migrate German DATEV EXTF Buchungsstapel or bank statement CSVs into Statera.")
    ap.add_argument("input_csv", nargs="?", type=Path); ap.add_argument("--file", dest="file_opt", type=Path)
    ap.add_argument("--mode", choices=("auto", "datev", "bank"), default="auto")
    ap.add_argument("--bank-account", default=""); ap.add_argument("--venue", default="Main Venue")
    ap.add_argument("--batch-key", default="accounting-csv-migration"); ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--apply", action="store_true"); ap.add_argument("--url", default="")
    ap.add_argument("--cookie", default=""); ap.add_argument("--token", default=""); ap.add_argument("--company", type=int, default=None)
    args = ap.parse_args(argv)
    src = args.file_opt or args.input_csv
    if not src: ap.error("provide an input CSV path")
    text, enc = decode_bytes(src.read_bytes())
    mode = detect_mode(text) if args.mode == "auto" else args.mode
    if mode == "datev": items, summary = parse_datev_extf(text, src.name, venue=args.venue, batch_key=args.batch_key)
    else: norm_csv, summary = parse_bank_csv(text)
    summary["detected_encoding"] = enc
    if args.apply:
        if not args.url or not (args.cookie or args.token): ap.error("--apply requires --url and either --cookie or --token")
        if args.company is not None:
            post_json(args.url, "/api/v3/auth/switch-company", {"company_id": args.company}, cookie=args.cookie, token=args.token)
        summary["mode"] = "apply"
        if mode == "datev":
            summary["apply_batches"] = [post_json(args.url, "/api/v3/intake/stage", {"items": items[i : i + CHUNK_SIZE], "dry_run": False},
                                                  cookie=args.cookie, token=args.token) for i in range(0, len(items), CHUNK_SIZE)]
        else:
            summary["apply_result"] = post_json(args.url, "/api/v2/bank/import-csv", {"csv_text": norm_csv, "bank_account": args.bank_account},
                                                cookie=args.cookie, token=args.token)
    print(json.dumps(summary, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

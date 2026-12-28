#!/usr/bin/env python3
"""1-command external booking portal CSV migrator for Statera (Python 3 stdlib only, dry-run default)."""
from __future__ import annotations

import argparse, csv, datetime as dt, io, json, re, sys, urllib.parse, urllib.request
from pathlib import Path

FORMULA_PREFIXES = ("=", "+", "-", "@", "\t", "\r")
PHONE_SAFE_RE = re.compile(r"^[0-9+\-(). /]+$")
TIME_RE = re.compile(r"(\d{1,2}):(\d{2})")
MAX_ROWS_PER_POST = 4000


def decode_bytes(raw: bytes) -> tuple[str, str]:
    if raw.startswith(b"\xef\xbb\xbf"):
        return raw.decode("utf-8-sig"), "utf-8-sig"
    try:
        return raw.decode("utf-8"), "utf-8"
    except UnicodeDecodeError:
        return raw.decode("cp1252"), "cp1252"


def norm_header(raw: str) -> str:
    s = raw.strip().strip('"').lower()
    for a, b in (("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss")):
        s = s.replace(a, b)
    return re.sub(r"[\s\-]+", "_", s)


def detect_delimiter(text: str) -> str:
    first = next((ln for ln in text.splitlines() if ln.strip()), "")
    counts = {d: first.count(d) for d in (";", ",", "\t")}
    best = max(counts, key=counts.get)
    return best if counts[best] > 0 else ","


def sanitize_cell(val: str) -> tuple[str, bool]:
    s = (val or "").replace("\x00", "").strip()
    if not s:
        return "", False
    cleaned = re.sub(r"[\r\n\t]+", " ", s).strip()
    flagged = s.startswith(FORMULA_PREFIXES) or cleaned.startswith(FORMULA_PREFIXES)
    while cleaned and cleaned[0] in ("=", "+", "-", "@"):
        cleaned = cleaned[1:].lstrip()
    return cleaned, flagged


def normalize_phone(raw: str, default_cc: str = "49") -> tuple[str, bool]:
    s = (raw or "").replace("\x00", "").strip()
    if not s:
        return "", False
    if s.startswith(("=", "@", "\t", "\r")) or not PHONE_SAFE_RE.match(s):
        return "", True
    compact = re.sub(r"[\s\-().\/]+", "", re.sub(r"\(\s*0\s*\)", "", s))
    if compact.startswith("+"):
        digits = compact[1:]
    elif compact.startswith("00"):
        digits = compact[2:]
    elif compact.startswith("0"):
        digits = f"{default_cc}{compact[1:]}"
    else:
        digits = f"{default_cc}{compact}" if len(compact) >= 7 else compact
    return (f"+{digits}", False) if digits.isdigit() and 7 <= len(digits) <= 15 else ("", False)


def normalize_date(raw: str) -> str | None:
    s = (raw or "").strip().strip('"').split("T")[0].split(" ")[0]
    for fmt in ("%Y-%m-%d", "%d.%m.%Y", "%d.%m.%y", "%d/%m/%Y"):
        try:
            return dt.datetime.strptime(s, fmt).date().isoformat()
        except ValueError:
            continue
    return None


def normalize_time(raw: str) -> str | None:
    m = TIME_RE.search((raw or "").strip())
    if not m:
        return None
    hh, mm = int(m.group(1)), int(m.group(2))
    return f"{hh:02d}:{mm:02d}" if 0 <= hh < 24 and 0 <= mm < 60 else None


def parse_party_size(raw: str) -> int:
    m = re.search(r"\d+", (raw or "").strip())
    return max(1, min(50, int(m.group(0)))) if m else 2


def render_csv(rows: list[dict]) -> str:
    buf = io.StringIO()
    cols = ["guest_name", "date", "time", "party_size", "email", "phone", "notes", "venue_name"]
    w = csv.DictWriter(buf, fieldnames=cols, lineterminator="\n")
    w.writeheader()
    w.writerows(rows)
    return buf.getvalue()


def parse_bookings_csv(text: str, *, default_venue: str = "", default_cc: str = "49") -> tuple[list[dict], str, dict]:
    delim = detect_delimiter(text)
    reader = csv.reader(io.StringIO(text), delimiter=delim)
    raw_hdrs = next(reader, [])
    if not raw_hdrs:
        raise ValueError("bookings CSV is empty")
    hdrs = [norm_header(h) for h in raw_hdrs]
    find = lambda pats: next((i for i, h in enumerate(hdrs) if any(h == p or p in h for p in pats)), None)
    c_name, c_first, c_last = find(("guest_name", "full_name", "gast", "guest", "name", "kunde", "customer")), find(("first_name", "vorname")), find(("last_name", "nachname"))
    c_date = find(("res_date", "booking_date", "reservation_date", "reservierungsdatum", "datum", "date"))
    c_time = find(("start_time", "uhrzeit", "time", "zeit", "slot"))
    c_party = find(("party_size", "guests", "personen", "covers", "pax", "gaeste", "anzahl", "party"))
    c_email = find(("guest_email", "e_mail", "email", "mail"))
    c_phone = find(("guest_phone", "telefon", "phone", "mobil", "mobile", "tel"))
    c_notes = find(("notes", "note", "notizen", "bemerkung", "kommentar", "special_requests"))
    c_diet = find(("dietary_notes", "dietary", "allergies", "allergien", "diaet", "ernaehrung"))
    c_venue = find(("venue_name", "standort", "location", "restaurant", "venue"))
    if (c_name is None and c_first is None and c_last is None) or c_date is None:
        raise ValueError("bookings CSV must include guest name and date columns")

    rows_out: list[dict] = []
    seen: set[tuple[str, str, str, str]] = set()
    total = dups = invalid = sanitized = covers = 0
    warnings: list[str] = []
    cell = lambda rec, idx: rec[idx] if idx is not None and idx < len(rec) else ""

    for rec in reader:
        if not any(c.strip() for c in rec):
            continue
        total += 1
        raw_name = cell(rec, c_name) if c_name is not None else f"{cell(rec, c_first)} {cell(rec, c_last)}".strip()
        guest, f1 = sanitize_cell(raw_name)
        raw_date = cell(rec, c_date)
        res_date = normalize_date(raw_date)
        if not guest or not res_date:
            invalid += 1; warnings.append(f"row {total}: missing valid guest name or date"); continue
        start_time = normalize_time(cell(rec, c_time)) or normalize_time(raw_date) or "19:00"
        party = parse_party_size(cell(rec, c_party))
        email, f2 = sanitize_cell(cell(rec, c_email))
        phone, f3 = normalize_phone(cell(rec, c_phone), default_cc)
        note, f4 = sanitize_cell(cell(rec, c_notes))
        diet, f5 = sanitize_cell(cell(rec, c_diet))
        venue, f6 = sanitize_cell(cell(rec, c_venue))
        sanitized += int(f1) + int(f2) + int(f3) + int(f4) + int(f5) + int(f6)
        merged_notes = " | ".join(p for p in (note, f"Dietary: {diet}" if diet else "") if p)
        venue_eff = venue or default_venue
        key = (venue_eff.lower(), res_date, start_time, guest.lower())
        if key in seen:
            dups += 1; continue
        seen.add(key); covers += party
        rows_out.append({"guest_name": guest, "date": res_date, "time": start_time, "party_size": party,
                         "email": email.lower(), "phone": phone, "notes": merged_notes, "venue_name": venue_eff})

    if not rows_out:
        raise ValueError("no valid reservations parsed from bookings CSV")
    dates = [r["date"] for r in rows_out]
    return rows_out, render_csv(rows_out), {
        "ok": True, "mode": "dry_run", "detected_delimiter": delim, "total_rows": total, "unique_rows": len(rows_out),
        "duplicates_removed": dups, "invalid_rows": invalid, "total_covers": covers, "formula_cells_sanitized": sanitized,
        "date_min": min(dates), "date_max": max(dates), "warnings": warnings, "sample": rows_out[:5],
    }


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
    ap = argparse.ArgumentParser(description="Migrate external dining/booking portal CSV exports into Statera.")
    ap.add_argument("input_csv", nargs="?", type=Path); ap.add_argument("--file", dest="file_opt", type=Path)
    ap.add_argument("--venue", default=""); ap.add_argument("--source", default="csv_import")
    ap.add_argument("--country-code", default="49"); ap.add_argument("--out", type=Path, default=None)
    ap.add_argument("--dry-run", action="store_true"); ap.add_argument("--apply", action="store_true")
    ap.add_argument("--url", default=""); ap.add_argument("--cookie", default=""); ap.add_argument("--token", default="")
    ap.add_argument("--company", type=int, default=None)
    args = ap.parse_args(argv)
    src = args.file_opt or args.input_csv
    if not src:
        ap.error("provide an input bookings CSV path")
    text, enc = decode_bytes(src.read_bytes())
    rows, norm_csv, summary = parse_bookings_csv(text, default_venue=args.venue, default_cc=args.country_code)
    summary["detected_encoding"] = enc
    if args.out:
        args.out.write_text(norm_csv, encoding="utf-8"); summary["written_csv"] = str(args.out)
    if args.apply:
        if not args.url or not (args.cookie or args.token):
            ap.error("--apply requires --url and either --cookie or --token")
        if args.company is not None:
            post_json(args.url, "/api/v3/auth/switch-company", {"company_id": args.company}, cookie=args.cookie, token=args.token)
        summary["mode"] = "apply"
        summary["apply_batches"] = [
            post_json(args.url, "/api/v3/reservations/import-csv",
                      {"csv_text": render_csv(rows[i : i + MAX_ROWS_PER_POST]), "venue_name": args.venue, "source": args.source},
                      cookie=args.cookie, token=args.token)
            for i in range(0, len(rows), MAX_ROWS_PER_POST)
        ]
    print(json.dumps(summary, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

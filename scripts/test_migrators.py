#!/usr/bin/env python3
"""Unit and mock-HTTP integration tests for Statera's 1-command CSV migration CLIs."""
from __future__ import annotations

import http.server, json, subprocess, sys, tempfile, threading, unittest
from pathlib import Path

sys.dont_write_bytecode = True
SCRIPTS_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parent
sys.path.insert(0, str(SCRIPTS_DIR))

import migrate_from_accounting_csv as acct_mod  # noqa: E402
import migrate_from_bookings_csv as book_mod  # noqa: E402
import migrate_from_erp as erp_mod  # noqa: E402


class MockStateraServer:
    def __init__(self) -> None:
        self.calls: list[dict] = []
        parent = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self) -> None:  # noqa: N802
                raw = self.rfile.read(int(self.headers.get("Content-Length", "0"))).decode("utf-8")
                body = json.loads(raw) if raw else {}
                parent.calls.append({"path": self.path, "cookie": self.headers.get("Cookie", ""),
                                     "origin": self.headers.get("Origin", ""), "body": body})
                if self.path == "/api/v3/intake/stage":
                    resp = {"ok": True, "staged": len(body.get("items", [])), "duplicates_skipped": 0}
                elif self.path == "/api/v2/bank/import-csv":
                    resp = {"ok": True, "report": {"imported": max(0, len(body.get("csv_text", "").strip().splitlines()) - 1)}}
                elif self.path == "/api/v3/reservations/import-csv":
                    resp = {"ok": True, "imported": max(0, len(body.get("csv_text", "").strip().splitlines()) - 1), "skipped": 0}
                else:
                    resp = {"ok": True}
                out = json.dumps(resp).encode("utf-8")
                self.send_response(200); self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(out))); self.end_headers(); self.wfile.write(out)

            def log_message(self, fmt: str, *args: object) -> None:  # noqa: ARG002
                return

        self.srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.srv.server_address[1]}"
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def close(self) -> None:
        self.srv.shutdown(); self.srv.server_close()


def run_cli(script: str, *args: str) -> dict:
    proc = subprocess.run([sys.executable, "-B", str(SCRIPTS_DIR / script), *args], capture_output=True, text=True, check=True)
    return json.loads(proc.stdout)


class TestMigrators(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.mock = MockStateraServer()

    def tearDown(self) -> None:
        self.mock.close(); self.tmp.cleanup()

    def test_no_float_used_in_migrators(self) -> None:
        for name in ("migrate_from_erp.py", "migrate_from_accounting_csv.py", "migrate_from_bookings_csv.py"):
            src = (SCRIPTS_DIR / name).read_text(encoding="utf-8")
            self.assertNotIn("float(", src, f"{name} must never use float()")

    def test_erp_dry_run_normalization_dedup_and_formula_neutralization(self) -> None:
        partners = self.root / "partners.csv"
        partners.write_text(
            "name;email;phone;vat\n"
            "=CMD|' /C calc'!A0;evil@example.de;030 1234-56;DE111111111\n"
            "Dup Contact;EVIL@example.de;+49 (0) 30 123456;DE111111111\n"
            "Nord GmbH;info@nord.de;0043 1 5551234;ATU12345678\n"
            "@SUM(1+1);badphone@example.de;=CMD|' /C calc'!A0;\n", encoding="utf-8",
        )
        products = self.root / "products.csv"
        products.write_text(
            "sku,name,list_price,vat_rate\n"
            "SRV-01,Beratung,\"1.234,56 €\",19%\n"
            "srv-01,Duplicate SKU,99.00,19\n"
            "FOOD-02,=HYPERLINK(\"http://x\"),19.99,7\n"
            "EX-03,Export Item,50,0%\n", encoding="utf-8",
        )
        invoices = self.root / "invoices.csv"
        invoices.write_text(
            "invoice_ref;supplier;invoice_date;due_date;net;gross;vat\n"
            "ER-2026-01;=CMD|' /C calc'!A0;15.01.2026;30.01.2026;120,00;;19%\n"
            "er-2026-01;Dup Supplier;15.01.2026;30.01.2026;120,00;;19%\n"
            "ER-2026-02;Bio Hof;2026-01-20;;;119,00;19%\n", encoding="utf-8",
        )
        items, summary = erp_mod.build_migration(partners, products, invoices)
        self.assertEqual(summary["stats"]["partners"], 3)
        self.assertEqual(summary["stats"]["products"], 3)
        self.assertEqual(summary["stats"]["invoices"], 2)
        self.assertEqual(summary["stats"]["duplicates_skipped"], 3)
        self.assertGreaterEqual(summary["stats"]["formula_cells_sanitized"], 5)
        self.assertEqual(summary["stats"]["product_price_total_minor"], 123456 + 1999 + 5000)
        self.assertEqual(summary["stats"]["invoice_net_total_minor"], 12000 + 10000)
        self.assertEqual(items[0]["proposed_payload"]["phone"], "+4930123456")
        self.assertEqual(items[1]["proposed_payload"]["phone"], "+4315551234")
        self.assertEqual(items[2]["proposed_payload"]["phone"], "")
        for it in items:
            self.assertFalse(it["title"].startswith(("=", "+", "-", "@")))
        cli_out = run_cli("migrate_from_erp.py", "--partners", str(partners), "--products", str(products), "--invoices", str(invoices))
        self.assertEqual(cli_out["mode"], "dry_run")
        self.assertEqual(len(self.mock.calls), 0)

    def test_erp_apply_chunks_over_200_and_switches_company(self) -> None:
        partners = self.root / "many.csv"
        partners.write_text("name,email,phone\n" + "\n".join(f"Partner {i},p{i}@example.de,0170{i:07d}" for i in range(205)) + "\n", encoding="utf-8")
        out = run_cli("migrate_from_erp.py", "--partners", str(partners), "--apply",
                      "--url", self.mock.url, "--cookie", "sess-tok-123", "--company", "2")
        self.assertEqual(out["mode"], "apply")
        self.assertEqual(len(self.mock.calls), 3)
        self.assertEqual(self.mock.calls[0]["path"], "/api/v3/auth/switch-company")
        self.assertEqual(self.mock.calls[0]["body"], {"company_id": 2})
        self.assertEqual(self.mock.calls[1]["path"], "/api/v3/intake/stage")
        self.assertEqual(len(self.mock.calls[1]["body"]["items"]), 200)
        self.assertEqual(len(self.mock.calls[2]["body"]["items"]), 5)
        self.assertEqual(self.mock.calls[1]["cookie"], "statera_session=sess-tok-123")
        self.assertEqual(self.mock.calls[1]["origin"], self.mock.url)

    def test_accounting_real_cp1252_datev_extf_dry_run_and_apply(self) -> None:
        extf = REPO_ROOT / "docs" / "compliance-de" / "EXTF_Buchungsstapel_SKR03_Muster.csv"
        self.assertTrue(extf.is_file())
        dry = run_cli("migrate_from_accounting_csv.py", str(extf))
        self.assertEqual(dry["detected_kind"], "datev_extf")
        self.assertEqual(dry["detected_encoding"], "cp1252")
        self.assertEqual(dry["format_version"], "700")
        self.assertEqual(dry["skr"], "03")
        self.assertEqual(dry["row_count"], 11)
        self.assertEqual(dry["soll_total_minor"], 145180)
        self.assertEqual(dry["haben_total_minor"], 171800)
        self.assertEqual((dry["date_min"], dry["date_max"]), ("2026-01-05", "2026-01-22"))
        self.assertEqual((dry["invalid_dates"], dry["out_of_range_dates"]), (0, 0))

        applied = run_cli("migrate_from_accounting_csv.py", str(extf), "--apply",
                          "--url", self.mock.url, "--cookie", "statera_session=abc", "--company", "1")
        self.assertEqual(applied["mode"], "apply")
        staged = [c for c in self.mock.calls if c["path"] == "/api/v3/intake/stage"][0]["body"]["items"]
        self.assertTrue(any(it["target_domain"] == "vendor_bill" and it["proposed_payload"]["reference"] == "ER-2026-0042"
                            and it["proposed_payload"]["net_minor"] == 12000 and it["proposed_payload"]["vat_rate_bps"] == 1900
                            for it in staged))
        _, bad_sum = acct_mod.parse_datev_extf(
            '"EXTF";700;21;"Buchungsstapel";13;;;;;;;;20260101;4;20260101;20260131;"Test";;;;;"EUR";;;;;"03"\n'
            'Umsatz;Soll/Haben-Kennzeichen;WKZ;;;;Konto;Gegenkonto;;Belegdatum;Belegfeld 1;;;Buchungstext\n'
            '10,00;S;EUR;;;;4930;1600;;3102;"ER-BAD";;;"=CMD|bad"\n', "bad.csv",
        )
        self.assertEqual(bad_sum["invalid_dates"], 1)

    def test_accounting_sparkasse_bank_csv_dry_run_and_apply(self) -> None:
        bank = self.root / "sparkasse.csv"
        bank.write_bytes((
            "Kontonummer;DE89370400440532013000\n"
            "Buchungstag;Beguenstigter;Verwendungszweck;Betrag;Soll/Haben\n"
            "18.12.2026;Gala Kunde GmbH;RE-2026-100;1.234,56;H\n"
            "19.12.2026;=CMD|' /C calc'!A0;@SUM(1+1) Einkauf Gemüse;89,50;S\n"
        ).encode("cp1252"))
        dry = run_cli("migrate_from_accounting_csv.py", str(bank))
        self.assertEqual((dry["detected_kind"], dry["detected_encoding"], dry["row_count"]), ("bank_csv", "cp1252", 2))
        self.assertEqual((dry["credits_minor"], dry["debits_minor"], dry["net_minor"]), (123456, 8950, 114506))
        self.assertEqual(dry["formula_cells_sanitized"], 2)

        applied = run_cli("migrate_from_accounting_csv.py", str(bank), "--apply",
                          "--url", self.mock.url, "--cookie", "bank-cookie", "--bank-account", "DE89370400440532013000")
        self.assertEqual(applied["mode"], "apply")
        self.assertEqual(self.mock.calls[-1]["path"], "/api/v2/bank/import-csv")
        csv_sent = self.mock.calls[-1]["body"]["csv_text"]
        self.assertIn("2026-12-18;Gala Kunde GmbH;RE-2026-100;1234,56;", csv_sent)
        self.assertIn("-89,50", csv_sent)
        self.assertNotIn("=CMD|", csv_sent)
        self.assertNotIn("@SUM", csv_sent)

    def test_bookings_csv_dedup_dietary_formula_and_apply(self) -> None:
        bookings = self.root / "bookings.csv"
        bookings.write_text(
            "Gast;Datum;Uhrzeit;Personen;E-Mail;Telefon;Notizen;Allergien\n"
            "Lena Sommer;12.04.2027;19:00;4;LENA@example.de;0170 111 2233;Fensterplatz;Vegan\n"
            "lena sommer;2027-04-12;19:00;4;lena@example.de;+491701112233;Duplicate;\n"
            "=CMD|' /C calc'!A0;13.04.2027;20:30;2;max@example.de;+49 (0) 30 998877;=HYPERLINK(\"x\");Nussfrei\n",
            encoding="utf-8",
        )
        rows, norm_csv, summary = book_mod.parse_bookings_csv(bookings.read_text(encoding="utf-8"), default_venue="Terrasse")
        self.assertEqual((summary["total_rows"], summary["unique_rows"], summary["duplicates_removed"]), (3, 2, 1))
        self.assertEqual((summary["total_covers"], summary["formula_cells_sanitized"]), (6, 2))
        self.assertEqual(rows[0]["phone"], "+491701112233")
        self.assertEqual(rows[0]["notes"], "Fensterplatz | Dietary: Vegan")
        self.assertNotIn("=CMD|", norm_csv)

        comma_rows, _, comma_sum = book_mod.parse_bookings_csv("guest_name,date,party_size,email\nAlex,2027-05-01T18:30,3,a@b.de\n")
        self.assertEqual((comma_sum["detected_delimiter"], comma_rows[0]["date"], comma_rows[0]["time"]), (",", "2027-05-01", "18:30"))

        out = run_cli("migrate_from_bookings_csv.py", str(bookings), "--venue", "Terrasse", "--apply",
                      "--url", self.mock.url, "--cookie", "res-cookie", "--company", "3")
        self.assertEqual(out["mode"], "apply")
        self.assertEqual(self.mock.calls[0]["path"], "/api/v3/auth/switch-company")
        self.assertEqual(self.mock.calls[1]["path"], "/api/v3/reservations/import-csv")
        self.assertEqual(out["apply_batches"][0]["imported"], 2)


if __name__ == "__main__":
    unittest.main()

# 10-Minute Migration Guide: From Cloud Bookkeeping CSV / DATEV Exports to Statera

Bring your opening balances, bank statements (`CAMT.053` / `MT940`), incoming E-Rechnungen (`XRechnung` / `ZUGFeRD`), and customer/supplier lists out of cloud bookkeeping tools into self-hosted Statera — ready for your Steuerberater's next `DATEV EXTF v700` import.

---

## 10-Minute Timeline

| Window | Step | Goal |
|---|---|---|
| **Min 0–2** | Initialize Statera with your exact chart (`SKR03`, `SKR04`, `SKR42`, or `Drittmittel`) | Match your Steuerberater's chart of accounts (`de_skr03`, `de_skr04`, `de_skr42`, `de_uni_drittmittel`) and enter your Beraternummer & Mandantennummer. |
| **Min 2–5** | Export `SuSa` (Summen- und Saldenliste), `CAMT.053` bank XML, open E-Rechnungen, and contact Excel/CSV | Download from your existing cloud bookkeeping tool at a clean period boundary (month-end or fiscal year start). |
| **Min 5–8** | Post opening balances (`EB-Werte`), import bank `CAMT.053`, upload open E-Rechnungen, and import contacts | Keep historical closed years archived in PDF/`GoBD Z3` from the old tool; start clean double-entry books in Statera from your cutover date. |
| **Min 8–10** | Export `DATEV EXTF v700` + `statera verify --json` & send test file to Steuerberater | Validate the exported Buchungsstapel in your Steuerberater's DATEV Testmandant and lock prior opening periods. |

---

## Field Mapping Table

| Cloud Bookkeeping / DATEV Export Field | Statera Target | Notes |
|---|---|---|
| `SuSa` Closing Balance per Account (`Konto`, `Saldo Soll/Haben`) | Opening Balance Journal Move (`EB-2026`, contra `9000` Saldenvortrag) | Debits must equal credits to the exact cent (`minor` units). |
| `CAMT.053` XML (`camt.053.001.08`) or `MT940` | `bank_entries` (`statera ledger camt053-import`) | Idempotent on bank transaction ID; auto-matches open invoices. |
| Incoming `XRechnung 3.0.2` (`.xml`) or `ZUGFeRD 2.3` (`.pdf`) | GoBD Document Vault + Draft Vendor Bill (`POST /api/v3/accounting/einvoice-import`) | Stores untouched original file with `SHA3-256` hash + creates reviewable bill draft. |
| Customers / Suppliers (`.xlsx` or `.csv`) | `crm_contacts` (`POST /api/v3/import/contacts.xlsx`) | Auto-maps German & English headers (`Name`/`Kunde`, `E-Mail`, `Telefon`). |
| Historical Open Receivables / Payables (`Offene Posten`) | Open Invoices / Vendor Bills + Opening Balance contra `9008`/`9009` | Enables immediate 3-stage DIN 5008 Mahnung + EPC GiroCode QR on overdue items. |
| Cost Centers (`Kostenstelle` / `KOST1`) | Venue / Cost Center metadata (`KOST1`, max 8 chars) | Exported cleanly in Columns 37–38 of Statera's 38-column `DATEV EXTF v700` DUO CSV. |

---

## Staging Dry-Run & Import Commands

Test the full flow on a staging database (`./books-staging.db`) before switching live bookkeeping:

```bash
# 1. Initialize with the exact chart preset used by your Steuerberater
statera --db ./books-staging.db init \
  --name "Muster GmbH" \
  --country DE \
  --preset de_skr03 \
  --vat-id "DE123456789"

# 2. Post a balanced opening balance entry (example: Bank 1200 opening balance 25.000,00 EUR vs Saldenvortrag 9000)
statera --db ./books-staging.db ledger post \
  --key "eb-2026-bank-1200" \
  --period 202601 \
  --reference "EB-2026-01" \
  --debit-account 1200 \
  --credit-account 9000 \
  --amount-minor 2500000

# 3. Import bank statements directly from your bank's CAMT.053 XML export
statera --db ./books-staging.db ledger camt053-import \
  --file ./bank-2026-01.camt053.xml \
  --period 202601

# 4. Verify trial balance and signed GoBD audit chain
statera --db ./books-staging.db ledger trial-balance --json
statera --db ./books-staging.db verify --json

# 5. Generate DATEV EXTF v700 Buchungsstapel & full GoBD Z3 archive for Steuerberater review
statera --db ./books-staging.db ledger datev-export --out ./EXTF_Test_2026_01.csv
statera --db ./books-staging.db ledger gobd-export --out-dir ./gobd-z3-staging
```

### Importing Existing Incoming E-Rechnungen (`XRechnung` / `ZUGFeRD`)
Upload any `.xml` or hybrid ZUGFeRD `.pdf` via the Web UI (**Accounting → Invoices & Bills → Import E-Rechnung**) or API:

```bash
curl -fsS -X POST "https://ops.example.de/api/v3/accounting/einvoice-import" \
  -H "Authorization: Bearer ${STATERA_API_TOKEN}" \
  -F "file=@./lieferant-rechnung-2026-001.xml"
```

---

## Top 3 Migration Traps (and How to Avoid Them)

1. **Switching Charts Mid-Year (`SKR03` vs `SKR04`):** Never mix `SKR03` and `SKR04` inside the same fiscal year. Confirm your Steuerberater's exact chart code (`03`, `04`, or `42`) and `Soll`- vs `Ist`-Versteuerung before running `statera init`.
2. **Closing Your Old Cloud Account Before Downloading the Full GoBD Archive:** German `§ 147 AO` (BEG IV) mandates 8-year retention for accounting vouchers and 10-year retention for financial statements. Before canceling your legacy cloud subscription, export its complete historical `GDPdU`/`GoBD Z3` ZIP, all original PDFs/XMLs, and final `SuSa`, and store them inside your encrypted off-site archive.
3. **Forgetting Automatik-Konten vs Explicit VAT Lines (`BU-Schlüssel 40`):** Cloud bookkeeping CSV exports often flatten VAT into gross lines while expecting DATEV Automatik-Konten (`8400`, `8300`) to calculate tax automatically. Statera posts explicit double-entry VAT lines (`1776`/`1771`/`1576`) and automatically attaches `BU-Schlüssel 40` on Automatik-Konten in its `DATEV EXTF v700` output so DATEV never double-calculates VAT. Share [`docs/compliance-de/EXTF_Buchungsstapel_SKR03_Muster.csv`](../compliance-de/EXTF_Buchungsstapel_SKR03_Muster.csv) with your Steuerberater first to confirm smooth import.

# Raw-Data Intake & LLM Business Onboarding Playbook

> **Mission:** When dropped into ANY real, messy business (multi-entity GmbHs, minority associates,
> Gmail/IONOS mailboxes, folders of mixed PDFs, scanned receipts, Word/Excel sheets, menus, leases,
> contracts, WhatsApp dumps, bank CSVs), sort and load **100% of raw data cleanly into Statera**
> with zero duplicates, strict legal-entity isolation, and a calm human-review queue for anything uncertain.

---

## 0. Hard Rules (Never Violate)
1. **Inspect legal entities & venues BEFORE importing a single byte.** Call `statera --db <path> doctor`
   and `GET /api/v1/agent/manifest.json` (or `statera_capabilities`) so you know every `company_id`,
   legal form, VAT ID, IBAN, and venue name.
2. **Never cross-contaminate legal entities.** A 29% minority associate (e.g. `Acme Partner GmbH`) or a
   personal sole trader (`Einzelunternehmen`) MUST stay strictly separated from 100%-controlled GmbHs.
   If an invoice, contract, or email does not clearly name the entity (`Rechnungsempfänger`, IBAN,
   venue name, or domain), **stage it with `confidence_bps < 9000`** so the owner can verify or reassign
   it in 1 click.
3. **Never auto-post raw ledger moves or auto-send external emails.**
   - Always configure mailboxes in **`read_and_draft_only`** mode first (`live_send: false`).
   - Always create vendor bills as **`draft`** (`target_domain: "vendor_bill"`), never auto-posting GL
     journal moves without `statera_post_move(simulate_only: true)` and owner sign-off.
4. **Everything must be idempotent.** Always include deterministic `source_sha3_256` (file SHA3-256)
   or `message_id` / `external_ref` so re-running after a partial pass produces **0 duplicates**.

---

## 1. The 5-Step Raw-Data Sorting Protocol

### Step 1 — Inventory & Scan Raw Sources
Before parsing individual files, build a complete inventory of every raw source the business owns:
- **Local folders / cloud exports:** Run `statera --db <path> intake scan --dir <folder> --company <id>`
  to extract text (uses `pdftotext` → pure-Rust PDF `FlateDecode` → `tesseract` OCR `deu+eng`),
  compute `source_sha3_256`, and inspect file sizes and text quality.
- **Scanned PDFs / photos with empty extracted text:** Run a vision model or local OCR to extract
  structured text and pass it via `content_text` / `raw_excerpt` so nothing enters the vault as unreadable bytes.
- **Mailboxes (IONOS, Gmail, Strato, All-Inkl, Microsoft 365):**
  1. Configure via `POST /api/v3/transports/email/setup` (`live_send: false`, `auto_sync: true`,
     `backfill_days: 30` or `90`, password sealed into `0600` external encrypted vault — NEVER in SQLite).
  2. Test first via `POST /api/v3/transports/email/test` (non-destructive login + INBOX count check).
  3. Trigger initial backfill via `POST /api/v3/transports/imap/sync` with `{"backfill_days": 90, "limit": 200}`.
     IMAP automatically decodes RFC 2047 UTF-8 German headers, strips HTML cleanly, and **auto-files PDF/image
     attachments straight into the GoBD Document Vault** linked to the email thread.
  4. For historical `.eml` / `.mbox` / Gmail Takeout exports: batch-ingest via `POST /api/v3/transports/email/ingest-batch`
     or MCP `statera_email_ingest_batch` (max 200/250 per call, idempotent on `message_id`).

### Step 2 — Classify Every Raw Artifact to Its Canonical Statera Domain

| Raw Business Artifact | Target Domain (`target_domain`) | Required Structured Fields (`proposed_payload`) | Also Link / Create |
|---|---|---|---|
| Supplier invoice PDF / receipt scan (`Eingangsrechnung`) | `document` **and** `vendor_bill` | `original_filename`, `content_text`/`content_base64`, `hint` (`category`, `venue`, `counterparty`, `doc_date`, `doc_ref`, `amount_minor`); plus `reference`, `supplier_name`, `venue_name`, `bill_date`, `due_date`, `net_minor`, `vat_rate_bps` (`0`/`700`/`1900`) | Link `doc_vault_id` once doc is filed |
| Outgoing invoice, tax notice (`UStVA`/`Finanzamt`), payroll slip, HACCP log | `document` | `original_filename`, `content_text`/`content_base64`, `hint` (auto-routes into GoBD folders `01`–`09`) | Verify folder `01`–`09` |
| Property lease PDF (`Mietvertrag`, `Pachtvertrag`, `Bürgschaft`) | `document` **and** `property_lease` | `owner_scope` (`entity` \| `personal_sole_trader`), `property_name`, `landlord_name`, `monthly_rent_minor`, `grundsteuer_minor`, `bank_guarantee_minor`, `lease_end_date`, `notice_notes` | File PDF in `05_Vertraege_Miete` |
| SaaS / vendor / utility / POS contract PDF | `document` **and** `contract` | `vendor_name`, `contract_title`, `category`, `monthly_fee_minor`, `auto_renew`, `notice_days`, `renewal_date`, `has_avv`, `clauses_text` | Auto-runs German L12 AGB/AVV trap scan |
| Restaurant menu PDF / Excel / CSV | `menu_item` | `venue_name`, `category`, `name`, `price_minor` (integer cents!), `dining_mode` (`dine_in` \| `takeaway`), `allergens` | Verify 7% vs 19% VAT category |
| Guest / vendor contact list (CSV, vCard, spreadsheet) | `contact` | `name`, `email`, `phone` (normalize to E.164 `+49...`), `source_utm` | Never overwrite verified DND flags |
| Banquet / wedding / corporate inquiry (email, PDF, form) | `opportunity` (and `banquet_booking` if dates/room confirmed) | `contact_name`, `contact_email`, `pipeline_name`, `stage_name`, `title`, `monetary_value_minor`; for booking: `venue_name`, `room_name`, `occ_from`, `occ_until` (`YYYY-MM-DDTHH:MM`), `guests`, `state` (`anfrage`\|`option`\|`bestaetigt`) | Overlap guard checks cross-entity conflicts |
| Historical email / WhatsApp thread export | `email` (or `statera_email_ingest_batch`) | `from_name`, `from_email`, `subject`, `body`, `external_ref` | PDF attachments auto-archive to Vault |
| Bank statements (`CAMT.053` XML, `MT940`, bank CSV) | `POST /api/v2/bank/import-camt`, `POST /api/v2/bank/import-csv` or AqBanking rail | Import via Banking API (or MCP `statera_bank_import_csv` / `statera_bank_import_camt`) so every line hashes (`tx_hash_sha3`) and reconciles against bills | Never manually duplicate bank rows |
| Dining / booking portal CSV export | `POST /api/v3/reservations/import-csv` (or MCP `statera_reservations_import_csv`) | `csv_text` (guest name, date, time, party size, email/phone, notes), optional `venue_name` | Deduplicates per venue/date/time/guest |

### Step 3 — Assign Honest Confidence Scores (`confidence_bps`: `0..=10000`)
- **`9200–10000` (High confidence):** Entity (`company_id`), counterparty, date, and amount (in integer minor units, e.g. `€142.50 → 14250`) are explicitly printed in the source text with zero ambiguity.
- **`7000–9199` (Needs human glance):** Missing venue/entity name, handwritten/noisy OCR, ambiguous VAT split, or uncertain lease renewal clause. **Always leave staged for owner review!**
- **`< 7000` (Low confidence):** Unreadable scan, unknown counterparty, or conflicting dates — stage with clear `reasoning` explaining what the owner needs to verify.

### Step 4 — Stage First, Dry-Run, Then Commit Cleanly
1. **Dry-run preview:** `POST /api/v3/intake/stage` with `"dry_run": true` to verify domain routing & counts.
2. **Stage batch (HTTP or MCP `statera_intake` action `stage_batch`):**
   - Pass up to 200 items per batch with `batch_key` (e.g. `"onboarding-2026-12-invoices"`), `source_sha3_256`, `confidence_bps`, `reasoning`, and `raw_excerpt`.
   - For spotless high-confidence documents/contacts/menus, you may pass `"auto_commit_min_bps": 9500` (server clamps `>= 9000` so uncertain items ALWAYS pause for the owner).
   - For leases, contracts, vendor bills, and ambiguous files: **stage without auto-commit** so the owner sees them in **Documents → Intake Queue** and approves or reassigns entities in one click.
3. **Multi-company CLI shortcut for clean folders:**
   ```bash
   statera --db <path> doc ingest --company <id> --file ./invoice.pdf --vault-dir ./vault
   statera --db <path> intake scan --company <id> --dir ./raw-invoices --stage
   statera --db <path> intake commit --company <id> --min-confidence 9500
   ```

### Step 5 — Verify End-to-End Before Reporting Done
Never claim onboarding is complete until ALL FOUR checks pass:
1. `statera --db <path> doctor` shows `ledger_verified: true`, zero broken cursors, and exact per-company counts.
2. `GET /api/v3/transports/email/status` shows `configured: true`, `has_password: true`, `last_status: "ok"`, and non-zero synced threads (if mailbox has mail).
3. `GET /api/v3/intake/items?status=staged` confirms remaining uncertain items are cleanly queued with human-readable `title`, `summary`, and `reasoning` for the owner.
4. `statera --db <path> verify` exits `0` (all signed cryptographic audit links verified, trial balance `€0.00` delta).

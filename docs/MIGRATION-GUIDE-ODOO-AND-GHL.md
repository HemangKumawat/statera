# Migrating to Statera from Odoo 19/20 Enterprise & GoHighLevel

Statera replaces both **Odoo 19/20 Enterprise** and **GoHighLevel** in a single formally verified, post-quantum Rust binary (`MIT OR Apache-2.0`) with zero per-seat SaaS rent and zero carrier rebilling markup.

---

## 1. Migrating from Odoo 19 / 20 Enterprise

### Step 1: Scoped Core-Books Dry-Run (`statera migrate odoo --scope core-books`)
Export your multi-entity Odoo ledger moves, bank statement lines, CRM opportunities, partners, chatter messages, products, quote templates, and filestore directory into a JSON bundle and run:

```bash
statera --db ./statera.db migrate odoo \
  --scope core-books \
  --bundle ./odoo-core-books.json \
  --filestore ./odoo-filestore/
```

- Every imported record carries a deterministic `(source_model, source_id)` external key (`0` duplicates on repeated runs).
- Every attachment is SHA-256 verified against the Odoo filestore and re-indexed in the GoBD vault.
- Emits an **O9 Migration Hazard Report** flagging `ir.rule` → Cedar policies, `x_studio_*` → `statera.extension/1`, QWeb mail templates, and non-portable PSP tokens.

### Step 2: Inventory Valuation Dry-Run (`statera migrate odoo --scope valuation`)
```bash
statera --db ./statera.db migrate odoo \
  --scope valuation \
  --bundle ./odoo-valuation-layers.json
```
Asserts `€0.00` variance between `SUM(valuation_layers)` (AVCO & FIFO) and GL Stock (`3980`).

### Step 3: Parallel Shadow Verification (`statera diff-odoo --all-entities`)
Run Statera in parallel beside Odoo and verify exact `€0.00` trial-balance, UStVA, and move-count parity across every legal entity:

```bash
statera --db ./statera.db diff-odoo \
  --all-entities \
  --expected ./odoo-parallel-snapshot.json
```

### Step 4: Ledger-Safe Cutover & Rollback Protocol
1. Never switch off legacy ERP until `statera diff-odoo --all-entities` exits `0` AND your **Steuerberater signs off in writing**.
2. If rollback is ever needed after ledger cutover: freeze Statera writes, export the post-cutover delta via **DATEV EXTF v700 + GoBD Z3 IDEA ZIP**, replay onto the last signed pre-cutover Odoo snapshot, and verify `€0.00` trial-balance parity before resuming Odoo.

---

## 2. Migrating from GoHighLevel (`#1–#36`)

1. Export contacts, pipelines, opportunities, tags, DND settings, and workflows from GoHighLevel (`v2`/`v3` JSON or CSV).
2. Import via `POST /api/v3/ghl/import-adversarial` or `statera import ghl`:
   - Local phone numbers (e.g. `0151 2345-6789`) normalize automatically to strict `E.164` (`+4915123456789`).
   - Currency-less floating-point values (`10.5`) convert deterministically into exact integer minor units (`1050 EUR`, zero float GL drift).
   - Mixed-case `Email` / `whatsApp` DND keys merge monotonically without wiping existing GDPR consents.
   - Misspelled `msclikid` click IDs are preserved losslessly; repeated un-keyed contact POSTs deduplicate to 1 row.
3. Verify `ML-DSA-65`-signed starter cartridges (`hospitality-de`, `agency-crm`, `retail-pos`, `services-trades`, `manufacturing-mrp`, `property-estate`):
   ```bash
   statera cartridges verify --dir ./cartridges
   ```

---

## 3. Multi-Rail Banking & Per-Register TSE Configuration

All rails ship together in Ring 1 Core and are selected at runtime per bank account or physical `Kasse`:
- **Banking:** `FinTS 3.0 / HBCI`, `EBICS 3.0`, `PSD2 Open Banking`, `ISO 20022 CAMT.053/054`, `SWIFT MT940`, `CSV`.
- **TSE / POS:** `Fiskaly Cloud TSE v2`, `Swissbit USB Local TSE` (one `client_id` per physical register), `NonFiscal`, `DevSandbox`.
- **Charts & VAT:** `SKR03`, `SKR04`, `IFRS`, `Soll` (accrual) & `Ist` (§ 20 UStG cash-basis), standalone & `Organschaft` UStVA.

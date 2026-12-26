# 10-Minute Migration Guide: From Legacy Python ERPs to Statera

Move companies, partners, products, open deals, posted accounting moves, bank lines, and SHA-256-verified filestore attachments out of a legacy Python ERP into a single Statera database — idempotently, with trial-balance reconciliation.

---

## 10-Minute Timeline

| Window | Step | Goal |
|---|---|---|
| **Min 0–2** | Initialize a clean staging DB & run `statera pons inspect` on custom addons | Identify custom fields, access rules, templates, and non-portable payment tokens before touching accounting data. |
| **Min 2–5** | Export your legacy JSON bundle (`core-books`) & filestore snapshot | Produce a structured `ErpCoreBooksBundle` JSON file + read-only copy of attachment binaries. |
| **Min 5–8** | Run `statera migrate erp-bundle` on a staging copy first | Import all entities idempotently (`(source_model, source_id)` external keys = zero duplicates on re-run) and verify every attachment SHA-256. |
| **Min 8–10** | Run `statera diff-ledger` + `statera verify --json` | Prove cent-exact trial-balance equality (`trial_balance_diff_minor == 0`) and signed audit-chain integrity before cutover. |

---

## Field Mapping Table

| Legacy ERP Model / Field | Statera Target (`statera-store`) | Notes |
|---|---|---|
| `res.company` (`id`, `name`, `vat`, `iban`, `country`) | `companies` (`source_model = 'res.company'`, `source_id`) | Preserves multi-entity legal structures for HGB § 290/§ 311 consolidation. |
| `res.partner` (`id`, `name`, `email`, `phone`, `vat`) | `crm_contacts` (`source_model = 'res.partner'`, `source_id`) | Stored with `vat_id`; cold imports never fabricate promotional consent. |
| `product.product` (`default_code`, `name`, `list_price`, `vat_rate`) | `products` (`sku`, `name`, `unit_price_minor`, `vat_rate_bps`) | Prices stored strictly in integer minor units (Euro cents), never floats. |
| `account.move` + `account.move.line` | `journal_moves` + `journal_lines` | Idempotency key `erp:account.move:<company_id>:<source_id>`; enforces exact `SUM(debit) == SUM(credit)`. |
| `account.bank.statement.line` | `bank_entries` (`erp-bank-<source_id>`) | Deduplicated on re-run for clean reconciliation. |
| `crm.lead` / `sale.order.template` / `mail.message` | `crm_opportunities`, `quote_templates`, `record_chatter` | Retains deal stage, monetary cents, and historical chatter notes. |
| `ir.attachment` + filestore binary | `doc_vault` (`source_model = 'ir.attachment'`) | Verifies SHA-256 of every file on disk before ingesting into the GoBD Document Vault. |
| Custom `x_studio_*` / `ir.rule` / `QWeb` | Hazard Report (`ErpMigrationReport`) | Surfaced explicitly for clean translation into `x_*` extension packs and Statera role policies. |

---

## Staging Dry-Run & Production Import Commands

Always test against a throwaway staging database first (`./staging-migration.db`), never directly against live books:

```bash
# 1. Inspect any legacy custom addon directory for compatibility hazards
statera pons inspect ./legacy-addons/my_custom_addon --format json --strict

# 2. Initialize a clean staging database matching your chart of accounts (de_skr03 | de_skr04 | de_skr42)
statera --db ./staging-migration.db init \
  --name "Muster GmbH" \
  --country DE \
  --preset de_skr03

# 3. Run the idempotent core-books importer (safe to re-run; skips already-imported IDs)
statera --db ./staging-migration.db migrate erp-bundle \
  --scope core-books \
  --bundle ./export-core-books.json \
  --filestore ./legacy-filestore-readonly

# 4. Verify cent-exact trial-balance parity across every entity
statera --db ./staging-migration.db diff-ledger \
  --all-entities \
  --expected ./legacy-trial-balance.json

# 5. Verify cryptographic audit chain and trial balance
statera --db ./staging-migration.db verify --json
```

### Minimal `export-core-books.json` Shape
```json
{
  "companies": [
    { "source_id": "1", "name": "Muster GmbH", "country": "DE", "vat_id": "DE123456789", "iban": "DE89370400440532013000", "city": "Berlin" }
  ],
  "partners": [
    { "source_id": "42", "company_source_id": "1", "name": "Lieferant Nord GmbH", "email": "buchhaltung@nord.example", "phone": "+4930123456", "vat_id": "DE987654321" }
  ],
  "products": [
    { "source_id": "10", "company_source_id": "1", "sku": "SRV-001", "name": "Beratungsstunde", "price_minor": 12000, "vat_rate_bps": 1900 }
  ],
  "journal_moves": [
    {
      "source_id": "2026-0001",
      "company_source_id": "1",
      "period_id": 202601,
      "reference": "RE-2026-0001",
      "lines": [
        { "account_code": 1400, "debit_minor": 11900, "credit_minor": 0, "label": "Forderung RE-2026-0001" },
        { "account_code": 8400, "debit_minor": 0, "credit_minor": 10000, "label": "Erlöse 19%" },
        { "account_code": 1776, "debit_minor": 0, "credit_minor": 1900, "label": "USt 19%" }
      ]
    }
  ],
  "attachments": [],
  "hazards": { "ir_rules": [], "studio_fields": [], "qweb_mail_templates": [], "psp_payment_tokens": [] }
}
```

---

## Top 3 Migration Traps (and How to Avoid Them)

1. **Floating-Point Rounding Drift in Export Scripts:** Legacy Python exports often emit decimal Euros (`19.99`). Convert amounts to integer cents (`1999` `minor`) using exact decimal arithmetic (`Decimal("19.99") * 100`) before generating JSON — Statera rejects any journal move where `SUM(debit_minor) != SUM(credit_minor)`.
2. **Orphaned Filestore Attachments & Missing Hashes:** Legacy ERPs frequently have database attachment rows whose underlying filestore blobs were lost during old server moves. Check `filestore_sha256_mismatches` in the migration JSON report before shutting down the old server so missing GoBD invoices are recovered first.
3. **Non-Portable Payment Service Provider (PSP) Tokens:** Saved card/SEPA mandate tokens stored inside a legacy ERP are bound to vendor-specific vault keys. Inspect `hazard_non_portable_psp_tokens` and re-collect customer mandates cleanly through your payment provider rather than copying dead token strings.

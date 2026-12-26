# 10-Minute Migration Guide: From SaaS Marketing CRMs to Statera

Migrate contacts, tags, per-channel Do-Not-Disturb (`DND`) opt-outs, deal pipelines, and automation workflow stubs out of per-seat SaaS marketing CRMs into Statera's self-hosted `inbox-crm` and `growth-automation` modules — idempotently, with EU DSGVO opt-out preservation.

---

## 10-Minute Timeline

| Window | Step | Goal |
|---|---|---|
| **Min 0–2** | Enable the `agency-crm` profile (or `inbox-crm` + `growth-automation`) | Activate Omnichannel Inbox, Deal Pipelines, E-Sign, Calm Mail, and DSGVO Consent/DND tracking without POS clutter. |
| **Min 2–5** | Export your CRM contacts, DND flags, pipelines, deals & workflows as JSON (or Excel/CSV) | Map fields into Statera's vendor-neutral `CrmExportBundle` JSON schema (keeps `dnd_settings` per channel intact!). |
| **Min 5–8** | Run `statera import bundle --format crm` on a staging DB (or `POST /api/v2/contacts/import-crm`) | Idempotent import deduplicates by external `vendor_id` and merges permanent DND flags monotonically (an opt-out can never be accidentally overwritten!). |
| **Min 8–10** | Review imported workflow stubs, connect Gmail/M365 OAuth2 & verify Safe Draft Mode | Confirm every outbound automation respects quiet hours, visit caps, and Double-Opt-In before turning live sends on. |

---

## Field Mapping Table

| SaaS Marketing CRM Export Field | Statera Target (`statera-store`) | Notes |
|---|---|---|
| `contacts[].id` | `crm_contacts.vendor_id` | Enables lossless idempotent re-imports with zero duplicates. |
| `contacts[].name` / `email` / `phone` / `source` | `crm_contacts` (`name`, `email_lower`, `phone_e164`, `source_utm`) | Deduplicated cleanly per company. |
| `contacts[].dnd` & `dnd_settings.{email,sms,whatsapp}.status` | `global_dnd`, `email_dnd`, `sms_dnd`, `whatsapp_dnd` | Merged strictly monotonically (`Permanent` DND always wins over `Active` or `Inactive`). |
| `contacts[].tags[]` | `crm_contacts.tags_json` | Set-unioned on re-import so existing tags are never lost. |
| `pipelines[].{id, name, stages[]}` | Stage/pipeline name resolution table | Maps opaque external pipeline/stage IDs into readable Kanban names. |
| `opportunities[].{id, contact_vendor_id, pipeline, stage, title, monetary_value_minor}` | `crm_opportunities` | Supports integer cents (`monetary_value_minor`) or decimal `monetary_value`; 1-click converts won deals into verified sales orders/invoices. |
| `workflows[].{id, name, status}` | `workflow_rules` (imported as safe, bounded rules: `max_visits = 5`, `allow_reentry = false`) | Prevents runaway automation loops immediately on import. |

---

## Staging Dry-Run & Import Commands

### Option A: CLI Idempotent Bundle Import (Recommended for Full CRM + DND + Deals)
```bash
# 1. Initialize staging DB & apply the Agency/CRM profile
statera --db ./crm-staging.db init --name "Muster Agentur GmbH" --country DE --preset de_skr03
statera --db ./crm-staging.db module profile agency-crm

# 2. Run dry-run import against staging DB
statera --db ./crm-staging.db import bundle --format crm --file ./crm-export.json

# 3. Re-run the exact same file to verify idempotency (duplicates_skipped increments, zero duplicate deals)
statera --db ./crm-staging.db import bundle --format crm --file ./crm-export.json

# 4. Verify database integrity
statera --db ./crm-staging.db verify --json
```

### Option B: Live API Import (`POST /api/v2/contacts/import-crm`)
```bash
curl -fsS -X POST "https://ops.example.de/api/v2/contacts/import-crm" \
  -H "Authorization: Bearer ${STATERA_API_TOKEN}" \
  -H "Content-Type: application/json" \
  --data-binary "@./crm-export.json"
```

### Minimal `crm-export.json` Shape
```json
{
  "pipelines": [
    {
      "id": "pipe_1",
      "name": "Client Retainers",
      "stages": [
        { "id": "st_1", "name": "Qualified" },
        { "id": "st_2", "name": "Proposal Sent" }
      ]
    }
  ],
  "workflows": [
    { "id": "wf_1", "name": "Inbound Inquiry Follow-Up", "status": "published" }
  ],
  "contacts": [
    {
      "id": "ext_c_101",
      "name": "Anna Beispiel",
      "email": "anna@beispiel.de",
      "phone": "+4915100000101",
      "dnd": false,
      "dnd_settings": {
        "email": { "status": "inactive", "code": "" },
        "sms": { "status": "permanent", "code": "STOP" }
      },
      "tags": ["retainer", "berlin"],
      "source": "website-form"
    }
  ],
  "opportunities": [
    {
      "id": "ext_o_201",
      "contact_vendor_id": "ext_c_101",
      "pipeline": "pipe_1",
      "stage": "st_2",
      "title": "Q1 Brand Retainer",
      "monetary_value_minor": 450000
    }
  ]
}
```

*(If you only need contacts without deals or per-channel DND, you can also upload an `.xlsx` sheet directly to `POST /api/v3/import/contacts.xlsx`.)*

---

## Top 3 Migration Traps (and How to Avoid Them)

1. **Losing Opt-Out / Blacklist Flags During CSV Round-Trips:** Flat CSV exports from SaaS CRMs often drop per-channel unsubscribes (`Email` vs `WhatsApp` vs `SMS`), exposing you to immediate `§ 7 UWG` and `DSGVO` fines if a campaign re-emails an unsubscribed lead. Always migrate opt-outs via `CrmExportBundle`'s `dnd_settings` map (where `permanent` DND is locked monotonically) rather than a stripped-down CSV.
2. **Re-Triggering Historical Automations on Imported Contacts:** Importing 5,000 contacts into an active "New Contact Created" workflow can flood old leads with welcome messages. Statera imports workflow stubs with safe visit bounds and does **not** fire outbound promos during bulk import — keep new mailboxes in **Safe Draft Mode** until you have verified triggers on one internal test contact.
3. **Hard-Coded Sub-Account Tracking Links & Webhooks:** Old landing pages and Meta/Google lead forms still post webhooks to your legacy SaaS CRM URL. Inventory every live form and webhook endpoint, point them to Statera's signed webhook listener (`STATERA_WEBHOOK_SECRET`), and retire the old SaaS CRM only after 14 days of zero traffic on the old endpoints.

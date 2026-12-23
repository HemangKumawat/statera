//! JSON schemas for the 15 zero-touch LLM onboarding MCP tools (`Phase 29`).

#![forbid(unsafe_code)]

use serde_json::{Value, json};

fn tool_def(name: &str, description: &str, required: &[&str], properties: Value) -> Value {
    let mut schema = serde_json::Map::new();
    schema.insert("type".to_owned(), json!("object"));
    schema.insert("required".to_owned(), json!(required));
    schema.insert("properties".to_owned(), properties);
    json!({
        "name": name,
        "description": description,
        "inputSchema": Value::Object(schema),
    })
}

pub(crate) fn onboarding_tool_definitions() -> Vec<Value> {
    vec![
        tool_def(
            "statera_email_setup",
            "Configure company IMAP/SMTP mailbox (presets: ionos, gmail, gmail_xoauth2, m365, strato, all-inkl, custom), sealing password into the encrypted 0600 vault. Defaults to Safe Draft mode.",
            &["email_address"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "provider_preset": { "type": "string", "default": "custom" },
                "email_address": { "type": "string" },
                "username": { "type": "string" },
                "password": { "type": "string" },
                "imap_host": { "type": "string" },
                "imap_port": { "type": "integer", "default": 993 },
                "smtp_host": { "type": "string" },
                "smtp_port": { "type": "integer", "default": 587 },
                "smtp_tls_mode": { "type": "string", "default": "starttls" },
                "live_send": { "type": "boolean", "default": false },
                "backfill_days": { "type": "integer", "default": 30 }
            }),
        ),
        tool_def(
            "statera_email_status",
            "Read configured mailbox status, sync cursors, send mode, and outbox metrics (zero secrets returned).",
            &[],
            json!({ "company_id": { "type": "integer", "default": 1 } }),
        ),
        tool_def(
            "statera_company_letterhead_update",
            "Update German § 35a GmbHG letterhead (street, postal_code, phone, email, hrb_ref, managing_director, registry_court).",
            &[],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "street": { "type": "string" },
                "postal_code": { "type": "string" },
                "phone": { "type": "string" },
                "email": { "type": "string" },
                "hrb_ref": { "type": "string" },
                "managing_director": { "type": "string" },
                "registry_court": { "type": "string" }
            }),
        ),
        tool_def(
            "statera_ai_provider_configure",
            "Install and activate a BYO-AI provider connector (ai-claude-cli, ai-gemini-cli, ai-ollama-local, ai-anthropic-api, ai-gemini-api, ai-openai-compat) as default.",
            &["slug"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "slug": { "type": "string" },
                "model": { "type": "string" },
                "endpoint_url": { "type": "string" },
                "api_key": { "type": "string" },
                "set_as_default": { "type": "boolean", "default": true }
            }),
        ),
        tool_def(
            "statera_reservations_sync",
            "Idempotently sync an external table reservation (google_reserve, dish, quandoo, thefork, or custom provider) onto Statera's floor plan.",
            &["provider", "external_ref", "venue_name", "res_date", "start_time", "party_size", "guest_name"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "provider": { "type": "string" },
                "external_ref": { "type": "string" },
                "venue_name": { "type": "string" },
                "res_date": { "type": "string" },
                "start_time": { "type": "string" },
                "party_size": { "type": "integer" },
                "guest_name": { "type": "string" },
                "guest_email": { "type": "string" },
                "guest_phone": { "type": "string" },
                "notes": { "type": "string" },
                "status": { "type": "string", "default": "booked" }
            }),
        ),
        tool_def(
            "statera_project_task_create",
            "Create a project/operations task linked optionally to a location or project record.",
            &["project_name", "title"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "project_name": { "type": "string" },
                "venue_name": { "type": "string", "default": "" },
                "title": { "type": "string" },
                "description": { "type": "string", "default": "" },
                "assignee": { "type": "string", "default": "" },
                "priority": { "type": "string", "default": "normal" },
                "due_date": { "type": "string", "default": "" },
                "linked_booking_id": { "type": "integer" }
            }),
        ),
        tool_def(
            "statera_project_task_list",
            "List project/operations tasks for a company.",
            &[],
            json!({ "company_id": { "type": "integer", "default": 1 } }),
        ),
        tool_def(
            "statera_inbox_snippet_create",
            "Create or update a reusable canned reply snippet for the Unified Inbox.",
            &["title", "body"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "title": { "type": "string" },
                "channel": { "type": "string", "default": "All" },
                "body": { "type": "string" }
            }),
        ),
        tool_def(
            "statera_inbox_snippet_list",
            "List all reusable inbox reply snippets for a company.",
            &[],
            json!({ "company_id": { "type": "integer", "default": 1 } }),
        ),
        tool_def(
            "statera_vendor_bill_create",
            "Create a SKR03/SKR04 draft vendor bill (VAT 0/700/1900 bps) optionally linked to a GoBD doc_vault_id.",
            &["reference", "supplier_name", "bill_date", "net_minor"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "reference": { "type": "string" },
                "supplier_name": { "type": "string" },
                "venue_name": { "type": "string", "default": "" },
                "bill_date": { "type": "string" },
                "due_date": { "type": "string" },
                "net_minor": { "type": "integer" },
                "vat_rate_bps": { "type": "integer", "default": 1900 },
                "doc_vault_id": { "type": "integer" }
            }),
        ),
        tool_def(
            "statera_bank_rail_connect",
            "Connect a German bank account rail (auto-detects Commerzbank, Sparkasse, Deutsche Bank, Volksbank from IBAN or explicit driver_slug).",
            &["iban", "account_label"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "driver_slug": { "type": "string" },
                "account_label": { "type": "string" },
                "iban": { "type": "string" },
                "rail_override": { "type": "string" },
                "endpoint_override": { "type": "string" },
                "user_id": { "type": "string", "default": "" },
                "customer_id": { "type": "string", "default": "" }
            }),
        ),
        tool_def(
            "statera_openwa_connect",
            "Install and configure the first-class OpenWA WhatsApp gateway connector & transport (seals API key into 0600 encrypted vault).",
            &["endpoint_url"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "endpoint_url": { "type": "string" },
                "session_name": { "type": "string", "default": "business" },
                "api_key": { "type": "string" },
                "live_send": { "type": "boolean", "default": false }
            }),
        ),
        tool_def(
            "statera_openwa_ingest",
            "Idempotently ingest an inbound OpenWA WhatsApp message into CRM Contacts and the Unified Inbox.",
            &["sender_phone", "body"],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "sender_name": { "type": "string" },
                "sender_phone": { "type": "string" },
                "body": { "type": "string" },
                "external_ref": { "type": "string" }
            }),
        ),
        tool_def(
            "statera_calm_mail_retriage",
            "Bootstrap known senders from company history (colleagues, bookings, deals, outbound replies, booking portals) and re-triage Screener messages into Imbox or Probable Spam.",
            &[],
            json!({
                "company_id": { "type": "integer", "default": 1 },
                "extra_known_emails": { "type": "array", "items": { "type": "string" } }
            }),
        ),
        tool_def(
            "statera_docs_reclassify",
            "Re-run the upgraded German GoBD auto-classifier on existing 09_Sonstiges documents (metadata only, preserves immutable SHA3-256 originals).",
            &[],
            json!({ "company_id": { "type": "integer", "default": 1 } }),
        ),
    ]
}

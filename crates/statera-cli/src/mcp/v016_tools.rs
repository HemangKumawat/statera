//! v0.16.0 MCP Tools (Bank CSV/CAMT, Booking CSV, E-Rechnung, Mahnung, Global Search, `OpenUI` Save)
//! and Embedded Topic Skill Resource Helpers (`skills/statera/*.md`).

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::agent_manifest::EMBEDDED_RUNTIME_SKILLS;
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_core::docvault::{ClassifierHint, is_non_fiscal_restricted_doc_category};
use statera_store::db::StateraDb;
use statera_store::german::csv_importers::{parse_bank_csv_entries, parse_bookings_csv_rows};
use statera_store::german::einvoice_parse::parse_inbound_einvoice_bytes;
use statera_store::german::mahnung_einvoice::IssueMahnungSpec;
use statera_store::reservations_store::DiningBookRequest;
use statera_store::slice2::current_period_id;
use statera_store::slice8::DocIngestRequest;

use super::ops_tools::{check_company, err_text, ok_text};
use super::phase18_tools::resolve_http_mcp_role;

const TOPIC_SKILL_RESOURCES: &[(&str, &str, &str, &str)] = &[
    ("statera://skills/accounting-tax", "statera/accounting-tax.md", "German Accounting & Tax Guide", "SKR03/04/42 ledger, E-Rechnung, Mahnung, UStVA, DATEV EXTF & GoBD operations."),
    ("statera://skills/hospitality-pos", "statera/hospitality-pos.md", "Hospitality POS, KDS & Reservations Guide", "Floor tables, KassenSichV TSE receipts, equal-split checkout, KDS & dining reservations."),
    ("statera://skills/modules-cartridges", "statera/modules-cartridges.md", "Modules & Extension Packs Guide", "Vertical profiles, module toggling, plugin store registry & declarative x_* extension packs."),
    ("statera://skills/workflows-automation", "statera/workflows-automation.md", "Declarative Workflows Automation Guide", "Authoring, dry-running, and installing bounded *.toml automation workflows."),
    ("statera://skills/troubleshoot-and-verify", "statera/troubleshoot-and-verify.md", "Troubleshooting & Verification Playbook", "Ground-truth doctor diagnostics, audit-chain verification, backups & recovery."),
];

pub(crate) fn extra_skill_resource_uris() -> &'static [&'static str] {
    &[
        "statera://skills/accounting-tax",
        "statera://skills/hospitality-pos",
        "statera://skills/modules-cartridges",
        "statera://skills/workflows-automation",
        "statera://skills/troubleshoot-and-verify",
    ]
}

pub(crate) fn extra_skill_resources_list() -> Vec<Value> {
    TOPIC_SKILL_RESOURCES
        .iter()
        .map(|(uri, _, name, desc)| json!({ "uri": uri, "name": name, "mimeType": "text/markdown", "description": desc }))
        .collect()
}

pub(crate) fn read_extra_skill_resource(uri: &str) -> Option<&'static str> {
    let (_, rel_path, _, _) = TOPIC_SKILL_RESOURCES.iter().find(|(u, _, _, _)| *u == uri)?;
    EMBEDDED_RUNTIME_SKILLS
        .iter()
        .find(|f| f.rel_path == *rel_path)
        .map(|f| f.content)
}

pub(crate) fn v016_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_bank_import_csv",
            "description": "Idempotently import a German bank statement CSV (Sparkasse, Volksbank/VR, N26, or generic) into bank_transactions and GL.",
            "inputSchema": {
                "type": "object",
                "required": ["csv_text"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "bank_account": { "type": "string" },
                    "csv_text": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_bank_import_camt",
            "description": "Idempotently import an ISO 20022 CAMT.053 XML bank statement into bank_transactions with automatic invoice matching.",
            "inputSchema": {
                "type": "object",
                "required": ["camt_xml"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "bank_account": { "type": "string" },
                    "camt_xml": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_reservations_import_csv",
            "description": "Bulk-import external dining booking portal CSV rows (guest name, date, time, party size, email/phone, notes) into table reservations.",
            "inputSchema": {
                "type": "object",
                "required": ["csv_text"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "csv_text": { "type": "string" },
                    "venue_name": { "type": "string" },
                    "source": { "type": "string", "default": "mcp_csv_import" }
                }
            }
        }),
        json!({
            "name": "statera_einvoice_import",
            "description": "Parse an inbound German E-Rechnung (XRechnung XML or base64 ZUGFeRD PDF), archive in GoBD Document Vault, and auto-draft a vendor bill.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "xml": { "type": "string" },
                    "base64_bytes": { "type": "string" },
                    "filename": { "type": "string" },
                    "venue_name": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_mahnung_issue",
            "description": "Issue a monotonic German DIN 5008 Mahnung (stage 1..=3) for an unpaid invoiced order, archive PDF, post stage>=2 fee/interest GL move, and stage safe outbox draft.",
            "inputSchema": {
                "type": "object",
                "required": ["order_id", "stage"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "order_id": { "type": "integer" },
                    "stage": { "type": "integer", "minimum": 1, "maximum": 3 },
                    "fee_minor": { "type": "integer" },
                    "overdue_days": { "type": "integer" },
                    "interest_bps": { "type": "integer" },
                    "is_b2b": { "type": "boolean" },
                    "buyer_email": { "type": "string" },
                    "note": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_search",
            "description": "Search workspace documents, sales orders, vendor bills, bank transactions, and (when role/module permits) contacts and bookings.",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 20 }
                }
            }
        }),
        json!({
            "name": "statera_openui_save",
            "description": "Save and optionally pin a custom OpenUI mini-app surface (root = Surface(...)) to the company workspace.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "openui_code"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "title": { "type": "string" },
                    "prompt": { "type": "string" },
                    "openui_code": { "type": "string" },
                    "pin_overview": { "type": "boolean", "default": false },
                    "pin_sidebar": { "type": "boolean", "default": true }
                }
            }
        }),
    ]
}

fn require_role_owner_mgr(db: &StateraDb, cap: &AgentCapability, cid: u64, label: &str) -> Result<(), Value> {
    match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if !matches!(r, Role::Owner | Role::Manager) => Err(err_text(format!("Forbidden: {label} requires Owner or Manager role"))),
        Err(e) => Err(err_text(e)),
        _ => Ok(()),
    }
}

pub(crate) fn handle_v016_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    let out = match name {
        "statera_bank_import_csv" => handle_bank_import_csv(db, cap, args),
        "statera_bank_import_camt" => handle_bank_import_camt(db, cap, args),
        "statera_reservations_import_csv" => handle_reservations_import_csv(db, cap, args),
        "statera_einvoice_import" => handle_einvoice_import(db, cap, args),
        "statera_mahnung_issue" => handle_mahnung_issue(db, cap, args),
        "statera_search" => handle_search(db, cap, args),
        "statera_openui_save" => handle_openui_save(db, cap, args),
        _ => return None,
    };
    Some(out)
}

fn resolve_bank_acct(db: &StateraDb, cid: u64, raw: &str, fallback: &str) -> String {
    if !raw.trim().is_empty() {
        return raw.trim().to_owned();
    }
    db.get_company(cid)
        .ok()
        .map(|c| c.iban.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

fn handle_bank_import_csv(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
    if let Err(e) = require_role_owner_mgr(db, cap, cid, "statera_bank_import_csv") { return e; }
    let csv = args.get("csv_text").and_then(Value::as_str).unwrap_or("");
    let entries = match parse_bank_csv_entries(csv) { Ok(e) => e, Err(m) => return err_text(m) };
    let acct = resolve_bank_acct(db, cid, args.get("bank_account").and_then(Value::as_str).unwrap_or(""), "DE-CSV-BANK");
    db.import_bank_entries(cid, current_period_id(), &acct, entries)
        .map_or_else(|e| err_text(e.to_string()), |rep| ok_text(&json!({ "ok": true, "report": rep })))
}

fn handle_bank_import_camt(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
    if let Err(e) = require_role_owner_mgr(db, cap, cid, "statera_bank_import_camt") { return e; }
    let xml = args.get("camt_xml").and_then(Value::as_str).unwrap_or("");
    let acct = resolve_bank_acct(db, cid, args.get("bank_account").and_then(Value::as_str).unwrap_or(""), "DE-CAMT-BANK");
    db.import_camt053_bank_statement(cid, current_period_id(), &acct, xml)
        .map_or_else(|e| err_text(e.to_string()), |rep| ok_text(&json!({ "ok": true, "report": rep })))
}

fn handle_reservations_import_csv(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
    match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if r == Role::AiAgent || eval_role_policy(r, Action::BookTable, false) != PolicyDecision::Allow => {
            return err_text("Forbidden: statera_reservations_import_csv requires BookTable permission");
        }
        Err(e) => return err_text(e),
        _ => {}
    }
    let csv = args.get("csv_text").and_then(Value::as_str).unwrap_or("");
    let default_venue = args.get("venue_name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map_or_else(
        || db.list_pos_tables(cid).ok().and_then(|t| t.first().map(|x| x.venue_name.clone())).unwrap_or_else(|| "Main Venue".to_owned()),
        ToOwned::to_owned,
    );
    let rows = match parse_bookings_csv_rows(csv, &default_venue) { Ok(r) => r, Err(m) => return err_text(m) };
    let src = args.get("source").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("mcp_csv_import");
    let (mut imported, mut skipped, mut errors) = (0_u64, 0_u64, Vec::new());
    for row in rows {
        let existing = db.list_dining_reservations(cid, Some(&row.res_date), Some(&row.venue_name)).unwrap_or_default();
        if existing.iter().any(|e| e.guest_name.eq_ignore_ascii_case(&row.guest_name) && e.start_time == row.start_time && e.status != "cancelled") {
            skipped += 1;
            continue;
        }
        match db.book_dining_reservation(cid, &DiningBookRequest {
            venue_name: row.venue_name, res_date: row.res_date, start_time: row.start_time, party_size: row.party_size,
            guest_name: row.guest_name, guest_email: row.guest_email, guest_phone: row.guest_phone,
            dietary_tags: String::new(), notes: row.notes, source: src.to_owned(), preferred_table_id: None,
        }) {
            Ok(_) => imported += 1,
            Err(e) => errors.push(e.to_string()),
        }
    }
    ok_text(&json!({ "ok": true, "imported": imported, "skipped": skipped, "errors": errors }))
}

fn handle_einvoice_import(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
    if let Err(e) = require_role_owner_mgr(db, cap, cid, "statera_einvoice_import") { return e; }
    let raw_bytes: Vec<u8> = if let Some(b64) = args.get("base64_bytes").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        match base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64.trim()) {
            Ok(b) => b,
            Err(e) => return err_text(format!("invalid base64_bytes: {e}")),
        }
    } else if let Some(xml) = args.get("xml").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        xml.as_bytes().to_vec()
    } else {
        return err_text("either xml or base64_bytes is required");
    };
    let parsed = match parse_inbound_einvoice_bytes(&raw_bytes) { Ok(p) => p, Err(m) => return err_text(m) };
    let fname = args.get("filename").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        .map_or_else(|| format!("einvoice_{}.xml", parsed.invoice_number.replace('/', "-")), ToOwned::to_owned);
    let venue = args.get("venue_name").and_then(Value::as_str).unwrap_or("").trim();
    let vdir = db.default_vault_dir();
    let req = DocIngestRequest {
        original_filename: fname,
        raw_bytes,
        text_override: Some(format!("E-Rechnung {} {} {}", parsed.format, parsed.invoice_number, parsed.seller_name)),
        hint: Some(ClassifierHint {
            category: Some("incoming_invoice".to_owned()),
            venue: (!venue.is_empty()).then(|| venue.to_owned()),
            counterparty: (!parsed.seller_name.is_empty()).then(|| parsed.seller_name.clone()),
            doc_date: (!parsed.issue_date.is_empty()).then(|| parsed.issue_date.clone()),
            doc_ref: (!parsed.invoice_number.is_empty()).then(|| parsed.invoice_number.clone()),
            summary: Some(format!("{} ({})", parsed.seller_name, parsed.format)),
        }),
        classifier_source: format!("mcp_einvoice:{}", parsed.format),
    };
    let doc_res = match db.ingest_and_autosort_document(cid, vdir.as_deref(), &req) { Ok(r) => r, Err(e) => return err_text(e.to_string()) };
    match db.try_autocreate_einvoice_vendor_bill_parsed(cid, Some(doc_res.document.id), &parsed, venue) {
        Ok(auto) => ok_text(&json!({ "ok": true, "document": doc_res.document, "parsed": parsed, "auto_draft": auto })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_mahnung_issue(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
    if let Err(e) = require_role_owner_mgr(db, cap, cid, "statera_mahnung_issue") { return e; }
    let order_id = args.get("order_id").and_then(Value::as_u64).unwrap_or(0);
    let stage = u8::try_from(args.get("stage").and_then(Value::as_u64).unwrap_or(0)).unwrap_or(0);
    let spec = IssueMahnungSpec {
        stage,
        fee_minor: args.get("fee_minor").and_then(Value::as_u64),
        interest_bps: args.get("interest_bps").and_then(Value::as_u64),
        overdue_days: args.get("overdue_days").and_then(Value::as_u64),
        due_days: args.get("due_days").and_then(Value::as_u64),
        is_b2b: args.get("is_b2b").and_then(Value::as_bool),
        buyer_email: args.get("buyer_email").and_then(Value::as_str).unwrap_or("").to_owned(),
        note: args.get("note").and_then(Value::as_str).unwrap_or("").to_owned(),
    };
    let vdir = db.default_vault_dir();
    db.issue_german_mahnung(cid, order_id, vdir.as_deref(), &spec, &cap.agent_id)
        .map_or_else(|e| err_text(e.to_string()), |out| ok_text(&json!({ "ok": true, "result": out })))
}

fn handle_search(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    let q = args.get("query").and_then(Value::as_str).unwrap_or("").trim().to_lowercase();
    if q.is_empty() { return err_text("query is required"); }
    let limit = usize::try_from(args.get("limit").and_then(Value::as_u64).unwrap_or(20)).unwrap_or(20).clamp(1, 50);
    let role = match resolve_http_mcp_role(db, cap, cid) { Ok(r) => r, Err(e) => return err_text(e) };
    let can_pii = role.is_none_or(|r| eval_role_policy(r, Action::ExportPii, false) == PolicyDecision::Allow);
    let enabled = db.list_company_modules(cid).map(|m| m.enabled_ids).unwrap_or_default();
    let has_mod = |m: &str| enabled.iter().any(|e| e == m);
    let mut hits: Vec<Value> = Vec::new();
    for d in db.list_doc_vault(cid).unwrap_or_default() {
        if !can_pii && is_non_fiscal_restricted_doc_category(d.category.as_str()) { continue; }
        if d.canonical_filename.to_lowercase().contains(&q) || d.original_name.to_lowercase().contains(&q) || d.counterparty.to_lowercase().contains(&q) {
            hits.push(json!({ "domain": "document", "id": d.id, "title": d.canonical_filename, "subtitle": d.folder }));
        }
    }
    for o in db.list_sales_orders(cid).unwrap_or_default() {
        if o.reference.to_lowercase().contains(&q) || o.buyer_name.to_lowercase().contains(&q) {
            hits.push(json!({ "domain": "order", "id": o.id, "title": o.reference, "subtitle": o.buyer_name }));
        }
    }
    for b in db.list_vendor_bills(cid).unwrap_or_default() {
        if b.reference.to_lowercase().contains(&q) || b.supplier_name.to_lowercase().contains(&q) {
            hits.push(json!({ "domain": "vendor_bill", "id": b.id, "title": b.reference, "subtitle": b.supplier_name }));
        }
    }
    if can_pii && has_mod("inbox-crm") {
        for c in db.list_crm_contacts(cid).unwrap_or_default() {
            if c.name.to_lowercase().contains(&q) || c.email_lower.to_lowercase().contains(&q) {
                hits.push(json!({ "domain": "contact", "id": c.id, "title": c.name, "subtitle": c.email_lower }));
            }
        }
    }
    if can_pii && has_mod("banquet-events") && role.is_none_or(|r| matches!(r, Role::Owner | Role::Manager | Role::HostDesk | Role::KitchenKds)) {
        for bk in db.list_banquet_bookings(cid).unwrap_or_default() {
            if bk.title.to_lowercase().contains(&q) || bk.contact_name.to_lowercase().contains(&q) {
                hits.push(json!({ "domain": "banquet", "id": bk.id, "title": bk.title, "subtitle": bk.venue_name }));
            }
        }
    }
    hits.truncate(limit);
    ok_text(&json!({ "ok": true, "query": q, "count": hits.len(), "results": hits }))
}

fn handle_openui_save(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
    if let Err(e) = require_role_owner_mgr(db, cap, cid, "statera_openui_save") { return e; }
    let title = args.get("title").and_then(Value::as_str).unwrap_or("").trim();
    let code = args.get("openui_code").and_then(Value::as_str).unwrap_or("").trim();
    if title.is_empty() || title.len() > 120 || code.is_empty() || code.len() > 24_000 || !code.contains("Surface(") {
        return err_text("valid title (1..120) and OpenUI Surface(...) code are required");
    }
    let Ok(id) = statera_pqc::random_token_hex(8) else { return err_text("CSPRNG unavailable"); };
    let entry = crate::v3_api::generative_ui_api::SavedOpenUiSurface {
        id: id.clone(),
        title: title.to_owned(),
        prompt: args.get("prompt").and_then(Value::as_str).unwrap_or("").trim().chars().take(400).collect(),
        openui_code: code.to_owned(),
        pin_overview: args.get("pin_overview").and_then(Value::as_bool).unwrap_or(false),
        pin_sidebar: args.get("pin_sidebar").and_then(Value::as_bool).unwrap_or(true),
        created_by: cap.agent_id.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    if let Some(vdir) = db.default_vault_dir()
        && let Err(e) = crate::v3_api::generative_ui_api::upsert_saved_surface_atomic(&vdir, cid, entry.clone())
    {
        return err_text(format!("failed persisting OpenUI surface: {e}"));
    }
    let _ = db.upsert_adaptive_surface(cid, "", &format!("openui:{id}"), &json!(entry), &cap.agent_id);
    ok_text(&json!({ "ok": true, "surface": entry }))
}

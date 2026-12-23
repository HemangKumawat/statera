//! MCP Write/Intake Tools for LLM Raw-Data Sorting & Onboarding (`Phase 21`):
//! - `statera_doc_ingest` — file a PDF/image/text document with optional LLM classification hints
//! - `statera_intake` — stage, inspect, commit, reject, or reassign raw-data batches
//! - `statera_email_ingest_batch` — idempotent bulk email + attachment import

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::Action as PolicyAction;
use statera_core::docvault::ClassifierHint;
use statera_store::db::StateraDb;
use statera_store::intake_store::StageIntakeInput;
use statera_store::slice8::DocIngestRequest;

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;
use crate::transports::mail_mime::{
    InboundImapMessage, InboundMailAttachment, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS_PER_EMAIL,
    MAX_BATCH_ATTACHMENT_BYTES, is_archivable_attachment, parse_raw_rfc5322,
    sanitize_attachment_filename,
};
use crate::transports::mail_sync_svc::ingest_parsed_emails_tx;

pub(crate) fn intake_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_doc_ingest",
            "description": "Auto-sort and file a document (PDF/image/CSV/text) into the GoBD Document Vault for a specific company_id with optional LLM classification hints (category, venue, counterparty, doc_date, doc_ref, amount_minor).",
            "inputSchema": {
                "type": "object",
                "required": ["original_filename"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "original_filename": { "type": "string" },
                    "content_text": { "type": "string" },
                    "content_base64": { "type": "string" },
                    "hint": { "type": "object" }
                }
            }
        }),
        json!({
            "name": "statera_intake",
            "description": "Universal LLM raw-data sorting queue. Actions: summary, list, stage_batch, commit, reject, reassign. Stage raw files/invoices/emails/menus/leases/contracts/bookings with confidence_bps (0..10000) so owners review uncertain items before filing.",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["summary", "list", "stage_batch", "commit", "reject", "reassign"] },
                    "status": { "type": "string", "default": "staged" },
                    "items": { "type": "array" },
                    "auto_commit_min_bps": { "type": "integer" },
                    "item_id": { "type": "integer" },
                    "target_company_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "statera_email_ingest_batch",
            "description": "Idempotently ingest historical or exported emails (raw RFC 5322 .eml or structured messages with base64 attachments) into Omnichannel Inbox and auto-file PDF/image attachments into the GoBD Vault.",
            "inputSchema": {
                "type": "object",
                "required": ["messages"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "source_tag": { "type": "string", "default": "mcp_email_import" },
                    "messages": { "type": "array" }
                }
            }
        }),
    ]
}

fn require_read_pii_gate(db: &StateraDb, cap: &AgentCapability, cid: u64) -> Result<(), Value> {
    match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(role)) => {
            let dec = statera_core::banking::eval_role_policy(role, PolicyAction::ExportPii, false);
            if dec != statera_core::banking::PolicyDecision::Allow {
                return Err(err_text("Forbidden: caller role cannot read raw-data intake PII"));
            }
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(e) => Err(err_text(e)),
    }
}

fn require_write_gate(db: &StateraDb, cap: &AgentCapability, cid: u64, act: PolicyAction) -> Result<(), Value> {
    if !cap.allow_live_commit {
        return Err(err_text("Authorization guard: read-only session cannot mutate intake or documents"));
    }
    match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(role)) => {
            let dec = statera_core::banking::eval_role_policy(role, act, false);
            if dec != statera_core::banking::PolicyDecision::Allow {
                return Err(err_text("Forbidden: caller role lacks permission for this intake action"));
            }
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(e) => Err(err_text(e)),
    }
}

pub(crate) fn handle_intake_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    match name {
        "statera_doc_ingest" => Some(handle_doc_ingest(db, cap, args)),
        "statera_intake" => Some(handle_intake_action(db, cap, args)),
        "statera_email_ingest_batch" => Some(handle_email_batch(db, cap, args)),
        _ => None,
    }
}

fn handle_doc_ingest(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if let Err(e) = require_write_gate(db, cap, cid, PolicyAction::MutateLedger) {
        return e;
    }
    let filename = args
        .get("original_filename")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if filename.is_empty() {
        return err_text("original_filename is required");
    }
    let content_text = args
        .get("content_text")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let raw_bytes = if let Some(b64) = args.get("content_base64").and_then(Value::as_str) {
        match B64.decode(b64.trim()) {
            Ok(b) if b.len() <= 10 * 1024 * 1024 => b,
            Ok(_) => return err_text("content_base64 exceeds 10 MiB limit"),
            Err(e) => return err_text(format!("invalid content_base64: {e}")),
        }
    } else if let Some(txt) = content_text.as_deref() {
        txt.as_bytes().to_vec()
    } else {
        return err_text("either content_text or content_base64 is required");
    };
    let hint: Option<ClassifierHint> = args
        .get("hint")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let req = DocIngestRequest {
        original_filename: filename,
        raw_bytes,
        text_override: content_text,
        hint,
        classifier_source: format!("mcp:{}", cap.agent_id),
    };
    let vault_dir = db.default_vault_dir();
    match db.ingest_and_autosort_document(cid, vault_dir.as_deref(), &req) {
        Ok(res) => ok_text(&res),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_intake_action(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let action = args.get("action").and_then(Value::as_str).unwrap_or("summary");
    let vault_dir = db.default_vault_dir();
    match action {
        "summary" => {
            if let Err(e) = require_read_pii_gate(db, cap, cid) {
                return e;
            }
            match db.intake_summary(cid) {
                Ok(s) => ok_text(&s),
                Err(e) => err_text(e.to_string()),
            }
        }
        "list" => {
            if let Err(e) = require_read_pii_gate(db, cap, cid) {
                return e;
            }
            let st = args.get("status").and_then(Value::as_str);
            match db.list_intake_items(cid, st, 100) {
                Ok(items) => ok_text(&json!({ "count": items.len(), "items": items })),
                Err(e) => err_text(e.to_string()),
            }
        }
        "stage_batch" => {
            if let Err(e) = require_write_gate(db, cap, cid, PolicyAction::MutateLedger) {
                return e;
            }
            let Some(arr) = args.get("items").and_then(Value::as_array) else {
                return err_text("items array is required for stage_batch");
            };
            if arr.len() > 200 {
                return err_text("maximum 200 items per stage_batch");
            }
            let auto_min = args
                .get("auto_commit_min_bps")
                .and_then(Value::as_u64)
                .map(|v| u32::try_from(v.clamp(9000, 10_000)).unwrap_or(9500));
            let mut parsed = Vec::with_capacity(arr.len());
            for raw in arr {
                match serde_json::from_value::<StageIntakeInput>(raw.clone()) {
                    Ok(v) => parsed.push(v),
                    Err(e) => return err_text(format!("invalid intake item: {e}")),
                }
            }
            match db.run_atomic_tx("sp_mcp_stage_batch", |tx| {
                let mut staged = 0_u64;
                let mut duplicates = 0_u64;
                let mut committed = 0_u64;
                let mut ids = Vec::with_capacity(parsed.len());
                for inp in &parsed {
                    let sr = tx.stage_intake_item(cid, inp, &cap.agent_id)?;
                    if sr.created { staged += 1; } else { duplicates += 1; }
                    ids.push(sr.item.id);
                    if let Some(min_bps) = auto_min
                        && sr.item.status == "staged"
                        && sr.item.confidence_bps >= min_bps
                    {
                        tx.commit_intake_item(cid, sr.item.id, vault_dir.as_deref(), &cap.agent_id)?;
                        committed += 1;
                    }
                }
                Ok((staged, duplicates, committed, ids))
            }) {
                Ok((staged, duplicates, committed, ids)) => ok_text(&json!({ "ok": true, "staged": staged, "duplicates_skipped": duplicates, "auto_committed": committed, "ids": ids })),
                Err(e) => err_text(e.to_string()),
            }
        }
        "commit" => {
            if let Err(e) = require_write_gate(db, cap, cid, PolicyAction::MutateLedger) {
                return e;
            }
            let Some(item_id) = args.get("item_id").and_then(Value::as_u64) else {
                return err_text("item_id is required");
            };
            match db.commit_intake_item(cid, item_id, vault_dir.as_deref(), &cap.agent_id) {
                Ok(out) => ok_text(&out),
                Err(e) => err_text(e.to_string()),
            }
        }
        "reject" => {
            if let Err(e) = require_write_gate(db, cap, cid, PolicyAction::MutateLedger) {
                return e;
            }
            let Some(item_id) = args.get("item_id").and_then(Value::as_u64) else {
                return err_text("item_id is required");
            };
            match db.reject_intake_item(cid, item_id, &cap.agent_id) {
                Ok(item) => ok_text(&item),
                Err(e) => err_text(e.to_string()),
            }
        }
        "reassign" => {
            if let Err(e) = require_write_gate(db, cap, cid, PolicyAction::MutateLedger) {
                return e;
            }
            let Some(item_id) = args.get("item_id").and_then(Value::as_u64) else {
                return err_text("item_id is required");
            };
            let Some(target_cid) = args.get("target_company_id").and_then(Value::as_u64) else {
                return err_text("target_company_id is required");
            };
            if !cap.allowed_companies.contains(&target_cid) {
                return err_text("Authorization guard: target_company_id not in allowed_companies");
            }
            match db.reassign_intake_company(cid, item_id, target_cid, &cap.agent_id) {
                Ok(item) => ok_text(&item),
                Err(e) => err_text(e.to_string()),
            }
        }
        other => err_text(format!("unknown statera_intake action: {other}")),
    }
}

fn handle_email_batch(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if let Err(e) = require_write_gate(db, cap, cid, PolicyAction::EditCrm) {
        return e;
    }
    let Some(arr) = args.get("messages").and_then(Value::as_array) else {
        return err_text("messages array is required");
    };
    if arr.len() > 200 {
        return err_text("maximum 200 emails per batch");
    }
    let source = args
        .get("source_tag")
        .and_then(Value::as_str)
        .unwrap_or("mcp_email_import");
    let mut parsed = Vec::with_capacity(arr.len());
    let mut batch_att_bytes = 0_usize;
    let mut skipped_attachments: Vec<String> = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        if let Some(raw) = item.get("raw_rfc5322").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            let Some(mut m) = parse_raw_rfc5322(format!("mcp-{}", idx + 1), raw.as_bytes()) else {
                return err_text(format!("Email #{} contains unparseable raw_rfc5322", idx + 1));
            };
            for sk in &m.skipped_attachments {
                skipped_attachments.push(format!("email #{}: {sk}", idx + 1));
            }
            m.attachments.retain(|att| {
                if batch_att_bytes.saturating_add(att.bytes.len()) <= MAX_BATCH_ATTACHMENT_BYTES {
                    batch_att_bytes = batch_att_bytes.saturating_add(att.bytes.len());
                    true
                } else {
                    skipped_attachments.push(format!("email #{}: '{}' skipped (batch byte cap)", idx + 1, att.filename));
                    false
                }
            });
            parsed.push(m);
            continue;
        }
        let mut atts = Vec::new();
        if let Some(raw_atts) = item.get("attachments").and_then(Value::as_array) {
            for (aidx, a) in raw_atts.iter().enumerate() {
                let fname = a.get("filename").and_then(Value::as_str).unwrap_or("");
                if aidx >= MAX_ATTACHMENTS_PER_EMAIL {
                    skipped_attachments.push(format!("email #{}: '{fname}' skipped (max {MAX_ATTACHMENTS_PER_EMAIL} attachments)", idx + 1));
                    continue;
                }
                let Some(b64) = a.get("content_base64").and_then(Value::as_str) else {
                    skipped_attachments.push(format!("email #{}: '{fname}' skipped (missing content_base64)", idx + 1));
                    continue;
                };
                let Ok(bytes) = B64.decode(b64.trim()) else {
                    skipped_attachments.push(format!("email #{}: '{fname}' skipped (invalid base64)", idx + 1));
                    continue;
                };
                let ct = a.get("content_type").and_then(Value::as_str).unwrap_or("application/octet-stream");
                let clean = sanitize_attachment_filename(fname, aidx + 1, ct);
                if bytes.len() > MAX_ATTACHMENT_BYTES || batch_att_bytes.saturating_add(bytes.len()) > MAX_BATCH_ATTACHMENT_BYTES {
                    skipped_attachments.push(format!("email #{}: '{clean}' skipped (size cap exceeded)", idx + 1));
                    continue;
                }
                if is_archivable_attachment(&clean, ct, bytes.len()) {
                    batch_att_bytes = batch_att_bytes.saturating_add(bytes.len());
                    atts.push(InboundMailAttachment { filename: clean, content_type: ct.to_owned(), bytes });
                } else {
                    skipped_attachments.push(format!("email #{}: '{clean}' skipped (unsupported type {ct})", idx + 1));
                }
            }
        }
        parsed.push(InboundImapMessage {
            uid: format!("mcp-{}", idx + 1),
            from_name: item.get("from_name").and_then(Value::as_str).unwrap_or("").to_owned(),
            from_email: item.get("from_email").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase(),
            subject: item.get("subject").and_then(Value::as_str).unwrap_or("").to_owned(),
            message_id: item.get("message_id").and_then(Value::as_str).unwrap_or("").to_owned(),
            body: item.get("body").and_then(Value::as_str).unwrap_or("").to_owned(),
            body_html: item.get("body_html").and_then(Value::as_str).unwrap_or("").to_owned(),
            cc_addresses: item.get("cc_addresses").and_then(Value::as_str).unwrap_or("").to_owned(),
            in_reply_to: item.get("in_reply_to").and_then(Value::as_str).unwrap_or("").to_owned(),
            imap_folder: item.get("imap_folder").and_then(Value::as_str).unwrap_or("INBOX").to_owned(),
            spam_headers_flagged: item.get("spam_headers_flagged").and_then(Value::as_bool).unwrap_or(false),
            inline_images: Vec::new(),
            attachments: atts,
            skipped_attachments: Vec::new(),
        });
    }
    let vault_dir = db.default_vault_dir();
    match ingest_parsed_emails_tx(db, cid, vault_dir.as_deref(), 0, &parsed, source) {
        Ok((imported, duplicates, attachments, retired)) => ok_text(&json!({
            "ok": true,
            "imported": imported,
            "duplicates_skipped": duplicates,
            "attachments_archived": attachments,
            "retired_followups": retired,
            "skipped_attachments": skipped_attachments,
        })),
        Err(e) => err_text(e.to_string()),
    }
}

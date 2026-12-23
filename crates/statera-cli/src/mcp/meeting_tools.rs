//! MCP Tools for the optional Ring-1 `meeting-crm` plugin (6 tools):
//! - `statera_meeting_overview` — Daily Brief + Weekly Digest
//! - `statera_meeting_ingest` — Idempotent Wispr Flow / VTT / SRT / transcript ingest
//! - `statera_meeting_list` — Search/list non-private meetings
//! - `statera_meeting_get` — Full non-private meeting detail (transcript capped at 60k chars)
//! - `statera_meeting_promises` — List / add / update two-way `i_owe` & `they_owe` promises
//! - `statera_meeting_ask` — Grounded FTS5 search strictly over non-private meetings
//!
//! Enforces `proof/MeetingCrmSafety.lean`: private meetings NEVER appear on any MCP tool.

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::{Action as PolicyAction, PolicyDecision, Role, eval_role_policy};
use statera_store::db::StateraDb;
use statera_store::meetings_store::{IngestMeetingInput, NewPromiseInput, UpdatePromisePatch};

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;

const MAX_MCP_TRANSCRIPT_CHARS: usize = 60_000;

pub(crate) fn meeting_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_meeting_overview",
            "description": "Return Meeting CRM Daily Brief (overdue i_owe, waiting they_owe, today's calls, open deals) and Weekly Digest. Excludes private meetings.",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        }),
        json!({
            "name": "statera_meeting_ingest",
            "description": "Idempotently ingest a call/meeting transcript (Wispr Flow, WebVTT, SRT, or Speaker: text notes) to extract participants, two-way promises, decisions, and 1-10 scorecard.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "transcript"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "title": { "type": "string" },
                    "occurred_at": { "type": "string" },
                    "duration_mins": { "type": "integer", "default": 30 },
                    "external_source": { "type": "string", "default": "wispr_flow" },
                    "external_id": { "type": "string" },
                    "self_name": { "type": "string" },
                    "transcript": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "is_private": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "statera_meeting_list",
            "description": "List or search non-private meetings with scorecard and open promise counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 25 }
                }
            }
        }),
        json!({
            "name": "statera_meeting_get",
            "description": "Read one non-private meeting's summary, participants, promises, scorecard, and transcript (capped at 60,000 chars). Private meetings are refused.",
            "inputSchema": {
                "type": "object",
                "required": ["meeting_id"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "meeting_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "statera_meeting_promises",
            "description": "Manage the two-way Promise Ledger (i_owe vs they_owe). Actions: list, add, update (done/open/snoozed/dropped).",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["list", "add", "update"] },
                    "direction": { "type": "string", "enum": ["i_owe", "they_owe"] },
                    "status": { "type": "string", "enum": ["open", "snoozed", "done", "dropped", "all"] },
                    "promise_id": { "type": "integer" },
                    "meeting_id": { "type": "integer" },
                    "contact_id": { "type": "integer" },
                    "owner_name": { "type": "string" },
                    "text": { "type": "string" },
                    "due_date": { "type": "string" },
                    "snooze_until": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_meeting_ask",
            "description": "Grounded full-text search strictly across non-private meeting transcripts and summaries, returning [Meeting #ID] citations.",
            "inputSchema": {
                "type": "object",
                "required": ["question"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "question": { "type": "string" },
                    "limit": { "type": "integer", "default": 8 }
                }
            }
        }),
    ]
}

fn require_meeting_mcp(
    db: &StateraDb,
    cap: &AgentCapability,
    cid: u64,
    write: bool,
) -> Result<(), Value> {
    if write && !cap.allow_live_commit {
        return Err(err_text("Authorization guard: read-only session cannot mutate Meeting CRM"));
    }
    match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(role)) => {
            if !matches!(role, Role::Owner | Role::Manager) {
                return Err(err_text("Forbidden: Meeting CRM MCP tools require Owner or Manager role"));
            }
            let act = if write { PolicyAction::EditCrm } else { PolicyAction::ExportPii };
            if eval_role_policy(role, act, false) != PolicyDecision::Allow {
                return Err(err_text("Forbidden: caller role lacks Meeting CRM permission"));
            }
        }
        Ok(None) => {}
        Err(e) => return Err(err_text(e)),
    }
    if !db.is_module_enabled(cid, "meeting-crm").unwrap_or(false) {
        return Err(err_text("Module 'meeting-crm' is not installed for this company"));
    }
    Ok(())
}

pub(crate) fn handle_meeting_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    match name {
        "statera_meeting_overview" => Some(handle_overview(db, cap, args)),
        "statera_meeting_ingest" => Some(handle_ingest(db, cap, args)),
        "statera_meeting_list" => Some(handle_list(db, cap, args)),
        "statera_meeting_get" => Some(handle_get(db, cap, args)),
        "statera_meeting_promises" => Some(handle_promises(db, cap, args)),
        "statera_meeting_ask" => Some(handle_ask(db, cap, args)),
        _ => None,
    }
}

fn handle_overview(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if let Err(e) = require_meeting_mcp(db, cap, cid, false) { return e; }
    match (db.build_daily_brief(cid), db.build_weekly_digest(cid)) {
        (Ok(mut brief), Ok(digest)) => {
            brief.private_excluded_count = 0;
            ok_text(&json!({ "daily_brief": brief, "weekly_digest": digest }))
        }
        (Err(e), _) | (_, Err(e)) => err_text(e.to_string()),
    }
}

fn handle_ingest(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if let Err(e) = require_meeting_mcp(db, cap, cid, true) { return e; }
    let input: IngestMeetingInput = match serde_json::from_value(args.clone()) {
        Ok(v) => v,
        Err(e) => return err_text(format!("invalid ingest arguments: {e}")),
    };
    if input.transcript.len() > 2_000_000 {
        return err_text("transcript exceeds 2 MB limit");
    }
    match db.ingest_meeting(cid, &input) {
        Ok(out) => ok_text(&json!({
            "ok": true,
            "created": out.created,
            "deduplicated": out.deduplicated,
            "meeting_id": out.detail.id,
            "is_private": out.detail.is_private,
            "summary": if out.detail.is_private { "[private meeting stored locally; excluded from agent surfaces]".to_owned() } else { out.detail.summary },
            "promises_extracted": if out.detail.is_private { 0 } else { out.detail.promises.len() },
            "participants_extracted": if out.detail.is_private { 0 } else { out.detail.participants.len() },
        })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_list(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if let Err(e) = require_meeting_mcp(db, cap, cid, false) { return e; }
    let q = args.get("query").and_then(Value::as_str);
    let lim = usize::try_from(args.get("limit").and_then(Value::as_u64).unwrap_or(25)).unwrap_or(25);
    match db.list_meetings(cid, q, false, false, lim) {
        Ok(meetings) => ok_text(&json!({ "count": meetings.len(), "meetings": meetings })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_get(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if let Err(e) = require_meeting_mcp(db, cap, cid, false) { return e; }
    let Some(mid) = args.get("meeting_id").and_then(Value::as_u64) else {
        return err_text("meeting_id is required");
    };
    // Lean 4 Invariant: `allow_private = false` unconditionally on MCP.
    match db.get_meeting_detail(cid, mid, false) {
        Ok(mut detail) => {
            if detail.transcript.chars().count() > MAX_MCP_TRANSCRIPT_CHARS {
                let mut cut: String = detail.transcript.chars().take(MAX_MCP_TRANSCRIPT_CHARS).collect();
                cut.push_str("\n...[truncated at 60,000 chars]");
                detail.transcript = cut;
            }
            ok_text(&detail)
        }
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_promises(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
    let write = action != "list";
    if let Err(e) = require_meeting_mcp(db, cap, cid, write) { return e; }
    match action {
        "list" => {
            let dir = args.get("direction").and_then(Value::as_str);
            let st = args.get("status").and_then(Value::as_str);
            let mid = args.get("meeting_id").and_then(Value::as_u64);
            match db.list_promises(cid, dir, st, mid, false) {
                Ok(rows) => ok_text(&json!({ "count": rows.len(), "promises": rows })),
                Err(e) => err_text(e.to_string()),
            }
        }
        "add" => {
            let dir = args.get("direction").and_then(Value::as_str).unwrap_or("i_owe");
            let owner = args.get("owner_name").and_then(Value::as_str).unwrap_or("");
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            let due = args.get("due_date").and_then(Value::as_str).unwrap_or("");
            let mid = args.get("meeting_id").and_then(Value::as_u64);
            let ct = args.get("contact_id").and_then(Value::as_u64);
            match db.add_promise(
                cid,
                &NewPromiseInput {
                    meeting_id: mid,
                    contact_id: ct,
                    direction: dir,
                    owner_name: owner,
                    text,
                    due_date: due,
                },
                false,
            ) {
                Ok(p) => ok_text(&p),
                Err(e) => err_text(e.to_string()),
            }
        }
        "update" => {
            let Some(pid) = args.get("promise_id").and_then(Value::as_u64) else {
                return err_text("promise_id is required");
            };
            match db.update_promise(
                cid,
                pid,
                &UpdatePromisePatch {
                    status: args.get("status").and_then(Value::as_str),
                    snooze_until: args.get("snooze_until").and_then(Value::as_str),
                    due_date: args.get("due_date").and_then(Value::as_str),
                    text: args.get("text").and_then(Value::as_str),
                },
                false,
            ) {
                Ok(p) => ok_text(&p),
                Err(e) => err_text(e.to_string()),
            }
        }
        other => err_text(format!("unknown statera_meeting_promises action: {other}")),
    }
}

fn handle_ask(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) { Ok(c) => c, Err(e) => return e };
    if let Err(e) = require_meeting_mcp(db, cap, cid, false) { return e; }
    let q = args.get("question").and_then(Value::as_str).unwrap_or("").trim();
    if q.is_empty() {
        return err_text("question is required");
    }
    let lim = usize::try_from(args.get("limit").and_then(Value::as_u64).unwrap_or(8)).unwrap_or(8);
    match db.ask_meetings_fts(cid, q, lim) {
        Ok(hits) => ok_text(&json!({ "question": q, "count": hits.len(), "citations": hits })),
        Err(e) => err_text(e.to_string()),
    }
}

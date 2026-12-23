//! MCP Tools for the Opt-In `voice-blackbox` Recorder & Closed-Catalog Adaptive UI Surfaces.
//!
//! Enables ANY LLM agent (Claude, Gemini, Grok, Cursor, Codex) to:
//! 1. Read user-recorded voice bug/feature reports, 30s pre/post replay metadata & ±1h logs.
//! 2. Retrieve Statera's closed-catalog Adaptive Surface schema and compose or persist
//!    responsive, auto-snapping Bento workspaces that adapt from 360px phones to 5120px ultrawide.

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_store::db::StateraDb;

fn ok_text(v: &impl serde::Serialize) -> Value {
    json!({ "content": [{ "type": "text", "text": serde_json::to_string(v).unwrap_or_default() }] })
}

fn err_text(msg: impl Into<String>) -> Value {
    json!({ "isError": true, "content": [{ "type": "text", "text": msg.into() }] })
}

fn check_company(cap: &AgentCapability, args: &Value) -> Result<u64, Value> {
    if cap.revoked {
        return Err(err_text("Authorization guard: capability revoked"));
    }
    let cid = args.get("company_id").and_then(Value::as_u64).or_else(|| cap.allowed_companies.first().copied()).unwrap_or(1);
    if cap.allowed_companies.contains(&cid) {
        Ok(cid)
    } else {
        Err(err_text("Authorization guard: deny_company"))
    }
}

/// Closed-catalog schema for LLM-authored Adaptive Surfaces (A2UI / json-render inspired).
#[must_use]
pub(crate) fn adaptive_ui_catalog_schema() -> Value {
    json!({
        "schema_version": "statera.adaptive.v1",
        "layout_engine": "react-grid-layout-auto-snap + css-container-queries",
        "breakpoints": {
            "superwide": { "min_px": 2560, "cols": 24 },
            "ultrawide": { "min_px": 1920, "cols": 20 },
            "wide": { "min_px": 1440, "cols": 16 },
            "lg": { "min_px": 1024, "cols": 12 },
            "md": { "min_px": 640, "cols": 8 },
            "sm": { "min_px": 0, "cols": 4 }
        },
        "block_catalog": [
            { "type": "kpi_hero", "props": ["title", "value", "subtitle", "accent", "ratio_label", "ratio_pct"] },
            { "type": "metric_tile", "props": ["title", "value", "detail", "badge", "route"] },
            { "type": "bar_breakdown", "props": ["title", "items: [{label, value_text, pct, tone}]"] },
            { "type": "action_list", "props": ["title", "items: [{label, badge, tone, route}]"] },
            { "type": "markdown_brief", "props": ["title", "body", "source"] }
        ],
        "block_adaptive_hints": {
            "priority": "1 (largest hero) .. 5 (compact card)",
            "min_cols": "minimum grid columns before auto-expanding on wide/ultrawide screens",
            "h": "default grid row height units (rowHeight=42px)"
        },
        "sync": "PUT /api/v3/ui/surfaces/{route} persists per-user or shared-company layouts and broadcasts live SSE 'ui_surface' to all connected LAN/remote devices."
    })
}

pub(crate) fn blackbox_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_blackbox_reports",
            "description": "Inspect or triage user-submitted Voice Blackbox bug/feature reports (voice transcript, viewport geometry, 30s pre/post 480p@10fps replay metadata, and ±1h RAM diagnostic logs).",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["list", "get", "triage"] },
                    "report_id": { "type": "integer" },
                    "status": { "type": "string", "enum": ["open", "triaged", "in_progress", "resolved"] },
                    "limit": { "type": "integer", "default": 25 }
                }
            }
        }),
        json!({
            "name": "statera_adaptive_surface",
            "description": "Retrieve Statera's closed-catalog Adaptive UI schema (for ultrawide/portrait auto-snapping Bento workspaces) or read/save/reset a synced workspace surface.",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["catalog", "get", "save", "reset"] },
                    "route": { "type": "string", "default": "overview" },
                    "scope": { "type": "string", "enum": ["company", "user"], "default": "company" },
                    "owner_email": { "type": "string", "default": "" },
                    "surface": { "type": "object" }
                }
            }
        }),
    ]
}

pub(crate) fn handle_blackbox_tool(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    match name {
        "statera_blackbox_reports" => Some(call_blackbox_reports(db, cap, args)),
        "statera_adaptive_surface" => Some(call_adaptive_surface(db, cap, args)),
        _ => None,
    }
}

fn call_blackbox_reports(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    match db.is_module_enabled(cid, "voice-blackbox") {
        Ok(true) => {}
        Ok(false) => {
            return err_text("Module 'voice-blackbox' is disabled for this company (enable it in Modules Manager)");
        }
        Err(e) => return err_text(e.to_string()),
    }
    let http_actor = cap.agent_id.strip_prefix("http-mcp:");
    let resolved_role = match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(r) => r,
        Err(e) => return err_text(e),
    };
    let is_owner_or_mgr = resolved_role.map_or(
        cap.allow_live_commit,
        |r| matches!(r, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager),
    );
    let restrict_to_self = http_actor.is_some() && (!cap.allow_live_commit || !is_owner_or_mgr);
    let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
    match action {
        "list" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(25);
            let filter_email = http_actor.filter(|_| restrict_to_self);
            match db.list_blackbox_reports_for_user(cid, filter_email, limit) {
                Ok(scoped) => ok_text(&json!({ "ok": true, "reports": scoped })),
                Err(e) => err_text(e.to_string()),
            }
        }
        "get" => {
            let Some(rid) = args.get("report_id").and_then(Value::as_u64) else {
                return err_text("report_id required");
            };
            match db.get_blackbox_report(cid, rid) {
                Ok(Some(mut rep)) => {
                    if let Some(actor) = http_actor.filter(|_| restrict_to_self)
                        && !rep.user_email.eq_ignore_ascii_case(actor)
                    {
                        return err_text("Forbidden: non-admin MCP session may only inspect its own blackbox reports");
                    }
                    let replay_len = rep.replay_json.len();
                    if replay_len > 8_192 {
                        rep.replay_json = format!(
                            "<omitted {} bytes replay payload — fetch via GET /api/v3/blackbox/reports/{}>",
                            replay_len, rep.id
                        );
                    }
                    ok_text(&json!({ "ok": true, "report": rep, "replay_bytes": replay_len }))
                }
                Ok(None) => err_text("blackbox report not found"),
                Err(e) => err_text(e.to_string()),
            }
        }
        "triage" => {
            if !cap.allow_live_commit || !is_owner_or_mgr {
                return err_text("Forbidden: only Owner or Manager may triage blackbox reports");
            }
            let Some(rid) = args.get("report_id").and_then(Value::as_u64) else {
                return err_text("report_id required");
            };
            let status = args.get("status").and_then(Value::as_str).unwrap_or("triaged");
            match db.update_blackbox_status(cid, rid, status) {
                Ok(true) => ok_text(&json!({ "ok": true, "report_id": rid, "status": status })),
                Ok(false) => err_text("blackbox report not found"),
                Err(e) => err_text(e.to_string()),
            }
        }
        other => err_text(format!("unknown statera_blackbox_reports action: {other}")),
    }
}

fn call_adaptive_surface(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    if cap.revoked {
        return err_text("Authorization guard: capability revoked");
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("catalog");
    if action == "catalog" {
        return ok_text(&adaptive_ui_catalog_schema());
    }
    if cap.effective_role == Some(statera_core::banking::Role::AiAgent) {
        return err_text("Forbidden: AiAgent role may only read the static adaptive UI catalog");
    }
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let route = args.get("route").and_then(Value::as_str).unwrap_or("overview").trim();
    let scope = args.get("scope").and_then(Value::as_str).unwrap_or("company");
    if route == "__plugin_sources__" {
        if matches!(action, "save" | "reset") {
            return err_text("Authorization guard: saved plugin server sources (__plugin_sources__) may only be managed by unscoped Owner via HTTP");
        }
        match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
            Ok(Some(r)) if r != statera_core::banking::Role::Owner => {
                return err_text("Forbidden: saved plugin server sources (__plugin_sources__) require Owner role");
            }
            Err(e) => return err_text(e),
            _ => {}
        }
    }
    if scope != "user" && matches!(action, "save" | "reset") {
        match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
            Ok(Some(r)) if !matches!(r, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) => {
                return err_text("Forbidden: company-wide adaptive surface mutations require Owner or Manager role");
            }
            Err(e) => return err_text(e),
            _ => {}
        }
    }
    // User-scoped surfaces are strictly bound to the authenticated caller identity (never cross-user overwrite).
    let caller_identity = cap.agent_id.strip_prefix("http-mcp:").unwrap_or(&cap.agent_id);
    let owner_email = if scope == "user" { caller_identity } else { "" };
    match action {
        "get" => match db.get_adaptive_surface(cid, owner_email, route, Some(scope)) {
            Ok(surface) => ok_text(&json!({ "ok": true, "surface": surface })),
            Err(e) => err_text(e.to_string()),
        },
        "save" => {
            if !cap.allow_live_commit {
                return err_text("Authorization guard: read-only session cannot save adaptive surfaces");
            }
            let Some(surface) = args.get("surface").filter(|v| v.is_object()) else {
                return err_text("surface JSON object required");
            };
            match db.upsert_adaptive_surface(cid, owner_email, route, surface, &cap.agent_id) {
                Ok(saved) => ok_text(&json!({ "ok": true, "surface": saved })),
                Err(e) => err_text(e.to_string()),
            }
        }
        "reset" => {
            if !cap.allow_live_commit {
                return err_text("Authorization guard: read-only session cannot reset adaptive surfaces");
            }
            match db.delete_adaptive_surface(cid, owner_email, route) {
                Ok(deleted) => ok_text(&json!({ "ok": true, "deleted": deleted })),
                Err(e) => err_text(e.to_string()),
            }
        }
        other => err_text(format!("unknown statera_adaptive_surface action: {other}")),
    }
}

//! Three tools for the optional Ring-1 `decision-inbox` plugin.

#![forbid(unsafe_code)]

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::{Action as PolicyAction, PolicyDecision, Role, eval_role_policy};
use statera_store::db::StateraDb;
use statera_store::decision_inbox_store::{ProposeDecisionInput, ProposeMarks};

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;

#[rustfmt::skip]
pub(crate) fn decision_inbox_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_raise_decision",
            "description": "Propose a typed decision card. dedupe_key is idempotent. Consequence is mandatory. Tier-1 Strict (tier1_strict) and GDPR Art. 9 refuse disallowed draft verbs.",
            "inputSchema": {
                "type": "object",
                "required": ["source_kind", "dedupe_key", "title", "why", "consequence"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "org_shared": { "type": "boolean", "default": false },
                    "source_kind": { "type": "string" },
                    "dedupe_key": { "type": "string" },
                    "title": { "type": "string" },
                    "why": { "type": "string" },
                    "consequence": { "type": "string" },
                    "floor": { "type": "string" },
                    "undo_class": { "type": "string" },
                    "draft_verb": { "type": "string" },
                    "requester_key": { "type": "string" },
                    "topic_key": { "type": "string" },
                    "draft_json": { "type": "string" },
                    "rollback_text": { "type": "string" },
                    "due_at": { "type": "string" },
                    "expires_at": { "type": "string" },
                    "urgency_bp": { "type": "integer" },
                    "impact_bp": { "type": "integer" },
                    "confidence_bp": { "type": "integer" },
                    "requester_rank": { "type": "integer" },
                    "topic_rank": { "type": "integer" },
                    "t1": { "type": "boolean" },
                    "art9": { "type": "boolean" },
                    "destructive": { "type": "boolean" },
                    "privilege": { "type": "boolean" },
                    "has_inverse": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "statera_list_decisions",
            "description": "List open now, glance, and quiet cards plus autos_armed for one actor. actor_id 0 is the shared org inbox.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "statera_await_decision",
            "description": "Read the current human verdict and edited payload for an item id or dedupe_key. Pending stays true while the card is open or snoozed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "item_id": { "type": "integer" },
                    "dedupe_key": { "type": "string" }
                }
            }
        }),
    ]
}

fn arg_str<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

fn arg_u64(args: &Value, key: &str) -> Option<u64> {
    match args.get(key)? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn arg_i64(args: &Value, key: &str) -> Option<i64> {
    match args.get(key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn arg_u16(args: &Value, key: &str) -> Option<u16> {
    arg_u64(args, key).and_then(|n| u16::try_from(n).ok())
}

fn arg_flag(args: &Value, key: &str) -> bool {
    match args.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        Some(Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn require_decision_mcp(
    db: &StateraDb,
    cap: &AgentCapability,
    cid: u64,
    write: bool,
) -> Result<(), Value> {
    if write && !cap.allow_live_commit {
        return Err(err_text(
            "Authorization guard: read-only session cannot mutate Decision Inbox",
        ));
    }
    let resolved = match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(role)) => Some(role),
        Ok(None) => cap.effective_role,
        Err(e) => return Err(err_text(e)),
    };
    if let Some(role) = resolved {
        if matches!(role, Role::TaxAdvisor | Role::Betriebspruefer) {
            return Err(err_text(
                "External fiscal role cannot access Decision Inbox",
            ));
        }
        if !matches!(role, Role::Owner | Role::Manager) {
            return Err(err_text("Decision Inbox requires Owner or Manager role"));
        }
        let act = if write {
            PolicyAction::EditCrm
        } else {
            PolicyAction::ExportPii
        };
        if eval_role_policy(role, act, false) != PolicyDecision::Allow {
            return Err(err_text(
                "Forbidden: caller role lacks Decision Inbox permission",
            ));
        }
    }
    match db.is_module_enabled(cid, "decision-inbox") {
        Ok(true) => Ok(()),
        Ok(false) => Err(err_text(
            "Module 'decision-inbox' is not installed for this company",
        )),
        Err(e) => Err(err_text(e.to_string())),
    }
}

fn resolve_actor(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Result<u64, Value> {
    if let Some(email) = cap.agent_id.strip_prefix("http-mcp:") {
        return match db.get_auth_user_by_email(email) {
            Ok(Some(user)) if user.active => Ok(user.id),
            Ok(_) => Err(err_text("Forbidden: authenticated MCP user record missing or inactive")),
            Err(e) => Err(err_text(e.to_string())),
        };
    }
    Ok(arg_u64(args, "actor_id").unwrap_or(0))
}

fn require_text<'a>(args: &'a Value, key: &str) -> Result<&'a str, Value> {
    let value = arg_str(args, key);
    if value.trim().is_empty() {
        Err(err_text(format!("{key} is required")))
    } else {
        Ok(value)
    }
}

pub(crate) fn handle_decision_inbox_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    match name {
        "statera_raise_decision" => Some(handle_raise(db, cap, args)),
        "statera_list_decisions" => Some(handle_list(db, cap, args)),
        "statera_await_decision" => Some(handle_await(db, cap, args)),
        _ => None,
    }
}

fn opened(
    db: &StateraDb,
    cap: &AgentCapability,
    args: &Value,
    write: bool,
) -> Result<(u64, u64), Value> {
    let cid = check_company(cap, args)?;
    require_decision_mcp(db, cap, cid, write)?;
    let actor = resolve_actor(db, cap, args)?;
    Ok((cid, actor))
}

fn handle_raise(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let (cid, actor) = match opened(db, cap, args, true) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let source = match require_text(args, "source_kind") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let dedupe = match require_text(args, "dedupe_key") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let title = match require_text(args, "title") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let why = match require_text(args, "why") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let consequence = match require_text(args, "consequence") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mut input = ProposeDecisionInput::new(source, dedupe, title, why, consequence);
    input.floor = arg_str(args, "floor");
    input.undo_class = arg_str(args, "undo_class");
    input.draft_verb = arg_str(args, "draft_verb");
    input.requester_key = arg_str(args, "requester_key");
    input.topic_key = arg_str(args, "topic_key");
    input.draft_json = arg_str(args, "draft_json");
    input.rollback_text = arg_str(args, "rollback_text");
    input.due_at = arg_str(args, "due_at");
    input.expires_at = arg_str(args, "expires_at");
    input.urgency_bp = arg_u16(args, "urgency_bp");
    input.impact_bp = arg_u16(args, "impact_bp");
    input.confidence_bp = arg_u16(args, "confidence_bp");
    input.requester_rank = arg_i64(args, "requester_rank");
    input.topic_rank = arg_i64(args, "topic_rank");
    input.has_inverse = arg_flag(args, "has_inverse");
    input.org_shared = arg_flag(args, "org_shared");
    input.marks = ProposeMarks {
        t1: arg_flag(args, "t1"),
        art9: arg_flag(args, "art9"),
        destructive: arg_flag(args, "destructive"),
        privilege: arg_flag(args, "privilege"),
    };
    match db.di_propose(cid, actor, &input) {
        Ok(body) => ok_text(&body),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_list(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let (cid, actor) = match opened(db, cap, args, false) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match db.di_get_inbox(cid, actor) {
        Ok(body) => ok_text(&body),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_await(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let (cid, actor) = match opened(db, cap, args, false) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let dedupe = arg_str(args, "dedupe_key");
    let dedupe = if dedupe.trim().is_empty() {
        None
    } else {
        Some(dedupe)
    };
    match db.di_await_decision(cid, actor, arg_i64(args, "item_id"), dedupe) {
        Ok(body) => ok_text(&body),
        Err(e) => err_text(e.to_string()),
    }
}

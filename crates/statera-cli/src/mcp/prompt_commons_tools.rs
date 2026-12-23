//! Five MCP tools for the optional Ring-1 `prompt-commons` plugin (AI Commons).

#![forbid(unsafe_code)]

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::{Action as PolicyAction, PolicyDecision, Role, eval_role_policy};
use statera_core::prompt_commons::DEFAULT_WINDOW_SEC;
use statera_store::db::StateraDb;
use statera_store::prompt_commons_store::{SubmitPromptInput, UpsertDonorInput};

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;

#[rustfmt::skip]
pub(crate) fn prompt_commons_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_prompts_list",
            "description": "List AI Commons mega-prompt requests, donor spare-capacity settings, and T-24h reset window status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "statera_prompts_submit",
            "description": "Submit a verbatim mega-prompt request to AI Commons so opted-in volunteers with spare AI credits can run it.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "prompt_body"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "email": { "type": "string" },
                    "title": { "type": "string" },
                    "prompt_body": { "type": "string" },
                    "expected_output": { "type": "string" },
                    "sensitivity": { "type": "string", "default": "public_community" },
                    "is_heavy": { "type": "boolean", "default": true },
                    "preferred_tools": { "type": "string" },
                    "tags": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_prompts_donor_config",
            "description": "Configure your own spare AI credit schedule (opt-in, next reset timestamp, pre-reset auto-distribution window in seconds, max tasks per cycle). Zero credentials stored.",
            "inputSchema": {
                "type": "object",
                "required": ["opted_in"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "email": { "type": "string" },
                    "opted_in": { "type": "boolean" },
                    "auto_distribute": { "type": "boolean", "default": true },
                    "reset_at_sec": { "type": "integer" },
                    "window_sec": { "type": "integer", "default": 86400 },
                    "max_per_cycle": { "type": "integer", "default": 3 },
                    "allow_internal": { "type": "boolean", "default": false },
                    "tools_csv": { "type": "string" },
                    "notes": { "type": "string" },
                    "reset_cycle_counter": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "statera_prompts_distribute",
            "description": "Run the verified T-24h reset-window distributor: requeues expired leases and assigns pending heavy mega-prompts to opted-in donors inside their pre-reset window.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "now_sec": { "type": "integer" },
                    "max_assignments": { "type": "integer", "default": 25 }
                }
            }
        }),
        json!({
            "name": "statera_prompts_complete",
            "description": "Submit the finished markdown result for a claimed or open AI Commons mega-prompt task and notify the requester.",
            "inputSchema": {
                "type": "object",
                "required": ["task_id", "result_md"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "email": { "type": "string" },
                    "task_id": { "type": "integer" },
                    "result_md": { "type": "string" }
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

fn arg_bool(args: &Value, key: &str, default_val: bool) -> bool {
    match args.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        Some(Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => default_val,
    }
}

fn require_prompts_mcp(
    db: &StateraDb,
    cap: &AgentCapability,
    cid: u64,
    write: bool,
) -> Result<bool, Value> {
    if write && !cap.allow_live_commit {
        return Err(err_text(
            "Authorization guard: read-only session cannot mutate AI Commons",
        ));
    }
    let resolved = match resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(role)) => Some(role),
        Ok(None) => cap.effective_role,
        Err(e) => return Err(err_text(e)),
    };
    let mut is_owner = true;
    if let Some(role) = resolved {
        if matches!(role, Role::TaxAdvisor | Role::Betriebspruefer) {
            return Err(err_text(
                "External fiscal role cannot access AI Prompt Commons",
            ));
        }
        if !matches!(role, Role::Owner | Role::Manager) {
            return Err(err_text("AI Commons requires Owner or Manager role"));
        }
        let act = if write {
            PolicyAction::EditCrm
        } else {
            PolicyAction::ExportPii
        };
        if eval_role_policy(role, act, false) != PolicyDecision::Allow {
            return Err(err_text(
                "Forbidden: caller role lacks AI Commons permission",
            ));
        }
        is_owner = role == Role::Owner;
    }
    match db.is_module_enabled(cid, "prompt-commons") {
        Ok(true) => Ok(is_owner),
        Ok(false) => Err(err_text(
            "Module 'prompt-commons' is not installed for this company",
        )),
        Err(e) => Err(err_text(e.to_string())),
    }
}

fn resolve_actor(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Result<(u64, String), Value> {
    if let Some(email) = cap.agent_id.strip_prefix("http-mcp:") {
        return match db.get_auth_user_by_email(email) {
            Ok(Some(user)) if user.active => Ok((user.id, user.email)),
            Ok(_) => Err(err_text("Forbidden: authenticated MCP user record missing or inactive")),
            Err(e) => Err(err_text(e.to_string())),
        };
    }
    let id = arg_u64(args, "actor_id").unwrap_or(1);
    let explicit_email = arg_str(args, "email").trim();
    let email = if explicit_email.is_empty() { format!("mcp-user-{id}@local") } else { explicit_email.to_owned() };
    Ok((id, email))
}

pub(crate) fn handle_prompt_commons_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    if !matches!(
        name,
        "statera_prompts_list"
            | "statera_prompts_submit"
            | "statera_prompts_donor_config"
            | "statera_prompts_distribute"
            | "statera_prompts_complete"
    ) {
        return None;
    }
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(err_val) => return Some(err_val),
    };
    let is_write = name != "statera_prompts_list";
    let is_owner = match require_prompts_mcp(db, cap, cid, is_write) {
        Ok(v) => v,
        Err(e) => return Some(e),
    };
    let (uid, email) = match resolve_actor(db, cap, args) {
        Ok(v) => v,
        Err(e) => return Some(e),
    };

    let res = match name {
        "statera_prompts_list" => db.pc_get_overview(cid, uid, &email),
        "statera_prompts_submit" => {
            let input = SubmitPromptInput {
                title: arg_str(args, "title"),
                prompt_body: arg_str(args, "prompt_body"),
                expected_output: arg_str(args, "expected_output"),
                sensitivity: arg_str(args, "sensitivity"),
                is_heavy: arg_bool(args, "is_heavy", true),
                preferred_tools: arg_str(args, "preferred_tools"),
                tags: arg_str(args, "tags"),
            };
            db.pc_submit_task(cid, uid, &email, &input)
        }
        "statera_prompts_donor_config" => {
            let input = UpsertDonorInput {
                opted_in: arg_bool(args, "opted_in", false),
                auto_distribute: arg_bool(args, "auto_distribute", true),
                reset_at_sec: arg_u64(args, "reset_at_sec").unwrap_or(0),
                window_sec: arg_u64(args, "window_sec").unwrap_or(DEFAULT_WINDOW_SEC),
                max_per_cycle: u32::try_from(arg_u64(args, "max_per_cycle").unwrap_or(3))
                    .unwrap_or(3),
                allow_internal: arg_bool(args, "allow_internal", false),
                tools_csv: arg_str(args, "tools_csv"),
                notes: arg_str(args, "notes"),
                reset_cycle_counter: arg_bool(args, "reset_cycle_counter", false),
            };
            db.pc_upsert_donor(cid, uid, &email, &input)
        }
        "statera_prompts_distribute" => {
            let now_ov = arg_u64(args, "now_sec");
            let max_a = usize::try_from(arg_u64(args, "max_assignments").unwrap_or(25))
                .unwrap_or(25);
            db.pc_run_distribute(cid, now_ov, max_a)
        }
        "statera_prompts_complete" => {
            let Some(task_id) = arg_i64(args, "task_id") else {
                return Some(err_text("Missing required integer 'task_id'"));
            };
            db.pc_complete_task(cid, task_id, uid, &email, is_owner, arg_str(args, "result_md"))
        }
        _ => return None,
    };

    Some(match res {
        Ok(val) => ok_text(&val),
        Err(e) => err_text(e.to_string()),
    })
}

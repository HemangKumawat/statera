//! MCP tools for the optional Ring-1 `workspace-studio` plugin (4 tools):
//! - `statera_workspace_overview` — pillars, 28 tools, snapshot (quiet hygiene admin-only)
//! - `statera_workspace_tools_list` — catalog merged with stewards and pending volunteers
//! - `statera_workspace_steward_enroll` — volunteer to steward or host a tool
//! - `statera_workspace_drive_guide` — privacy-safe Master Volunteer Drive Guide markdown

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::{Action as PolicyAction, PolicyDecision, Role, eval_role_policy};
use statera_store::db::StateraDb;
use statera_store::workspace_studio_store::WsEnrollSteward;

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;

pub(crate) fn workspace_studio_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_workspace_overview",
            "description": "Workspace Studio overview: 6 best-practice pillars, 28 nonprofit tools with stewards, and the admin snapshot. Strips private quiet_hygiene unless the caller is an Owner. Requires the workspace-studio module.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "privacy": { "type": "integer", "enum": [0, 1], "default": 0 }
                }
            }
        }),
        json!({
            "name": "statera_workspace_tools_list",
            "description": "List all 28 Workspace Studio nonprofit and self-hosted tools merged with steward rosters and pending volunteer requests.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "privacy": { "type": "integer", "enum": [0, 1], "default": 0 }
                }
            }
        }),
        json!({
            "name": "statera_workspace_steward_enroll",
            "description": "Volunteer to manage or host one catalog tool. Upserts a pending steward request for an organization member.",
            "inputSchema": {
                "type": "object",
                "required": ["tool_id", "applicant_name", "applicant_email"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "tool_id": { "type": "string" },
                    "applicant_name": { "type": "string" },
                    "applicant_email": { "type": "string" },
                    "role_title": { "type": "string" },
                    "note": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_workspace_drive_guide",
            "description": "Render the Master Volunteer Drive Guide markdown. privacy=1 hides steward email addresses.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "privacy": { "type": "integer", "enum": [0, 1], "default": 0 }
                }
            }
        }),
    ]
}

fn privacy_flag(args: &Value) -> bool {
    match args.get("privacy") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        Some(Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

fn require_workspace_mcp(
    db: &StateraDb,
    cap: &AgentCapability,
    cid: u64,
    write: bool,
) -> Result<bool, Value> {
    if write && !cap.allow_live_commit {
        return Err(err_text(
            "Authorization guard: read-only session cannot mutate Workspace Studio",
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
                "External fiscal role cannot access Workspace Studio",
            ));
        }
        if !matches!(role, Role::Owner | Role::Manager) {
            return Err(err_text("Workspace Studio requires Owner or Manager role"));
        }
        let act = if write {
            PolicyAction::EditCrm
        } else {
            PolicyAction::ExportPii
        };
        if eval_role_policy(role, act, false) != PolicyDecision::Allow {
            return Err(err_text(
                "Forbidden: caller role lacks Workspace Studio permission",
            ));
        }
    }
    match db.is_module_enabled(cid, "workspace-studio") {
        Ok(true) => Ok(resolved == Some(Role::Owner)),
        Ok(false) => Err(err_text(
            "Module 'workspace-studio' is not installed for this company",
        )),
        Err(e) => Err(err_text(e.to_string())),
    }
}

pub(crate) fn handle_workspace_studio_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    match name {
        "statera_workspace_overview" => Some(handle_overview(db, cap, args)),
        "statera_workspace_tools_list" => Some(handle_tools(db, cap, args)),
        "statera_workspace_steward_enroll" => Some(handle_enroll(db, cap, args)),
        "statera_workspace_drive_guide" => Some(handle_guide(db, cap, args)),
        _ => None,
    }
}

fn handle_overview(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let is_admin = match require_workspace_mcp(db, cap, cid, false) {
        Ok(flag) => flag,
        Err(e) => return e,
    };
    match db.ws_get_overview(cid, is_admin, privacy_flag(args)) {
        Ok(body) => ok_text(&body),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_tools(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let is_admin = match require_workspace_mcp(db, cap, cid, false) {
        Ok(flag) => flag,
        Err(e) => return e,
    };
    match db.ws_get_overview(cid, is_admin, privacy_flag(args)) {
        Ok(body) => ok_text(&json!({
            "tools": body.get("tools").cloned().unwrap_or_else(|| Value::Array(Vec::new())),
            "pending_steward_count": body
                .get("pending_steward_count")
                .cloned()
                .unwrap_or_else(|| Value::from(0)),
            "is_admin": is_admin,
        })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_enroll(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let is_admin = match require_workspace_mcp(db, cap, cid, true) {
        Ok(flag) => flag,
        Err(e) => return e,
    };
    let name = arg_str(args, "applicant_name");
    let email = arg_str(args, "applicant_email");
    if name.trim().is_empty() || email.trim().is_empty() {
        return err_text("applicant_name and applicant_email are required");
    }
    match db.ws_enroll_steward(
        cid,
        is_admin,
        &WsEnrollSteward {
            tool_id: arg_str(args, "tool_id"),
            applicant_name: name,
            applicant_email: email,
            role_title: arg_str(args, "role_title"),
            note: arg_str(args, "note"),
        },
    ) {
        Ok(body) => ok_text(&body),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_guide(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if let Err(e) = require_workspace_mcp(db, cap, cid, false) {
        return e;
    }
    let privacy = privacy_flag(args);
    match db.ws_render_drive_guide(cid, privacy) {
        Ok(markdown) => ok_text(&json!({ "markdown": markdown, "privacy": privacy })),
        Err(e) => err_text(e.to_string()),
    }
}

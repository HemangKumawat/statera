//! Five MCP tools for the optional Ring-1 `upgrade-consolidation` plugin.

#![forbid(unsafe_code)]

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::{Action as PolicyAction, PolicyDecision, Role, eval_role_policy};
use statera_core::consolidation_release::GateEvidence;
use statera_store::db::StateraDb;
use statera_store::upgrades_store::{
    ApplyMigrationInput, LinkGithubInput, ProposeUpgradeInput,
};

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;

#[rustfmt::skip]
pub(crate) fn upgrades_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_upgrades_list",
            "description": "List volunteer GitHub links, Omarchy release-train upgrade proposals (proposal/rc/stable/retired), zero-secret private-sharing commands, and applied migration watermark.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "statera_upgrades_link_github",
            "description": "Link a contributor's GitHub handle and default private-sharing preference (zero passwords or OAuth tokens stored).",
            "inputSchema": {
                "type": "object",
                "required": ["github_handle"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "email": { "type": "string" },
                    "github_handle": { "type": "string" },
                    "default_repo_url": { "type": "string" },
                    "default_visibility": { "type": "string", "default": "private_collaborator" },
                    "agent_lane": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_upgrades_propose",
            "description": "Push a volunteer upgrade proposal (public or private GitHub repo, or internal Forgejo). Returns exact zero-secret private-share gh commands for agents and raises an Admin Decision Inbox card.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "summary", "repo_url"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "email": { "type": "string" },
                    "title": { "type": "string" },
                    "summary": { "type": "string" },
                    "upgrade_kind": { "type": "string", "default": "cartridge_plugin" },
                    "repo_url": { "type": "string" },
                    "branch_or_pr": { "type": "string", "default": "main" },
                    "commit_sha": { "type": "string" },
                    "visibility": { "type": "string", "default": "private_collaborator" },
                    "private_share_ready": { "type": "boolean", "default": false },
                    "artifact_url": { "type": "string" },
                    "migration_ts": { "type": "integer", "default": 0 },
                    "project_task_id": { "type": "integer", "default": 0 },
                    "share_scope": { "type": "string", "default": "merge_request" },
                    "changelog_md": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_upgrades_promote",
            "description": "Admin-only Omarchy release-train transition (proposal -> rc -> stable -> retired), strictly bounded by verified release-train safety checks.",
            "inputSchema": {
                "type": "object",
                "required": ["proposal_id", "target_stage"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "proposal_id": { "type": "integer" },
                    "target_stage": { "type": "string" },
                    "ci_passed": { "type": "boolean", "default": false },
                    "proofs_passed": { "type": "boolean", "default": false },
                    "visual_passed": { "type": "boolean", "default": false },
                    "rc_soak_passed": { "type": "boolean", "default": false },
                    "signature_valid": { "type": "boolean", "default": false },
                    "migration_idempotent": { "type": "boolean", "default": false },
                    "rollback_snapshot_ready": { "type": "boolean", "default": false },
                    "review_note": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_upgrades_apply_migration",
            "description": "Admin-only strictly monotonic Omarchy timestamped migration gate (timestamp > last_applied, snapshot_ready, idempotent).",
            "inputSchema": {
                "type": "object",
                "required": ["migration_ts", "title"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "proposal_id": { "type": "integer", "default": 0 },
                    "migration_ts": { "type": "integer" },
                    "title": { "type": "string" },
                    "snapshot_ready": { "type": "boolean", "default": false },
                    "idempotent": { "type": "boolean", "default": false },
                    "snapshot_ref": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_upgrades_poll_create",
            "description": "Admin-only: publish a feature & improvement priority poll so volunteers can vote on which upgrades get consolidated next.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "options"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "options": { "type": "array", "items": { "type": "string" } }
                }
            }
        }),
        json!({
            "name": "statera_upgrades_poll_vote",
            "description": "Cast or change your vote on an open feature & improvement priority poll.",
            "inputSchema": {
                "type": "object",
                "required": ["poll_id", "option_idx"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "actor_id": { "type": "integer" },
                    "poll_id": { "type": "integer" },
                    "option_idx": { "type": "integer" }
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

fn require_upgrades_mcp(
    db: &StateraDb,
    cap: &AgentCapability,
    cid: u64,
    write: bool,
) -> Result<bool, Value> {
    if write && !cap.allow_live_commit {
        return Err(err_text(
            "Authorization guard: read-only session cannot mutate Upgrade Consolidation",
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
                "External fiscal role cannot access Upgrade Consolidation",
            ));
        }
        if !matches!(role, Role::Owner | Role::Manager) {
            return Err(err_text(
                "Upgrade Consolidation requires Owner or Manager role",
            ));
        }
        let act = if write {
            PolicyAction::EditCrm
        } else {
            PolicyAction::ExportPii
        };
        if eval_role_policy(role, act, false) != PolicyDecision::Allow {
            return Err(err_text(
                "Forbidden: caller role lacks Upgrade Consolidation permission",
            ));
        }
        is_owner = role == Role::Owner;
    }
    match db.is_module_enabled(cid, "upgrade-consolidation") {
        Ok(true) => Ok(is_owner),
        Ok(false) => Err(err_text(
            "Module 'upgrade-consolidation' is not installed for this company",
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

pub(crate) fn handle_upgrades_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    if !matches!(
        name,
        "statera_upgrades_list"
            | "statera_upgrades_link_github"
            | "statera_upgrades_propose"
            | "statera_upgrades_promote"
            | "statera_upgrades_apply_migration"
            | "statera_upgrades_poll_create"
            | "statera_upgrades_poll_vote"
    ) {
        return None;
    }
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(err_val) => return Some(err_val),
    };
    let is_write = name != "statera_upgrades_list";
    let is_owner = match require_upgrades_mcp(db, cap, cid, is_write) {
        Ok(v) => v,
        Err(e) => return Some(e),
    };
    let (uid, email) = match resolve_actor(db, cap, args) {
        Ok(v) => v,
        Err(e) => return Some(e),
    };

    let res = match name {
        "statera_upgrades_list" => db.uc_get_overview(cid, uid, &email, is_owner),
        "statera_upgrades_link_github" => {
            let input = LinkGithubInput {
                github_handle: arg_str(args, "github_handle"),
                default_repo_url: arg_str(args, "default_repo_url"),
                default_visibility: arg_str(args, "default_visibility"),
                agent_lane: arg_str(args, "agent_lane"),
            };
            db.uc_link_github(cid, uid, &email, &input)
        }
        "statera_upgrades_propose" => {
            let input = ProposeUpgradeInput {
                title: arg_str(args, "title"),
                summary: arg_str(args, "summary"),
                upgrade_kind: arg_str(args, "upgrade_kind"),
                repo_url: arg_str(args, "repo_url"),
                branch_or_pr: arg_str(args, "branch_or_pr"),
                commit_sha: arg_str(args, "commit_sha"),
                visibility: arg_str(args, "visibility"),
                private_share_ready: arg_bool(args, "private_share_ready", false),
                artifact_url: arg_str(args, "artifact_url"),
                migration_ts: arg_u64(args, "migration_ts").unwrap_or(0),
                project_task_id: arg_i64(args, "project_task_id").unwrap_or(0),
                share_scope: arg_str(args, "share_scope"),
                changelog_md: arg_str(args, "changelog_md"),
            };
            db.uc_propose_upgrade(cid, uid, &email, &input)
        }
        "statera_upgrades_promote" => {
            let Some(pid) = arg_i64(args, "proposal_id") else {
                return Some(err_text("Missing required integer 'proposal_id'"));
            };
            let ev = GateEvidence {
                ci_passed: arg_bool(args, "ci_passed", false),
                lean_passed: arg_bool(args, "proofs_passed", false) || arg_bool(args, "lean_passed", false),
                visual_passed: arg_bool(args, "visual_passed", false),
                rc_soak_passed: arg_bool(args, "rc_soak_passed", false),
                pq_signature_valid: arg_bool(args, "signature_valid", false) || arg_bool(args, "pq_signature_valid", false),
                migration_idempotent: arg_bool(args, "migration_idempotent", false),
                rollback_snapshot_ready: arg_bool(args, "rollback_snapshot_ready", false),
            };
            db.uc_promote_upgrade(
                cid,
                pid,
                &email,
                is_owner,
                arg_str(args, "target_stage"),
                ev,
                arg_str(args, "review_note"),
            )
        }
        "statera_upgrades_apply_migration" => {
            let Some(ts) = arg_u64(args, "migration_ts") else {
                return Some(err_text("Missing required integer 'migration_ts'"));
            };
            let input = ApplyMigrationInput {
                proposal_id: arg_i64(args, "proposal_id").unwrap_or(0),
                migration_ts: ts,
                title: arg_str(args, "title"),
                snapshot_ready: arg_bool(args, "snapshot_ready", false),
                idempotent: arg_bool(args, "idempotent", false),
                snapshot_ref: arg_str(args, "snapshot_ref"),
            };
            db.uc_apply_migration(cid, &email, is_owner, &input)
        }
        "statera_upgrades_poll_create" => {
            let opts: Vec<String> = args
                .get("options")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            db.uc_create_poll(
                cid,
                &email,
                is_owner,
                arg_str(args, "title"),
                arg_str(args, "description"),
                &opts,
            )
        }
        "statera_upgrades_poll_vote" => {
            let Some(pid) = arg_i64(args, "poll_id") else {
                return Some(err_text("Missing required integer 'poll_id'"));
            };
            let Some(idx) = arg_u64(args, "option_idx").and_then(|v| usize::try_from(v).ok())
            else {
                return Some(err_text("Missing required integer 'option_idx'"));
            };
            db.uc_vote_poll(cid, pid, uid, &email, idx)
        }
        _ => return None,
    };

    Some(match res {
        Ok(val) => ok_text(&val),
        Err(e) => err_text(e.to_string()),
    })
}

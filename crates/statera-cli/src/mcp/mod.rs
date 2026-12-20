//! Live stdio AND remote HTTP JSON-RPC 2.0 Model Context Protocol (MCP 2024-11-05) server.
//!
//! Every write call is gated by `statera_core::agent_gate::evaluate_agent_action`
//! (`proof/AgentGate.lean` + `specifications/agent_spend_gate.toml`), server-minted step-up
//! co-sign tokens (`D7`), and transactional idempotency (`proof/Idempotency.lean`).

mod blackbox_tools;
mod decision_inbox_tools;
mod intake_tools;
mod meeting_tools;
mod onboarding_defs;
mod onboarding_tools;
mod workspace_studio_tools;
pub mod ops_tools;
mod phase17_tools;
mod phase18_tools;
mod prompt_commons_tools;
mod reputation_tools;
mod tools;
mod upgrades_tools;

pub use ops_tools::build_live_agent_manifest;
pub use tools::mcp_post_move_payload_hash;

use std::io::{self, BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_store::db::StateraDb;

pub fn default_agent_capability(
    max_auto_commit_minor: u64,
    allow_live_commit: bool,
) -> AgentCapability {
    AgentCapability {
        agent_id: "mcp-client".to_owned(),
        revoked: false,
        allowed_companies: vec![1],
        allowed_models: vec![
            "ledger.move".to_owned(),
            "stock.move".to_owned(),
            "system.verify".to_owned(),
        ],
        max_auto_commit_minor,
        allow_live_commit,
        effective_role: None,
    }
}

/// Collect all registered MCP tool definitions (shared by `tools/list` and `/api/v1/agent/manifest.json`).
#[must_use]
pub(crate) fn all_tool_definitions() -> Vec<Value> {
    let mut list = tools::tool_definitions().as_array().cloned().unwrap_or_default();
    list.extend(ops_tools::extra_tool_definitions());
    list.extend(blackbox_tools::blackbox_tool_definitions());
    list.extend(reputation_tools::reputation_tool_definitions());
    list.extend(phase17_tools::phase17_tool_definitions());
    list.extend(phase18_tools::phase18_tool_definitions());
    list.extend(intake_tools::intake_tool_definitions());
    list.extend(meeting_tools::meeting_tool_definitions());
    list.extend(workspace_studio_tools::workspace_studio_tool_definitions());
    list.extend(decision_inbox_tools::decision_inbox_tool_definitions());
    list.extend(prompt_commons_tools::prompt_commons_tool_definitions());
    list.extend(upgrades_tools::upgrades_tool_definitions());
    list.extend(onboarding_defs::onboarding_tool_definitions());
    list
}

/// Dispatch a single MCP `tools/call` invocation (exposed for integration testing).
pub fn dispatch_mcp_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Value {
    if cap.revoked {
        return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: capability revoked" }] });
    }
    if let Some(res) = decision_inbox_tools::handle_decision_inbox_tool_call(db, cap, name, args) {
        return res;
    }
    if let Some(res) = prompt_commons_tools::handle_prompt_commons_tool_call(db, cap, name, args) {
        return res;
    }
    if let Some(res) = upgrades_tools::handle_upgrades_tool_call(db, cap, name, args) {
        return res;
    }
    if let Some(res) = workspace_studio_tools::handle_workspace_studio_tool_call(db, cap, name, args) {
        return res;
    }
    if let Some(res) = meeting_tools::handle_meeting_tool_call(db, cap, name, args) {
        return res;
    }
    if let Some(res) = onboarding_tools::handle_onboarding_tool_call(db, cap, name, args) {
        return res;
    }
    tools::handle_tool_call(db, cap, name, args)
}

/// Process a full JSON-RPC 2.0 MCP request (shared identically by stdio `statera mcp` & `POST /api/v3/mcp`).
pub fn handle_mcp_jsonrpc(db: &mut StateraDb, cap: &AgentCapability, req: &Value) -> Value {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {}, "resources": {} },
            "serverInfo": { "name": "statera-mcp", "version": env!("CARGO_PKG_VERSION") }
        }),
        "tools/list" => json!({ "tools": all_tool_definitions() }),
        "tools/call" => {
            if cap.revoked {
                json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: capability revoked" }] })
            } else {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                decision_inbox_tools::handle_decision_inbox_tool_call(db, cap, name, &args)
                    .or_else(|| prompt_commons_tools::handle_prompt_commons_tool_call(db, cap, name, &args))
                    .or_else(|| upgrades_tools::handle_upgrades_tool_call(db, cap, name, &args))
                    .or_else(|| workspace_studio_tools::handle_workspace_studio_tool_call(db, cap, name, &args))
                    .or_else(|| meeting_tools::handle_meeting_tool_call(db, cap, name, &args))
                    .or_else(|| onboarding_tools::handle_onboarding_tool_call(db, cap, name, &args))
                    .unwrap_or_else(|| tools::handle_tool_call(db, cap, name, &args))
            }
        }
        "resources/list" => {
            let mut val = ops_tools::mcp_resources_list();
            if let Some(arr) = val.get_mut("resources").and_then(Value::as_array_mut) {
                arr.push(json!({
                    "uri": "statera://skills/meeting-crm",
                    "name": "Meeting Intelligence & Wispr Flow Sync Playbook",
                    "mimeType": "text/markdown",
                    "description": "Zero-cloud Wispr Flow, VTT/SRT & call transcript sync guide for the optional meeting-crm plugin."
                }));
                arr.push(json!({
                    "uri": "statera://skills/agent-build-guide",
                    "name": "Build & Contribute Guide (Rust-Only, Lean 4, Ring-2 & Private GitHub)",
                    "mimeType": "text/markdown",
                    "description": "Authoritative engineering contract for AI agents building plugins, workflows, mini-apps, or Rust PRs for Statera."
                }));
            }
            val
        }
        "resources/read" => {
            if cap.revoked {
                json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: capability revoked" }] })
            } else {
                let uri = req
                    .get("params")
                    .and_then(|p| p.get("uri"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if uri == "statera://skills/meeting-crm" {
                    json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": statera_core::agent_manifest::RUNTIME_SKILL_MEETING_CRM }] })
                } else if uri == "statera://skills/agent-build-guide" || uri == "statera://skills/build-for-seva-hub" {
                    json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": statera_core::agent_manifest::render_agent_build_guide(env!("CARGO_PKG_VERSION"), statera_core::LEAN_THEOREMS) }] })
                } else {
                    ops_tools::mcp_resources_read(db, cap, uri)
                }
            }
        }
        "ping" => json!({}),
        m if m.starts_with("notifications/") => json!({}),
        _ => {
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("unsupported method: {method}") }
            });
        }
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Run the stdio JSON-RPC 2.0 MCP server until EOF.
pub fn run_mcp_stdio(
    db_path: &Path,
    max_auto_commit_minor: u64,
    allow_live_commit: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    let cap = default_agent_capability(max_auto_commit_minor, allow_live_commit);
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                writeln!(stdout, "{err}")?;
                stdout.flush()?;
                continue;
            }
        };
        if req.get("id").is_none() {
            continue;
        }
        let resp = handle_mcp_jsonrpc(&mut db, &cap, &req);
        writeln!(stdout, "{resp}")?;
        stdout.flush()?;
    }
    Ok(())
}

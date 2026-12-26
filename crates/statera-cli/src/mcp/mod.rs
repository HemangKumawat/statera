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
mod v016_tools;

pub use ops_tools::build_live_agent_manifest;
pub use tools::mcp_post_move_payload_hash;

use std::io::{self, BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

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
    list.extend(v016_tools::v016_tool_definitions());
    list
}

/// Map a `/json/2/` model name to the optional Ring-1 module required to query or mutate it.
/// Aligned 1-to-1 with `json2_ops::load_model_records` and `execute_json2_mutation`.
pub(crate) fn required_module_for_json2_model(model: &str) -> Option<&'static str> {
    match model {
        "pos.table" | "pos.menu_item" | "pos.session" => Some("hospitality-pos"),
        "reservations.booking" | "rental.reservation" => Some("reservations-host"),
        "delivery.order" => Some("delivery-aggregators"),
        "banquet.booking" => Some("banquet-events"),
        "team.shift" => Some("team-hr-de"),
        "omarchy.workflow" => Some("omarchy-workflows"),
        "subscription.contract" => Some("compliance-estate"),
        "crm.contact" | "res.partner" | "crm.opportunity" | "crm.lead" => Some("inbox-crm"),
        "fleet.vehicle" | "repair.order" => Some("projects-field"),
        _ => None,
    }
}

/// Exhaustive Ring-1 gate classification for every `statera_*` MCP tool.
/// Fails CLOSED (`Unknown`) so newly added tools cannot silently bypass vertical isolation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum McpToolGate {
    Core,
    AnyOf(&'static [&'static str]),
    Unknown,
}

fn classify_mcp_tool(tool_name: &str) -> McpToolGate {
    match tool_name {
        // Ring-0 Core Ledger, Documents, Bank, Verification, Discovery & Meta-Control
        "statera_describe" | "statera_verify" | "statera_doctor" | "statera_capabilities"
        | "statera_query" | "statera_mutate_custom" | "statera_modules" | "statera_notes"
        | "statera_trial_balance" | "statera_list_orders" | "statera_doc_search"
        | "statera_doc_list" | "statera_doc_ingest" | "statera_docs_reclassify"
        | "statera_intake" | "statera_bank_transactions" | "statera_bank_rail_connect"
        | "statera_vendor_bill_create" | "statera_company_letterhead_update"
        | "statera_ai_provider_configure" | "statera_check_policy" | "statera_post_move"
        | "statera_ota_manager" | "statera_adaptive_surface" | "statera_bank_import_csv"
        | "statera_bank_import_camt" | "statera_einvoice_import" | "statera_mahnung_issue"
        | "statera_search" | "statera_openui_save" => McpToolGate::Core,

        // Ring-1 Inbox, Calm Mail, OpenWA & CRM Pipeline (12 tools)
        "statera_list_contacts" | "statera_list_opportunities" | "statera_convert_deal_to_order"
        | "statera_list_inbox" | "statera_inbox_snippet_create" | "statera_inbox_snippet_list"
        | "statera_calm_mail_retriage" | "statera_openwa_connect" | "statera_openwa_ingest"
        | "statera_email_setup" | "statera_email_status" | "statera_email_ingest_batch" => {
            McpToolGate::AnyOf(&["inbox-crm"])
        }

        // Ring-1 Governance, Commons, Upgrades, Workspace & Meetings
        "statera_raise_decision" | "statera_list_decisions" | "statera_await_decision" => {
            McpToolGate::AnyOf(&["decision-inbox"])
        }
        "statera_prompts_list" | "statera_prompts_submit" | "statera_prompts_distribute"
        | "statera_prompts_complete" | "statera_prompts_donor_config" => {
            McpToolGate::AnyOf(&["prompt-commons"])
        }
        "statera_upgrades_list" | "statera_upgrades_propose" | "statera_upgrades_promote"
        | "statera_upgrades_link_github" | "statera_upgrades_poll_create"
        | "statera_upgrades_poll_vote" | "statera_upgrades_apply_migration" => {
            McpToolGate::AnyOf(&["upgrade-consolidation"])
        }
        "statera_workspace_overview" | "statera_workspace_tools_list"
        | "statera_workspace_steward_enroll" | "statera_workspace_drive_guide" => {
            McpToolGate::AnyOf(&["workspace-studio"])
        }
        "statera_meeting_overview" | "statera_meeting_list" | "statera_meeting_get"
        | "statera_meeting_ingest" | "statera_meeting_ask" | "statera_meeting_promises" => {
            McpToolGate::AnyOf(&["meeting-crm"])
        }

        // Ring-1 Verticals, Operations & Edge
        "statera_blackbox_reports" => McpToolGate::AnyOf(&["voice-blackbox"]),
        "statera_sentiment" | "statera_web_presence" => McpToolGate::AnyOf(&["reputation-reach"]),
        "statera_social_autopilot" => McpToolGate::AnyOf(&["social-autopilot"]),
        "statera_science_lab" => McpToolGate::AnyOf(&["science-lab-ops"]),
        "statera_edge_ops" | "statera_edge_tuning" => McpToolGate::AnyOf(&["venue-edge-ops"]),
        "statera_staff_diagnostics" => McpToolGate::AnyOf(&["team-hr-de", "venue-edge-ops"]),
        "statera_ngo" => McpToolGate::AnyOf(&[
            "ngo-funds-grants", "ngo-courses-zpp", "ngo-outreach-chapters",
            "ngo-social-syndicator", "ngo-ads-studio", "ngo-watch-knowledge",
        ]),
        "statera_pos_status" | "statera_list_vouchers" => McpToolGate::AnyOf(&["hospitality-pos"]),
        "statera_list_reservations" | "statera_reservations_sync" | "statera_reservations_import_csv" => {
            McpToolGate::AnyOf(&["reservations-host"])
        }
        "statera_workflows" => McpToolGate::AnyOf(&["omarchy-workflows"]),
        "statera_fifo_valuation" => McpToolGate::AnyOf(&["inventory-mrp"]),
        "statera_cash_roas" | "statera_capi_outbox" | "statera_list_workflows" => {
            McpToolGate::AnyOf(&["growth-automation"])
        }
        "statera_project_task_create" | "statera_project_task_list" => {
            McpToolGate::AnyOf(&["projects-field"])
        }
        "statera_list_subscriptions" => McpToolGate::AnyOf(&["compliance-estate"]),
        _ => McpToolGate::Unknown,
    }
}

/// Exact 1-to-1 allowlist of Core MCP tools permitted for `Role::AiAgent` (`tools/list` AND `tools/call`).
fn ai_agent_tool_allowed(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "statera_describe"
            | "statera_verify"
            | "statera_query"
            | "statera_trial_balance"
            | "statera_list_orders"
            | "statera_doc_list"
            | "statera_bank_transactions"
            | "statera_check_policy"
            | "statera_adaptive_surface"
    )
}

fn check_mcp_tool_module_gate(db: &StateraDb, cap: &AgentCapability, name: &str, args: &Value) -> Option<Value> {
    let cid = args
        .get("company_id")
        .and_then(Value::as_u64)
        .or_else(|| cap.allowed_companies.first().copied())
        .unwrap_or(1);
    if !cap.allowed_companies.contains(&cid) {
        return Some(json!({
            "isError": true,
            "content": [{ "type": "text", "text": format!("Authorization guard: company #{cid} is outside capability scope") }]
        }));
    }
    let gate = classify_mcp_tool(name);
    if cap.effective_role == Some(statera_core::banking::Role::AiAgent)
        && (!matches!(gate, McpToolGate::Core) || !ai_agent_tool_allowed(name))
    {
        return Some(json!({
            "isError": true,
            "content": [{ "type": "text", "text": format!("Authorization guard: AiAgent role is restricted to read-only core tools; '{name}' denied") }]
        }));
    }
    match gate {
        McpToolGate::Core => None,
        McpToolGate::Unknown => Some(json!({
            "isError": true,
            "content": [{ "type": "text", "text": format!("Unknown or unclassified MCP tool '{name}' denied") }]
        })),
        McpToolGate::AnyOf(reqs) => {
            let enabled = db.list_company_modules(cid).map(|m| m.enabled_ids).unwrap_or_default();
            if reqs.iter().any(|r| enabled.iter().any(|e| e == r)) {
                None
            } else {
                Some(json!({
                    "isError": true,
                    "content": [{ "type": "text", "text": format!("Module disabled: MCP tool '{name}' requires one of {reqs:?} to be enabled for company #{cid}") }]
                }))
            }
        }
    }
}

fn resolve_effective_mcp_fiscal_mode(db: &StateraDb, explicit: Option<FiscalMode>) -> FiscalMode {
    if db.is_latched_de_prod().unwrap_or(true) {
        return FiscalMode::DeProd;
    }
    if let Some(m) = explicit {
        return m;
    }
    if std::env::var("STATERA_FISCAL_MODE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("dev_sandbox")) {
        FiscalMode::DevSandbox
    } else {
        FiscalMode::DeProd
    }
}

/// Dispatch a single MCP `tools/call` invocation with explicit `FiscalMode`.
pub fn dispatch_mcp_tool_call_with_mode(
    db: &mut StateraDb,
    cap: &AgentCapability,
    fiscal_mode: Option<FiscalMode>,
    name: &str,
    args: &Value,
) -> Value {
    if cap.revoked {
        return json!({ "isError": true, "content": [{ "type": "text", "text": "Authorization guard: capability revoked" }] });
    }
    if let Some(blocked) = check_mcp_tool_module_gate(db, cap, name, args) {
        return blocked;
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
    let eff_mode = resolve_effective_mcp_fiscal_mode(db, fiscal_mode);
    if let Some(res) = v016_tools::handle_v016_tool_call(db, cap, name, args) {
        return res;
    }
    if let Some(res) = onboarding_tools::handle_onboarding_tool_call(db, cap, eff_mode, name, args) {
        return res;
    }
    tools::handle_tool_call(db, cap, eff_mode, name, args)
}

/// Dispatch a single MCP `tools/call` invocation (exposed for integration testing).
pub fn dispatch_mcp_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Value {
    dispatch_mcp_tool_call_with_mode(db, cap, None, name, args)
}

/// Filter MCP tool definitions by the active company's enabled modules (strict fail-closed).
pub(crate) fn filtered_tool_definitions(db: &StateraDb, company_id: u64) -> Vec<Value> {
    let enabled = db.list_company_modules(company_id).map(|m| m.enabled_ids).unwrap_or_default();
    all_tool_definitions()
        .into_iter()
        .filter(|tool| {
            let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
            match classify_mcp_tool(name) {
                McpToolGate::Core => true,
                McpToolGate::AnyOf(reqs) => reqs.iter().any(|r| enabled.iter().any(|e| e == r)),
                McpToolGate::Unknown => false,
            }
        })
        .collect()
}

/// Process a full JSON-RPC 2.0 MCP request with explicit `FiscalMode`.
pub fn handle_mcp_jsonrpc_with_mode(
    db: &mut StateraDb,
    cap: &AgentCapability,
    fiscal_mode: Option<FiscalMode>,
    req: &Value,
) -> Value {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {}, "resources": {} },
            "serverInfo": { "name": "statera-mcp", "version": statera_core::ota_update::compiled_release_version() }
        }),
        "tools/list" => {
            let cid = cap.allowed_companies.first().copied().unwrap_or(1);
            let mut tools = filtered_tool_definitions(db, cid);
            if cap.effective_role == Some(statera_core::banking::Role::AiAgent) {
                tools.retain(|t| t.get("name").and_then(Value::as_str).is_some_and(|n| matches!(classify_mcp_tool(n), McpToolGate::Core) && ai_agent_tool_allowed(n)));
            }
            json!({ "tools": tools })
        }
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            dispatch_mcp_tool_call_with_mode(db, cap, fiscal_mode, name, &args)
        }
        "resources/list" => {
            let mut val = ops_tools::mcp_resources_list();
            let is_ai = cap.effective_role == Some(statera_core::banking::Role::AiAgent);
            let meeting_enabled = cap.allowed_companies.first().is_some_and(|&c| db.is_module_enabled(c, "meeting-crm").unwrap_or(false));
            if let Some(arr) = val.get_mut("resources").and_then(Value::as_array_mut) {
                if is_ai {
                    arr.retain(|r| !matches!(r.get("uri").and_then(Value::as_str), Some("statera://manifest" | "statera://doctor" | "statera://notes")));
                } else if meeting_enabled {
                    arr.push(json!({
                        "uri": "statera://skills/meeting-crm",
                        "name": "Meeting Intelligence & Wispr Flow Sync Playbook",
                        "mimeType": "text/markdown",
                        "description": "Zero-cloud Wispr Flow, VTT/SRT & call transcript sync guide for the optional meeting-crm plugin."
                    }));
                }
                arr.push(json!({
                    "uri": "statera://skills/agent-build-guide",
                    "name": "Build & Contribute Guide (Rust-Only, Formally Verified, Modular Extensions & Private GitHub)",
                    "mimeType": "text/markdown",
                    "description": "Authoritative engineering contract for AI agents building plugins, workflows, mini-apps, or Rust PRs for Statera."
                }));
            }
            val
        }
        "resources/read" => {
            if cap.revoked {
                json!({ "isError": true, "content": [{ "type": "text", "text": "Authorization guard: capability revoked" }] })
            } else {
                let uri = req
                    .get("params")
                    .and_then(|p| p.get("uri"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if uri == "statera://skills/meeting-crm" {
                    let is_ai = cap.effective_role == Some(statera_core::banking::Role::AiAgent);
                    let meeting_enabled = cap.allowed_companies.first().is_some_and(|&c| db.is_module_enabled(c, "meeting-crm").unwrap_or(false));
                    if is_ai || !meeting_enabled {
                        json!({ "isError": true, "error": "Forbidden: statera://skills/meeting-crm requires an authorized human role and enabled meeting-crm module" })
                    } else {
                        json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": statera_core::agent_manifest::RUNTIME_SKILL_MEETING_CRM }] })
                    }
                } else if uri == "statera://skills/agent-build-guide" {
                    json!({ "contents": [{ "uri": uri, "mimeType": "text/markdown", "text": statera_core::agent_manifest::render_agent_build_guide(statera_core::ota_update::compiled_release_version(), statera_core::LEAN_THEOREMS) }] })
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

/// Process a full JSON-RPC 2.0 MCP request (shared identically by stdio `statera mcp` & tests).
pub fn handle_mcp_jsonrpc(db: &mut StateraDb, cap: &AgentCapability, req: &Value) -> Value {
    handle_mcp_jsonrpc_with_mode(db, cap, None, req)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mcp_tool_is_explicitly_classified_and_unknown_fails_closed() {
        let defs = all_tool_definitions();
        assert_eq!(defs.len(), 89, "expected 89 MCP tools");
        for def in defs {
            let name = def.get("name").and_then(Value::as_str).unwrap_or("");
            assert_ne!(
                classify_mcp_tool(name),
                McpToolGate::Unknown,
                "MCP tool '{name}' is missing explicit core/module classification"
            );
        }
        assert_eq!(classify_mcp_tool("statera_unregistered_future_tool"), McpToolGate::Unknown);
    }
}

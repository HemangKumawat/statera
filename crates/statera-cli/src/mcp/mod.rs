//! Live stdio Model Context Protocol (MCP 2024-11-05) server for Statera.
//!
//! Every write call is gated by `statera_core::agent_gate::evaluate_agent_action`
//! (`proof/AgentGate.lean`), server-minted step-up co-sign tokens (`D7`), and transactional
//! idempotency (`proof/Idempotency.lean`).

mod tools;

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
    }
}

/// Dispatch a single MCP `tools/call` invocation (exposed for integration testing).
pub fn dispatch_mcp_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Value {
    tools::handle_tool_call(db, cap, name, args)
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
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        if id.is_none() {
            continue;
        }
        let resp_result = match method {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "statera-mcp", "version": env!("CARGO_PKG_VERSION") }
            }),
            "tools/list" => json!({ "tools": tools::tool_definitions() }),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                tools::handle_tool_call(&mut db, &cap, name, &args)
            }
            _ => json!({ "error": format!("unsupported method: {method}") }),
        };
        let resp = json!({
            "jsonrpc": "2.0",
            "id": id.unwrap_or(Value::Null),
            "result": resp_result
        });
        writeln!(stdout, "{resp}")?;
        stdout.flush()?;
    }
    Ok(())
}

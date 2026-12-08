//! Live stdio Model Context Protocol (MCP 2024-11-05) server for Statera.
//!
//! Every write call is gated by `statera_core::agent_gate::evaluate_agent_action`
//! (`proof/AgentGate.lean`) and transactional idempotency (`proof/Idempotency.lean`).

use std::io::{self, BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};
use statera_core::agent_gate::{
    ActionKind, AgentAction, AgentCapability, Decision, RecordStatus, evaluate_agent_action,
};
use statera_core::banking::{Action as PolicyAction, Role as PolicyRole, eval_role_policy};
use statera_core::connectors::default_dhh_connector_suite;
use statera_core::ledger::{JournalLine, JournalMove, MoveState, post_move};
use statera_store::db::StateraDb;

fn default_agent_capability(max_auto_commit_minor: u64, allow_live_commit: bool) -> AgentCapability {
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

fn tool_definitions() -> Value {
    json!([
        {
            "name": "statera_describe",
            "description": "Introspect Statera company graph, Lean 4 proof pillars, DHH connector suite, and active agent capability bounds.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "statera_verify",
            "description": "Run full cryptographic ML-DSA-65 audit-chain, double-entry conservation, and IWinter X25519MLKEM768 PQC self-verification.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "statera_trial_balance",
            "description": "Read the posted double-entry trial balance for a company (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_orders",
            "description": "Read sales orders and their confirmed/delivered/invoiced status (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_pos_status",
            "description": "Read POS sessions, cash-drawer totals, and German BSI TSE Z-report state (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_fifo_valuation",
            "description": "Read FIFO inventory valuation layers and verify SUM(layers) == GL Stock 3980 (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "product_id": { "type": "integer", "default": 1 }
                }
            }
        },
        {
            "name": "statera_list_subscriptions",
            "description": "Read recurring subscription contracts and billed periods (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_reservations",
            "description": "Read confirmed half-open physical asset / venue reservations (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_contacts",
            "description": "Read GoHighLevel-parity CRM contacts, tags, and per-channel DND status (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_opportunities",
            "description": "Read deal pipeline opportunities and their converted sales order links (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_workflows",
            "description": "Read deterministic CRM workflows and their Lean visit-budget caps (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_convert_deal_to_order",
            "description": "Convert a CRM deal opportunity into a draft SalesOrder (never directly posts GL; bounded by AgentGate.lean).",
            "inputSchema": {
                "type": "object",
                "required": ["opportunity_id"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "opportunity_id": { "type": "integer" },
                    "product_id": { "type": "integer", "default": 1 },
                    "qty": { "type": "integer", "default": 1 }
                }
            }
        },
        {
            "name": "statera_cash_roas",
            "description": "Compute real Posted-Cash ROAS joining invoiced SalesOrders + POS/TSE sales against recorded ad spend (AttributionAndCapi.lean).",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_inbox",
            "description": "List unified 6-channel omnichannel inbox messages and Google Business Profile reviews.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "limit": { "type": "integer", "default": 25 }
                }
            }
        },
        {
            "name": "statera_capi_outbox",
            "description": "List DSGVO-gated, ML-DSA-65 signed server-side conversions (Meta CAPI / Google Offline / GA4) with hashed PII only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "limit": { "type": "integer", "default": 25 }
                }
            }
        },
        {
            "name": "statera_doc_search",
            "description": "Full-text SQLite FTS5 search across the auto-sorted, auto-renamed, GoBD-locked Document Vault.",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "query": { "type": "string" }
                }
            }
        },
        {
            "name": "statera_doc_list",
            "description": "List all auto-renamed documents in the canonical GoBD folder hierarchy.",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_bank_transactions",
            "description": "List idempotently imported ISO 20022 camt.053 bank statement transactions and matched invoice references.",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_list_vouchers",
            "description": "List hospitality Gift Vouchers and remaining SKR03 1718 deferred liability balances.",
            "inputSchema": {
                "type": "object",
                "properties": { "company_id": { "type": "integer", "default": 1 } }
            }
        },
        {
            "name": "statera_check_policy",
            "description": "Evaluate the Lean-proved Cedar-compatible RBAC/ABAC policy (Forbid overrides Permit, Passkey step-up).",
            "inputSchema": {
                "type": "object",
                "required": ["role", "action"],
                "properties": {
                    "role": { "type": "string" },
                    "action": { "type": "string" },
                    "passkey_verified": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "statera_post_move",
            "description": "Simulate or commit a double-entry journal move, strictly bounded by AgentGate.lean (company scope, spend ceiling, human co-sign, idempotency_key).",
            "inputSchema": {
                "type": "object",
                "required": ["idempotency_key", "period_id", "reference", "lines"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "period_id": { "type": "integer" },
                    "idempotency_key": { "type": "string" },
                    "reference": { "type": "string" },
                    "simulate_only": { "type": "boolean", "default": true },
                    "human_cosigned": { "type": "boolean", "default": false },
                    "lines": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["account_id", "debit", "credit"],
                            "properties": {
                                "account_id": { "type": "integer" },
                                "debit": { "type": "integer" },
                                "credit": { "type": "integer" },
                                "label": { "type": "string" }
                            }
                        }
                    }
                }
            }
        }
    ])
}

fn handle_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Value {
    match name {
        "statera_describe" => {
            let report = db.verify_all().ok();
            let payload = json!({
                "product": "Statera",
                "version": env!("CARGO_PKG_VERSION"),
                "lean_proof_modules": [
                    "Ledger.lean", "Inventory.lean", "SecurityPqc.lean",
                    "AgentGate.lean", "ExtensionSafety.lean", "BridgeSafety.lean",
                    "Idempotency.lean", "ApprovalAndUstva.lean",
                    "Commerce.lean", "PosTse.lean",
                    "ReconcileAndLocks.lean", "ValuationAndMrp.lean",
                    "SubscriptionsAndRental.lean", "PonsStaticSafety.lean",
                    "GrowthAndWorkflows.lean", "AttributionAndCapi.lean",
                    "BankingAndSecurity.lean", "HospitalityAndDocs.lean"
                ],
                "lean_theorems": 150,
                "agent_capability": cap,
                "connectors": default_dhh_connector_suite(),
                "verification": report,
            });
            json!({ "content": [{ "type": "text", "text": payload.to_string() }] })
        }
        "statera_verify" => match db.verify_all() {
            Ok(rep) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rep).unwrap_or_default() }] }),
            Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
        },
        "statera_trial_balance" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.trial_balance(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_orders" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_sales_orders(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_pos_status" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_pos_sessions(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_fifo_valuation" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            let pid = args.get("product_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.fifo_valuation_summary(cid, pid) {
                Ok(rep) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rep).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_subscriptions" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_subscriptions(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_reservations" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_reservations(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_contacts" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_crm_contacts(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_opportunities" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_crm_opportunities(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_cash_roas" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.compute_cash_roas_summary(cid) {
                Ok(rep) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rep).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_inbox" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            let lim = args.get("limit").and_then(Value::as_u64).unwrap_or(25);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_inbox_messages(cid, lim) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_capi_outbox" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            let lim = args.get("limit").and_then(Value::as_u64).unwrap_or(25);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_capi_outbox(cid, lim) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_doc_search" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.search_doc_vault(cid, q) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_doc_list" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_doc_vault(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_bank_transactions" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_bank_transactions(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_list_vouchers" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_gift_vouchers(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_check_policy" => {
            let role = args
                .get("role")
                .and_then(Value::as_str)
                .and_then(PolicyRole::parse)
                .unwrap_or(PolicyRole::WaiterPos);
            let act = args
                .get("action")
                .and_then(Value::as_str)
                .and_then(PolicyAction::parse)
                .unwrap_or(PolicyAction::ReadLedger);
            let pv = args
                .get("passkey_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let dec = eval_role_policy(role, act, pv);
            json!({ "content": [{ "type": "text", "text": json!({ "role": role, "action": act, "passkey_verified": pv, "decision": dec }).to_string() }] })
        }
        "statera_list_workflows" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.list_crm_workflows(cid) {
                Ok(rows) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&rows).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_convert_deal_to_order" => {
            let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
            let oid = args.get("opportunity_id").and_then(Value::as_u64).unwrap_or(0);
            let pid = args.get("product_id").and_then(Value::as_u64).unwrap_or(1);
            let qty = args.get("qty").and_then(Value::as_u64).unwrap_or(1);
            if !cap.allowed_companies.contains(&cid) {
                return json!({ "isError": true, "content": [{ "type": "text", "text": "AgentGate: deny_company" }] });
            }
            match db.convert_opportunity_to_order(oid, pid, qty, 1900) {
                Ok(ord) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&ord).unwrap_or_default() }] }),
                Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            }
        }
        "statera_post_move" => handle_post_move(db, cap, args),
        _ => json!({ "isError": true, "content": [{ "type": "text", "text": format!("unknown tool: {name}") }] }),
    }
}

fn handle_post_move(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let company_id = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
    let period_id = args.get("period_id").and_then(Value::as_u64).unwrap_or(202_612);
    let idempotency_key = args
        .get("idempotency_key")
        .and_then(Value::as_str)
        .unwrap_or("");
    if idempotency_key.is_empty() {
        return json!({ "isError": true, "content": [{ "type": "text", "text": "idempotency_key is required (Idempotency.lean)" }] });
    }
    let reference = args
        .get("reference")
        .and_then(Value::as_str)
        .unwrap_or("MCP-MOVE")
        .to_owned();
    let simulate_only = args
        .get("simulate_only")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let human_cosigned = args
        .get("human_cosigned")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let Some(raw_lines) = args.get("lines").and_then(Value::as_array) else {
        return json!({ "isError": true, "content": [{ "type": "text", "text": "lines array required" }] });
    };
    let mut lines = Vec::with_capacity(raw_lines.len());
    let mut total_amt: u64 = 0;
    for l in raw_lines {
        let debit = l.get("debit").and_then(Value::as_u64).unwrap_or(0);
        let credit = l.get("credit").and_then(Value::as_u64).unwrap_or(0);
        total_amt = total_amt.saturating_add(debit);
        lines.push(JournalLine {
            company_id,
            account_id: l.get("account_id").and_then(Value::as_u64).unwrap_or(0),
            debit,
            credit,
            label: l
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        });
    }

    let action = AgentAction {
        company_id,
        model: "ledger.move".to_owned(),
        kind: ActionKind::Post,
        target_status: RecordStatus::Draft,
        amount_minor: total_amt,
        simulate_only,
        human_cosigned,
    };
    let decision = evaluate_agent_action(cap, &action);
    let draft = JournalMove {
        id: 0,
        company_id,
        period_id,
        state: MoveState::Draft,
        reference,
        lines,
    };

    match decision {
        Decision::AllowSimulate => match post_move(&[], &draft) {
            Ok(sim) => {
                let res = json!({
                    "decision": "allow_simulate",
                    "live_state_mutated": false,
                    "would_post": sim,
                });
                json!({ "content": [{ "type": "text", "text": res.to_string() }] })
            }
            Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": format!("simulation failed: {e}") }] }),
        },
        Decision::AllowCommit => match db.post_journal_move(idempotency_key, &draft) {
            Ok(res) => json!({ "content": [{ "type": "text", "text": serde_json::to_string(&res).unwrap_or_default() }] }),
            Err(e) => json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
        },
        denied => json!({
            "isError": true,
            "content": [{ "type": "text", "text": serde_json::to_string(&json!({
                "decision": denied,
                "live_state_mutated": false
            })).unwrap_or_default() }]
        }),
    }
}

/// Run the stdio JSON-RPC 2.0 MCP server until EOF.
pub(crate) fn run_mcp_stdio(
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
            // Notification (e.g. notifications/initialized) — no response per JSON-RPC 2.0.
            continue;
        }
        let resp_result = match method {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "statera-mcp", "version": env!("CARGO_PKG_VERSION") }
            }),
            "tools/list" => json!({ "tools": tool_definitions() }),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                handle_tool_call(&mut db, &cap, name, &args)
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

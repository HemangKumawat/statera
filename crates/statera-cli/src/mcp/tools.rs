//! MCP tool schema definitions & company-scoped / server-stepup-gated handlers (`D7`).

use serde_json::{Value, json};
use statera_core::agent_gate::{
    ActionKind, AgentAction, AgentCapability, Decision, RecordStatus, evaluate_agent_action,
};
use statera_core::banking::{Action as PolicyAction, Role as PolicyRole, eval_role_policy};
use statera_core::connectors::default_dhh_connector_suite;
use statera_core::ledger::{JournalLine, JournalMove, MoveState, post_move};
use statera_pqc::sha3_256_hex;
use statera_store::db::StateraDb;
use statera_store::slice2::current_period_id;

pub(crate) fn tool_definitions() -> Value {
    json!([
        {
            "name": "statera_describe",
            "description": "Introspect Statera company graph, formal verification summary, connector suite, and active agent capability bounds.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "statera_verify",
            "description": "Run full cryptographic audit-chain, double-entry conservation, and transport security self-verification.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "statera_trial_balance",
            "description": "Read the posted double-entry trial balance for a company (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_list_orders",
            "description": "Read sales orders and their confirmed/delivered/invoiced status (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_pos_status",
            "description": "Read POS sessions, cash-drawer totals, and German BSI TSE Z-report state (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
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
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_list_reservations",
            "description": "Read confirmed half-open physical asset / venue reservations (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_list_contacts",
            "description": "Read CRM contacts, tags, and per-channel DND status (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_list_opportunities",
            "description": "Read deal pipeline opportunities and their converted sales order links (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_list_workflows",
            "description": "Read deterministic CRM workflows and their verified visit-budget caps (read-only).",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_convert_deal_to_order",
            "description": "Convert a company-scoped CRM deal opportunity into a draft SalesOrder.",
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
            "description": "Compute Posted-Cash ROAS joining invoiced SalesOrders + POS/TSE sales against ad spend.",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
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
            "description": "List DSGVO-gated, cryptographically signed server-side conversions with hashed PII only.",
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
            "description": "Full-text search across the GoBD Document Vault.",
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
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_bank_transactions",
            "description": "List idempotently imported ISO 20022 camt.053 bank statement transactions.",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_list_vouchers",
            "description": "List Gift Vouchers and remaining SKR03 1718 deferred liability balances.",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        },
        {
            "name": "statera_check_policy",
            "description": "Evaluate formally verified RBAC/ABAC access policy.",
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
            "description": "Simulate or commit a double-entry journal move bounded by verified spending limits. Commits above max_auto_commit_minor require a real server-minted stepup_token (client booleans are ignored).",
            "inputSchema": {
                "type": "object",
                "required": ["idempotency_key", "period_id", "reference", "lines"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "period_id": { "type": "integer" },
                    "idempotency_key": { "type": "string" },
                    "reference": { "type": "string" },
                    "simulate_only": { "type": "boolean", "default": true },
                    "stepup_token": { "type": "string" },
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

pub(crate) fn handle_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    fiscal_mode: statera_store::slice9::FiscalMode,
    name: &str,
    args: &Value,
) -> Value {
    match name {
        "statera_describe" => {
            let cid = match args.get("company_id").and_then(Value::as_u64) {
                Some(_) => match check_company(cap, args) { Ok(c) => c, Err(e) => return e },
                None => match cap.allowed_companies.first().copied() {
                    Some(c) if !cap.revoked => c,
                    _ => return err_text("Authorization guard: deny_company"),
                },
            };
            let report = match db.verify_company(cid) {
                Ok(r) => r,
                Err(e) => return err_text(format!("ledger verification failed: {e}")),
            };
            let payload = json!({
                "product": "Statera",
                "version": statera_core::ota_update::compiled_release_version(),
                "lean_proof_modules_count": statera_core::LEAN_PROOF_MODULES,
                "lean_theorems": statera_core::LEAN_THEOREMS,
                "verified_spec_kernels": statera_core::SYNTHESIZED_VERIFIED_SPECS,
                "agent_capability": cap,
                "connectors": default_dhh_connector_suite(),
                "verification": report,
            });
            json!({ "content": [{ "type": "text", "text": payload.to_string() }] })
        }
        "statera_verify" => {
            let cid = match args.get("company_id").and_then(Value::as_u64) {
                Some(_) => match check_company(cap, args) { Ok(c) => c, Err(e) => return e },
                None => match cap.allowed_companies.first().copied() {
                    Some(c) if !cap.revoked => c,
                    _ => return err_text("Authorization guard: deny_company"),
                },
            };
            match db.verify_company(cid) {
                Ok(rep) => ok_text(&rep),
                Err(e) => err_text(e.to_string()),
            }
        }
        "statera_trial_balance" => match check_mcp_action(db, cap, args, PolicyAction::ReadLedger, "trial balance") {
            Ok(cid) => db.trial_balance(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_list_orders" => match check_mcp_action(db, cap, args, PolicyAction::ReadLedger, "sales orders") {
            Ok(cid) => db.list_sales_orders(cid).map_or_else(|e| err_text(e.to_string()), |mut r| { if cap.effective_role == Some(PolicyRole::AiAgent) { r.iter_mut().for_each(crate::json2::redact_ai_order); } ok_text(&r) }),
            Err(e) => e,
        },
        "statera_pos_status" => match check_mcp_action(db, cap, args, PolicyAction::ReadLedger, "POS sessions") {
            Ok(cid) => db.list_pos_sessions(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_fifo_valuation" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "FIFO valuation") {
            Ok(cid) => {
                let pid = args.get("product_id").and_then(Value::as_u64).unwrap_or(1);
                db.fifo_valuation_summary(cid, pid)
                    .map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r))
            }
            Err(e) => e,
        },
        "statera_list_subscriptions" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "subscriptions") {
            Ok(cid) => db.list_subscriptions(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_list_reservations" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "reservations") {
            Ok(cid) => db.list_reservations(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_list_contacts" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "CRM contacts") {
            Ok(cid) => db.list_crm_contacts(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_list_opportunities" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "CRM opportunities") {
            Ok(cid) => db.list_crm_opportunities(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_cash_roas" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "cash ROAS") {
            Ok(cid) => db.compute_cash_roas_summary(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_list_inbox" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "inbox messages") {
            Ok(cid) => db.list_inbox_messages(cid, args.get("limit").and_then(Value::as_u64).unwrap_or(25))
                .map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_capi_outbox" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "CAPI conversion outbox") {
            Ok(cid) => db.list_capi_outbox(cid, args.get("limit").and_then(Value::as_u64).unwrap_or(25))
                .map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_doc_search" => if cap.effective_role == Some(PolicyRole::AiAgent) {
            err_text("Authorization guard: full-text GoBD document search requires a human ledger role")
        } else {
            match check_doc_pii_strip(db, cap, args) {
                Ok((cid, strip)) => db.search_doc_vault_filtered(cid, args.get("query").and_then(Value::as_str).unwrap_or(""), strip)
                    .map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
                Err(e) => e,
            }
        },
        "statera_doc_list" => match check_doc_pii_strip(db, cap, args) {
            Ok((cid, strip)) => db.list_doc_vault(cid).map_or_else(|e| err_text(e.to_string()), |mut r| {
                if strip { r.retain(|d| !statera_core::docvault::is_non_fiscal_restricted_doc_category(d.category.as_str())); }
                if cap.effective_role == Some(PolicyRole::AiAgent) { r.iter_mut().for_each(crate::json2::redact_ai_doc); }
                ok_text(&r)
            }),
            Err(e) => e,
        },
        "statera_bank_transactions" => match check_mcp_action(db, cap, args, PolicyAction::ReadLedger, "bank transactions") {
            Ok(cid) => db.list_bank_transactions(cid).map_or_else(|e| err_text(e.to_string()), |mut r| { if cap.effective_role == Some(PolicyRole::AiAgent) { r.iter_mut().for_each(crate::json2::redact_ai_bank_tx); } ok_text(&r) }),
            Err(e) => e,
        },
        "statera_list_vouchers" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "gift vouchers") {
            Ok(cid) => db.list_gift_vouchers(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_check_policy" => {
            let role = args.get("role").and_then(Value::as_str).and_then(PolicyRole::parse).unwrap_or(PolicyRole::WaiterPos);
            let act = args.get("action").and_then(Value::as_str).and_then(PolicyAction::parse).unwrap_or(PolicyAction::ReadLedger);
            let pv = args.get("passkey_verified").and_then(Value::as_bool).unwrap_or(false);
            ok_text(&json!({ "role": role, "action": act, "passkey_verified": pv, "decision": eval_role_policy(role, act, pv) }))
        }
        "statera_list_workflows" => match check_mcp_action(db, cap, args, PolicyAction::ExportPii, "workflows") {
            Ok(cid) => db.list_crm_workflows(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            Err(e) => e,
        },
        "statera_convert_deal_to_order" => {
            if !cap.allow_live_commit { return err_text("Authorization guard: deny_commit_disabled"); }
            match check_mcp_action(db, cap, args, PolicyAction::MutateLedger, "deal conversion") {
                Ok(cid) => {
                    let oid = args.get("opportunity_id").and_then(Value::as_u64).unwrap_or(0);
                    let pid = args.get("product_id").and_then(Value::as_u64).unwrap_or(1);
                    let qty = args.get("qty").and_then(Value::as_u64).unwrap_or(1);
                    db.convert_opportunity_to_order_for_company(cid, oid, pid, qty, 1900)
                        .map_or_else(|e| err_text(e.to_string()), |ord| ok_text(&ord))
                }
                Err(e) => e,
            }
        }
        "statera_post_move" => handle_post_move(db, cap, args),
        other => super::ops_tools::handle_extra_tool_call(db, cap, fiscal_mode, other, args)
            .unwrap_or_else(|| err_text(format!("unknown tool: {other}"))),
    }
}

fn check_mcp_action(db: &StateraDb, cap: &AgentCapability, args: &Value, act: PolicyAction, what: &str) -> Result<u64, Value> {
    let cid = check_company(cap, args)?;
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if eval_role_policy(r, act, false) != statera_core::banking::PolicyDecision::Allow => {
            Err(err_text(format!("Forbidden: role lacks {act:?} permission for {what}")))
        }
        Err(e) => Err(err_text(e)),
        _ => Ok(cid),
    }
}

fn check_doc_pii_strip(db: &StateraDb, cap: &AgentCapability, args: &Value) -> Result<(u64, bool), Value> {
    let cid = check_company(cap, args)?;
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) => Ok((cid, eval_role_policy(r, PolicyAction::ExportPii, false) != statera_core::banking::PolicyDecision::Allow)),
        Ok(None) => Ok((cid, false)),
        Err(e) => Err(err_text(e)),
    }
}

/// Deterministic canonical-JSON payload hash bound to server-minted `mcp_post_move` step-up tokens,
/// committing unambiguously to company, period, `idempotency_key`, reference, AND every journal line (injection-free).
pub fn mcp_post_move_payload_hash(
    company_id: u64,
    period_id: u64,
    idempotency_key: &str,
    reference: &str,
    lines: &[JournalLine],
) -> String {
    let line_tuples: Vec<Value> = lines
        .iter()
        .map(|l| json!([l.account_id, l.debit, l.credit, l.label.trim()]))
        .collect();
    let canonical = json!({
        "action": "mcp_post_move",
        "company_id": company_id,
        "period_id": period_id,
        "idempotency_key": idempotency_key,
        "reference": reference,
        "lines": line_tuples,
    });
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    sha3_256_hex(&bytes)
}

fn handle_post_move(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let company_id = args.get("company_id").and_then(Value::as_u64).or_else(|| cap.allowed_companies.first().copied()).unwrap_or(1);
    let period_id = args.get("period_id").and_then(Value::as_u64).unwrap_or_else(current_period_id);
    let idempotency_key = args.get("idempotency_key").and_then(Value::as_str).unwrap_or("");
    if idempotency_key.is_empty() {
        return err_text("idempotency_key is required for replay-safe ledger posting");
    }
    let reserved_prefixes = [
        "pos:", "asset:", "sub:", "proposal:", "voucher.", "camt053:",
        "inv:", "order:", "credit-note:", "bank:", "paywh:", "delivery:",
    ];
    if reserved_prefixes.iter().any(|p| idempotency_key.starts_with(p)) {
        return err_text("idempotency_key uses a reserved internal ledger prefix");
    }
    let reference = args.get("reference").and_then(Value::as_str).unwrap_or("MCP-MOVE").to_owned();
    let simulate_only = args.get("simulate_only").and_then(Value::as_bool).unwrap_or(true);
    let required_action = if simulate_only { PolicyAction::ReadLedger } else { PolicyAction::MutateLedger };
    if let Err(resp) = check_mcp_action(db, cap, args, required_action, "statera_post_move") {
        return resp;
    }
    let Some(raw_lines) = args.get("lines").and_then(Value::as_array) else {
        return err_text("lines array required");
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
            label: l.get("label").and_then(Value::as_str).unwrap_or("").to_owned(),
        });
    }
    // D7: Client-supplied `"human_cosigned": true` is IGNORED! Only a valid, single-use
    // server-minted `stepup_token` bound to the full lines + reference hash unlocks human co-sign.
    let payload_hash = mcp_post_move_payload_hash(company_id, period_id, idempotency_key, &reference, &lines);
    let expected_caller = cap.agent_id.strip_prefix("http-mcp:");
    let human_cosigned = if !simulate_only && total_amt > cap.max_auto_commit_minor {
        match args.get("stepup_token").and_then(Value::as_str) {
            Some(tok) if !tok.trim().is_empty() => match db.consume_stepup_token_for_company(tok, expected_caller, company_id, "mcp_post_move", &payload_hash) {
                Ok(v) => v,
                Err(e) => return err_text(format!("step-up verification failed: {e}")),
            },
            _ => false,
        }
    } else {
        false
    };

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
            Ok(sim) => ok_text(&json!({
                "decision": "allow_simulate",
                "live_state_mutated": false,
                "would_post": sim,
            })),
            Err(e) => err_text(format!("simulation failed: {e}")),
        },
        Decision::AllowCommit => match db.post_journal_move(idempotency_key, &draft) {
            Ok(res) => ok_text(&res),
            Err(e) => err_text(e.to_string()),
        },
        denied => err_text(
            serde_json::to_string(&json!({
                "decision": denied,
                "live_state_mutated": false,
                "required_stepup_action": "mcp_post_move",
                "payload_hash": payload_hash,
            }))
            .unwrap_or_default(),
        ),
    }
}

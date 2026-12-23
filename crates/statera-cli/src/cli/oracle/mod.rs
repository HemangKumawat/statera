//! Live Rust-vs-Lean 4 direct-import differential oracle runner (`D14`).
//!
//! Runs `LEAN_PATH=<proof_dir>/.build lean --run <oracle_path>` against all 48 directly imported
//! kernel-checked Lean 4 proof modules (zero hand-copied mirror predicates).

mod cases_phase3;
mod cases_phase4;
mod cases_phase5;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use statera_core::agent_gate::{
    ActionKind, AgentAction, AgentCapability, Decision, RecordStatus, evaluate_agent_action,
};
use statera_core::attribution::{CapiInput, can_send_inbox_reply, compute_roas_bps, evaluate_capi_dispatch};
use statera_core::banking::{
    PolicyDecision, SepaBatchOutcome, check_passkey_sign_count, eval_cedar, evaluate_sepa_batch,
};
use statera_core::commerce::{OrderOutcome, OrderState, SalesOrder, invoice_order};
use statera_core::docvault::{
    DocIngestOutcome, DocMutation, DocMutationOutcome, evaluate_doc_ingest, evaluate_doc_mutation,
};
use statera_core::extensions::{
    BridgeCall, BridgeOp, BridgeVerdict, ExtensionManifest, ExtensionVerdict, PluginCap,
    check_bridge_call, check_extension,
};
use statera_core::growth::{
    DndStatus, EnrollStepOutcome, SendDecision, SendPolicyInput, SendPurpose as CrmPurpose,
    SnapshotOutcome, check_snapshot_version, eval_goto_step, evaluate_send_intent,
};
use statera_core::hospitality::{DiningMode, VoucherRedeemOutcome, hospitality_vat_bps, redeem_voucher};
use statera_core::idempotency::{
    ApplyOutcome, InvoiceLine, classify_external_command, summarize_de_invoice,
};
use statera_core::inventory::{StockError, StockMove, StockMoveState, TwoLocState, finalize_move};
use statera_core::ledger::{JournalLine, JournalMove, MoveState, PostError, post_move};
use statera_core::operations::{BookOutcome, Reservation, confirm_reservation};
use statera_core::pons_inspect::{Json2AuthDecision, check_json2_auth};
use statera_core::pos::{
    PaymentMethod, PosOutcome, PosReceiptInput, PosSession, SessionState, record_sale,
};
use statera_core::reconcile::{
    JournalKind, LockDates as CoreLockDates, LockDecision, ReconcileOutcome, ReconcileState,
    apply_partial_match, check_post_date, straight_line_schedule,
};
use statera_core::security::{BackupCipher, CryptoProfile, SigAlg, TlsKem, admit_crypto_profile};
use statera_core::transports::{
    PaymentEventKind, decide_dag_step, decide_outbox_dispatch, evaluate_payment_webhook,
};
use statera_core::valuation::{
    ValOutcome, ValuationLayer, ValuationState, issue_from_head_layer,
};

fn build_differential_cases() -> Vec<(String, String)> {
    vec![
        (
            "ledger|1|0|0|1|1|11900|11900".to_owned(),
            match post_move(
                &[],
                &JournalMove {
                    id: 1,
                    company_id: 1,
                    period_id: 1,
                    state: MoveState::Draft,
                    reference: String::new(),
                    lines: vec![
                        JournalLine { company_id: 1, account_id: 1200, debit: 11_900, credit: 0, label: String::new() },
                        JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 11_900, label: String::new() },
                    ],
                },
            ) {
                Ok(_) => "ok".to_owned(),
                Err(_) => "err".to_owned(),
            },
        ),
        (
            "ledger|1|0|0|1|1|11900|11899".to_owned(),
            match post_move(
                &[],
                &JournalMove {
                    id: 1,
                    company_id: 1,
                    period_id: 1,
                    state: MoveState::Draft,
                    reference: String::new(),
                    lines: vec![
                        JournalLine { company_id: 1, account_id: 1200, debit: 11_900, credit: 0, label: String::new() },
                        JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 11_899, label: String::new() },
                    ],
                },
            ) {
                Err(PostError::Unbalanced) => "unbalanced".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "stock|1|55|10|20|1|1|50".to_owned(),
            match finalize_move(
                TwoLocState { company_id: 1, src_loc: 10, dest_loc: 20, src_qty: 50, dest_qty: 0 },
                &StockMove { id: 1, company_id: 1, product_id: 1, src_loc: 10, dest_loc: 20, qty: 55, state: StockMoveState::Assigned },
            ) {
                Err(StockError::InsufficientStock) => "insufficient_stock".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "agent|0|1|1|0|0|1|0|75000|50000".to_owned(),
            match evaluate_agent_action(
                &AgentCapability {
                    agent_id: "a".to_owned(),
                    revoked: false,
                    allowed_companies: vec![1],
                    allowed_models: vec!["m".to_owned()],
                    max_auto_commit_minor: 50_000,
                    allow_live_commit: true,
                    effective_role: None,
                },
                &AgentAction {
                    company_id: 1,
                    model: "m".to_owned(),
                    kind: ActionKind::Post,
                    target_status: RecordStatus::Draft,
                    amount_minor: 75_000,
                    simulate_only: false,
                    human_cosigned: false,
                },
            ) {
                Decision::DenyNeedsHumanCosign => "deny_needs_human_cosign".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "idem|1|1".to_owned(),
            match classify_external_command(true, true) {
                ApplyOutcome::DuplicateNoop => "duplicate_noop".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "vat|10000|1000|500".to_owned(),
            {
                let s = summarize_de_invoice(&[
                    InvoiceLine { description: "a".to_owned(), net_minor: 10_000, rate_bps: 1900 },
                    InvoiceLine { description: "b".to_owned(), net_minor: 1_000, rate_bps: 700 },
                    InvoiceLine { description: "c".to_owned(), net_minor: 500, rate_bps: 0 },
                ]);
                format!("{},{},{}", s.vat_19, s.vat_7, s.gross_total)
            },
        ),
        ("webhook|0|0".to_owned(), cases_phase5::rust_live_webhook_bad_hmac()),
        ("ustva|19000|700|9500|0".to_owned(), cases_phase5::rust_live_ustva_check()),
        (
            "commerce|0|0".to_owned(),
            match invoice_order(&SalesOrder {
                id: 1, company_id: 1, state: OrderState::Draft, ordered_qty: 2,
                gross_total_minor: 1000, delivered: false, invoiced: false, invoice_count: 0, delivery_count: 0,
            })
            .1
            {
                OrderOutcome::RejectedNotConfirmed => "rejected_not_confirmed".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "pos|1|1|0|1190".to_owned(),
            match record_sale(
                &PosSession {
                    id: 1, state: SessionState::Opened, opening_cash_minor: 0,
                    cash_sales_minor: 0, card_sales_minor: 0, z_report_posted: false, z_report_count: 0,
                },
                &PosReceiptInput {
                    amount_minor: 1_190, method: PaymentMethod::Cash, is_german_fiscal: true, tse: None,
                },
            )
            .1
            {
                PosOutcome::RejectedMissingBsiTse => "rejected_missing_bsi_tse".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "lock|20251231|20261130|20251231|20261115|1".to_owned(),
            match check_post_date(
                CoreLockDates {
                    fiscalyear_lock: 20_251_231, tax_lock: 20_261_130,
                    sale_lock: 0, purchase_lock: 0, hard_lock: 20_251_231,
                },
                20_261_115,
                JournalKind::General,
                true,
            ) {
                LockDecision::RejectedTaxLock => "rejected_tax_lock".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "reconcile|10000|10000|4000|1".to_owned(),
            match apply_partial_match(
                &ReconcileState {
                    bank_open_minor: 10_000, invoice_open_minor: 10_000, partials: Vec::new(), next_id: 1,
                },
                1, 1, 4_000, true,
            )
            .1
            {
                ReconcileOutcome::RejectedProviderMustMatchFull => "rejected_provider_must_match_full".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "deprec|100000|3".to_owned(),
            {
                let sc = straight_line_schedule(100_000, 3);
                format!("{},{}", sc[0], sc[sc.len() - 1])
            },
        ),
        (
            "fifo|10|50000|4".to_owned(),
            {
                let st = ValuationState {
                    layers: vec![ValuationLayer { layer_id: 1, company_id: 1, rem_qty: 10, rem_val_minor: 50_000 }],
                    gl_stock_val_minor: 50_000,
                };
                let (next, tv, o) = issue_from_head_layer(&st, 1, 4);
                if o == ValOutcome::Applied {
                    format!("applied,{tv},{}", next.gl_stock_val_minor)
                } else {
                    "other".to_owned()
                }
            },
        ),
        (
            "rental|1000|2000|2000|3000".to_owned(),
            match confirm_reservation(
                &[Reservation { company_id: 1, asset_id: 1, start_ms: 1_000, end_ms: 2_000 }],
                Reservation { company_id: 1, asset_id: 1, start_ms: 2_000, end_ms: 3_000 },
            )
            .1
            {
                BookOutcome::Confirmed => "confirmed".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "json2|1|1|1".to_owned(),
            match check_json2_auth(true, true, true) {
                Json2AuthDecision::DenyReadonlyScope => "deny_readonly_scope".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "crm_send|0|0|1|0|0|1".to_owned(),
            match evaluate_send_intent(SendPolicyInput {
                global_dnd: false, channel_dnd: DndStatus::Inactive, purpose: CrmPurpose::Promo,
                has_explicit_consent: false, in_quiet_window: false, has_known_carrier_price: true,
            }) {
                SendDecision::DenyBlockedDndOrConsent => "deny_blocked_dnd_or_consent".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "crm_goto|3|3".to_owned(),
            match eval_goto_step(3, 3).1 {
                EnrollStepOutcome::StoppedBudget => "stopped_budget".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "crm_snap|3|2|0".to_owned(),
            match check_snapshot_version(3, 2, false) {
                SnapshotOutcome::RejectedStaleVersion => "rejected_stale_version".to_owned(),
                SnapshotOutcome::Applied => "applied".to_owned(),
            },
        ),
        (
            "capi|0|0|1|0|1|1|1|1".to_owned(),
            evaluate_capi_dispatch(CapiInput {
                has_tracking_consent: false, global_dnd: false, pii_hashed: true, event_id_seen: false,
                requires_posted_revenue: true, source_posted: true, revenue_minor: 50_000, pqc_signed: true,
            })
            .as_str()
            .to_owned(),
        ),
        (
            "capi|1|0|1|0|1|1|1|1".to_owned(),
            evaluate_capi_dispatch(CapiInput {
                has_tracking_consent: true, global_dnd: false, pii_hashed: true, event_id_seen: false,
                requires_posted_revenue: true, source_posted: true, revenue_minor: 50_000, pqc_signed: true,
            })
            .as_str()
            .to_owned(),
        ),
        ("roas|450000|100000".to_owned(), compute_roas_bps(450_000, 100_000).to_string()),
        (
            "inbox_reply|0|1|0".to_owned(),
            if can_send_inbox_reply(false, DndStatus::Active) { "allowed" } else { "blocked" }.to_owned(),
        ),
        (
            "sepa|500000|100000|0|0|1".to_owned(),
            match evaluate_sepa_batch(500_000, 100_000, false, false, true) {
                SepaBatchOutcome::RejectedNeedsDualControl => "rejected_needs_dual_control".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "cedar|1|1".to_owned(),
            match eval_cedar(true, true) {
                PolicyDecision::Deny => "deny".to_owned(),
                PolicyDecision::Allow => "allow".to_owned(),
            },
        ),
        (
            "passkey|5|6".to_owned(),
            if check_passkey_sign_count(5, 6) { "ok" } else { "replay_rejected" }.to_owned(),
        ),
        (
            "voucher|5000|2000".to_owned(),
            match redeem_voucher(5000, 2000) {
                VoucherRedeemOutcome::Redeemed { new_balance } => format!("redeemed,{new_balance}"),
                _ => "other".to_owned(),
            },
        ),
        (
            "doc_ingest|0|1|1".to_owned(),
            match evaluate_doc_ingest(false, true, true) {
                DocIngestOutcome::Stored => "stored".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "doc_mut|1|1|0".to_owned(),
            match evaluate_doc_mutation(true, true, DocMutation::Delete) {
                DocMutationOutcome::DenyGobdImmutable => "deny_gobd_immutable".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        ("hosp_vat|takeaway".to_owned(), hospitality_vat_bps(DiningMode::Takeaway).to_string()),
        (
            "crypto_profile|1|1|1|1".to_owned(),
            if admit_crypto_profile(CryptoProfile {
                tls_kem: TlsKem::X25519MlKem768,
                audit_sig: SigAlg::MlDsa65,
                backup_cipher: BackupCipher::Age1Pq1MlKem768,
                zero_cve_gate_pass: true,
            }) { "admitted" } else { "rejected" }.to_owned(),
        ),
        (
            "crypto_profile|0|1|1|1".to_owned(),
            if admit_crypto_profile(CryptoProfile {
                tls_kem: TlsKem::X25519Only,
                audit_sig: SigAlg::MlDsa65,
                backup_cipher: BackupCipher::Age1Pq1MlKem768,
                zero_cve_gate_pass: true,
            }) { "admitted" } else { "rejected" }.to_owned(),
        ),
        (
            "bridge|raw_sql".to_owned(),
            match check_bridge_call(&BridgeCall {
                plugin_name: "sidecar".to_owned(), plugin_company: 1, target_company: 1,
                op: BridgeOp::RawSql, debit_total: 100, credit_total: 100, audit_signed_ml_dsa_65: true,
            }) {
                BridgeVerdict::DenyRawSql => "deny_raw_sql".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "ext|ledger|0".to_owned(),
            match check_extension(&ExtensionManifest {
                name: "ext".to_owned(), namespace_prefix: "ledger".to_owned(),
                requested_caps: vec![PluginCap::ReadModel], added_fields: vec!["x_custom".to_owned()],
                dropped_non_empty_fields: Vec::new(), signed_ml_dsa_65: true,
            }) {
                ExtensionVerdict::RejectProtectedNamespace => "reject_protected_namespace".to_owned(),
                _ => "other".to_owned(),
            },
        ),
        (
            "pay_webhook|1|0|10000|290".to_owned(),
            evaluate_payment_webhook(true, false, PaymentEventKind::Capture, 10_000, 290).as_str().to_owned(),
        ),
        (
            "pay_webhook|1|1|10000|290".to_owned(),
            evaluate_payment_webhook(true, true, PaymentEventKind::Capture, 10_000, 290).as_str().to_owned(),
        ),
        (
            "pay_webhook|0|0|10000|290".to_owned(),
            evaluate_payment_webhook(false, false, PaymentEventKind::Capture, 10_000, 290).as_str().to_owned(),
        ),
        (
            "outbox_dispatch|1|0|0|5".to_owned(),
            decide_outbox_dispatch(true, false, 0, 5).as_str().to_owned(),
        ),
        (
            "outbox_dispatch|0|0|5|5".to_owned(),
            decide_outbox_dispatch(false, false, 5, 5).as_str().to_owned(),
        ),
        (
            "dag_step|0|0|64|64".to_owned(),
            decide_dag_step(false, false, 64, 64).as_str().to_owned(),
        ),
    ]
}

pub fn run_lean_differential_oracle(oracle_path: &Path) -> Result<u64, Box<dyn std::error::Error>> {
    let resolved_oracle = if oracle_path.is_dir() { oracle_path.join("Oracle.lean") } else { oracle_path.to_path_buf() };
    let oracle_path = resolved_oracle.as_path();
    let home = std::env::var("HOME").unwrap_or_default();
    let elan_lean = PathBuf::from(&home).join(".elan/bin/lean");
    let lean_bin = if elan_lean.is_file() { elan_lean } else { PathBuf::from("lean") };

    let proof_dir_raw = oracle_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let proof_dir_canon = std::fs::canonicalize(proof_dir_raw).unwrap_or_else(|_| proof_dir_raw.to_path_buf());
    let proof_dir = proof_dir_canon.as_path();
    let synth_py = proof_dir.parent().unwrap_or(proof_dir).join("scripts/spec_synth.py");
    if !synth_py.is_file() {
        return Err(format!("spec drift verifier missing: {}", synth_py.display()).into());
    }
    let st = Command::new("python3").arg(&synth_py).arg("--check").status()?;
    if !st.success() { return Err("spec_synth.py --check failed: spec/proof/Rust drift detected".into()); }
    let build_dir = proof_dir.join(".build");
    if cases_phase5::olean_artifacts_stale(proof_dir, &build_dir) {
        let check_sh = proof_dir.join("check.sh");
        if !check_sh.is_file() {
            return Err(format!("proof verifier missing for stale .olean rebuild: {}", check_sh.display()).into());
        }
        let status = Command::new("bash")
            .arg(&check_sh)
            .env("PATH", format!("{home}/.elan/bin:{}", std::env::var("PATH").unwrap_or_default()))
            .status()?;
        if !status.success() {
            return Err("proof/check.sh failed while building .olean artifacts".into());
        }
    }

    let mut cases = build_differential_cases();
    cases.extend(cases_phase3::phase3_differential_cases());
    cases.extend(cases_phase4::phase4_differential_cases());
    cases.extend(cases_phase5::phase5_differential_cases());
    if cases.len() != statera_core::LEAN_ORACLE_VECTORS {
        return Err(format!(
            "LEAN_ORACLE_VECTORS constant drift: runtime oracle has {} cases but statera_core::LEAN_ORACLE_VECTORS = {}",
            cases.len(),
            statera_core::LEAN_ORACLE_VECTORS
        )
        .into());
    }
    let mut cmd = Command::new(&lean_bin);
    cmd.env("LEAN_PATH", &build_dir)
        .arg("--run")
        .arg(oracle_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        for (q, _) in &cases {
            writeln!(stdin, "{q}")?;
        }
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(format!(
            "Verification oracle exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    let lean_lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if lean_lines.len() != cases.len() {
        return Err(format!(
            "Verification oracle line count mismatch: {} vs {}",
            lean_lines.len(),
            cases.len()
        )
        .into());
    }
    for ((q, rust_ans), lean_ans) in cases.iter().zip(lean_lines.iter()) {
        if rust_ans != lean_ans {
            return Err(format!("DRIFT on {q}: rust={rust_ans} != oracle={lean_ans}").into());
        }
    }
    Ok(u64::try_from(cases.len())?)
}

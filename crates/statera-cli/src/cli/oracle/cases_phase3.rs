//! Phase 3+ differential oracle test vectors mirroring the new named Lean 4 proof modules.

use statera_core::enterprise_math::{
    AvcoPool, CashBasisInvoice, EntityRelation, EntityWage, MinijobVerdict, avco_add_landed_cost,
    avco_issue, avco_receive, cash_basis_deferred_remaining, classify_hgb_relation,
    compute_fx_reval_entry, evaluate_intercompany_elimination, evaluate_minijob_cap,
    evaluate_shift_compliance, release_vat_on_payment, EliminationDecision,
};

use statera_core::crm_parity::{
    BankLineStatus, RetentionClass, evaluate_agency_snapshot, evaluate_bank_line_admit,
    evaluate_hard_delete,
};

use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_core::calm_mail::{HeuristicSignals, SenderRule, route_incoming};
use statera_core::delivery::{
    CommissionTaxRegime, DeliveryStatus, WebhookOutcome, can_auto_accept_delivery,
    can_transition_delivery, check_payout_reconcile, compute_delivery_settlement,
    evaluate_delivery_webhook,
};
use statera_core::omarchy_workflows::{
    can_access_module_endpoint, evaluate_omarchy_workflow,
};
use statera_core::passkey_hospitality::{
    LoginMethod, admit_service_slot, check_webauthn_login_sign_count, decide_waitlist_promotion,
    effective_passkey_only, eval_login_policy, eval_passkey_invite,
};
use statera_core::wasm_ext::{WasmHostCap, WasmPluginManifest, evaluate_wasm_plugin};

pub(crate) fn phase3_differential_cases() -> Vec<(String, String)> {
    let mut out = vec![
        (
            "consol|2900|0|50000".to_owned(),
            {
                let rel = classify_hgb_relation(false, 2_900, false);
                match evaluate_intercompany_elimination(EntityRelation::Parent, rel, 50_000) {
                    EliminationDecision::EliminateFull(e) => format!("eliminate,{e}"),
                    EliminationDecision::ExcludedNotControlled => "excluded_not_controlled".to_owned(),
                    EliminationDecision::RejectedZeroAmount => "rejected_zero".to_owned(),
                }
            },
        ),
        (
            "consol|10000|0|50000".to_owned(),
            {
                let rel = classify_hgb_relation(false, 10_000, false);
                match evaluate_intercompany_elimination(EntityRelation::Parent, rel, 50_000) {
                    EliminationDecision::EliminateFull(e) => format!("eliminate,{e}"),
                    EliminationDecision::ExcludedNotControlled => "excluded_not_controlled".to_owned(),
                    EliminationDecision::RejectedZeroAmount => "rejected_zero".to_owned(),
                }
            },
        ),
        (
            "consol|4000|1|25000".to_owned(),
            {
                let rel = classify_hgb_relation(false, 4_000, true);
                match evaluate_intercompany_elimination(EntityRelation::Parent, rel, 25_000) {
                    EliminationDecision::EliminateFull(e) => format!("eliminate,{e}"),
                    EliminationDecision::ExcludedNotControlled => "excluded_not_controlled".to_owned(),
                    EliminationDecision::RejectedZeroAmount => "rejected_zero".to_owned(),
                }
            },
        ),
        (
            "cash_vat|11900|1900|0|5950".to_owned(),
            {
                let inv = CashBasisInvoice {
                    gross_minor: 11_900,
                    total_vat_minor: 1_900,
                    paid_so_far_minor: 0,
                    released_vat_minor: 0,
                };
                let (next, delta) = release_vat_on_payment(inv, 5_950);
                format!("{delta},{}", cash_basis_deferred_remaining(next))
            },
        ),
        (
            "cash_vat|11900|1900|0|11900".to_owned(),
            {
                let inv = CashBasisInvoice {
                    gross_minor: 11_900,
                    total_vat_minor: 1_900,
                    paid_so_far_minor: 0,
                    released_vat_minor: 0,
                };
                let (next, delta) = release_vat_on_payment(inv, 11_900);
                format!("{delta},{}", cash_basis_deferred_remaining(next))
            },
        ),
        (
            "fx_reval|100000|108500".to_owned(),
            {
                let e = compute_fx_reval_entry(100_000, 108_500);
                format!("{},{},{},{}", e.asset_debit, e.asset_credit, e.fx_gain_credit, e.fx_loss_debit)
            },
        ),
        (
            "fx_reval|100000|94000".to_owned(),
            {
                let e = compute_fx_reval_entry(100_000, 94_000);
                format!("{},{},{},{}", e.asset_debit, e.asset_credit, e.fx_gain_credit, e.fx_loss_debit)
            },
        ),
        (
            "avco|0|0|10|10000|4|500".to_owned(),
            {
                let p0 = AvcoPool { qty: 0, total_val_minor: 0, gl_stock_minor: 0 };
                let p1 = avco_receive(p0, 10, 10_000);
                let p2 = avco_add_landed_cost(p1, 500);
                let (p3, taken) = avco_issue(p2, 4);
                format!("{},{},{},{taken}", p3.qty, p3.total_val_minor, p3.gl_stock_minor)
            },
        ),
        (
            "arbzg|601|45|700|0|1".to_owned(),
            evaluate_shift_compliance(601, 45, 700, false, 1).as_str().to_owned(),
        ),
        (
            "arbzg|480|30|660|0|8".to_owned(),
            evaluate_shift_compliance(480, 30, 660, false, 8).as_str().to_owned(),
        ),
        (
            "minijob|60300|5000|35000|30000".to_owned(),
            match evaluate_minijob_cap(
                60_300,
                5_000,
                &[
                    EntityWage { company_id: 1, gross_minor: 35_000 },
                    EntityWage { company_id: 2, gross_minor: 30_000 },
                ],
            ) {
                MinijobVerdict::WithinCap(r) => format!("within,{r}"),
                MinijobVerdict::NearCapWarning(r) => format!("near,{r}"),
                MinijobVerdict::BreachCrossEntityCap(e) => format!("breach,{e}"),
            },
        ),
        (
            "minijob|60300|5000|20000|20000".to_owned(),
            match evaluate_minijob_cap(
                60_300,
                5_000,
                &[
                    EntityWage { company_id: 1, gross_minor: 20_000 },
                    EntityWage { company_id: 2, gross_minor: 20_000 },
                ],
            ) {
                MinijobVerdict::WithinCap(r) => format!("within,{r}"),
                MinijobVerdict::NearCapWarning(r) => format!("near,{r}"),
                MinijobVerdict::BreachCrossEntityCap(e) => format!("breach,{e}"),
            },
        ),
        (
            "tenant_snap|2|1|1|1|0".to_owned(),
            evaluate_agency_snapshot(2, 1, true, true, false).as_str().to_owned(),
        ),
        (
            "tenant_snap|2|1|1|1|1".to_owned(),
            evaluate_agency_snapshot(2, 1, true, true, true).as_str().to_owned(),
        ),
        (
            "tenant_snap|1|1|1|0|0".to_owned(),
            evaluate_agency_snapshot(1, 1, true, false, false).as_str().to_owned(),
        ),
        (
            "beg_iv|7|1".to_owned(),
            evaluate_hard_delete(RetentionClass::Voucher8yBegIv, 7).as_str().to_owned(),
        ),
        (
            "beg_iv|8|1".to_owned(),
            evaluate_hard_delete(RetentionClass::Voucher8yBegIv, 8).as_str().to_owned(),
        ),
        (
            "bank_feed|0|0|5000".to_owned(),
            evaluate_bank_line_admit(BankLineStatus::Pending, false, 5_000).as_str().to_owned(),
        ),
        (
            "bank_feed|1|1|5000".to_owned(),
            evaluate_bank_line_admit(BankLineStatus::Booked, true, 5_000).as_str().to_owned(),
        ),
        (
            "bank_feed|1|0|5000".to_owned(),
            evaluate_bank_line_admit(BankLineStatus::Booked, false, 5_000).as_str().to_owned(),
        ),
        (
            "wasm_cap|ledger|read|0|1|10000".to_owned(),
            evaluate_wasm_plugin(&WasmPluginManifest {
                plugin_id: "p1".to_owned(), namespace_prefix: "ledger".to_owned(),
                caps: vec![WasmHostCap::ReadModelScoped], drops_non_empty_column: false,
                signed_ml_dsa_65: true, fuel_limit: 10_000,
            }).as_str().to_owned(),
        ),
        (
            "wasm_cap|x_ext|raw_sql|0|1|10000".to_owned(),
            evaluate_wasm_plugin(&WasmPluginManifest {
                plugin_id: "p1".to_owned(), namespace_prefix: "x_ext".to_owned(),
                caps: vec![WasmHostCap::RawSql], drops_non_empty_column: false,
                signed_ml_dsa_65: true, fuel_limit: 10_000,
            }).as_str().to_owned(),
        ),
        (
            "wasm_cap|x_ext|fs|0|1|10000".to_owned(),
            evaluate_wasm_plugin(&WasmPluginManifest {
                plugin_id: "p1".to_owned(), namespace_prefix: "x_ext".to_owned(),
                caps: vec![WasmHostCap::FilesystemIo], drops_non_empty_column: false,
                signed_ml_dsa_65: true, fuel_limit: 10_000,
            }).as_str().to_owned(),
        ),
        (
            "wasm_cap|x_ext|read|1|1|10000".to_owned(),
            evaluate_wasm_plugin(&WasmPluginManifest {
                plugin_id: "p1".to_owned(), namespace_prefix: "x_ext".to_owned(),
                caps: vec![WasmHostCap::ReadModelScoped], drops_non_empty_column: true,
                signed_ml_dsa_65: true, fuel_limit: 10_000,
            }).as_str().to_owned(),
        ),
        (
            "wasm_cap|x_ext|write_custom|0|1|10000".to_owned(),
            evaluate_wasm_plugin(&WasmPluginManifest {
                plugin_id: "p1".to_owned(), namespace_prefix: "x_ext".to_owned(),
                caps: vec![WasmHostCap::WriteCustomField], drops_non_empty_column: false,
                signed_ml_dsa_65: true, fuel_limit: 10_000,
            }).as_str().to_owned(),
        ),
        (
            "login_policy|1|1|1|1|0".to_owned(),
            eval_login_policy(true, true, true, true, LoginMethod::Password).as_str().to_owned(),
        ),
        (
            "login_policy|1|1|1|1|1".to_owned(),
            eval_login_policy(true, true, true, true, LoginMethod::Passkey).as_str().to_owned(),
        ),
        (
            "passkey_invite|1|1|100|200".to_owned(),
            eval_passkey_invite(true, true, 100, 200).as_str().to_owned(),
        ),
        (
            "passkey_invite|0|1|200|200".to_owned(),
            eval_passkey_invite(false, true, 200, 200).as_str().to_owned(),
        ),
        (
            "webauthn_login_sc|0|0|1".to_owned(),
            if check_webauthn_login_sign_count(0, 0, true) { "ok" } else { "replay_rejected" }.to_owned(),
        ),
        (
            "webauthn_login_sc|5|4|1".to_owned(),
            if check_webauthn_login_sign_count(5, 4, true) { "ok" } else { "replay_rejected" }.to_owned(),
        ),
        (
            "service_slot|6|1|12|20|24|1|1".to_owned(),
            admit_service_slot(6, 1, 12, 20, 24, true, true).as_str().to_owned(),
        ),
        (
            "waitlist_promote|6|4|1".to_owned(),
            decide_waitlist_promotion(6, 4, true).as_str().to_owned(),
        ),
        (
            "delivery_webhook|1|0|0".to_owned(),
            match evaluate_delivery_webhook(true, false, false) {
                WebhookOutcome::Accepted => "accepted",
                WebhookOutcome::RejectedBadSignature => "rejected_bad_signature",
                WebhookOutcome::RejectedChannelDisabled => "rejected_channel_disabled",
                WebhookOutcome::DuplicateNoop => "duplicate_noop",
            }
            .to_owned(),
        ),
        (
            "delivery_webhook|1|1|1".to_owned(),
            match evaluate_delivery_webhook(true, true, true) {
                WebhookOutcome::Accepted => "accepted",
                WebhookOutcome::RejectedBadSignature => "rejected_bad_signature",
                WebhookOutcome::RejectedChannelDisabled => "rejected_channel_disabled",
                WebhookOutcome::DuplicateNoop => "duplicate_noop",
            }
            .to_owned(),
        ),
        (
            "delivery_settle|3500|1400|0|de_vat_19".to_owned(),
            {
                let s = compute_delivery_settlement(3500, 1400, 0, CommissionTaxRegime::DeVat19);
                format!(
                    "{},{},{},{},{}",
                    s.booked_gross_revenue,
                    s.commission_minor,
                    s.commission_vat_minor,
                    s.net_payout_minor,
                    u8::from(s.reverse_charge_13b)
                )
            },
        ),
        (
            "delivery_settle|4000|3000|0|eu_reverse_charge_13b".to_owned(),
            {
                let s = compute_delivery_settlement(4000, 3000, 0, CommissionTaxRegime::EuReverseCharge13b);
                format!(
                    "{},{},{},{},{}",
                    s.booked_gross_revenue,
                    s.commission_minor,
                    s.commission_vat_minor,
                    s.net_payout_minor,
                    u8::from(s.reverse_charge_13b)
                )
            },
        ),
        (
            "delivery_settle|3500|3000|0|direct_zero".to_owned(),
            {
                let s = compute_delivery_settlement(3500, 3000, 0, CommissionTaxRegime::DirectZero);
                format!(
                    "{},{},{},{},{}",
                    s.booked_gross_revenue,
                    s.commission_minor,
                    s.commission_vat_minor,
                    s.net_payout_minor,
                    u8::from(s.reverse_charge_13b)
                )
            },
        ),
        (
            "delivery_pause|1|1|1000|2000".to_owned(),
            if can_auto_accept_delivery(true, true, 1000, 2000) { "auto_accept" } else { "manual_only" }.to_owned(),
        ),
        (
            "delivery_transition|delivered|accepted".to_owned(),
            if can_transition_delivery(DeliveryStatus::Delivered, DeliveryStatus::Accepted) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "delivery_transition|incoming|accepted".to_owned(),
            if can_transition_delivery(DeliveryStatus::Incoming, DeliveryStatus::Accepted) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "delivery_reconcile|2800|100|2700".to_owned(),
            if check_payout_reconcile(2800, 100, 2700) { "balanced" } else { "mismatch" }.to_owned(),
        ),
        (
            "delivery_reconcile|2800|100|2699".to_owned(),
            if check_payout_reconcile(2800, 100, 2699) { "balanced" } else { "mismatch" }.to_owned(),
        ),
        (
            "omarchy_wf|1|0|1|1|0|2|0|2".to_owned(),
            evaluate_omarchy_workflow(true, false, true, true, false, 2, 0, 2).as_str().to_owned(),
        ),
        (
            "omarchy_wf|1|1|0|1|0|2|0|2".to_owned(),
            evaluate_omarchy_workflow(true, true, false, true, false, 2, 0, 2).as_str().to_owned(),
        ),
        (
            "omarchy_wf|1|1|1|0|0|2|0|2".to_owned(),
            evaluate_omarchy_workflow(true, true, true, false, false, 2, 0, 2).as_str().to_owned(),
        ),
        (
            "omarchy_wf|1|1|1|1|1|2|0|2".to_owned(),
            evaluate_omarchy_workflow(true, true, true, true, true, 2, 0, 2).as_str().to_owned(),
        ),
        (
            "omarchy_wf|1|1|1|1|0|2|2|2".to_owned(),
            evaluate_omarchy_workflow(true, true, true, true, false, 2, 2, 2).as_str().to_owned(),
        ),
        (
            "omarchy_wf|1|1|1|1|0|20|0|2".to_owned(),
            evaluate_omarchy_workflow(true, true, true, true, false, 20, 0, 2).as_str().to_owned(),
        ),
        (
            "module_gate|0|0".to_owned(),
            if can_access_module_endpoint(false, false) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "module_gate|1|0".to_owned(),
            if can_access_module_endpoint(true, false) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "calm_mail_route|unscreened|1|0|0".to_owned(),
            route_incoming(SenderRule::Unscreened, HeuristicSignals { looks_like_cold_pitch: true, looks_like_invoice_or_receipt: false, looks_like_newsletter: false }).as_str().to_owned(),
        ),
        (
            "calm_mail_route|unscreened|0|1|0".to_owned(),
            route_incoming(SenderRule::Unscreened, HeuristicSignals { looks_like_cold_pitch: false, looks_like_invoice_or_receipt: true, looks_like_newsletter: false }).as_str().to_owned(),
        ),
        (
            "calm_mail_route|human_blocked_spam|0|0|0".to_owned(),
            route_incoming(SenderRule::HumanBlockedSpam, HeuristicSignals::default()).as_str().to_owned(),
        ),
        (
            "calm_mail_route|unscreened|0|0|0".to_owned(),
            route_incoming(SenderRule::Unscreened, HeuristicSignals::default()).as_str().to_owned(),
        ),
        (
            "effective_passkey|0|1|0".to_owned(),
            if effective_passkey_only(false, true, 0) { "sealed" } else { "open_kitchen" }.to_owned(),
        ),
        (
            "effective_passkey|0|1|1".to_owned(),
            if effective_passkey_only(false, true, 1) { "sealed" } else { "open_kitchen" }.to_owned(),
        ),
    ];
    // Exhaustive 13 roles x 17 actions x 2 passkey_verified = 442-cell Rust-vs-Lean RBAC matrix.
    let all_roles = [
        Role::Owner, Role::Manager, Role::WaiterPos, Role::OrderTaker, Role::KitchenKds, Role::HostDesk,
        Role::Cleaner, Role::Technician, Role::LabTechnician, Role::TempWorker, Role::TaxAdvisor,
        Role::Betriebspruefer, Role::AiAgent,
    ];
    let all_actions = [
        ("read_ledger", Action::ReadLedger), ("take_order", Action::TakeOrder), ("ring_pos", Action::RingPos),
        ("void_pos_item", Action::VoidPosItem), ("view_kds", Action::ViewKds), ("manage_menu_86", Action::ManageMenu86),
        ("book_table", Action::BookTable), ("facility_task", Action::FacilityTask), ("manage_maintenance", Action::ManageMaintenance),
        ("operate_lab_safety", Action::OperateLabSafety), ("run_diagnostics", Action::RunDiagnostics), ("edit_crm", Action::EditCrm),
        ("export_pii", Action::ExportPii), ("mutate_ledger", Action::MutateLedger), ("change_lock_date", Action::ChangeLockDate),
        ("approve_sepa_batch", Action::ApproveSepaBatch), ("rotate_keys", Action::RotateKeys),
    ];
    for role in all_roles {
        for (act_name, act) in all_actions {
            for pv in [false, true] {
                let expected = match eval_role_policy(role, act, pv) {
                    PolicyDecision::Allow => "allow",
                    PolicyDecision::Deny => "deny",
                };
                out.push((format!("role_policy|{}|{act_name}|{}", role.as_str(), u8::from(pv)), expected.to_owned()));
            }
        }
    }
    out
}

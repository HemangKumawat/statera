//! Live Rust-vs-Lean 4 differential oracle vectors covering Support Desk (`support_otp`,
//! `support_reply`) AND all 8 Phase-5 proof modules (`ForgeReleaseSafety`, `GutscheinAndGuarantee`,
//! `MeetingCrmSafety`, `NgoOperations`, `OtaUpdateSafety`, `RemoteDeskKvmSafety`,
//! `StaffAccessAndDiagnostics`, `StatutoryRulepackSafety`).

use statera_core::forge_control::{ForgeChannel, ForgeReleaseGate, eval_forge_promotion};
use statera_core::german_tax::{compute_gewst_minor, compute_kst_and_solz_minor};
use statera_core::gutschein_revenue::{SplitRedeemResult, eval_voucher_split_redeem};
use statera_core::meeting_crm::clamp_scorecard;
use statera_core::ngo::{StipendKind, StipendOutcome, check_stipend_cap};
use statera_core::ota_update::{OtaChannel, ReleaseSeverity, eval_channel_allows};
use statera_core::remote_desk_kvm::eval_stream_capability_bounds;
use statera_core::staff_diagnostics::{DiagDecision, DiagnosticScope, LeaseDecision, eval_diagnostic_grant, eval_temp_lease};
use statera_core::statutory_rules::{embedded_de_rulepack, resolve_mindestlohn};
use statera_core::support_desk::{
    OtpDecision, OtpGateContext, SensitiveAction, can_ai_auto_reply, evaluate_otp_gate,
};
use statera_core::tax_audit::{kassenminus_check, sequence_gaps_check};

fn otp_str(d: OtpDecision) -> &'static str {
    match d {
        OtpDecision::Allow => "allow",
        OtpDecision::DenyNeedsOtp => "deny_needs_otp",
        OtpDecision::DenyBindingMismatch => "deny_binding_mismatch",
        OtpDecision::DenyAttemptsExhausted => "deny_attempts_exhausted",
        OtpDecision::DenyExpired => "deny_expired",
    }
}

fn forge_str(g: ForgeReleaseGate) -> &'static str {
    match g {
        ForgeReleaseGate::AllowPromotion => "allow",
        ForgeReleaseGate::DenyUnsigned => "deny_unsigned",
        ForgeReleaseGate::DenyUnverifiedLean => "deny_unverified_lean",
        ForgeReleaseGate::DenyVersionRegression => "deny_version_regression",
        ForgeReleaseGate::DenyIncompatibleApi => "deny_incompatible_api",
        ForgeReleaseGate::DenyUnhealthyCanary => "deny_unhealthy_canary",
    }
}

fn lease_str(d: LeaseDecision) -> &'static str {
    match d {
        LeaseDecision::Allow => "allow",
        LeaseDecision::DenyLeaseRequired => "deny_lease_required",
        LeaseDecision::DenyRevoked => "deny_revoked",
        LeaseDecision::DenyNotYetActive => "deny_not_yet_active",
        LeaseDecision::DenyExpired => "deny_expired",
    }
}

fn diag_str(d: DiagDecision) -> &'static str {
    match d {
        DiagDecision::Allow => "allow",
        DiagDecision::DenyNoGrant => "deny_no_grant",
        DiagDecision::DenyRevoked => "deny_revoked",
        DiagDecision::DenyExpired => "deny_expired",
        DiagDecision::DenyScopeMismatch => "deny_scope_mismatch",
    }
}

pub(super) fn rust_live_webhook_bad_hmac() -> String {
    use statera_core::connectors::{ThreadActor, ThreadTarget, ThreadWebhookEvent, WebhookOutcome};
    let Ok(mut mem) = statera_store::db::StateraDb::open_in_memory() else { return "err".to_owned(); };
    let _ = mem.init_company("Oracle GmbH", "DE", "de_skr03", "DE123456789");
    let ev = ThreadWebhookEvent {
        spec: "statera.thread/1".to_owned(),
        id: "orc-wh-1".to_owned(),
        time: "2026-12-20T00:00:00Z".to_owned(),
        source: "paperless".to_owned(),
        event_type: "document.ingested".to_owned(),
        actor: ThreadActor { email: "ext@example.org".to_owned(), external_id: "doc_1".to_owned() },
        thread: ThreadTarget { model: "account.move".to_owned(), id: "draft".to_owned() },
        url: "https://paperless.local/documents/1".to_owned(),
        data: serde_json::json!({"supplier": "Oracle GmbH", "invoice_number": "INV-1", "net_minor": 1000, "rate_bps": 1900, "period_id": 202_612}),
    };
    match mem.ingest_thread_webhook(b"raw", "0000", b"real-secret", &ev) {
        Ok(res) if res.outcome == WebhookOutcome::RejectedBadHmac => "rejected_bad_hmac".to_owned(),
        _ => "other".to_owned(),
    }
}

pub(super) fn olean_artifacts_stale(proof_dir: &std::path::Path, build_dir: &std::path::Path) -> bool {
    let scan_dirs = [
        (proof_dir.to_path_buf(), ""),
        (proof_dir.join("oracle"), ""),
        (proof_dir.join("generated"), "gen_"),
    ];
    let mut oldest_olean: Option<std::time::SystemTime> = None;
    let mut expected_oleans = std::collections::BTreeSet::new();
    for (dir, prefix) in scan_dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { return true };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_none_or(|x| x != "lean") { continue; }
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            let olean_name = format!("{prefix}{stem}.olean");
            expected_oleans.insert(olean_name.clone());
            let olean = build_dir.join(&olean_name);
            let (Ok(lm), Ok(om)) = (p.metadata().and_then(|m| m.modified()), olean.metadata().and_then(|m| m.modified())) else {
                return true;
            };
            if lm > om { return true; }
            oldest_olean = Some(oldest_olean.map_or(om, |cur| cur.min(om)));
        }
    }
    let Ok(built_entries) = std::fs::read_dir(build_dir) else { return true };
    for entry in built_entries.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|x| x == "olean") {
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else { return true };
            if !expected_oleans.contains(fname) { return true; }
        }
    }
    let Some(oldest) = oldest_olean else { return true; };
    let repo_root = proof_dir.parent().unwrap_or(proof_dir);
    let extra_inputs = [
        proof_dir.join("Oracle.lean"),
        proof_dir.join("check.sh"),
        repo_root.join("scripts/spec_synth.py"),
    ];
    for inp in extra_inputs {
        let Ok(tm) = inp.metadata().and_then(|m| m.modified()) else { return true; };
        if tm > oldest { return true; }
    }
    let Ok(specs) = std::fs::read_dir(repo_root.join("specifications")) else { return true };
    for entry in specs.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|x| x == "toml")
            && p.metadata().and_then(|m| m.modified()).is_ok_and(|tm| tm > oldest)
        {
            return true;
        }
    }
    false
}

pub(super) fn rust_live_ustva_check() -> String {
    use statera_core::ledger::{JournalLine, JournalMove, MoveState};
    let Ok(mut mem) = statera_store::db::StateraDb::open_in_memory() else { return "err".to_owned(); };
    let _ = mem.init_company("Oracle GmbH", "DE", "de_skr03", "DE123456789");
    let _ = mem.post_journal_move(
        "oracle-ustva-1",
        &JournalMove {
            id: 0, company_id: 1, period_id: 202_612, state: MoveState::Draft, reference: "ORC-USTVA".to_owned(),
            lines: vec![
                JournalLine { company_id: 1, account_id: 1200, debit: 10_200, credit: 0, label: "net".to_owned() },
                JournalLine { company_id: 1, account_id: 1576, debit: 9_500, credit: 0, label: "vorst".to_owned() },
                JournalLine { company_id: 1, account_id: 1776, debit: 0, credit: 19_000, label: "ust19".to_owned() },
                JournalLine { company_id: 1, account_id: 1771, debit: 0, credit: 700, label: "ust7".to_owned() },
            ],
        },
    );
    match mem.compute_ustva(1, 202_612) {
        Ok(u) => format!("{},{},{}", u.output_vat_minor, u.kz66_input_vat_minor, u.zahllast_minor),
        Err(_) => "err".to_owned(),
    }
}

pub(super) fn phase5_differential_cases() -> Vec<(String, String)> {
    let rp = embedded_de_rulepack();
    let split_ok = match eval_voucher_split_redeem(10_000, 3_500, 1_500) {
        SplitRedeemResult::Redeemed { new_balance } => format!("redeemed:{new_balance}"),
        SplitRedeemResult::RejectZero => "reject_zero".to_owned(),
        SplitRedeemResult::RejectInsufficient => "reject_insufficient".to_owned(),
    };
    let split_insuff = match eval_voucher_split_redeem(2_000, 1_500, 1_000) {
        SplitRedeemResult::Redeemed { new_balance } => format!("redeemed:{new_balance}"),
        SplitRedeemResult::RejectZero => "reject_zero".to_owned(),
        SplitRedeemResult::RejectInsufficient => "reject_insufficient".to_owned(),
    };
    let stipend_ok = match check_stipend_cap(StipendKind::Ehrenamt26a, 50_000, 20_000) {
        StipendOutcome::Allow => "allow",
        StipendOutcome::DenyZeroAmount => "deny_zero",
        StipendOutcome::DenyCapExceeded => "deny_cap_exceeded",
    };
    let stipend_over = match check_stipend_cap(StipendKind::Ehrenamt26a, 80_000, 20_000) {
        StipendOutcome::Allow => "allow",
        StipendOutcome::DenyZeroAmount => "deny_zero",
        StipendOutcome::DenyCapExceeded => "deny_cap_exceeded",
    };
    vec![
        // SupportDeskSafety (`support_otp` & `support_reply`)
        (
            "support_otp|modify_booking|1|10|1|10|1|1|5|1000|2000".to_owned(),
            otp_str(evaluate_otp_gate(
                SensitiveAction::ModifyBooking,
                OtpGateContext {
                    req_company_id: 1, req_session_id: 10, otp_company_id: 1, otp_session_id: 10,
                    verified: true, attempts: 1, max_attempts: 5, now_secs: 1000, expires_secs: 2000,
                },
            )).to_owned(),
        ),
        (
            "support_otp|modify_booking|1|10|2|10|1|1|5|1000|2000".to_owned(),
            otp_str(evaluate_otp_gate(
                SensitiveAction::ModifyBooking,
                OtpGateContext {
                    req_company_id: 1, req_session_id: 10, otp_company_id: 2, otp_session_id: 10,
                    verified: true, attempts: 1, max_attempts: 5, now_secs: 1000, expires_secs: 2000,
                },
            )).to_owned(),
        ),
        (
            "support_reply|1|0|0".to_owned(),
            if can_ai_auto_reply(true, false, false) { "allow" } else { "skip" }.to_owned(),
        ),
        (
            "support_reply|1|1|0".to_owned(),
            if can_ai_auto_reply(true, true, false) { "allow" } else { "skip" }.to_owned(),
        ),
        // ForgeReleaseSafety
        (
            "forge_promote|1|1|1|10|11|1|2|stable".to_owned(),
            forge_str(eval_forge_promotion(true, true, true, 10, 11, 1, 2, ForgeChannel::Ring2Stable)).to_owned(),
        ),
        (
            "forge_promote|0|1|1|10|11|1|2|stable".to_owned(),
            forge_str(eval_forge_promotion(false, true, true, 10, 11, 1, 2, ForgeChannel::Ring2Stable)).to_owned(),
        ),
        // GutscheinAndGuarantee
        ("gutschein_split|10000|3500|1500".to_owned(), split_ok),
        ("gutschein_split|2000|1500|1000".to_owned(), split_insuff),
        // MeetingCrmSafety
        ("meeting_score|0".to_owned(), clamp_scorecard(0).to_string()),
        ("meeting_score|15".to_owned(), clamp_scorecard(15).to_string()),
        // NgoOperations
        ("ngo_stipend|ehrenamt|50000|20000".to_owned(), stipend_ok.to_owned()),
        ("ngo_stipend|ehrenamt|80000|20000".to_owned(), stipend_over.to_owned()),
        // OtaUpdateSafety
        (
            "ota_channel|security_only|feature".to_owned(),
            if eval_channel_allows(OtaChannel::SecurityOnly, ReleaseSeverity::FeatureRelease) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "ota_channel|security_only|kev".to_owned(),
            if eval_channel_allows(OtaChannel::SecurityOnly, ReleaseSeverity::KevEmergency) { "allow" } else { "deny" }.to_owned(),
        ),
        // RemoteDeskKvmSafety
        (
            "remote_stream|3840|2160|120|10|1|1|1|1".to_owned(),
            if eval_stream_capability_bounds(3840, 2160, 120, 10, true, true, true, true) { "allow" } else { "deny" }.to_owned(),
        ),
        (
            "remote_stream|3840|2160|120|8|1|0|1|0".to_owned(),
            if eval_stream_capability_bounds(3840, 2160, 120, 8, true, false, true, false) { "allow" } else { "deny" }.to_owned(),
        ),
        // StaffAccessAndDiagnostics
        (
            "temp_lease|1|1|0|1500|1000|2000".to_owned(),
            lease_str(eval_temp_lease(true, true, false, 1500, 1000, 2000)).to_owned(),
        ),
        (
            "temp_lease|1|1|0|2500|1000|2000".to_owned(),
            lease_str(eval_temp_lease(true, true, false, 2500, 1000, 2000)).to_owned(),
        ),
        (
            "diag_grant|1|0|1500|2000|remote|remote".to_owned(),
            diag_str(eval_diagnostic_grant(true, false, 1500, 2000, DiagnosticScope::DiagRemoteDesk, DiagnosticScope::DiagRemoteDesk)).to_owned(),
        ),
        (
            "diag_grant|1|0|1500|2000|pos|ipkvm".to_owned(),
            diag_str(eval_diagnostic_grant(true, false, 1500, 2000, DiagnosticScope::DiagPosTsePrinters, DiagnosticScope::DiagIpKvmPower)).to_owned(),
        ),
        (
            "diag_grant|1|0|2500|2000|remote|remote".to_owned(),
            diag_str(eval_diagnostic_grant(true, false, 2500, 2000, DiagnosticScope::DiagRemoteDesk, DiagnosticScope::DiagRemoteDesk)).to_owned(),
        ),
        // StatutoryRulepackSafety
        ("statutory_wage|2026".to_owned(), resolve_mindestlohn(&rp, "2026-06-01").hourly_minor.to_string()),
        ("statutory_wage|2027".to_owned(), resolve_mindestlohn(&rp, "2027-02-01").hourly_minor.to_string()),
        // GermanTaxFiling
        ("gewst_tax|10000000|0|410".to_owned(), compute_gewst_minor(10_000_000, true, 410).to_string()),
        (
            "kst_solz|10000000".to_owned(),
            {
                let (k, s) = compute_kst_and_solz_minor(10_000_000);
                format!("{k},{s}")
            },
        ),
        // TaxAuditCompliance
        (
            "kassenminus|10000|5000|-20000".to_owned(),
            match kassenminus_check(10_000, &[("a".to_owned(), 5_000), ("b".to_owned(), -20_000)]) {
                Some((idx, _, _)) => format!("neg:{idx}"),
                None => "none".to_owned(),
            },
        ),
        ("seq_gaps|1|2|5".to_owned(), sequence_gaps_check(&[1, 2, 5]).0.len().to_string()),
    ]
}

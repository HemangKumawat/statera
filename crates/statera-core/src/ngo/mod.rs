//! Pure, `#![forbid(unsafe_code)]` Deep NGO Operating System domain kernel.
//!
//! Every safety gate mirrors `proof/NgoOperations.lean` 1-to-1 (20 kernel-checked Lean 4 theorems):
//! - SKR42 4-sphere restricted-fund conservation (`§ 55 AO`)
//! - German `§ 10b EStG` donation receipt eligibility (`<= €300` simplified vs formal)
//! - Volunteer tax-free stipend caps (`§ 3 Nr. 26a` €840 Ehrenamt / `§ 3 Nr. 26` €3,000 Übungsleiter)
//! - Fail-closed `§ 20 SGB V` ZPP reimbursement packet gate (exact integer `attended * 5 >= total * 4`)
//! - Content-hash-locked ad/media approval & quoted-cost budget cap
//! - Deterministic FTS5 quote verifier gate (`0 present / 1 near_match_requote / 2 unverified_remove`)
//! - AEO clinical / mental-health mandatory human review & crisis helpline routing
//! - Press/sentiment anti-spam alert budget (`<= 1` daily brief, `>= 6h` urgent cooldown)
//! - Lineage-pinned board/funder utilization reports (zero ungrounded numbers)
//! - Multi-channel event promo broadcast, bilingual DE/EN gate, community group anti-spam relay & banner freshness

#![forbid(unsafe_code)]

mod syndicator;
pub use syndicator::*;

use serde::{Deserialize, Serialize};

/// German `§ 10b EStG` simplified proof ceiling (`€300.00` = `30_000` cents).
pub const ESTG_10B_SIMPLIFIED_LIMIT_CENTS: u64 = 30_000;
/// `§ 3 Nr. 26a EStG` Ehrenamtspauschale annual tax-free cap (`€840.00`).
pub const EHRENAMT_26A_ANNUAL_CAP_CENTS: u64 = 84_000;
/// `§ 3 Nr. 26 EStG` Übungsleiterpauschale annual tax-free cap (`€3,000.00`).
pub const UEBUNGSLEITER_26_ANNUAL_CAP_CENTS: u64 = 300_000;
/// Anti-spam urgent alert minimum cooldown (`6h = 360 min`).
pub const URGENT_ALERT_COOLDOWN_MINUTES: u64 = 360;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NgoSphere {
    Ideell,
    Vermoegensverwaltung,
    Zweckbetrieb,
    Wirtschaftlich,
}

impl NgoSphere {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ideell => "ideell",
            Self::Vermoegensverwaltung => "vermoegensverwaltung",
            Self::Zweckbetrieb => "zweckbetrieb",
            Self::Wirtschaftlich => "wirtschaftlich",
        }
    }

    #[must_use]
    pub fn parse_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ideell" | "ideeller_bereich" => Some(Self::Ideell),
            "vermoegensverwaltung" | "vermögensverwaltung" | "asset_management" => {
                Some(Self::Vermoegensverwaltung)
            }
            "zweckbetrieb" | "purpose_enterprise" => Some(Self::Zweckbetrieb),
            "wirtschaftlich" | "wirtschaftlicher_geschaeftsbetrieb" | "commercial" => {
                Some(Self::Wirtschaftlich)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FundSpendOutcome {
    Allow,
    DenyZeroAmount,
    DenyWrongSphere,
    DenyBudgetExceeded,
}

/// Mirror of `Statera.NgoOperations.checkSphereSpend`.
#[must_use]
pub const fn check_sphere_spend(
    restricted: bool,
    grant_sphere: NgoSphere,
    spend_sphere: NgoSphere,
    budget_cents: u64,
    spent_cents: u64,
    amount_cents: u64,
) -> FundSpendOutcome {
    if amount_cents == 0 {
        FundSpendOutcome::DenyZeroAmount
    } else if restricted && !matches!(
        (grant_sphere, spend_sphere),
        (NgoSphere::Ideell, NgoSphere::Ideell)
            | (NgoSphere::Vermoegensverwaltung, NgoSphere::Vermoegensverwaltung)
            | (NgoSphere::Zweckbetrieb, NgoSphere::Zweckbetrieb)
            | (NgoSphere::Wirtschaftlich, NgoSphere::Wirtschaftlich)
    ) {
        FundSpendOutcome::DenyWrongSphere
    } else if spent_cents.saturating_add(amount_cents) > budget_cents {
        FundSpendOutcome::DenyBudgetExceeded
    } else {
        FundSpendOutcome::Allow
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DonationReceiptKind {
    SimplifiedProof,
    Formal10bReceipt,
    DenyZeroAmount,
    DenyCommercialSphere,
}

/// Mirror of `Statera.NgoOperations.evalDonationReceipt`.
#[must_use]
pub const fn eval_donation_receipt(sphere: NgoSphere, amount_cents: u64) -> DonationReceiptKind {
    if amount_cents == 0 {
        DonationReceiptKind::DenyZeroAmount
    } else if matches!(sphere, NgoSphere::Wirtschaftlich) {
        DonationReceiptKind::DenyCommercialSphere
    } else if amount_cents <= ESTG_10B_SIMPLIFIED_LIMIT_CENTS {
        DonationReceiptKind::SimplifiedProof
    } else {
        DonationReceiptKind::Formal10bReceipt
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StipendKind {
    Ehrenamt26a,
    Uebungsleiter26,
}

impl StipendKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ehrenamt26a => "ehrenamt_26a",
            Self::Uebungsleiter26 => "uebungsleiter_26",
        }
    }

    #[must_use]
    pub const fn annual_cap_cents(self) -> u64 {
        match self {
            Self::Ehrenamt26a => EHRENAMT_26A_ANNUAL_CAP_CENTS,
            Self::Uebungsleiter26 => UEBUNGSLEITER_26_ANNUAL_CAP_CENTS,
        }
    }

    #[must_use]
    pub fn parse_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ehrenamt" | "ehrenamt_26a" | "ehrenamt26a" | "26a" => Some(Self::Ehrenamt26a),
            "uebungsleiter" | "übungsleiter" | "uebungsleiter_26" | "uebungsleiter26" | "26" => {
                Some(Self::Uebungsleiter26)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StipendOutcome {
    Allow,
    DenyZeroAmount,
    DenyCapExceeded,
}

/// Mirror of `Statera.NgoOperations.checkStipendCap`.
#[must_use]
pub const fn check_stipend_cap(
    kind: StipendKind,
    ytd_cents: u64,
    amount_cents: u64,
) -> StipendOutcome {
    if amount_cents == 0 {
        StipendOutcome::DenyZeroAmount
    } else if ytd_cents.saturating_add(amount_cents) > kind.annual_cap_cents() {
        StipendOutcome::DenyCapExceeded
    } else {
        StipendOutcome::Allow
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZppPacketOutcome {
    Issue,
    DenyNotCertified,
    DenyMissingFields,
    DenyZeroFee,
    DenyInvalidUnits,
    DenyUnder80PctAttendance,
}

/// Mirror of `Statera.NgoOperations.evalZppPacket` (`attended * 5 >= total * 4`).
#[must_use]
pub const fn eval_zpp_packet(
    course_certified: bool,
    all_fields_present: bool,
    paid_fee_cents: u64,
    attended_units: u64,
    total_units: u64,
) -> ZppPacketOutcome {
    if !course_certified {
        ZppPacketOutcome::DenyNotCertified
    } else if !all_fields_present {
        ZppPacketOutcome::DenyMissingFields
    } else if paid_fee_cents == 0 {
        ZppPacketOutcome::DenyZeroFee
    } else if total_units == 0 {
        ZppPacketOutcome::DenyInvalidUnits
    } else if attended_units.saturating_mul(5) < total_units.saturating_mul(4) {
        ZppPacketOutcome::DenyUnder80PctAttendance
    } else {
        ZppPacketOutcome::Issue
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPublishOutcome {
    Publish,
    DenyUnapproved,
    DenyHashMismatch,
    DenyOverBudget,
}

/// Mirror of `Statera.NgoOperations.evalContentHashApproval` (hash strings must be non-empty & identical).
#[must_use]
pub fn eval_content_hash_approval(
    human_approved: bool,
    approved_hash: &str,
    current_hash: &str,
    quoted_cost_cents: u64,
    budget_cap_cents: u64,
) -> ApprovalPublishOutcome {
    if !human_approved {
        ApprovalPublishOutcome::DenyUnapproved
    } else if approved_hash.trim().is_empty() || approved_hash != current_hash {
        ApprovalPublishOutcome::DenyHashMismatch
    } else if quoted_cost_cents > budget_cap_cents {
        ApprovalPublishOutcome::DenyOverBudget
    } else {
        ApprovalPublishOutcome::Publish
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteVerifyStatus {
    Present,
    NearMatchRequote,
    UnverifiedRemove,
}

impl QuoteVerifyStatus {
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Present => 0,
            Self::NearMatchRequote => 1,
            Self::UnverifiedRemove => 2,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::NearMatchRequote => "near_match_requote",
            Self::UnverifiedRemove => "unverified_remove",
        }
    }
}

/// Mirror of `Statera.NgoOperations.allowQuotePublish`.
#[must_use]
pub const fn allow_quote_publish(status: QuoteVerifyStatus) -> bool {
    matches!(status, QuoteVerifyStatus::Present)
}

/// Deterministic quote matcher against verified corpus hits (normalized whitespace & case).
#[must_use]
pub fn classify_quote_against_corpus(candidate: &str, corpus_texts: &[String]) -> QuoteVerifyStatus {
    let norm_cand = normalize_quote_text(candidate);
    if norm_cand.is_empty() {
        return QuoteVerifyStatus::UnverifiedRemove;
    }
    let cand_tokens: Vec<&str> = norm_cand.split_whitespace().collect();
    let mut best_overlap_pct: usize = 0;
    for src in corpus_texts {
        let norm_src = normalize_quote_text(src);
        if norm_src.contains(&norm_cand) {
            return QuoteVerifyStatus::Present;
        }
        if !cand_tokens.is_empty() {
            let hits = cand_tokens
                .iter()
                .filter(|t| t.len() >= 3 && norm_src.contains(**t))
                .count();
            let pct = (hits * 100) / cand_tokens.len();
            if pct > best_overlap_pct {
                best_overlap_pct = pct;
            }
        }
    }
    if best_overlap_pct >= 60 {
        QuoteVerifyStatus::NearMatchRequote
    } else {
        QuoteVerifyStatus::UnverifiedRemove
    }
}

fn normalize_quote_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AeoPublishOutcome {
    Publish,
    HoldHumanReview,
    HoldMissingHelpline,
}

/// Mirror of `Statera.NgoOperations.evalAeoPublish`.
#[must_use]
pub const fn eval_aeo_publish(
    touches_clinical: bool,
    human_reviewed: bool,
    has_helpline_box: bool,
) -> AeoPublishOutcome {
    if !touches_clinical {
        AeoPublishOutcome::Publish
    } else if !human_reviewed {
        AeoPublishOutcome::HoldHumanReview
    } else if !has_helpline_box {
        AeoPublishOutcome::HoldMissingHelpline
    } else {
        AeoPublishOutcome::Publish
    }
}

/// Deterministic clinical / mental-health topic detector (EN + DE) for AEO safety gating.
#[must_use]
pub fn detect_clinical_mental_health_trigger(text: &str) -> bool {
    const TRIGGERS: &[&str] = &[
        "depression",
        "depressiv",
        "suicide",
        "suizid",
        "ptsd",
        "ptbs",
        "trauma",
        "panic attack",
        "panikattacke",
        "anxiety disorder",
        "angststoerung",
        "angststörung",
        "bipolar",
        "psychosis",
        "psychose",
        "self-harm",
        "selbstverletzung",
        "antidepressant",
        "antidepressiva",
        "clinical diagnosis",
        "burnout-therapie",
    ];
    let lower = text.to_lowercase();
    TRIGGERS.iter().any(|k| lower.contains(k))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchAlertKind {
    DailyBrief,
    UrgentAlert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchAlertOutcome {
    Send,
    SuppressDailyCap,
    SuppressCooldown,
    SuppressNotUrgent,
}

/// Mirror of `Statera.NgoOperations.evalWatchAlert`.
#[must_use]
pub const fn eval_watch_alert(
    kind: WatchAlertKind,
    daily_briefs_sent_today: u64,
    elapsed_urgent_min: u64,
    meets_urgent_threshold: bool,
) -> WatchAlertOutcome {
    match kind {
        WatchAlertKind::DailyBrief => {
            if daily_briefs_sent_today > 0 {
                WatchAlertOutcome::SuppressDailyCap
            } else {
                WatchAlertOutcome::Send
            }
        }
        WatchAlertKind::UrgentAlert => {
            if !meets_urgent_threshold {
                WatchAlertOutcome::SuppressNotUrgent
            } else if elapsed_urgent_min < URGENT_ALERT_COOLDOWN_MINUTES {
                WatchAlertOutcome::SuppressCooldown
            } else {
                WatchAlertOutcome::Send
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineageReportOutcome {
    Render,
    RefuseEmpty,
    RefuseUngrounded,
}

/// Mirror of `Statera.NgoOperations.evalLineageReport`.
#[must_use]
pub const fn eval_lineage_report(
    total_metrics: u64,
    ungrounded_metrics: u64,
) -> LineageReportOutcome {
    if total_metrics == 0 {
        LineageReportOutcome::RefuseEmpty
    } else if ungrounded_metrics > 0 {
        LineageReportOutcome::RefuseUngrounded
    } else {
        LineageReportOutcome::Render
    }
}

//! Pure `#![forbid(unsafe_code)]` Signed Statutory Rulepack & Germany/EU 2026–2027 Compliance Kernel.
//!
//! Mirrors `proof/StatutoryRulepackSafety.lean` 1-to-1 (13 kernel-checked Lean 4 theorems):
//! - Single effective-dated source of truth (`rules/de-statutory.toml`, signed with `ML-DSA-65`)
//! - Anti-rollback, signature-gated OTA rulepack sync (`statera rules sync`)
//! - Effective-dated `Mindestlohn` (`€13.90` 2026 -> `€14.60` 2027), `Minijob` (`€603` -> `€633`),
//!   permanent 7% gastronomy food VAT (`§ 12 Abs. 2 Nr. 15 UStG`), `§ 14 UStG` B2B E-Invoice
//!   `€800,000` (2027) / all-B2B (2028) mandate, `§ 19 UStG` `€25k/€100k` hard cliff,
//!   `BEG IV` 8-year retention, `§ 146a Abs. 4 AO` 30-day Kassenmeldung deadline,
//!   `§ 201 StGB` recording consent, and electronic `Widerrufsbutton` 2-step confirmation.

#![forbid(unsafe_code)]

mod parser;

pub use parser::parse_statutory_rulepack_toml;

use serde::{Deserialize, Serialize};

/// Canonical embedded German/EU statutory rulepack (`rules/de-statutory.toml`).
pub const EMBEDDED_DE_STATUTORY_TOML: &str = include_str!("../../../../rules/de-statutory.toml");
/// Canonical `ML-DSA-65` detached signature hex (`SigDomain::StatutoryRulepack`) over `EMBEDDED_DE_STATUTORY_TOML`.
pub const EMBEDDED_DE_STATUTORY_SIG_HEX: &str = include_str!("../../../../rules/signature.hex");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RulepackSyncDecision {
    AcceptNewRulepack,
    DenyInvalidPqcSig,
    DenyRollback,
    DenyExpired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WageCheckDecision {
    Compliant,
    RejectBelowMindestlohn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EinvoiceMandateDecision {
    RequireEn16931,
    PdfAllowedWithConsent,
    ExemptKleinbetragOrB2c,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KleinunternehmerCliffDecision {
    StayExempt,
    MustChargeVatImmediately,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingConsentDecision {
    AllowIngest,
    DenyUnconsentedRecording,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WithdrawalDecision {
    WithdrawalRecorded,
    RejectUnconfirmed,
    RejectNoReceiptQueued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KassenmeldungStatus {
    Reported,
    PendingWithinWindow,
    OverdueAlert,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GastroFoodVatEntry {
    pub effective_from: String,
    pub dine_in_bps: u64,
    pub takeaway_bps: u64,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MindestlohnEntry {
    pub effective_from: String,
    pub hourly_minor: u64,
    pub minijob_cap_minor: u64,
    pub midijob_upper_minor: u64,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstBracketEntry {
    pub effective_from: String,
    pub grundfreibetrag_eur: u64,
    pub zone2_end_eur: u64,
    pub zone3_end_eur: u64,
    pub zone4_end_eur: u64,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatutoryRulepack {
    pub schema_version: u64,
    pub rulepack_id: String,
    pub rulepack_seq: u64,
    pub published_utc: String,
    pub expires_utc: String,
    pub jurisdiction: String,
    pub xrechnung_version: String,
    pub zugferd_version: String,
    pub sepa_pain001: String,
    pub sepa_camt053: String,
    pub dsfinvk_version: String,
    pub buchungsbelege_years: u32,
    pub jahresabschluss_years: u32,
    pub geschaeftsbriefe_years: u32,
    pub general_years: u32,
    pub gwg_max_minor: u64,
    pub geschenk_freigrenze_minor: u64,
    pub bewirtung_deductible_pct: u64,
    pub home_office_day_minor: u64,
    pub home_office_max_days: u64,
    pub verpflegung_over_8h_minor: u64,
    pub verpflegung_24h_minor: u64,
    pub kleinunternehmer_prior_max_minor: u64,
    pub kleinunternehmer_current_cliff_minor: u64,
    pub einvoice_receive_from: String,
    pub einvoice_over_800k_from: String,
    pub einvoice_over_800k_threshold_minor: u64,
    pub einvoice_all_b2b_from: String,
    pub kleinbetrag_exempt_minor: u64,
    pub kassenmeldung_active_from: String,
    pub kassenmeldung_deadline_days: u64,
    pub bfsg_active_from: String,
    pub widerrufsbutton_active_from: String,
    pub eu_ai_act_art50_active_from: String,
    pub ppwr_own_container_active_from: String,
    pub gastro_drink_vat_bps: u64,
    pub combo_drink_share_bps: u64,
    pub gastro_food_vat_schedule: Vec<GastroFoodVatEntry>,
    pub mindestlohn_schedule: Vec<MindestlohnEntry>,
    pub est_grundfreibetrag_schedule: Vec<EstBracketEntry>,
}

impl Default for StatutoryRulepack {
    fn default() -> Self {
        Self {
            schema_version: 1,
            rulepack_id: "de-eu-statutory".to_owned(),
            rulepack_seq: 1,
            published_utc: "2026-12-18T21:00:00Z".to_owned(),
            expires_utc: "2027-06-30T23:59:59Z".to_owned(),
            jurisdiction: "DE-EU".to_owned(),
            xrechnung_version: "3.0.2".to_owned(),
            zugferd_version: "2.3".to_owned(),
            sepa_pain001: "pain.001.001.09".to_owned(),
            sepa_camt053: "camt.053.001.08".to_owned(),
            dsfinvk_version: "2.3".to_owned(),
            buchungsbelege_years: 8,
            jahresabschluss_years: 10,
            geschaeftsbriefe_years: 6,
            general_years: 2,
            gwg_max_minor: 80_000,
            geschenk_freigrenze_minor: 5_000,
            bewirtung_deductible_pct: 70,
            home_office_day_minor: 600,
            home_office_max_days: 210,
            verpflegung_over_8h_minor: 1_400,
            verpflegung_24h_minor: 2_800,
            kleinunternehmer_prior_max_minor: 2_500_000,
            kleinunternehmer_current_cliff_minor: 10_000_000,
            einvoice_receive_from: "2025-01-01".to_owned(),
            einvoice_over_800k_from: "2027-01-01".to_owned(),
            einvoice_over_800k_threshold_minor: 80_000_000,
            einvoice_all_b2b_from: "2028-01-01".to_owned(),
            kleinbetrag_exempt_minor: 25_000,
            kassenmeldung_active_from: "2025-07-01".to_owned(),
            kassenmeldung_deadline_days: 30,
            bfsg_active_from: "2025-06-28".to_owned(),
            widerrufsbutton_active_from: "2026-06-19".to_owned(),
            eu_ai_act_art50_active_from: "2026-08-02".to_owned(),
            ppwr_own_container_active_from: "2027-02-12".to_owned(),
            gastro_drink_vat_bps: 1900,
            combo_drink_share_bps: 3000,
            gastro_food_vat_schedule: Vec::new(),
            mindestlohn_schedule: Vec::new(),
            est_grundfreibetrag_schedule: Vec::new(),
        }
    }
}

/// Return the compile-time embedded German/EU statutory rulepack.
#[must_use]
pub fn embedded_de_rulepack() -> StatutoryRulepack {
    parse_statutory_rulepack_toml(EMBEDDED_DE_STATUTORY_TOML).unwrap_or_default()
}

/// Resolve active `Mindestlohn` + `Minijob` entry for an ISO `YYYY-MM-DD` date.
#[must_use]
pub fn resolve_mindestlohn(rp: &StatutoryRulepack, iso_date: &str) -> MindestlohnEntry {
    let day = iso_date.trim().get(..10).unwrap_or("2026-12-18");
    rp.mindestlohn_schedule
        .iter()
        .rfind(|e| e.effective_from.as_str() <= day)
        .or_else(|| rp.mindestlohn_schedule.first())
        .cloned()
        .unwrap_or_else(|| MindestlohnEntry {
            effective_from: "2026-01-01".to_owned(),
            hourly_minor: 1390,
            minijob_cap_minor: 60_300,
            midijob_upper_minor: 200_000,
            source: "default".to_owned(),
        })
}

/// Resolve active gastronomy food VAT entry (`dine_in_bps` / `takeaway_bps`) for an ISO `YYYY-MM-DD` date.
#[must_use]
pub fn resolve_gastro_food_vat(rp: &StatutoryRulepack, iso_date: &str) -> GastroFoodVatEntry {
    let day = iso_date.trim().get(..10).unwrap_or("2026-12-18");
    rp.gastro_food_vat_schedule
        .iter()
        .rfind(|e| e.effective_from.as_str() <= day)
        .or_else(|| rp.gastro_food_vat_schedule.first())
        .cloned()
        .unwrap_or_else(|| GastroFoodVatEntry {
            effective_from: "2026-01-01".to_owned(),
            dine_in_bps: 700,
            takeaway_bps: 700,
            source: "default".to_owned(),
        })
}

/// Resolve active `§ 32a EStG` Grundfreibetrag bracket entry for an ISO `YYYY-MM-DD` date.
#[must_use]
pub fn resolve_est_brackets(rp: &StatutoryRulepack, iso_date: &str) -> EstBracketEntry {
    let day = iso_date.trim().get(..10).unwrap_or("2026-12-18");
    rp.est_grundfreibetrag_schedule
        .iter()
        .rfind(|e| e.effective_from.as_str() <= day)
        .or_else(|| rp.est_grundfreibetrag_schedule.first())
        .cloned()
        .unwrap_or_else(|| EstBracketEntry {
            effective_from: "2026-01-01".to_owned(),
            grundfreibetrag_eur: 12_348,
            zone2_end_eur: 17_799,
            zone3_end_eur: 69_878,
            zone4_end_eur: 277_825,
            source: "default".to_owned(),
        })
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalRulepackSync`.
#[must_use]
pub const fn eval_rulepack_sync(
    pqc_sig_valid: bool,
    current_seq: u64,
    manifest_seq: u64,
    now_unix: u64,
    expires_unix: u64,
) -> RulepackSyncDecision {
    if !pqc_sig_valid {
        RulepackSyncDecision::DenyInvalidPqcSig
    } else if manifest_seq <= current_seq {
        RulepackSyncDecision::DenyRollback
    } else if now_unix >= expires_unix {
        RulepackSyncDecision::DenyExpired
    } else {
        RulepackSyncDecision::AcceptNewRulepack
    }
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalMindestlohn`.
#[must_use]
pub fn eval_mindestlohn(rp: &StatutoryRulepack, iso_date: &str, hourly_minor: u64) -> WageCheckDecision {
    let active = resolve_mindestlohn(rp, iso_date);
    if hourly_minor < active.hourly_minor {
        WageCheckDecision::RejectBelowMindestlohn
    } else {
        WageCheckDecision::Compliant
    }
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalEinvoiceMandate` with explicit `§ 34a UStDV`
/// Kleinunternehmer B2B E-Invoice issuance exemption.
#[must_use]
pub fn eval_einvoice_mandate_for_entity(
    rp: &StatutoryRulepack,
    iso_date: &str,
    is_domestic_b2b: bool,
    gross_minor: u64,
    prior_year_turnover_minor: u64,
    is_kleinunternehmer: bool,
) -> EinvoiceMandateDecision {
    if is_kleinunternehmer {
        return EinvoiceMandateDecision::ExemptKleinbetragOrB2c;
    }
    eval_einvoice_mandate(rp, iso_date, is_domestic_b2b, gross_minor, prior_year_turnover_minor)
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalEinvoiceMandate`.
#[must_use]
pub fn eval_einvoice_mandate(
    rp: &StatutoryRulepack,
    iso_date: &str,
    is_domestic_b2b: bool,
    gross_minor: u64,
    prior_year_turnover_minor: u64,
) -> EinvoiceMandateDecision {
    let day = iso_date.trim().get(..10).unwrap_or("2026-12-18");
    if !is_domestic_b2b || gross_minor <= rp.kleinbetrag_exempt_minor {
        EinvoiceMandateDecision::ExemptKleinbetragOrB2c
    } else if day >= rp.einvoice_all_b2b_from.as_str()
        || (day >= rp.einvoice_over_800k_from.as_str()
            && prior_year_turnover_minor > rp.einvoice_over_800k_threshold_minor)
    {
        EinvoiceMandateDecision::RequireEn16931
    } else {
        EinvoiceMandateDecision::PdfAllowedWithConsent
    }
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalKleinunternehmerCliff`.
#[must_use]
pub const fn eval_kleinunternehmer_cliff(
    rp: &StatutoryRulepack,
    prior_year_minor: u64,
    current_ytd_minor: u64,
    invoice_net_minor: u64,
) -> KleinunternehmerCliffDecision {
    if prior_year_minor > rp.kleinunternehmer_prior_max_minor
        || current_ytd_minor.saturating_add(invoice_net_minor)
            > rp.kleinunternehmer_current_cliff_minor
    {
        KleinunternehmerCliffDecision::MustChargeVatImmediately
    } else {
        KleinunternehmerCliffDecision::StayExempt
    }
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalRecordingConsent` (`§ 201 StGB`).
#[must_use]
pub const fn eval_recording_consent(
    has_audio_recording: bool,
    all_participants_consented: bool,
) -> RecordingConsentDecision {
    if has_audio_recording && !all_participants_consented {
        RecordingConsentDecision::DenyUnconsentedRecording
    } else {
        RecordingConsentDecision::AllowIngest
    }
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalElectronicWithdrawal` (June 19, 2026 Widerrufsbutton).
#[must_use]
pub const fn eval_electronic_withdrawal(
    confirmed: bool,
    receipt_queued: bool,
) -> WithdrawalDecision {
    if !confirmed {
        WithdrawalDecision::RejectUnconfirmed
    } else if !receipt_queued {
        WithdrawalDecision::RejectNoReceiptQueued
    } else {
        WithdrawalDecision::WithdrawalRecorded
    }
}

/// Mirrors `Statera.StatutoryRulepackSafety.evalKassenmeldung` (`§ 146a Abs. 4 AO`).
#[must_use]
pub const fn eval_kassenmeldung(
    rp: &StatutoryRulepack,
    is_reported: bool,
    days_since_event: u64,
) -> KassenmeldungStatus {
    if is_reported {
        KassenmeldungStatus::Reported
    } else if days_since_event > rp.kassenmeldung_deadline_days {
        KassenmeldungStatus::OverdueAlert
    } else {
        KassenmeldungStatus::PendingWithinWindow
    }
}

/// Split a German gastronomy combo meal / buffet gross total into `(food_7pct_minor, drink_19pct_minor)`
/// using the BMF simplification share (default 30% drinks / 70% food), strictly conserving cents.
#[must_use]
pub const fn split_combo_meal_minor(rp: &StatutoryRulepack, gross_minor: u64) -> (u64, u64) {
    let drink = gross_minor.saturating_mul(rp.combo_drink_share_bps) / 10_000;
    let food = gross_minor.saturating_sub(drink);
    (food, drink)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_de_rulepack_switches_cleanly_at_2027_cliff() {
        let rp = embedded_de_rulepack();
        assert_eq!(rp.buchungsbelege_years, 8);
        assert_eq!(rp.jahresabschluss_years, 10);
        assert_eq!(resolve_mindestlohn(&rp, "2026-12-31").hourly_minor, 1390);
        assert_eq!(resolve_mindestlohn(&rp, "2026-12-31").minijob_cap_minor, 60_300);
        assert_eq!(resolve_mindestlohn(&rp, "2027-01-01").hourly_minor, 1460);
        assert_eq!(resolve_mindestlohn(&rp, "2027-01-01").minijob_cap_minor, 63_300);
        assert_eq!(resolve_gastro_food_vat(&rp, "2026-12-18").dine_in_bps, 700);
        assert_eq!(resolve_gastro_food_vat(&rp, "2025-12-31").dine_in_bps, 1900);
        assert_eq!(eval_mindestlohn(&rp, "2027-01-01", 1390), WageCheckDecision::RejectBelowMindestlohn);
        assert_eq!(eval_mindestlohn(&rp, "2027-01-01", 1460), WageCheckDecision::Compliant);
        assert_eq!(
            eval_einvoice_mandate(&rp, "2027-01-01", true, 50_000, 90_000_000),
            EinvoiceMandateDecision::RequireEn16931
        );
        assert_eq!(
            eval_einvoice_mandate(&rp, "2027-01-01", true, 25_000, 90_000_000),
            EinvoiceMandateDecision::ExemptKleinbetragOrB2c
        );
        assert_eq!(
            eval_kleinunternehmer_cliff(&rp, 2_000_000, 9_500_000, 600_000),
            KleinunternehmerCliffDecision::MustChargeVatImmediately
        );
        assert_eq!(
            eval_recording_consent(true, false),
            RecordingConsentDecision::DenyUnconsentedRecording
        );
        assert_eq!(
            eval_electronic_withdrawal(true, true),
            WithdrawalDecision::WithdrawalRecorded
        );
        assert_eq!(split_combo_meal_minor(&rp, 10_000), (7_000, 3_000));
    }
}

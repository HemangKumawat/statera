//! Phase 3 Enterprise Domain Math mirroring the 6 new Lean 4 proof modules 1-to-1:
//! - `ConsolidationControlGate.lean` (`HGB § 290` / `§ 311`)
//! - `CashBasisVatConservation.lean` (`§ 20 UStG` `Ist-Versteuerung`)
//! - `FxRevaluationBalance.lean` (unrealized FX revaluation & CTA)
//! - `AvcoFifoGlEquality.lean` (AVCO moving-average & landed-cost GL equality)
//! - `ArbzgMilogCompliance.lean` (`§ 3/4/5 ArbZG`, `§ 17 MiLoG`)
//! - `MinijobCrossEntityAlert.lean` (parameterized cross-entity `Minijob` ceiling)
//!
//! Also provides GS1-128 barcode decoding and ESC/POS / ZVT hardware peripheral framing.

use serde::{Deserialize, Serialize};

use crate::verified_kernels::{arbzg_minijob, hgb_consolidation};
use crate::{CompanyId, MinorUnits};

// ── 1. HGB § 290 / § 311 Consolidation Control Gate ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityRelation {
    Parent,
    ControlledSubsidiary,
    AssociateEquityOnly,
    Unrelated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EliminationDecision {
    EliminateFull(MinorUnits),
    ExcludedNotControlled,
    RejectedZeroAmount,
}

pub const fn classify_hgb_relation(
    is_parent: bool,
    voting_share_bps: u64,
    has_control_agreement: bool,
) -> EntityRelation {
    let p = hgb_consolidation::Parameters { majority_bps: 5_000, associate_min_bps: 2_000 };
    let u = hgb_consolidation::State { is_parent, voting_share_bps, has_control_agreement, counterparty_controlled: false, amount_minor: 0 };
    if is_parent {
        EntityRelation::Parent
    } else if hgb_consolidation::is_controlled_subsidiary(&p, &u) {
        EntityRelation::ControlledSubsidiary
    } else if hgb_consolidation::is_associate(&p, &u) {
        EntityRelation::AssociateEquityOnly
    } else {
        EntityRelation::Unrelated
    }
}

pub const fn is_consolidated_line_by_line(rel: EntityRelation) -> bool {
    matches!(rel, EntityRelation::Parent | EntityRelation::ControlledSubsidiary)
}

pub const fn evaluate_intercompany_elimination(
    seller_rel: EntityRelation,
    buyer_rel: EntityRelation,
    amount_minor: MinorUnits,
) -> EliminationDecision {
    let p = hgb_consolidation::Parameters { majority_bps: 5_000, associate_min_bps: 2_000 };
    let u = hgb_consolidation::State {
        is_parent: matches!(seller_rel, EntityRelation::Parent),
        voting_share_bps: if matches!(seller_rel, EntityRelation::ControlledSubsidiary) { 10_000 } else { 0 },
        has_control_agreement: false,
        counterparty_controlled: is_consolidated_line_by_line(buyer_rel),
        amount_minor,
    };
    if amount_minor == 0 {
        EliminationDecision::RejectedZeroAmount
    } else if hgb_consolidation::can_eliminate_intercompany(&p, &u) {
        EliminationDecision::EliminateFull(amount_minor)
    } else {
        EliminationDecision::ExcludedNotControlled
    }
}

// ── 2. Cash-Basis (`Ist`) VAT Conservation (§ 20 UStG) ──────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VatRegime {
    SollAccrual,
    IstCashBasis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashBasisInvoice {
    pub gross_minor: MinorUnits,
    pub total_vat_minor: MinorUnits,
    pub paid_so_far_minor: MinorUnits,
    pub released_vat_minor: MinorUnits,
}

pub const fn cash_basis_deferred_remaining(inv: CashBasisInvoice) -> MinorUnits {
    inv.total_vat_minor.saturating_sub(inv.released_vat_minor)
}

pub const fn vat_post_account_skr03(regime: VatRegime, rate_bps: u64) -> u64 {
    match regime {
        VatRegime::SollAccrual => {
            if rate_bps == 700 { 1771 } else { 1776 }
        }
        VatRegime::IstCashBasis => {
            if rate_bps == 700 { 1761 } else { 1766 }
        }
    }
}

pub fn release_vat_on_payment(
    inv: CashBasisInvoice,
    payment_minor: MinorUnits,
) -> (CashBasisInvoice, MinorUnits) {
    if payment_minor == 0 || inv.gross_minor == 0 || inv.paid_so_far_minor >= inv.gross_minor {
        return (inv, 0);
    }
    let new_paid = inv.paid_so_far_minor.saturating_add(payment_minor).min(inv.gross_minor);
    let target_released = if new_paid >= inv.gross_minor {
        inv.total_vat_minor
    } else {
        let num = u128::from(new_paid) * u128::from(inv.total_vat_minor);
        let q = u64::try_from(num / u128::from(inv.gross_minor)).unwrap_or(inv.total_vat_minor);
        q.min(inv.total_vat_minor)
    };
    let delta = target_released.saturating_sub(inv.released_vat_minor);
    (
        CashBasisInvoice {
            paid_so_far_minor: new_paid,
            released_vat_minor: inv.released_vat_minor.saturating_add(delta),
            ..inv
        },
        delta,
    )
}

// ── 3. Multi-Currency FX Revaluation & CTA ──────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxRevalEntry {
    pub asset_debit: MinorUnits,
    pub asset_credit: MinorUnits,
    pub fx_gain_credit: MinorUnits,
    pub fx_loss_debit: MinorUnits,
}

pub fn convert_fx_minor(foreign_minor: MinorUnits, rate_micro: u64) -> MinorUnits {
    let prod = u128::from(foreign_minor) * u128::from(rate_micro);
    u64::try_from(prod / 1_000_000).unwrap_or(u64::MAX)
}

pub const fn compute_fx_reval_entry(old_home: MinorUnits, new_home: MinorUnits) -> FxRevalEntry {
    if new_home >= old_home {
        let gain = new_home - old_home;
        FxRevalEntry {
            asset_debit: gain,
            asset_credit: 0,
            fx_gain_credit: gain,
            fx_loss_debit: 0,
        }
    } else {
        let loss = old_home - new_home;
        FxRevalEntry {
            asset_debit: 0,
            asset_credit: loss,
            fx_gain_credit: 0,
            fx_loss_debit: loss,
        }
    }
}

pub const fn reverse_fx_reval_entry(e: FxRevalEntry) -> FxRevalEntry {
    FxRevalEntry {
        asset_debit: e.asset_credit,
        asset_credit: e.asset_debit,
        fx_gain_credit: e.fx_loss_debit,
        fx_loss_debit: e.fx_gain_credit,
    }
}

// ── 4. AVCO Valuation vs GL Stock Equality ──────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvcoPool {
    pub qty: u64,
    pub total_val_minor: MinorUnits,
    pub gl_stock_minor: MinorUnits,
}

pub const fn avco_receive(p: AvcoPool, add_qty: u64, add_val_minor: MinorUnits) -> AvcoPool {
    if add_qty == 0 {
        return p;
    }
    AvcoPool {
        qty: p.qty.saturating_add(add_qty),
        total_val_minor: p.total_val_minor.saturating_add(add_val_minor),
        gl_stock_minor: p.gl_stock_minor.saturating_add(add_val_minor),
    }
}

pub const fn avco_add_landed_cost(p: AvcoPool, landed_minor: MinorUnits) -> AvcoPool {
    if p.qty == 0 || landed_minor == 0 {
        return p;
    }
    AvcoPool {
        qty: p.qty,
        total_val_minor: p.total_val_minor.saturating_add(landed_minor),
        gl_stock_minor: p.gl_stock_minor.saturating_add(landed_minor),
    }
}

pub fn avco_issue(p: AvcoPool, take_qty: u64) -> (AvcoPool, MinorUnits) {
    if take_qty == 0 || take_qty > p.qty || p.qty == 0 {
        return (p, 0);
    }
    let taken_val = if take_qty == p.qty {
        p.total_val_minor
    } else {
        let num = u128::from(p.total_val_minor) * u128::from(take_qty);
        u64::try_from(num / u128::from(p.qty)).unwrap_or(p.total_val_minor)
    };
    (
        AvcoPool {
            qty: p.qty - take_qty,
            total_val_minor: p.total_val_minor.saturating_sub(taken_val),
            gl_stock_minor: p.gl_stock_minor.saturating_sub(taken_val),
        },
        taken_val,
    )
}

// ── 5. ArbZG & § 17 MiLoG Working-Time Compliance ───────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArbzgVerdict {
    Compliant,
    ViolationDailyMax10h,
    ViolationBreakInsufficient,
    ViolationRestPeriod,
    ViolationMilog7DayLate,
}

impl ArbzgVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compliant => "compliant",
            Self::ViolationDailyMax10h => "violation_daily_max_10h",
            Self::ViolationBreakInsufficient => "violation_break_insufficient",
            Self::ViolationRestPeriod => "violation_rest_period",
            Self::ViolationMilog7DayLate => "violation_milog_7day_late",
        }
    }
}

pub const fn required_break_mins(net_work_mins: u64) -> u64 {
    let p = arbzg_minijob::Parameters { minijob_cap_minor: 55_600, hospitality_rest_exception: false };
    let u = arbzg_minijob::State { net_work_mins, break_mins: 0, rest_mins: 0, days_lag: 0, total_monthly_minor: 0 };
    arbzg_minijob::required_break_mins(&p, &u)
}

pub const fn evaluate_shift_compliance(
    net_work_mins: u64,
    break_mins: u64,
    rest_since_prior_end_mins: u64,
    hospitality_rest_exception: bool,
    days_lag_to_record: u64,
) -> ArbzgVerdict {
    let p = arbzg_minijob::Parameters { minijob_cap_minor: 55_600, hospitality_rest_exception };
    let u = arbzg_minijob::State { net_work_mins, break_mins, rest_mins: rest_since_prior_end_mins, days_lag: days_lag_to_record, total_monthly_minor: 0 };
    let min_rest = arbzg_minijob::min_rest_mins(&p, &u);
    if net_work_mins > 600 {
        ArbzgVerdict::ViolationDailyMax10h
    } else if break_mins < required_break_mins(net_work_mins) {
        ArbzgVerdict::ViolationBreakInsufficient
    } else if rest_since_prior_end_mins < min_rest {
        ArbzgVerdict::ViolationRestPeriod
    } else if days_lag_to_record > 7 {
        ArbzgVerdict::ViolationMilog7DayLate
    } else {
        debug_assert!(arbzg_minijob::shift_compliant(&p, &u));
        ArbzgVerdict::Compliant
    }
}

// ── 6. Parameterized Cross-Entity Minijob Alert (§ 8 SGB IV) ────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityWage {
    pub company_id: CompanyId,
    pub gross_minor: MinorUnits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MinijobVerdict {
    WithinCap(MinorUnits),
    NearCapWarning(MinorUnits),
    BreachCrossEntityCap(MinorUnits),
}

pub fn evaluate_minijob_cap(
    cap_minor: MinorUnits,
    warn_margin_minor: MinorUnits,
    wages: &[EntityWage],
) -> MinijobVerdict {
    let total: MinorUnits = wages.iter().fold(0_u64, |a, w| a.saturating_add(w.gross_minor));
    let p = arbzg_minijob::Parameters { minijob_cap_minor: cap_minor, hospitality_rest_exception: false };
    let u = arbzg_minijob::State { net_work_mins: 0, break_mins: 0, rest_mins: 0, days_lag: 0, total_monthly_minor: total };
    if arbzg_minijob::minijob_breached(&p, &u) {
        MinijobVerdict::BreachCrossEntityCap(total - cap_minor)
    } else if total.saturating_add(warn_margin_minor) >= cap_minor {
        MinijobVerdict::NearCapWarning(cap_minor - total)
    } else {
        MinijobVerdict::WithinCap(cap_minor - total)
    }
}

// ── 7. Declining-Balance AfA & GS1-128 / ESC-POS / ZVT Helpers ──────────────

/// Compute declining-balance `AfA` schedule whose sum equals `base_minor` exactly
/// (switches to straight-line when higher and absorbs any rounding cents on the final period).
pub fn declining_balance_schedule(
    base_minor: MinorUnits,
    periods: usize,
    rate_bps: u64,
) -> Vec<MinorUnits> {
    if periods == 0 || base_minor == 0 {
        return Vec::new();
    }
    let mut rem = base_minor;
    let mut out = Vec::with_capacity(periods);
    for idx in 0..periods {
        let left = periods - idx;
        if left == 1 {
            out.push(rem);
            rem = 0;
        } else {
            let linear = rem / u64::try_from(left).unwrap_or(1);
            let decl = u64::try_from((u128::from(rem) * u128::from(rate_bps)) / 10_000)
                .unwrap_or(linear);
            let step = decl.max(linear).min(rem);
            out.push(step);
            rem = rem.saturating_sub(step);
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gs1Parsed {
    pub gtin: Option<String>,
    pub batch_lot: Option<String>,
    pub expiry_yymmdd: Option<String>,
    pub serial: Option<String>,
}

/// Parse human-readable parenthesized GS1-128 strings e.g. `(01)04012345678901(17)270630(10)LOT42`.
pub fn parse_gs1_128(raw: &str) -> Gs1Parsed {
    let mut res = Gs1Parsed::default();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'('
            && let Some(rel_end) = raw[i + 1..].find(')')
        {
            let ai = &raw[i + 1..i + 1 + rel_end];
            let val_start = i + 2 + rel_end;
            let val_end = raw[val_start..].find('(').map_or(raw.len(), |p| val_start + p);
            let val = raw[val_start..val_end].trim().to_owned();
            match ai {
                "01" => res.gtin = Some(val),
                "10" => res.batch_lot = Some(val),
                "17" => res.expiry_yymmdd = Some(val),
                "21" => res.serial = Some(val),
                _ => {}
            }
            i = val_end;
            continue;
        }
        i += 1;
    }
    res
}

/// Build an ESC/POS binary thermal receipt buffer (ESC @ init, UTF-8 text lines, GS V cut).
pub fn encode_escpos_receipt(lines: &[&str]) -> Vec<u8> {
    let mut buf = vec![0x1B, 0x40]; // ESC @ initialize
    for line in lines {
        buf.extend_from_slice(line.as_bytes());
        buf.push(b'\n');
    }
    buf.extend_from_slice(&[0x1D, 0x56, 0x41, 0x03]); // GS V A 3 partial cut
    buf
}

/// Build a ZVT German card-terminal Authorization frame (`06 01`, 6-byte BCD amount in cents).
pub fn encode_zvt_authorization(amount_minor: MinorUnits) -> Vec<u8> {
    let digits = format!("{amount_minor:012}");
    let b = digits.as_bytes();
    let mut bcd = Vec::with_capacity(6);
    let (pairs, _) = b.as_chunks::<2>();
    for pair in pairs {
        let hi = pair[0].saturating_sub(b'0') & 0x0F;
        let lo = pair[1].saturating_sub(b'0') & 0x0F;
        bcd.push((hi << 4) | lo);
    }
    let mut frame = vec![0x06, 0x01, 0x0A, 0x04];
    frame.extend_from_slice(&bcd);
    frame.extend_from_slice(&[0x49, 0x09, 0x78]); // Currency code 0978 (EUR)
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase3_core_math_invariants_hold() {
        assert_eq!(classify_hgb_relation(false, 2_900, false), EntityRelation::AssociateEquityOnly);
        assert_eq!(
            evaluate_intercompany_elimination(EntityRelation::Parent, EntityRelation::AssociateEquityOnly, 50_000),
            EliminationDecision::ExcludedNotControlled
        );
        assert_eq!(
            evaluate_intercompany_elimination(EntityRelation::Parent, EntityRelation::ControlledSubsidiary, 50_000),
            EliminationDecision::EliminateFull(50_000)
        );

        let inv = CashBasisInvoice { gross_minor: 11_900, total_vat_minor: 1_900, paid_so_far_minor: 0, released_vat_minor: 0 };
        let (i1, d1) = release_vat_on_payment(inv, 5_950);
        let (i2, d2) = release_vat_on_payment(i1, 5_950);
        assert_eq!(d1 + d2, 1_900);
        assert_eq!(cash_basis_deferred_remaining(i2), 0);

        let fx = compute_fx_reval_entry(100_000, 108_500);
        assert_eq!(fx.asset_debit, 8_500);
        assert_eq!(fx.fx_gain_credit, 8_500);
        let rev = reverse_fx_reval_entry(fx);
        assert_eq!(rev.asset_credit, 8_500);
        assert_eq!(rev.fx_loss_debit, 8_500);

        let p0 = AvcoPool { qty: 0, total_val_minor: 0, gl_stock_minor: 0 };
        let p1 = avco_receive(p0, 10, 10_000);
        let p2 = avco_add_landed_cost(p1, 500);
        let (p3, taken) = avco_issue(p2, 4);
        assert_eq!(p3.total_val_minor, p3.gl_stock_minor);
        assert_eq!(taken + p3.total_val_minor, 10_500);

        assert_eq!(evaluate_shift_compliance(601, 45, 700, false, 1), ArbzgVerdict::ViolationDailyMax10h);
        assert_eq!(evaluate_shift_compliance(480, 30, 650, false, 1), ArbzgVerdict::ViolationRestPeriod);
        assert_eq!(evaluate_shift_compliance(480, 30, 660, false, 8), ArbzgVerdict::ViolationMilog7DayLate);
        assert_eq!(evaluate_shift_compliance(480, 30, 660, false, 2), ArbzgVerdict::Compliant);

        let mj = evaluate_minijob_cap(60_300, 5_000, &[
            EntityWage { company_id: 1, gross_minor: 35_000 },
            EntityWage { company_id: 2, gross_minor: 30_000 },
        ]);
        assert_eq!(mj, MinijobVerdict::BreachCrossEntityCap(4_700));

        let sch = declining_balance_schedule(100_000, 5, 2_500);
        assert_eq!(sch.iter().sum::<u64>(), 100_000);

        let gs1 = parse_gs1_128("(01)04012345678901(17)270630(10)BATCH-A(21)SN99");
        assert_eq!(gs1.gtin.as_deref(), Some("04012345678901"));
        assert_eq!(gs1.expiry_yymmdd.as_deref(), Some("270630"));
        assert_eq!(gs1.batch_lot.as_deref(), Some("BATCH-A"));
        assert_eq!(gs1.serial.as_deref(), Some("SN99"));

        assert!(encode_escpos_receipt(&["STATERA POS", "TOTAL EUR 12.50"]).ends_with(&[0x1D, 0x56, 0x41, 0x03]));
        assert_eq!(encode_zvt_authorization(12_345)[4..10], [0x00, 0x00, 0x00, 0x01, 0x23, 0x45]);
    }
}

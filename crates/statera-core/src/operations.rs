//! Slice S5 Operations Invariants mirroring `proof/SubscriptionsAndRental.lean` 1-to-1:
//! - Subscription proration (`goods` untouched, `service` bounded), collection-lock safety,
//!   idempotent period billing, and SEPA `pain.008` mandate/EUR gate.
//! - Half-open `[start_ms, end_ms)` physical asset/venue reservation disjointness.
//! - Sticky SLA failure and frozen posted payroll contract dates.

use serde::{Deserialize, Serialize};

use crate::{CompanyId, MinorUnits};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductKind {
    Service,
    Goods,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockState {
    Clear,
    Unknown,
    Failed,
}

/// Mirrors `Statera.SubscriptionsAndRental.prorateMinor`.
pub fn prorate_minor(
    kind: ProductKind,
    full_minor: MinorUnits,
    remaining_days: u64,
    period_days: u64,
) -> MinorUnits {
    match kind {
        ProductKind::Goods => full_minor,
        ProductKind::Service => {
            if period_days == 0 || remaining_days >= period_days {
                full_minor
            } else {
                u64::try_from(
                    (u128::from(full_minor) * u128::from(remaining_days)) / u128::from(period_days),
                )
                .unwrap_or(full_minor)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillOutcome {
    Billed,
    BlockedUnknownLock,
    AlreadyBilledNoop,
    RejectedInactive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubContract {
    pub active: bool,
    pub lock: LockState,
    pub billed_periods: Vec<u64>,
}

/// Mirrors `Statera.SubscriptionsAndRental.billPeriod`.
pub fn bill_period(c: &SubContract, period: u64) -> (SubContract, BillOutcome) {
    if !c.active {
        return (c.clone(), BillOutcome::RejectedInactive);
    }
    if c.lock == LockState::Unknown {
        return (c.clone(), BillOutcome::BlockedUnknownLock);
    }
    if c.billed_periods.contains(&period) {
        return (c.clone(), BillOutcome::AlreadyBilledNoop);
    }
    let mut next = c.clone();
    next.billed_periods.push(period);
    (next, BillOutcome::Billed)
}

/// Mirrors `Statera.SubscriptionsAndRental.admitSepaDirectDebit`.
pub fn admit_sepa_direct_debit(mandate_active: bool, is_eur: bool) -> bool {
    mandate_active && is_eur
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reservation {
    pub company_id: CompanyId,
    pub asset_id: u64,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookOutcome {
    Confirmed,
    RejectedInvalidRange,
    RejectedOverlap,
}

/// Calls Lanyon-synthesized `verified_kernels::interval_booking::intervals_overlap`.
pub fn half_open_overlap(a: Reservation, b: Reservation) -> bool {
    crate::verified_kernels::interval_booking::intervals_overlap(
        &crate::verified_kernels::interval_booking::Parameters {
            same_company: a.company_id == b.company_id,
            same_asset: a.asset_id == b.asset_id,
        },
        &crate::verified_kernels::interval_booking::State {
            start_a: a.start_ms,
            end_a: a.end_ms,
            start_b: b.start_ms,
            end_b: b.end_ms,
        },
    )
}

/// Calls Lanyon-synthesized `verified_kernels::interval_booking::interval_valid` & `intervals_overlap`.
pub fn confirm_reservation(
    existing: &[Reservation],
    r: Reservation,
) -> (Vec<Reservation>, BookOutcome) {
    let valid = crate::verified_kernels::interval_booking::interval_valid(
        &crate::verified_kernels::interval_booking::Parameters {
            same_company: true,
            same_asset: true,
        },
        &crate::verified_kernels::interval_booking::State {
            start_a: r.start_ms,
            end_a: r.end_ms,
            start_b: r.start_ms,
            end_b: r.end_ms,
        },
    );
    if !valid {
        return (existing.to_vec(), BookOutcome::RejectedInvalidRange);
    }
    if existing.iter().any(|&e| half_open_overlap(e, r)) {
        return (existing.to_vec(), BookOutcome::RejectedOverlap);
    }
    let mut out = existing.to_vec();
    out.push(r);
    (out, BookOutcome::Confirmed)
}

/// Mirrors `Statera.SubscriptionsAndRental.updateSlaFailed`.
pub fn update_sla_failed(already_failed: bool, breached_now: bool) -> bool {
    already_failed || breached_now
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayrollContract {
    pub start_date: u64,
    pub end_date: u64,
    pub has_posted_run: bool,
}

/// Mirrors `Statera.SubscriptionsAndRental.editPayrollContractDates`.
pub fn edit_payroll_contract_dates(
    c: PayrollContract,
    new_start: u64,
    new_end: u64,
) -> PayrollContract {
    if c.has_posted_run {
        c
    } else {
        PayrollContract {
            start_date: new_start,
            end_date: new_end,
            has_posted_run: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscriptions_reservations_sla_and_payroll_match_lean_proofs() {
        assert_eq!(prorate_minor(ProductKind::Goods, 9_900, 10, 30), 9_900);
        assert_eq!(prorate_minor(ProductKind::Service, 9_900, 10, 30), 3_300);
        assert!(admit_sepa_direct_debit(true, true));
        assert!(!admit_sepa_direct_debit(true, false));

        let blocked = SubContract {
            active: true,
            lock: LockState::Unknown,
            billed_periods: Vec::new(),
        };
        assert_eq!(bill_period(&blocked, 202_612).1, BillOutcome::BlockedUnknownLock);

        let ok_sub = SubContract {
            active: true,
            lock: LockState::Clear,
            billed_periods: Vec::new(),
        };
        let (s1, o1) = bill_period(&ok_sub, 202_612);
        assert_eq!(o1, BillOutcome::Billed);
        assert_eq!(bill_period(&s1, 202_612).1, BillOutcome::AlreadyBilledNoop);

        let r1 = Reservation {
            company_id: 1,
            asset_id: 7,
            start_ms: 1_000,
            end_ms: 2_000,
        };
        let (ex1, bo1) = confirm_reservation(&[], r1);
        assert_eq!(bo1, BookOutcome::Confirmed);
        // Overlapping rejected
        let r_ov = Reservation {
            company_id: 1,
            asset_id: 7,
            start_ms: 1_500,
            end_ms: 2_500,
        };
        assert_eq!(confirm_reservation(&ex1, r_ov).1, BookOutcome::RejectedOverlap);
        // Touching endpoint allowed
        let r_touch = Reservation {
            company_id: 1,
            asset_id: 7,
            start_ms: 2_000,
            end_ms: 3_000,
        };
        assert_eq!(confirm_reservation(&ex1, r_touch).1, BookOutcome::Confirmed);

        assert!(update_sla_failed(true, false));
        let pc = PayrollContract {
            start_date: 20_260_101,
            end_date: 20_261_231,
            has_posted_run: true,
        };
        assert_eq!(edit_payroll_contract_dates(pc, 20_260_201, 20_261_231), pc);
    }
}

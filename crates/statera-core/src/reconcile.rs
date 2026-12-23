//! Slice S5 Accounting Invariants mirroring `proof/ReconcileAndLocks.lean` 1-to-1:
//! - Five-tier lock-date hierarchy (monotonic `hard_lock_date`, tax lock across all journals)
//! - Exact minor-unit partial/full bank reconciliation with local unreconcile (prevents partial-reconcile & provider residual corruption)
//! - Exact integer straight-line fixed-asset depreciation schedules (zero cent drift).

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

/// Five-tier Legacy ERP lock-date hierarchy (`YYYYMMDD` integers; `0` = unset).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockDates {
    pub fiscalyear_lock: u64,
    pub tax_lock: u64,
    pub sale_lock: u64,
    pub purchase_lock: u64,
    pub hard_lock: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalKind {
    Sale,
    Purchase,
    Bank,
    General,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockDecision {
    Allowed,
    RejectedHardLock,
    RejectedFiscalLock,
    RejectedTaxLock,
    RejectedSaleLock,
    RejectedPurchaseLock,
}

/// Mirrors `Statera.ReconcileAndLocks.checkPostDate`.
pub fn check_post_date(
    locks: LockDates,
    post_date: u64,
    kind: JournalKind,
    has_tax: bool,
) -> LockDecision {
    if locks.hard_lock > 0 && post_date <= locks.hard_lock {
        LockDecision::RejectedHardLock
    } else if has_tax && locks.tax_lock > 0 && post_date <= locks.tax_lock {
        LockDecision::RejectedTaxLock
    } else if locks.fiscalyear_lock > 0 && post_date <= locks.fiscalyear_lock {
        LockDecision::RejectedFiscalLock
    } else if kind == JournalKind::Sale && locks.sale_lock > 0 && post_date <= locks.sale_lock {
        LockDecision::RejectedSaleLock
    } else if kind == JournalKind::Purchase
        && locks.purchase_lock > 0
        && post_date <= locks.purchase_lock
    {
        LockDecision::RejectedPurchaseLock
    } else {
        LockDecision::Allowed
    }
}

/// Mirrors `Statera.ReconcileAndLocks.advanceHardLock` (strictly monotonic forward).
pub fn advance_hard_lock(locks: LockDates, new_date: u64) -> LockDates {
    if new_date > locks.hard_lock {
        LockDates {
            hard_lock: new_date,
            ..locks
        }
    } else {
        locks
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartialMatch {
    pub id: u64,
    pub bank_line_id: u64,
    pub invoice_id: u64,
    pub amount_minor: MinorUnits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconcileState {
    pub bank_open_minor: MinorUnits,
    pub invoice_open_minor: MinorUnits,
    pub partials: Vec<PartialMatch>,
    pub next_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconcileOutcome {
    Matched,
    RejectedZero,
    RejectedExceedsOpen,
    RejectedProviderMustMatchFull,
}

/// Mirrors `Statera.ReconcileAndLocks.applyPartialMatch`.
pub fn apply_partial_match(
    s: &ReconcileState,
    bank_line_id: u64,
    invoice_id: u64,
    amount_minor: MinorUnits,
    is_provider_capture: bool,
) -> (ReconcileState, ReconcileOutcome) {
    if amount_minor == 0 {
        return (s.clone(), ReconcileOutcome::RejectedZero);
    }
    if amount_minor > s.bank_open_minor || amount_minor > s.invoice_open_minor {
        return (s.clone(), ReconcileOutcome::RejectedExceedsOpen);
    }
    if is_provider_capture && amount_minor != s.bank_open_minor {
        return (s.clone(), ReconcileOutcome::RejectedProviderMustMatchFull);
    }
    let mut next = s.clone();
    next.bank_open_minor -= amount_minor;
    next.invoice_open_minor -= amount_minor;
    next.partials.push(PartialMatch {
        id: next.next_id,
        bank_line_id,
        invoice_id,
        amount_minor,
    });
    next.next_id = next.next_id.saturating_add(1);
    (next, ReconcileOutcome::Matched)
}

/// Mirrors `Statera.ReconcileAndLocks.removePartial` (strictly local unreconcile).
pub fn remove_partial(partials: &[PartialMatch], target_id: u64) -> Vec<PartialMatch> {
    partials
        .iter()
        .filter(|p| p.id != target_id)
        .cloned()
        .collect()
}

pub fn is_fully_reconciled(open_minor: MinorUnits) -> bool {
    open_minor == 0
}

pub fn matching_label(partials: &[PartialMatch], open_minor: MinorUnits) -> Option<&'static str> {
    if partials.is_empty() {
        None
    } else if open_minor == 0 {
        Some("FULL")
    } else {
        Some("PARTIAL")
    }
}

/// Mirrors `Statera.ReconcileAndLocks.straightLineSchedule` (exact integer partition, zero cent drift).
pub fn straight_line_schedule(base: MinorUnits, periods: u64) -> Vec<MinorUnits> {
    if periods == 0 {
        return Vec::new();
    }
    let capped = periods.min(1200);
    let q = base / capped;
    let r = base % capped;
    let mut out = Vec::with_capacity(usize::try_from(capped).unwrap_or(1200));
    for _ in 0..(capped - 1) {
        out.push(q);
    }
    out.push(q + r);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_dates_reconcile_and_depreciation_match_lean_theorems() {
        let locks = LockDates {
            fiscalyear_lock: 20_251_231,
            tax_lock: 20_261_130,
            sale_lock: 0,
            purchase_lock: 0,
            hard_lock: 20_251_231,
        };
        assert_eq!(advance_hard_lock(locks, 20_240_101).hard_lock, 20_251_231);
        assert_eq!(advance_hard_lock(locks, 20_260_630).hard_lock, 20_260_630);
        assert_eq!(
            check_post_date(locks, 20_261_115, JournalKind::General, true),
            LockDecision::RejectedTaxLock
        );
        assert_eq!(
            check_post_date(locks, 20_251_231, JournalKind::Sale, false),
            LockDecision::RejectedHardLock
        );

        let st = ReconcileState {
            bank_open_minor: 10_000,
            invoice_open_minor: 10_000,
            partials: Vec::new(),
            next_id: 1,
        };
        assert_eq!(
            apply_partial_match(&st, 1, 1, 4_000, true).1,
            ReconcileOutcome::RejectedProviderMustMatchFull
        );
        let (st1, o1) = apply_partial_match(&st, 1, 1, 4_000, false);
        assert_eq!(o1, ReconcileOutcome::Matched);
        let (st2, o2) = apply_partial_match(&st1, 2, 1, 6_000, false);
        assert_eq!(o2, ReconcileOutcome::Matched);
        assert!(is_fully_reconciled(st2.invoice_open_minor));
        assert_eq!(matching_label(&st2.partials, st2.invoice_open_minor), Some("FULL"));
        // Local unreconcile keeps partial #2 intact
        let rem = remove_partial(&st2.partials, 1);
        assert_eq!(rem.len(), 1);
        assert_eq!(rem[0].id, 2);

        let sched = straight_line_schedule(100_000, 3);
        assert_eq!(sched, vec![33_333, 33_333, 33_334]);
        assert_eq!(sched.iter().sum::<u64>(), 100_000);
    }
}

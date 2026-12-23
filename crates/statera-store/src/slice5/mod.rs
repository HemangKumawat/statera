//! Slice S5 Enterprise Parity Store:
//! - Five-tier monotonic lock dates (`ReconcileAndLocks.lean`)
//! - Fixed-asset straight-line depreciation boards
//! - FIFO inventory valuation layers (`SUM(layers) == GL Stock 3980`)
//! - Subscriptions & idempotent recurring billing
//! - Unified half-open `[start_ms, end_ms)` non-overlapping reservations on `banquet_bookings`.

mod assets_fifo;
mod subs_rental;

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::idempotency::ApplyOutcome;
use statera_core::operations::{BillOutcome, BookOutcome, LockState, ProductKind};
use statera_core::reconcile::{LockDates, advance_hard_lock};
use statera_core::valuation::{ValOutcome, ValuationLayer};
use statera_core::{CompanyId, MinorUnits, PeriodId, ProductId, Qty};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixedAssetRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub acquisition_minor: MinorUnits,
    pub salvage_minor: MinorUnits,
    pub periods_total: u64,
    pub periods_posted: u64,
    pub schedule_minor: Vec<MinorUnits>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DepreciationRunResult {
    pub asset_id: u64,
    pub period_index: u64,
    pub amount_minor: MinorUnits,
    pub outcome: ApplyOutcome,
    pub move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FifoSummary {
    pub product_id: ProductId,
    pub layers: Vec<ValuationLayer>,
    pub total_qty: Qty,
    pub sum_layers_minor: MinorUnits,
    pub gl_stock_account_minor: u64,
    pub invariant_holds: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FifoIssueResult {
    pub product_id: ProductId,
    pub taken_qty: Qty,
    pub cogs_minor: MinorUnits,
    pub outcome: ValOutcome,
    pub move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub customer_name: String,
    pub plan_name: String,
    pub product_kind: ProductKind,
    pub recurring_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub active: bool,
    pub collection_lock: LockState,
    pub billed_periods: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubBillResult {
    pub contract_id: u64,
    pub period_id: PeriodId,
    pub outcome: BillOutcome,
    pub billed_gross_minor: MinorUnits,
    pub move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReservationRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub asset_id: u64,
    pub asset_name: String,
    pub guest_or_customer: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReservationBookResult {
    pub outcome: BookOutcome,
    pub reservation: Option<ReservationRow>,
}

impl StateraDb {
    pub fn ensure_slice5_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }

    pub fn get_lock_dates(&self, company_id: CompanyId) -> Result<LockDates, StoreError> {
        let row: Option<(i64, i64, i64, i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT fiscalyear_lock, tax_lock, sale_lock, purchase_lock, hard_lock
                 FROM company_lock_dates WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        match row {
            None => Ok(LockDates::default()),
            Some((fy, tx, sa, pu, ha)) => Ok(LockDates {
                fiscalyear_lock: to_u64(fy)?,
                tax_lock: to_u64(tx)?,
                sale_lock: to_u64(sa)?,
                purchase_lock: to_u64(pu)?,
                hard_lock: to_u64(ha)?,
            }),
        }
    }

    /// Update lock dates while strictly enforcing `hard_lock_monotonic` (`ReconcileAndLocks.lean`)
    /// and 8-digit `YYYYMMDD` date validity (rejecting 6-digit `YYYYMM` fail-open inputs).
    pub fn set_lock_dates(
        &mut self,
        company_id: CompanyId,
        requested: LockDates,
    ) -> Result<LockDates, StoreError> {
        for (lbl, v) in [
            ("fiscalyear_lock", requested.fiscalyear_lock),
            ("tax_lock", requested.tax_lock),
            ("sale_lock", requested.sale_lock),
            ("purchase_lock", requested.purchase_lock),
            ("hard_lock", requested.hard_lock),
        ] {
            if v != 0 {
                let (y, m, d) = (i32::try_from(v / 10_000).unwrap_or(0), u32::try_from((v / 100) % 100).unwrap_or(0), u32::try_from(v % 100).unwrap_or(0));
                if !(19_700_101..=29_991_231).contains(&v) || chrono::NaiveDate::from_ymd_opt(y, m, d).is_none() {
                    return Err(StoreError::Integrity(format!("invalid {lbl} '{v}': expected 0 or valid 8-digit YYYYMMDD date")));
                }
            }
        }
        let current = self.get_lock_dates(company_id)?;
        let effective_hard = advance_hard_lock(current, requested.hard_lock).hard_lock;
        let saved = LockDates {
            hard_lock: effective_hard,
            ..requested
        };
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO company_lock_dates
             (company_id, fiscalyear_lock, tax_lock, sale_lock, purchase_lock, hard_lock)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id) DO UPDATE SET
               fiscalyear_lock = excluded.fiscalyear_lock,
               tax_lock = excluded.tax_lock,
               sale_lock = excluded.sale_lock,
               purchase_lock = excluded.purchase_lock,
               hard_lock = excluded.hard_lock",
            params![
                to_i64(company_id)?,
                to_i64(saved.fiscalyear_lock)?,
                to_i64(saved.tax_lock)?,
                to_i64(saved.sale_lock)?,
                to_i64(saved.purchase_lock)?,
                to_i64(saved.hard_lock)?
            ],
        )?;
        let payload = format!(
            "locks.set|company={company_id}|fy={}|tax={}|hard={}",
            saved.fiscalyear_lock, saved.tax_lock, saved.hard_lock
        );
        signer.append_tx(&tx, "locks.set", payload.as_bytes())?;
        tx.commit()?;
        Ok(saved)
    }
}

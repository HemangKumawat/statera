//! Slice S5 Enterprise Parity Store (SQLite WAL single-writer + `ML-DSA-65` audit chain):
//! - Five-tier monotonic lock dates (`ReconcileAndLocks.lean`)
//! - Fixed-asset straight-line depreciation boards (zero cent drift, idempotent monthly posting)
//! - FIFO inventory valuation layers (`SUM(layers) == GL Stock 3980`, `ValuationAndMrp.lean`)
//! - Subscriptions & idempotent recurring billing (`SubscriptionsAndRental.lean`)
//! - Half-open `[start_ms, end_ms)` non-overlapping venue/equipment reservations.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::idempotency::{ApplyOutcome, InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::operations::{
    BillOutcome, BookOutcome, LockState, ProductKind, Reservation, SubContract, bill_period,
    confirm_reservation,
};
use statera_core::reconcile::{LockDates, advance_hard_lock, straight_line_schedule};
use statera_core::valuation::{
    ValOutcome, ValuationLayer, ValuationState, issue_from_head_layer, receive_layer,
    sum_layer_val,
};
use statera_core::{CompanyId, MinorUnits, PeriodId, ProductId, Qty};

use crate::db::{PostResult, StateraDb, StoreError};

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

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
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS company_lock_dates (
                company_id INTEGER PRIMARY KEY,
                fiscalyear_lock INTEGER NOT NULL DEFAULT 0,
                tax_lock INTEGER NOT NULL DEFAULT 0,
                sale_lock INTEGER NOT NULL DEFAULT 0,
                purchase_lock INTEGER NOT NULL DEFAULT 0,
                hard_lock INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS fixed_assets (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                acquisition_minor INTEGER NOT NULL CHECK (acquisition_minor >= 0),
                salvage_minor INTEGER NOT NULL DEFAULT 0,
                periods_total INTEGER NOT NULL CHECK (periods_total > 0),
                periods_posted INTEGER NOT NULL DEFAULT 0,
                schedule_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS stock_valuation_layers (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                product_id INTEGER NOT NULL,
                rem_qty INTEGER NOT NULL CHECK (rem_qty >= 0),
                rem_val_minor INTEGER NOT NULL CHECK (rem_val_minor >= 0),
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS subscription_contracts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                customer_name TEXT NOT NULL,
                plan_name TEXT NOT NULL,
                product_kind TEXT NOT NULL,
                recurring_minor INTEGER NOT NULL CHECK (recurring_minor > 0),
                vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
                active INTEGER NOT NULL DEFAULT 1,
                collection_lock TEXT NOT NULL DEFAULT 'clear',
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS subscription_invoices (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                contract_id INTEGER NOT NULL REFERENCES subscription_contracts(id),
                period_id INTEGER NOT NULL,
                gross_minor INTEGER NOT NULL,
                move_id INTEGER,
                created_at TEXT NOT NULL,
                UNIQUE (company_id, contract_id, period_id)
            );
            CREATE TABLE IF NOT EXISTS reservations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                asset_id INTEGER NOT NULL,
                asset_name TEXT NOT NULL,
                guest_or_customer TEXT NOT NULL,
                start_ms INTEGER NOT NULL,
                end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
                state TEXT NOT NULL DEFAULT 'confirmed',
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_reservations_asset
                ON reservations (company_id, asset_id, start_ms, end_ms);",
        )?;
        // Seed clean-room SKR03 Enterprise accounts idempotently (Fixed Assets, Stock Valuation, COGS, Depreciation)
        for (code, en, de, kind) in [
            (200_i64, "Accumulated Depreciation", "Kumulierte Abschreibungen", "asset"),
            (3000_i64, "Cost of Goods Sold", "Wareneinsatz", "expense"),
            (3980_i64, "Inventory Stock Valuation", "Bestand Waren", "asset"),
            (4830_i64, "Depreciation Expense", "Abschreibungen auf Sachanlagen", "expense"),
        ] {
            self.conn_ref().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                 VALUES (1, ?1, NULL, ?2, ?3, ?4)",
                params![code, en, de, kind],
            )?;
        }
        Ok(())
    }

    // ============================================================
    // 1. Five-Tier Monotonic Lock Dates
    // ============================================================

    pub fn get_lock_dates(&self, company_id: CompanyId) -> Result<LockDates, StoreError> {
        self.ensure_slice5_tables()?;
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

    /// Update lock dates while strictly enforcing `hard_lock_monotonic` (`ReconcileAndLocks.lean`).
    pub fn set_lock_dates(
        &mut self,
        company_id: CompanyId,
        requested: LockDates,
    ) -> Result<LockDates, StoreError> {
        let current = self.get_lock_dates(company_id)?;
        let effective_hard = advance_hard_lock(current, requested.hard_lock).hard_lock;
        let saved = LockDates {
            hard_lock: effective_hard,
            ..requested
        };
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
        Self::append_audit_event_tx(&tx, "locks.set", payload.as_bytes())?;
        tx.commit()?;
        Ok(saved)
    }

    // ============================================================
    // 2. Fixed Assets & Exact Straight-Line Depreciation
    // ============================================================

    pub fn create_fixed_asset(
        &mut self,
        company_id: CompanyId,
        name: &str,
        acquisition_minor: MinorUnits,
        salvage_minor: MinorUnits,
        periods_total: u64,
    ) -> Result<FixedAssetRow, StoreError> {
        self.ensure_slice5_tables()?;
        let base = acquisition_minor.saturating_sub(salvage_minor);
        let schedule = straight_line_schedule(base, periods_total);
        let sched_json = serde_json::to_string(&schedule)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO fixed_assets
             (company_id, name, acquisition_minor, salvage_minor, periods_total, periods_posted, schedule_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7)",
            params![
                to_i64(company_id)?,
                name,
                to_i64(acquisition_minor)?,
                to_i64(salvage_minor)?,
                to_i64(periods_total)?,
                sched_json,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("asset.create|id={id}|base={base}|periods={periods_total}");
        Self::append_audit_event_tx(&tx, "asset.create", payload.as_bytes())?;
        tx.commit()?;
        self.get_fixed_asset(id)
    }

    pub fn get_fixed_asset(&self, asset_id: u64) -> Result<FixedAssetRow, StoreError> {
        struct RawAsset {
            cid: i64,
            name: String,
            acq: i64,
            salv: i64,
            ptot: i64,
            ppost: i64,
            sjson: String,
        }
        self.ensure_slice5_tables()?;
        let row: Option<RawAsset> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, name, acquisition_minor, salvage_minor, periods_total, periods_posted, schedule_json
                 FROM fixed_assets WHERE id = ?1",
                params![to_i64(asset_id)?],
                |r| {
                    Ok(RawAsset {
                        cid: r.get(0)?,
                        name: r.get(1)?,
                        acq: r.get(2)?,
                        salv: r.get(3)?,
                        ptot: r.get(4)?,
                        ppost: r.get(5)?,
                        sjson: r.get(6)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("fixed asset #{asset_id}")))?;
        let schedule_minor: Vec<MinorUnits> = serde_json::from_str(&raw.sjson)?;
        Ok(FixedAssetRow {
            id: asset_id,
            company_id: to_u64(raw.cid)?,
            name: raw.name,
            acquisition_minor: to_u64(raw.acq)?,
            salvage_minor: to_u64(raw.salv)?,
            periods_total: to_u64(raw.ptot)?,
            periods_posted: to_u64(raw.ppost)?,
            schedule_minor,
        })
    }

    /// Post one monthly depreciation installment idempotently to GL (`4830` / `200`).
    pub fn post_asset_depreciation_step(
        &mut self,
        asset_id: u64,
        period_id: PeriodId,
    ) -> Result<DepreciationRunResult, StoreError> {
        let asset = self.get_fixed_asset(asset_id)?;
        let idx = usize::try_from(asset.periods_posted).map_err(|_| StoreError::IntConv)?;
        let Some(&amt) = asset.schedule_minor.get(idx) else {
            return Ok(DepreciationRunResult {
                asset_id,
                period_index: asset.periods_posted,
                amount_minor: 0,
                outcome: ApplyOutcome::DuplicateNoop,
                move_id: None,
            });
        };
        let step_num = asset.periods_posted + 1;
        let idem_key = format!("asset:{asset_id}:step:{step_num}");
        let draft = JournalMove {
            id: 0,
            company_id: asset.company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("DEP-{asset_id}-{step_num}"),
            lines: vec![
                JournalLine {
                    company_id: asset.company_id,
                    account_id: 4830,
                    debit: amt,
                    credit: 0,
                    label: format!("Depreciation {} ({step_num}/{})", asset.name, asset.periods_total),
                },
                JournalLine {
                    company_id: asset.company_id,
                    account_id: 200,
                    debit: 0,
                    credit: amt,
                    label: format!("Accum. Dep. {} ({step_num}/{})", asset.name, asset.periods_total),
                },
            ],
        };
        let PostResult { move_id, outcome, .. } = self.post_journal_move(&idem_key, &draft)?;
        if outcome == ApplyOutcome::Committed {
            self.conn_ref().execute(
                "UPDATE fixed_assets SET periods_posted = periods_posted + 1 WHERE id = ?1",
                params![to_i64(asset_id)?],
            )?;
        }
        Ok(DepreciationRunResult {
            asset_id,
            period_index: step_num,
            amount_minor: amt,
            outcome,
            move_id,
        })
    }

    // ============================================================
    // 3. FIFO Valuation Layers (SUM(layers) == GL Stock 3980)
    // ============================================================

    fn load_fifo_layers(
        &self,
        company_id: CompanyId,
        product_id: ProductId,
    ) -> Result<Vec<ValuationLayer>, StoreError> {
        self.ensure_slice5_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, rem_qty, rem_val_minor
             FROM stock_valuation_layers
             WHERE company_id = ?1 AND product_id = ?2 AND rem_qty > 0
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(product_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, rq, rv) = r?;
            out.push(ValuationLayer {
                layer_id: to_u64(id)?,
                company_id: to_u64(cid)?,
                rem_qty: to_u64(rq)?,
                rem_val_minor: to_u64(rv)?,
            });
        }
        Ok(out)
    }

    fn gl_stock_account_net_debit(&self, company_id: CompanyId) -> Result<u64, StoreError> {
        let (deb, cred): (i64, i64) = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             WHERE m.company_id = ?1 AND m.state = 'posted' AND l.account_id = 3980",
            params![to_i64(company_id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        to_u64((deb - cred).max(0))
    }

    pub fn receive_fifo_layer(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        product_id: ProductId,
        qty: Qty,
        val_minor: MinorUnits,
        period_id: PeriodId,
    ) -> Result<(FifoSummary, ValOutcome), StoreError> {
        self.ensure_slice5_tables()?;
        let layers = self.load_fifo_layers(company_id, product_id)?;
        let gl = self.gl_stock_account_net_debit(company_id)?;
        let st = ValuationState {
            layers,
            gl_stock_val_minor: gl,
        };
        let (_, outcome) = receive_layer(&st, 0, company_id, qty, val_minor);
        if outcome != ValOutcome::Applied {
            return Ok((self.fifo_valuation_summary(company_id, product_id)?, outcome));
        }

        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("FIFO-IN-P{product_id}-Q{qty}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: 3980,
                    debit: val_minor,
                    credit: 0,
                    label: format!("Stock Receipt Product #{product_id} (qty {qty})"),
                },
                JournalLine {
                    company_id,
                    account_id: 1600,
                    debit: 0,
                    credit: val_minor,
                    label: format!("GRNI / AP Receipt Product #{product_id}"),
                },
            ],
        };
        let post_res = self.post_journal_move(idempotency_key, &draft)?;
        if post_res.outcome == ApplyOutcome::Committed {
            let now = Utc::now().to_rfc3339();
            self.conn_ref().execute(
                "INSERT INTO stock_valuation_layers (company_id, product_id, rem_qty, rem_val_minor, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    to_i64(company_id)?,
                    to_i64(product_id)?,
                    to_i64(qty)?,
                    to_i64(val_minor)?,
                    now
                ],
            )?;
        }
        Ok((
            self.fifo_valuation_summary(company_id, product_id)?,
            ValOutcome::Applied,
        ))
    }

    pub fn issue_fifo_layer(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        product_id: ProductId,
        take_qty: Qty,
        period_id: PeriodId,
    ) -> Result<FifoIssueResult, StoreError> {
        self.ensure_slice5_tables()?;
        let layers = self.load_fifo_layers(company_id, product_id)?;
        let gl = self.gl_stock_account_net_debit(company_id)?;
        let st = ValuationState {
            layers: layers.clone(),
            gl_stock_val_minor: gl,
        };
        let (next, take_val, outcome) = issue_from_head_layer(&st, company_id, take_qty);
        if outcome != ValOutcome::Applied {
            return Ok(FifoIssueResult {
                product_id,
                taken_qty: 0,
                cogs_minor: 0,
                outcome,
                move_id: None,
            });
        }
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("FIFO-OUT-P{product_id}-Q{take_qty}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: 3000,
                    debit: take_val,
                    credit: 0,
                    label: format!("COGS FIFO Issue Product #{product_id} (qty {take_qty})"),
                },
                JournalLine {
                    company_id,
                    account_id: 3980,
                    debit: 0,
                    credit: take_val,
                    label: format!("Stock Valuation Issue Product #{product_id}"),
                },
            ],
        };
        let post_res = self.post_journal_move(idempotency_key, &draft)?;
        if post_res.outcome == ApplyOutcome::Committed
            && let Some(head) = layers.first()
        {
            if next.layers.first().is_some_and(|l| l.layer_id == head.layer_id) {
                let upd = &next.layers[0];
                self.conn_ref().execute(
                    "UPDATE stock_valuation_layers SET rem_qty = ?1, rem_val_minor = ?2 WHERE id = ?3",
                    params![to_i64(upd.rem_qty)?, to_i64(upd.rem_val_minor)?, to_i64(head.layer_id)?],
                )?;
            } else {
                self.conn_ref().execute(
                    "UPDATE stock_valuation_layers SET rem_qty = 0, rem_val_minor = 0 WHERE id = ?1",
                    params![to_i64(head.layer_id)?],
                )?;
            }
        }
        Ok(FifoIssueResult {
            product_id,
            taken_qty: take_qty,
            cogs_minor: take_val,
            outcome: ValOutcome::Applied,
            move_id: post_res.move_id,
        })
    }

    pub fn fifo_valuation_summary(
        &self,
        company_id: CompanyId,
        product_id: ProductId,
    ) -> Result<FifoSummary, StoreError> {
        let layers = self.load_fifo_layers(company_id, product_id)?;
        let sum_layers = sum_layer_val(&layers);
        let total_qty = layers.iter().map(|l| l.rem_qty).sum();
        let all_layers_val: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(rem_val_minor), 0) FROM stock_valuation_layers WHERE company_id = ?1 AND rem_qty > 0",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let gl = self.gl_stock_account_net_debit(company_id)?;
        Ok(FifoSummary {
            product_id,
            layers,
            total_qty,
            sum_layers_minor: sum_layers,
            gl_stock_account_minor: gl,
            invariant_holds: to_u64(all_layers_val)? == gl,
        })
    }

    // ============================================================
    // 4. Subscriptions & Idempotent Period Billing
    // ============================================================

    pub fn create_subscription(
        &mut self,
        company_id: CompanyId,
        customer_name: &str,
        plan_name: &str,
        product_kind: ProductKind,
        recurring_minor: MinorUnits,
        vat_rate_bps: u64,
    ) -> Result<SubscriptionRow, StoreError> {
        self.ensure_slice5_tables()?;
        let kind_str = match product_kind {
            ProductKind::Service => "service",
            ProductKind::Goods => "goods",
        };
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO subscription_contracts
             (company_id, customer_name, plan_name, product_kind, recurring_minor, vat_rate_bps, active, collection_lock, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 'clear', ?7)",
            params![
                to_i64(company_id)?,
                customer_name,
                plan_name,
                kind_str,
                to_i64(recurring_minor)?,
                to_i64(vat_rate_bps)?,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("sub.create|id={id}|plan={plan_name}|minor={recurring_minor}");
        Self::append_audit_event_tx(&tx, "sub.create", payload.as_bytes())?;
        tx.commit()?;
        self.get_subscription(id)
    }

    pub fn get_subscription(&self, contract_id: u64) -> Result<SubscriptionRow, StoreError> {
        struct RawSub {
            cid: i64,
            cust: String,
            plan: String,
            kind: String,
            rec: i64,
            vat: i64,
            act: i64,
            lock: String,
        }
        self.ensure_slice5_tables()?;
        let row: Option<RawSub> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, customer_name, plan_name, product_kind, recurring_minor, vat_rate_bps, active, collection_lock
                 FROM subscription_contracts WHERE id = ?1",
                params![to_i64(contract_id)?],
                |r| {
                    Ok(RawSub {
                        cid: r.get(0)?,
                        cust: r.get(1)?,
                        plan: r.get(2)?,
                        kind: r.get(3)?,
                        rec: r.get(4)?,
                        vat: r.get(5)?,
                        act: r.get(6)?,
                        lock: r.get(7)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("subscription #{contract_id}")))?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT period_id FROM subscription_invoices WHERE contract_id = ?1 ORDER BY period_id ASC",
        )?;
        let billed_periods = stmt
            .query_map(params![to_i64(contract_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SubscriptionRow {
            id: contract_id,
            company_id: to_u64(raw.cid)?,
            customer_name: raw.cust,
            plan_name: raw.plan,
            product_kind: if raw.kind == "goods" {
                ProductKind::Goods
            } else {
                ProductKind::Service
            },
            recurring_minor: to_u64(raw.rec)?,
            vat_rate_bps: to_u64(raw.vat)?,
            active: raw.act != 0,
            collection_lock: match raw.lock.as_str() {
                "unknown" => LockState::Unknown,
                "failed" => LockState::Failed,
                _ => LockState::Clear,
            },
            billed_periods,
        })
    }

    pub fn list_subscriptions(&self, company_id: CompanyId) -> Result<Vec<SubscriptionRow>, StoreError> {
        self.ensure_slice5_tables()?;
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM subscription_contracts WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_subscription(id)).collect()
    }

    pub fn bill_subscription_period(
        &mut self,
        contract_id: u64,
        period_id: PeriodId,
    ) -> Result<SubBillResult, StoreError> {
        let sub = self.get_subscription(contract_id)?;
        let core = SubContract {
            active: sub.active,
            lock: sub.collection_lock,
            billed_periods: sub.billed_periods.clone(),
        };
        let (_, outcome) = bill_period(&core, period_id);
        if outcome != BillOutcome::Billed {
            return Ok(SubBillResult {
                contract_id,
                period_id,
                outcome,
                billed_gross_minor: 0,
                move_id: None,
            });
        }
        let sum = summarize_de_invoice(&[InvoiceLine {
            description: format!("{} ({period_id})", sub.plan_name),
            net_minor: sub.recurring_minor,
            rate_bps: sub.vat_rate_bps,
        }]);
        let mut lines = vec![
            JournalLine {
                company_id: sub.company_id,
                account_id: 1400,
                debit: sum.gross_total,
                credit: 0,
                label: format!("Sub AR {} ({period_id})", sub.customer_name),
            },
            JournalLine {
                company_id: sub.company_id,
                account_id: 8400,
                debit: 0,
                credit: sub.recurring_minor,
                label: format!("Sub Revenue {} ({period_id})", sub.plan_name),
            },
        ];
        if sum.vat_19 > 0 {
            lines.push(JournalLine {
                company_id: sub.company_id,
                account_id: 1776,
                debit: 0,
                credit: sum.vat_19,
                label: "Output VAT 19%".to_owned(),
            });
        }
        if sum.vat_7 > 0 {
            lines.push(JournalLine {
                company_id: sub.company_id,
                account_id: 1771,
                debit: 0,
                credit: sum.vat_7,
                label: "Output VAT 7%".to_owned(),
            });
        }
        let draft = JournalMove {
            id: 0,
            company_id: sub.company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("SUB-{contract_id}-{period_id}"),
            lines,
        };
        let PostResult { move_id, .. } =
            self.post_journal_move(&format!("sub:{contract_id}:period:{period_id}"), &draft)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT OR IGNORE INTO subscription_invoices (company_id, contract_id, period_id, gross_minor, move_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(sub.company_id)?,
                to_i64(contract_id)?,
                to_i64(period_id)?,
                to_i64(sum.gross_total)?,
                move_id.map(to_i64).transpose()?,
                now
            ],
        )?;
        Ok(SubBillResult {
            contract_id,
            period_id,
            outcome: BillOutcome::Billed,
            billed_gross_minor: sum.gross_total,
            move_id,
        })
    }

    // ============================================================
    // 5. Half-Open Non-Overlapping Asset / Venue Reservations
    // ============================================================

    pub fn book_reservation(
        &mut self,
        company_id: CompanyId,
        asset_id: u64,
        asset_name: &str,
        guest_or_customer: &str,
        start_ms: u64,
        end_ms: u64,
    ) -> Result<ReservationBookResult, StoreError> {
        self.ensure_slice5_tables()?;
        let existing_rows = self.list_reservations(company_id)?;
        let existing_core: Vec<Reservation> = existing_rows
            .iter()
            .map(|r| Reservation {
                company_id: r.company_id,
                asset_id: r.asset_id,
                start_ms: r.start_ms,
                end_ms: r.end_ms,
            })
            .collect();
        let req = Reservation {
            company_id,
            asset_id,
            start_ms,
            end_ms,
        };
        let (_, outcome) = confirm_reservation(&existing_core, req);
        if outcome != BookOutcome::Confirmed {
            return Ok(ReservationBookResult {
                outcome,
                reservation: None,
            });
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Authoritative SQL half-open overlap guard inside BEGIN IMMEDIATE WAL
        let overlap: Option<i64> = tx
            .query_row(
                "SELECT id FROM reservations
                 WHERE company_id = ?1 AND asset_id = ?2 AND state = 'confirmed'
                   AND start_ms < ?3 AND end_ms > ?4
                 LIMIT 1",
                params![
                    to_i64(company_id)?,
                    to_i64(asset_id)?,
                    to_i64(end_ms)?,
                    to_i64(start_ms)?
                ],
                |r| r.get(0),
            )
            .optional()?;
        if overlap.is_some() {
            return Ok(ReservationBookResult {
                outcome: BookOutcome::RejectedOverlap,
                reservation: None,
            });
        }
        tx.execute(
            "INSERT INTO reservations (company_id, asset_id, asset_name, guest_or_customer, start_ms, end_ms, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'confirmed', ?7)",
            params![
                to_i64(company_id)?,
                to_i64(asset_id)?,
                asset_name,
                guest_or_customer,
                to_i64(start_ms)?,
                to_i64(end_ms)?,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("reserve.confirm|id={id}|asset={asset_id}|start={start_ms}|end={end_ms}");
        Self::append_audit_event_tx(&tx, "reserve.confirm", payload.as_bytes())?;
        tx.commit()?;
        Ok(ReservationBookResult {
            outcome: BookOutcome::Confirmed,
            reservation: Some(ReservationRow {
                id,
                company_id,
                asset_id,
                asset_name: asset_name.to_owned(),
                guest_or_customer: guest_or_customer.to_owned(),
                start_ms,
                end_ms,
            }),
        })
    }

    pub fn list_reservations(&self, company_id: CompanyId) -> Result<Vec<ReservationRow>, StoreError> {
        self.ensure_slice5_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, asset_id, asset_name, guest_or_customer, start_ms, end_ms
             FROM reservations WHERE company_id = ?1 AND state = 'confirmed'
             ORDER BY start_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, aid, aname, cust, sms, ems) = r?;
            out.push(ReservationRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                asset_id: to_u64(aid)?,
                asset_name: aname,
                guest_or_customer: cust,
                start_ms: to_u64(sms)?,
                end_ms: to_u64(ems)?,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_slice5_locks_assets_fifo_subscriptions_and_reservations_verify() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Tegeler Pilot GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        // 1. Monotonic hard lock date
        let l1 = db
            .set_lock_dates(
                1,
                LockDates {
                    fiscalyear_lock: 20_251_231,
                    tax_lock: 20_261_130,
                    sale_lock: 0,
                    purchase_lock: 0,
                    hard_lock: 20_251_231,
                },
            )
            .expect("set locks");
        assert_eq!(l1.hard_lock, 20_251_231);
        // Attempt backward hard lock -> ignored!
        let l2 = db
            .set_lock_dates(
                1,
                LockDates {
                    hard_lock: 20_240_101,
                    ..l1
                },
            )
            .expect("attempt back");
        assert_eq!(l2.hard_lock, 20_251_231);

        // 2. Fixed Asset exact straight-line schedule + idempotent monthly posting
        let asset = db
            .create_fixed_asset(1, "Espresso Machine", 100_000, 0, 3)
            .expect("asset");
        assert_eq!(asset.schedule_minor, vec![33_333, 33_333, 33_334]);
        let r1 = db.post_asset_depreciation_step(asset.id, 202_612).expect("d1");
        assert_eq!(r1.amount_minor, 33_333);
        assert_eq!(r1.outcome, ApplyOutcome::Committed);

        // 3. FIFO Valuation Layers: SUM(layers) == GL Stock 3980 before and after issue!
        let (f1, o_in) = db
            .receive_fifo_layer("fifo:in:1", 1, 1, 10, 50_000, 202_612)
            .expect("fifo in");
        assert_eq!(o_in, ValOutcome::Applied);
        assert!(f1.invariant_holds);
        assert_eq!(f1.sum_layers_minor, 50_000);

        let f_out = db
            .issue_fifo_layer("fifo:out:1", 1, 1, 4, 202_612)
            .expect("fifo out");
        assert_eq!(f_out.outcome, ValOutcome::Applied);
        assert_eq!(f_out.cogs_minor, 20_000);
        let f2 = db.fifo_valuation_summary(1, 1).expect("sum");
        assert!(f2.invariant_holds);
        assert_eq!(f2.sum_layers_minor, 30_000);
        assert_eq!(f2.gl_stock_account_minor, 30_000);

        // 4. Subscription idempotent period billing
        let sub = db
            .create_subscription(1, "Partner GmbH", "Pro Hosting", ProductKind::Service, 10_000, 1900)
            .expect("sub");
        let b1 = db.bill_subscription_period(sub.id, 202_612).expect("b1");
        assert_eq!(b1.outcome, BillOutcome::Billed);
        assert_eq!(b1.billed_gross_minor, 11_900);
        let b2 = db.bill_subscription_period(sub.id, 202_612).expect("b2");
        assert_eq!(b2.outcome, BillOutcome::AlreadyBilledNoop);

        // 5. Half-open Reservations: overlap rejected, touching back-to-back confirmed!
        let bk1 = db
            .book_reservation(1, 101, "Ballroom A", "Wedding Meyer", 1_000, 2_000)
            .expect("bk1");
        assert_eq!(bk1.outcome, BookOutcome::Confirmed);
        let bk_ov = db
            .book_reservation(1, 101, "Ballroom A", "Corporate X", 1_500, 2_500)
            .expect("bk_ov");
        assert_eq!(bk_ov.outcome, BookOutcome::RejectedOverlap);
        let bk_touch = db
            .book_reservation(1, 101, "Ballroom A", "Evening Gala", 2_000, 3_000)
            .expect("bk_touch");
        assert_eq!(bk_touch.outcome, BookOutcome::Confirmed);

        // 6. Full ML-DSA-65 + double-entry self-proof passes!
        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
        assert_eq!(rep.total_debit_minor, rep.total_credit_minor);
    }
}

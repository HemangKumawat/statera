//! Fixed assets (exact straight-line `AfA`) and FIFO inventory valuation layers (`SUM(layers) == GL 3980`).

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::reconcile::straight_line_schedule;
use statera_core::valuation::{
    ValOutcome, ValuationLayer, ValuationState, issue_from_head_layer, receive_layer,
    sum_layer_val,
};
use statera_core::{CompanyId, MinorUnits, PeriodId, ProductId, Qty};

use crate::db::{PostResult, StateraDb, StoreError, to_i64, to_u64};

use super::{DepreciationRunResult, FifoIssueResult, FifoSummary, FixedAssetRow};

impl StateraDb {
    pub fn create_fixed_asset(
        &mut self,
        company_id: CompanyId,
        name: &str,
        acquisition_minor: MinorUnits,
        salvage_minor: MinorUnits,
        periods_total: u64,
    ) -> Result<FixedAssetRow, StoreError> {
        if periods_total == 0 || periods_total > 1200 {
            return Err(StoreError::Integrity("periods_total must be between 1 and 1200".to_owned()));
        }
        let base = acquisition_minor.saturating_sub(salvage_minor);
        let schedule = straight_line_schedule(base, periods_total);
        let sched_json = serde_json::to_string(&schedule)?;
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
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
        signer.append_tx_company(&tx, company_id, "asset.create", payload.as_bytes())?;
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

    /// Company-scoped monthly depreciation step (prevents cross-tenant IDOR on bare `asset_id`).
    pub fn post_asset_depreciation_step_for_company(
        &mut self,
        company_id: CompanyId,
        asset_id: u64,
        period_id: PeriodId,
    ) -> Result<DepreciationRunResult, StoreError> {
        let asset = self.get_fixed_asset(asset_id)?;
        if asset.company_id != company_id {
            return Err(StoreError::NotFound(format!("fixed asset #{asset_id}")));
        }
        self.post_asset_depreciation_step(asset_id, period_id)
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
        let ca = self.chart_accounts(asset.company_id)?;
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
                    account_id: ca.depreciation,
                    debit: amt,
                    credit: 0,
                    label: format!(
                        "Depreciation {} ({step_num}/{})",
                        asset.name, asset.periods_total
                    ),
                },
                JournalLine {
                    company_id: asset.company_id,
                    account_id: ca.fixed_asset,
                    debit: 0,
                    credit: amt,
                    label: format!(
                        "Accum. Dep. {} ({step_num}/{})",
                        asset.name, asset.periods_total
                    ),
                },
            ],
        };
        self.run_atomic_tx("asset_depreciation", |db| {
            let PostResult { move_id, outcome, .. } = db.post_journal_move(&idem_key, &draft)?;
            if outcome == ApplyOutcome::Committed {
                db.conn_ref().execute(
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
        })
    }

    fn load_fifo_layers(
        &self,
        company_id: CompanyId,
        product_id: ProductId,
    ) -> Result<Vec<ValuationLayer>, StoreError> {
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
        let stock_acc = self.chart_accounts(company_id)?.stock;
        let (deb, cred): (i64, i64) = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             WHERE m.company_id = ?1 AND m.state = 'posted' AND l.account_id = ?2",
            params![to_i64(company_id)?, to_i64(stock_acc)?],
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

        let ca = self.chart_accounts(company_id)?;
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("FIFO-IN-P{product_id}-Q{qty}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: ca.stock,
                    debit: val_minor,
                    credit: 0,
                    label: format!("Stock Receipt Product #{product_id} (qty {qty})"),
                },
                JournalLine {
                    company_id,
                    account_id: ca.ap,
                    debit: 0,
                    credit: val_minor,
                    label: format!("GRNI / AP Receipt Product #{product_id}"),
                },
            ],
        };
        let cid_i = to_i64(company_id)?;
        let pid_i = to_i64(product_id)?;
        let qty_i = to_i64(qty)?;
        let val_i = to_i64(val_minor)?;
        self.run_atomic_tx("receive_fifo_layer", |db| {
            let post_res = db.post_journal_move(idempotency_key, &draft)?;
            if post_res.outcome == ApplyOutcome::Committed {
                let now = Utc::now().to_rfc3339();
                db.conn_ref().execute(
                    "INSERT INTO stock_valuation_layers (company_id, product_id, rem_qty, rem_val_minor, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![cid_i, pid_i, qty_i, val_i, now],
                )?;
            }
            Ok((db.fifo_valuation_summary(company_id, product_id)?, ValOutcome::Applied))
        })
    }

    pub fn issue_fifo_layer(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        product_id: ProductId,
        take_qty: Qty,
        period_id: PeriodId,
    ) -> Result<FifoIssueResult, StoreError> {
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
        let ca = self.chart_accounts(company_id)?;
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("FIFO-OUT-P{product_id}-Q{take_qty}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: ca.cogs_fifo,
                    debit: take_val,
                    credit: 0,
                    label: format!("COGS FIFO Issue Product #{product_id} (qty {take_qty})"),
                },
                JournalLine {
                    company_id,
                    account_id: ca.stock,
                    debit: 0,
                    credit: take_val,
                    label: format!("Stock Valuation Issue Product #{product_id}"),
                },
            ],
        };
        self.run_atomic_tx("issue_fifo_layer", |db| {
            let post_res = db.post_journal_move(idempotency_key, &draft)?;
            if post_res.outcome == ApplyOutcome::Committed
                && let Some(head) = layers.first()
            {
                if next.layers.first().is_some_and(|l| l.layer_id == head.layer_id) {
                    let upd = &next.layers[0];
                    db.conn_ref().execute(
                        "UPDATE stock_valuation_layers SET rem_qty = ?1, rem_val_minor = ?2 WHERE id = ?3",
                        params![to_i64(upd.rem_qty)?, to_i64(upd.rem_val_minor)?, to_i64(head.layer_id)?],
                    )?;
                } else {
                    db.conn_ref().execute(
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
        })
    }

    pub fn fifo_valuation_summary(
        &self,
        company_id: CompanyId,
        product_id: ProductId,
    ) -> Result<FifoSummary, StoreError> {
        let layers = self.load_fifo_layers(company_id, product_id)?;
        let sum_layers = sum_layer_val(&layers);
        let total_qty = layers.iter().map(|l| l.rem_qty).fold(0_u64, u64::saturating_add);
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
}

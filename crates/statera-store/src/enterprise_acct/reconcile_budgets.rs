//! Wave 3.1 Bank Reconciliation Models (`Skonto`/tolerance), Down Payments, & Budgets.

use chrono::Utc;
use rusqlite::params;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64};
use crate::slice2::current_period_id;
use super::BudgetVarianceRow;

impl StateraDb {
    /// Apply a Bank Reconciliation Model (`Skonto` + small payment-tolerance auto-writeoff) settling `invoice_minor` with `bank_paid_minor`.
    #[expect(clippy::too_many_arguments, reason = "bank reconciliation model parameters")]
    pub fn apply_bank_reconcile_model(
        &mut self,
        company_id: CompanyId,
        model_name: &str,
        invoice_ref: &str,
        invoice_minor: MinorUnits,
        bank_paid_minor: MinorUnits,
        skonto_bps: u64,
        tolerance_minor: MinorUnits,
    ) -> Result<(u64, MinorUnits), StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO bank_reconcile_models (company_id, name, match_pattern, skonto_bps, tolerance_minor, writeoff_account_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 8736, ?6)
             ON CONFLICT(company_id, name) DO UPDATE SET skonto_bps = excluded.skonto_bps, tolerance_minor = excluded.tolerance_minor",
            params![to_i64(company_id)?, model_name, invoice_ref, to_i64(skonto_bps)?, to_i64(tolerance_minor)?, now],
        )?;
        let diff = invoice_minor.saturating_sub(bank_paid_minor);
        let max_skonto = u64::try_from((u128::from(invoice_minor) * u128::from(skonto_bps)) / 10_000).unwrap_or(0);
        if diff > max_skonto.saturating_add(tolerance_minor) {
            return Err(StoreError::Conflict(format!(
                "shortfall {diff} exceeds Skonto ({max_skonto}) + tolerance ({tolerance_minor})"
            )));
        }
        self.ensure_phase3_account(company_id, 8736, "Gewaehrte Skonti 19%", "revenue")?;
        let mut lines = vec![
            JournalLine { company_id, account_id: 1200, debit: bank_paid_minor, credit: 0, label: format!("Bank settle {invoice_ref}") },
            JournalLine { company_id, account_id: 1400, debit: 0, credit: invoice_minor, label: format!("AR cleared {invoice_ref}") },
        ];
        if diff > 0 {
            lines.push(JournalLine {
                company_id,
                account_id: 8736,
                debit: diff,
                credit: 0,
                label: format!("Skonto/tolerance writeoff ({model_name}) {invoice_ref}"),
            });
        }
        let mv = self.post_journal_move(&(format!("RECON-MODEL-{invoice_ref}")), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("RECON-MODEL-{invoice_ref}"),
            lines,
        })?;
        Ok((mv.move_id.unwrap_or(0), diff))
    }

    /// Post a customer Down Payment (`Anzahlung`, SKR03 `1718`) and optionally settle it on final invoice.
    pub fn post_down_payment(
        &mut self,
        company_id: CompanyId,
        order_ref: &str,
        pct_bps: u64,
        amount_minor: MinorUnits,
    ) -> Result<u64, StoreError> {
        self.ensure_phase3_account(company_id, 1718, "Erhaltene Anzahlungen", "liability")?;
        let mv = self.post_journal_move(&(format!("DP-{order_ref}")), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("DP-{order_ref}"),
            lines: vec![
                JournalLine { company_id, account_id: 1200, debit: amount_minor, credit: 0, label: format!("Down payment {order_ref}") },
                JournalLine { company_id, account_id: 1718, debit: 0, credit: amount_minor, label: format!("Customer deposit {order_ref}") },
            ],
        })?;
        self.conn.execute(
            "INSERT INTO down_payments (company_id, order_ref, pct_bps, amount_minor, move_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![to_i64(company_id)?, order_ref, to_i64(pct_bps)?, to_i64(amount_minor)?, to_i64(mv.move_id.unwrap_or(0))?, Utc::now().to_rfc3339()],
        )?;
        Ok(mv.move_id.unwrap_or(0))
    }

    /// Upsert budget line and compute planned-vs-actual variance from posted `journal_lines`.
    pub fn upsert_budget_and_variance(
        &self,
        company_id: CompanyId,
        period_key: &str,
        account_id: u64,
        planned_minor: MinorUnits,
    ) -> Result<BudgetVarianceRow, StoreError> {
        self.conn.execute(
            "INSERT INTO budgets (company_id, period_key, account_id, planned_minor, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(company_id, period_key, account_id) DO UPDATE SET planned_minor = excluded.planned_minor",
            params![to_i64(company_id)?, period_key, to_i64(account_id)?, to_i64(planned_minor)?, Utc::now().to_rfc3339()],
        )?;
        let actual: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(credit_minor - debit_minor), 0) FROM journal_lines WHERE company_id = ?1 AND account_id = ?2",
            params![to_i64(company_id)?, to_i64(account_id)?],
            |r| r.get(0),
        )?;
        let planned_i = to_i64(planned_minor)?;
        Ok(BudgetVarianceRow {
            account_id,
            planned_minor,
            actual_minor: actual,
            variance_minor: actual.saturating_sub(planned_i),
        })
    }
}

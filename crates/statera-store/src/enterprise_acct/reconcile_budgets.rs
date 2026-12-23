//! Wave 3.1 Bank Reconciliation Models (`Skonto`/tolerance), Down Payments, & Budgets.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use super::BudgetVarianceRow;

impl StateraDb {
    /// Apply a Bank Reconciliation Model (`Skonto` + small payment-tolerance auto-writeoff) settling `invoice_minor` with `bank_paid_minor`.
    /// Defaults to 19% VAT; use [`Self::apply_bank_reconcile_model_with_vat`] for 7% or 0% invoices.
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
        self.apply_bank_reconcile_model_with_vat(
            company_id, model_name, invoice_ref, invoice_minor, bank_paid_minor, skonto_bps, tolerance_minor, 1900,
        )
    }

    #[expect(clippy::too_many_arguments, reason = "bank reconciliation model parameters with explicit VAT rate")]
    pub fn apply_bank_reconcile_model_with_vat(
        &mut self,
        company_id: CompanyId,
        model_name: &str,
        invoice_ref: &str,
        invoice_minor: MinorUnits,
        bank_paid_minor: MinorUnits,
        skonto_bps: u64,
        tolerance_minor: MinorUnits,
        vat_rate_bps: u64,
    ) -> Result<(u64, MinorUnits), StoreError> {
        crate::db::ledger::validate_de_vat_rate_bps(vat_rate_bps)?;
        self.run_atomic_tx("apply_bank_reconcile_model", |db| {
            let ca = db.chart_accounts(company_id)?;
            let is_skr03 = ca.bank == 1200;
            let is_ku = db.get_company_legal_profile(company_id)?.kleinunternehmer_active;
            let eff_vat = if is_ku { 0 } else { vat_rate_bps };
            let skonto_acc = match (is_skr03, eff_vat) {
                (true, 0) => 8730,
                (false, 0) => 4730,
                (true, 700) => 8731,
                (false, 700) => 4731,
                (true, _) => 8736,
                (false, _) => 4736,
            };
            let now = Utc::now().to_rfc3339();
            db.conn.execute(
                "INSERT INTO bank_reconcile_models (company_id, name, match_pattern, skonto_bps, tolerance_minor, writeoff_account_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(company_id, name) DO UPDATE SET skonto_bps = excluded.skonto_bps, tolerance_minor = excluded.tolerance_minor, writeoff_account_id = excluded.writeoff_account_id",
                params![to_i64(company_id)?, model_name, invoice_ref, to_i64(skonto_bps)?, to_i64(tolerance_minor)?, to_i64(skonto_acc)?, now],
            )?;
            let norm_inv = invoice_ref.trim().strip_prefix("INV-").unwrap_or(invoice_ref.trim());
            let mut order_gross_opt: Option<u64> = None;
            let mut prior_settled = 0_u64;
            if !norm_inv.is_empty()
                && let Some((og, st)) = db.conn.query_row(
                    "SELECT gross_total_minor, state FROM sales_orders WHERE company_id = ?1 AND reference = ?2 AND invoiced = 1",
                    params![to_i64(company_id)?, norm_inv], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                ).optional()?
            {
                if st == "credited" {
                    return Err(StoreError::Conflict(format!("sales order '{norm_inv}' was credited (Storno) and has no open AR balance")));
                }
                let og_u = to_u64(og.max(0))?;
                prior_settled = db.prior_settled_for_order(company_id, norm_inv, None)?;
                if prior_settled >= og_u {
                    return Err(StoreError::Conflict(format!("sales order '{norm_inv}' is already fully settled ({prior_settled} >= {og_u})")));
                }
                order_gross_opt = Some(og_u);
            }
            let open_ar_cap = order_gross_opt.map_or(invoice_minor, |og| invoice_minor.min(og.saturating_sub(prior_settled)));
            let diff = open_ar_cap.saturating_sub(bank_paid_minor);
            let overpay = bank_paid_minor.saturating_sub(open_ar_cap);
            let max_skonto = u64::try_from((u128::from(open_ar_cap) * u128::from(skonto_bps)) / 10_000).unwrap_or(0);
            if diff > max_skonto.saturating_add(tolerance_minor) {
                return Err(StoreError::Conflict(format!(
                    "shortfall {diff} exceeds Skonto ({max_skonto}) + tolerance ({tolerance_minor})"
                )));
            }
            db.ensure_phase3_account(company_id, skonto_acc, "Gewaehrte Skonti", "revenue")?;
            let mut lines = vec![
                JournalLine { company_id, account_id: ca.bank_clearing, debit: bank_paid_minor, credit: 0, label: format!("Bank clearing settle {invoice_ref}") },
                JournalLine { company_id, account_id: ca.ar, debit: 0, credit: open_ar_cap, label: format!("AR cleared {invoice_ref}") },
            ];
            if overpay > 0 {
                db.ensure_phase3_account(company_id, ca.customer_advance_liability, "Erhaltene Anzahlungen / Kundenueberzahlungen", "liability")?;
                lines.push(JournalLine {
                    company_id,
                    account_id: ca.customer_advance_liability,
                    debit: 0,
                    credit: overpay,
                    label: format!("Customer overpayment credit {invoice_ref}"),
                });
            }
            if diff > 0 {
                if eff_vat == 0 {
                    lines.push(JournalLine {
                        company_id,
                        account_id: skonto_acc,
                        debit: diff,
                        credit: 0,
                        label: if is_ku { format!("Skonto/tolerance writeoff § 19 UStG ({model_name}) {invoice_ref}") } else { format!("Skonto 0% ({model_name}) {invoice_ref}") },
                    });
                } else {
                    let div = 10_000_u128 + u128::from(eff_vat);
                    let net_skonto = u64::try_from((u128::from(diff) * 10_000 + div / 2) / div).unwrap_or(diff);
                    let vat_skonto = diff.saturating_sub(net_skonto);
                    let vat_acc = if eff_vat == 700 { ca.output_vat7 } else { ca.output_vat19 };
                    if net_skonto > 0 {
                        lines.push(JournalLine { company_id, account_id: skonto_acc, debit: net_skonto, credit: 0, label: format!("Skonto net ({model_name}) {invoice_ref}") });
                    }
                    if vat_skonto > 0 {
                        lines.push(JournalLine { company_id, account_id: vat_acc, debit: vat_skonto, credit: 0, label: format!("Skonto § 17 UStG VAT adjustment {invoice_ref}") });
                    }
                }
            }
            let mv = db.post_journal_move(
                &format!("RECON-MODEL-{invoice_ref}-{prior_settled}-{bank_paid_minor}"),
                &JournalMove {
                    id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                    reference: format!("RECON-MODEL-{invoice_ref}"), lines,
                },
            )?;
            if let Some(og_u) = order_gross_opt && mv.outcome == statera_core::idempotency::ApplyOutcome::Committed {
                let st_new = if prior_settled.saturating_add(open_ar_cap) >= og_u { "paid" } else { "partially_paid" };
                db.conn.execute("UPDATE sales_orders SET state = ?1 WHERE company_id = ?2 AND reference = ?3 AND state != 'credited'", params![st_new, to_i64(company_id)?, norm_inv])?;
            }
            Ok((mv.move_id.unwrap_or(0), diff))
        })
    }

    /// Post a chart-aware customer Down Payment (`Anzahlung`) extracting § 13 Abs. 1 Nr. 1a S. 4 `UStG` VAT
    /// (unless Kleinunternehmer § 19 `UStG` is active). Defaults to 19% VAT.
    pub fn post_down_payment(
        &mut self,
        company_id: CompanyId,
        order_ref: &str,
        pct_bps: u64,
        amount_minor: MinorUnits,
    ) -> Result<u64, StoreError> {
        self.post_down_payment_with_vat(company_id, order_ref, pct_bps, amount_minor, 1900)
    }

    pub fn post_down_payment_with_vat(
        &mut self,
        company_id: CompanyId,
        order_ref: &str,
        pct_bps: u64,
        amount_minor: MinorUnits,
        vat_rate_bps: u64,
    ) -> Result<u64, StoreError> {
        crate::db::ledger::validate_de_vat_rate_bps(vat_rate_bps)?;
        self.run_atomic_tx("post_down_payment", |db| {
            let ca = db.chart_accounts(company_id)?;
            let is_ku = db.check_kleinunternehmer_for_sale(company_id, amount_minor)?;
            let eff_vat = if is_ku { 0 } else { vat_rate_bps };
            db.ensure_phase3_account(company_id, ca.customer_advance_liability, "Erhaltene Anzahlungen", "liability")?;
            let mut lines = vec![JournalLine {
                company_id, account_id: ca.bank_clearing, debit: amount_minor, credit: 0,
                label: format!("Down payment {order_ref}"),
            }];
            if eff_vat == 0 {
                lines.push(JournalLine {
                    company_id, account_id: ca.customer_advance_liability, debit: 0, credit: amount_minor,
                    label: if is_ku { format!("Customer deposit § 19 UStG {order_ref}") } else { format!("Customer deposit 0% {order_ref}") },
                });
            } else {
                let div = 10_000_u128 + u128::from(eff_vat);
                let net = u64::try_from((u128::from(amount_minor) * 10_000 + div / 2) / div).unwrap_or(amount_minor);
                let vat = amount_minor.saturating_sub(net);
                let vat_acc = if eff_vat == 700 { ca.output_vat7 } else { ca.output_vat19 };
                if net > 0 {
                    lines.push(JournalLine { company_id, account_id: ca.customer_advance_liability, debit: 0, credit: net, label: format!("Customer deposit net {order_ref}") });
                }
                if vat > 0 {
                    lines.push(JournalLine { company_id, account_id: vat_acc, debit: 0, credit: vat, label: format!("Down payment § 13 Abs. 1 Nr. 1a UStG VAT {order_ref}") });
                }
            }
            let existing_dp_count: i64 = db.conn.query_row(
                "SELECT COUNT(*) FROM down_payments WHERE company_id = ?1 AND order_ref = ?2",
                params![to_i64(company_id)?, order_ref], |r| r.get(0),
            )?;
            let same_dp_exists: i64 = db.conn.query_row(
                "SELECT COUNT(*) FROM down_payments WHERE company_id = ?1 AND order_ref = ?2 AND pct_bps = ?3 AND amount_minor = ?4",
                params![to_i64(company_id)?, order_ref, to_i64(pct_bps)?, to_i64(amount_minor)?], |r| r.get(0),
            )?;
            let idem_key = if same_dp_exists > 0 || existing_dp_count == 0 {
                format!("DP-{order_ref}")
            } else {
                format!("DP-{order_ref}-M{}", existing_dp_count + 1)
            };
            let mv = db.post_journal_move(&idem_key, &JournalMove {
                id: 0, company_id, period_id: current_period_id(), state: MoveState::Draft,
                reference: idem_key.clone(), lines,
            })?;
            if mv.outcome == statera_core::idempotency::ApplyOutcome::Committed {
                db.conn.execute(
                    "INSERT INTO down_payments (company_id, order_ref, pct_bps, amount_minor, move_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![to_i64(company_id)?, order_ref, to_i64(pct_bps)?, to_i64(amount_minor)?, to_i64(mv.move_id.unwrap_or(0))?, Utc::now().to_rfc3339()],
                )?;
            }
            Ok(mv.move_id.unwrap_or(0))
        })
    }

    /// Clear all open customer Down Payments (`Anzahlungen`) for `order_ref` onto the final invoice
    /// (`Schlussrechnung`), reversing `customer_advance_liability` and previously declared § 13 Abs. 1 Nr. 1a
    /// deposit VAT against `ca.ar` so VAT is never double-counted. Returns total cleared deposit gross (`BT-113`).
    pub fn apply_down_payments_on_final_invoice(
        &mut self,
        company_id: CompanyId,
        order_ref: &str,
        period_id: u64,
    ) -> Result<MinorUnits, StoreError> {
        self.run_atomic_tx("clear_down_payments", |db| {
            db.clear_down_payments_for_order_tx(company_id, order_ref, period_id)
        })
    }

    pub(crate) fn clear_down_payments_for_order_tx(
        &mut self,
        company_id: CompanyId,
        order_ref: &str,
        period_id: u64,
    ) -> Result<MinorUnits, StoreError> {
        let cid_i = to_i64(company_id)?;
        let raw_ref = order_ref.trim();
        let norm_ref = raw_ref.strip_prefix("INV-").unwrap_or(raw_ref);
        let inv_ref = format!("INV-{norm_ref}");
        let rows: Vec<(i64, u64, i64)> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, amount_minor, move_id FROM down_payments
                 WHERE company_id = ?1 AND order_ref IN (?2, ?3, ?4) AND cleared_move_id IS NULL
                 ORDER BY id ASC",
            )?;
            stmt.query_map(params![cid_i, raw_ref, norm_ref, inv_ref], |r| {
                Ok((r.get::<_, i64>(0)?, u64::try_from(r.get::<_, i64>(1)?.max(0)).unwrap_or(0), r.get::<_, i64>(2)?))
            })?.collect::<Result<Vec<_>, _>>()?
        };
        if rows.is_empty() {
            return Ok(0);
        }
        let ca = self.chart_accounts(company_id)?;
        let mut total_cleared: u64 = 0;
        for (dp_id, dp_gross, orig_move_id) in rows {
            if dp_gross == 0 { continue; }
            let orig_lines: Vec<(u64, u64)> = {
                let mut stmt = self.conn.prepare(
                    "SELECT account_id, credit_minor FROM journal_lines
                     WHERE company_id = ?1 AND move_id = ?2 AND credit_minor > 0",
                )?;
                stmt.query_map(params![cid_i, orig_move_id], |r| {
                    Ok((u64::try_from(r.get::<_, i64>(0)?.max(0)).unwrap_or(0), u64::try_from(r.get::<_, i64>(1)?.max(0)).unwrap_or(0)))
                })?.collect::<Result<Vec<_>, _>>()?
            };
            let mut lines = Vec::new();
            let mut sum_deb: u64 = 0;
            for (acc, cr) in orig_lines {
                if acc == ca.customer_advance_liability || acc == ca.output_vat19 || acc == ca.output_vat7 {
                    lines.push(JournalLine {
                        company_id, account_id: acc, debit: cr, credit: 0,
                        label: format!("Schlussrechnung clear down payment #{dp_id} ({norm_ref})"),
                    });
                    sum_deb = sum_deb.saturating_add(cr);
                }
            }
            if sum_deb == 0 {
                lines.push(JournalLine {
                    company_id, account_id: ca.customer_advance_liability, debit: dp_gross, credit: 0,
                    label: format!("Schlussrechnung clear down payment #{dp_id} ({norm_ref})"),
                });
                sum_deb = dp_gross;
            }
            lines.push(JournalLine {
                company_id, account_id: ca.ar, debit: 0, credit: sum_deb,
                label: format!("Deduct down payment #{dp_id} on final invoice ({norm_ref})"),
            });
            let key = format!("DP-CLEAR-{norm_ref}-{dp_id}");
            let mv = self.post_journal_move(&key, &JournalMove {
                id: 0, company_id, period_id, state: MoveState::Draft, reference: key.clone(), lines,
            })?;
            if let Some(cmid) = mv.move_id {
                self.conn.execute(
                    "UPDATE down_payments SET cleared_move_id = ?1 WHERE id = ?2 AND company_id = ?3",
                    params![to_i64(cmid)?, dp_id, cid_i],
                )?;
            }
            total_cleared = total_cleared.saturating_add(sum_deb);
        }
        Ok(total_cleared)
    }

    /// Sum recorded down payments for `order_ref` (both pending and cleared) so final invoices/PDFs/GiroCodes
    /// deduct `BT-113 PrepaidAmount` accurately instead of double-billing deposits.
    pub fn order_down_payments_minor(&self, company_id: CompanyId, order_ref: &str) -> Result<u64, StoreError> {
        let raw_ref = order_ref.trim();
        let norm_ref = raw_ref.strip_prefix("INV-").unwrap_or(raw_ref);
        let inv_ref = format!("INV-{norm_ref}");
        let sum: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(amount_minor), 0) FROM down_payments WHERE company_id = ?1 AND order_ref IN (?2, ?3, ?4)",
            params![to_i64(company_id)?, raw_ref, norm_ref, inv_ref],
            |r| r.get(0),
        )?;
        Ok(u64::try_from(sum.max(0)).unwrap_or(0))
    }

    /// Upsert budget line and compute sign-correct planned-vs-actual variance from posted `journal_lines`.
    pub fn upsert_budget_and_variance(
        &self,
        company_id: CompanyId,
        period_key: &str,
        account_id: u64,
        planned_minor: MinorUnits,
    ) -> Result<BudgetVarianceRow, StoreError> {
        let acct_kind: String = self.conn.query_row(
            "SELECT LOWER(kind) FROM accounts WHERE company_id = ?1 AND code = ?2",
            params![to_i64(company_id)?, to_i64(account_id)?],
            |r| r.get(0),
        ).map_err(|_| StoreError::NotFound(format!("account {account_id} not found for company {company_id}")))?;
        self.conn.execute(
            "INSERT INTO budgets (company_id, period_key, account_id, planned_minor, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(company_id, period_key, account_id) DO UPDATE SET planned_minor = excluded.planned_minor",
            params![to_i64(company_id)?, period_key, to_i64(account_id)?, to_i64(planned_minor)?, Utc::now().to_rfc3339()],
        )?;
        let (month_lo, month_hi, day_lo, day_hi) = parse_budget_period_bounds(period_key);
        let (debit_sum, credit_sum): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             WHERE m.company_id = ?1 AND m.state = 'posted' AND l.account_id = ?2
               AND COALESCE(m.source_model, '') != 'hgb_consolidation'
               AND ((m.period_id BETWEEN ?3 AND ?4) OR (m.period_id BETWEEN ?5 AND ?6))",
            params![to_i64(company_id)?, to_i64(account_id)?, month_lo, month_hi, day_lo, day_hi],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let is_debit_normal = acct_kind == "expense" || acct_kind.starts_with("asset");
        let actual = if is_debit_normal { debit_sum.saturating_sub(credit_sum) } else { credit_sum.saturating_sub(debit_sum) };
        let planned_i = to_i64(planned_minor)?;
        Ok(BudgetVarianceRow {
            account_id,
            planned_minor,
            actual_minor: actual,
            variance_minor: actual.saturating_sub(planned_i),
        })
    }
}

fn parse_budget_period_bounds(period_key: &str) -> (i64, i64, i64, i64) {
    let pk = period_key.trim();
    if pk.len() == 7 && pk.as_bytes()[4] == b'-'
        && let (Ok(y), Ok(m)) = (pk[0..4].parse::<i64>(), pk[5..7].parse::<i64>())
        && (2000..=2100).contains(&y) && (1..=12).contains(&m)
    {
        let ym = y * 100 + m;
        return (ym, ym, ym * 100 + 1, ym * 100 + 31);
    }
    if pk.len() == 6 && let Ok(ym) = pk.parse::<i64>() {
        let (y, m) = (ym / 100, ym % 100);
        if (2000..=2100).contains(&y) && (1..=12).contains(&m) {
            return (ym, ym, ym * 100 + 1, ym * 100 + 31);
        }
    }
    if pk.len() == 4 && let Ok(y) = pk.parse::<i64>() && (2000..=2100).contains(&y) {
        return (y * 100 + 1, y * 100 + 12, y * 10_000 + 101, y * 10_000 + 1231);
    }
    (0, i64::MAX, 0, i64::MAX)
}

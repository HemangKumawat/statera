//! Subscriptions billing and unified half-open asset reservations (stored on `banquet_bookings`).

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::operations::{
    BillOutcome, BookOutcome, LockState, ProductKind, Reservation, SubContract, bill_period,
    confirm_reservation,
};
use statera_core::{CompanyId, MinorUnits, PeriodId};

use crate::db::{PostResult, StateraDb, StoreError, to_i64, to_u64};

use super::{ReservationBookResult, ReservationRow, SubBillResult, SubscriptionRow};

impl StateraDb {
    pub fn create_subscription(
        &mut self,
        company_id: CompanyId,
        customer_name: &str,
        plan_name: &str,
        product_kind: ProductKind,
        recurring_minor: MinorUnits,
        vat_rate_bps: u64,
    ) -> Result<SubscriptionRow, StoreError> {
        if !matches!(vat_rate_bps, 0 | 700 | 1900) {
            return Err(StoreError::Integrity(format!(
                "Unsupported German VAT rate {vat_rate_bps} bps on subscription (allowed: 0, 700, 1900)"
            )));
        }
        let kind_str = match product_kind {
            ProductKind::Service => "service",
            ProductKind::Goods => "goods",
        };
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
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
        signer.append_tx_company(&tx, company_id, "sub.create", payload.as_bytes())?;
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

    /// Company-scoped subscription billing (prevents cross-tenant IDOR on bare `contract_id`).
    pub fn bill_subscription_period_for_company(
        &mut self,
        company_id: CompanyId,
        contract_id: u64,
        period_id: PeriodId,
    ) -> Result<SubBillResult, StoreError> {
        let sub = self.get_subscription(contract_id)?;
        if sub.company_id != company_id {
            return Err(StoreError::NotFound(format!("subscription #{contract_id}")));
        }
        self.bill_subscription_period(contract_id, period_id)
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
        let period_year = if period_id >= 10_000_000 {
            i32::try_from(period_id / 10_000).ok()
        } else if period_id >= 200_001 {
            i32::try_from(period_id / 100).ok()
        } else {
            None
        };
        let is_ku = self.check_kleinunternehmer_for_sale_in_year(
            sub.company_id,
            period_year,
            sub.recurring_minor,
        )?;
        let eff_vat_bps = if is_ku { 0 } else { sub.vat_rate_bps };
        let sum = summarize_de_invoice(&[InvoiceLine {
            description: format!("{} ({period_id})", sub.plan_name),
            net_minor: sub.recurring_minor,
            rate_bps: eff_vat_bps,
        }]);
        let ca = self.chart_accounts(sub.company_id)?;
        let rev_acct = match eff_vat_bps {
            700 => ca.rev7,
            0 => ca.rev0,
            _ => ca.rev19,
        };
        let rev_label = if is_ku {
            format!("Sub Revenue § 19 UStG {} ({period_id})", sub.plan_name)
        } else {
            format!("Sub Revenue {} ({period_id})", sub.plan_name)
        };
        let mut lines = vec![
            JournalLine {
                company_id: sub.company_id,
                account_id: ca.ar,
                debit: sum.gross_total,
                credit: 0,
                label: format!("Sub AR {} ({period_id})", sub.customer_name),
            },
            JournalLine {
                company_id: sub.company_id,
                account_id: rev_acct,
                debit: 0,
                credit: sub.recurring_minor,
                label: rev_label,
            },
        ];
        if sum.vat_19 > 0 {
            lines.push(JournalLine {
                company_id: sub.company_id,
                account_id: ca.output_vat19,
                debit: 0,
                credit: sum.vat_19,
                label: "Output VAT 19%".to_owned(),
            });
        }
        if sum.vat_7 > 0 {
            lines.push(JournalLine {
                company_id: sub.company_id,
                account_id: ca.output_vat7,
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
        self.run_atomic_tx("bill_subscription", |db| {
            let PostResult { move_id, .. } =
                db.post_journal_move(&format!("sub:{contract_id}:period:{period_id}"), &draft)?;
            let now = Utc::now().to_rfc3339();
            db.conn_ref().execute(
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
        })
    }

    /// Book a half-open `[start_ms, end_ms)` asset reservation directly on unified `banquet_bookings`.
    pub fn book_reservation(
        &mut self,
        company_id: CompanyId,
        asset_id: u64,
        asset_name: &str,
        guest_or_customer: &str,
        start_ms: u64,
        end_ms: u64,
    ) -> Result<ReservationBookResult, StoreError> {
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

        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let overlap: Option<i64> = tx
            .query_row(
                "SELECT id FROM banquet_bookings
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
            "INSERT INTO banquet_bookings
             (company_id, asset_id, room_name, title, contact_name, start_ms, end_ms, state, created_at)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, 'confirmed', ?7)",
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
        signer.append_tx_company(&tx, company_id, "reserve.confirm", payload.as_bytes())?;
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
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, asset_id, room_name, contact_name, start_ms, end_ms
             FROM banquet_bookings
             WHERE company_id = ?1 AND asset_id > 0 AND state = 'confirmed'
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
    use statera_core::idempotency::ApplyOutcome;
    use statera_core::operations::{BillOutcome, BookOutcome, ProductKind};
    use statera_core::reconcile::LockDates;
    use statera_core::valuation::ValOutcome;

    use crate::db::StateraDb;

    #[test]
    fn full_slice5_locks_assets_fifo_subscriptions_and_reservations_verify() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Pilot Venue GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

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

        let asset = db
            .create_fixed_asset(1, "Espresso Machine", 100_000, 0, 3)
            .expect("asset");
        assert_eq!(asset.schedule_minor, vec![33_333, 33_333, 33_334]);
        let r1 = db.post_asset_depreciation_step(asset.id, 202_612).expect("d1");
        assert_eq!(r1.amount_minor, 33_333);
        assert_eq!(r1.outcome, ApplyOutcome::Committed);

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

        let sub = db
            .create_subscription(1, "Partner GmbH", "Pro Hosting", ProductKind::Service, 10_000, 1900)
            .expect("sub");
        let b1 = db.bill_subscription_period(sub.id, 202_612).expect("b1");
        assert_eq!(b1.outcome, BillOutcome::Billed);
        assert_eq!(b1.billed_gross_minor, 11_900);
        assert_eq!(
            db.bill_subscription_period(sub.id, 202_612).expect("b2").outcome,
            BillOutcome::AlreadyBilledNoop
        );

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

        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
        assert_eq!(rep.total_debit_minor, rep.total_credit_minor);
    }
}

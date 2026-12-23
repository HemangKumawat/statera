//! Multi-line orders (`summarize_de_invoice` exact mixed VAT) and guarded credit notes (`D10`).

use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice10::{NewOrderLine, OrderLineRow};

impl StateraDb {
    /// Create a multi-line sales order using exact EN 16931 `summarize_de_invoice` totals (`D10`).
    pub fn create_multiline_order(
        &mut self,
        company_id: CompanyId,
        reference: &str,
        buyer_name: &str,
        buyer_vat: &str,
        lines: &[NewOrderLine],
    ) -> Result<(crate::slice34::OrderRow, Vec<OrderLineRow>), StoreError> {
        if lines.is_empty() {
            return Err(StoreError::Integrity("Order requires at least one line".to_owned()));
        }
        let mut computed = Vec::new();
        let mut inv_lines = Vec::new();
        let mut total_net = 0_u64;
        for l in lines {
            if !matches!(l.vat_rate_bps, 0 | 700 | 1900) {
                return Err(StoreError::Integrity(format!("unsupported German VAT rate {} bps (allowed: 0, 700, 1900)", l.vat_rate_bps)));
            }
            let base = l.unit_net_minor.saturating_mul(l.qty.max(1));
            let disc = base.saturating_mul(l.discount_bps.min(10_000)) / 10_000;
            let net = base.saturating_sub(disc);
            let line_sum = summarize_de_invoice(&[InvoiceLine {
                description: l.description.clone(),
                net_minor: net,
                rate_bps: l.vat_rate_bps,
            }]);
            total_net = total_net.saturating_add(net);
            inv_lines.push(InvoiceLine {
                description: l.description.clone(),
                net_minor: net,
                rate_bps: l.vat_rate_bps,
            });
            computed.push((l, l.vat_rate_bps, net, line_sum.gross_total));
        }
        let doc_summary = summarize_de_invoice(&inv_lines);
        let primary_vat = lines.first().map_or(1900_u64, |l| l.vat_rate_bps);
        let ord = self.create_sales_order(&crate::slice34::NewSalesOrder {
            company_id,
            reference,
            buyer_name,
            buyer_vat,
            product_id: 1,
            qty: 1,
            unit_net_minor: total_net.max(1),
            vat_rate_bps: primary_vat,
        })?;
        self.conn_ref().execute(
            "UPDATE sales_orders SET gross_total_minor = ?1 WHERE id = ?2",
            params![to_i64(doc_summary.gross_total)?, to_i64(ord.id)?],
        )?;
        let mut saved_lines = Vec::new();
        for (l, eff_vat, net, gross) in computed {
            self.conn_ref().execute(
                "INSERT INTO order_lines
                 (order_id, description, qty, unit_net_minor, vat_rate_bps, discount_bps, line_net_minor, line_gross_minor)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    to_i64(ord.id)?,
                    l.description.trim(),
                    to_i64(l.qty.max(1))?,
                    to_i64(l.unit_net_minor)?,
                    to_i64(eff_vat)?,
                    to_i64(l.discount_bps)?,
                    to_i64(net)?,
                    to_i64(gross)?
                ],
            )?;
            let lid = to_u64(self.conn_ref().last_insert_rowid())?;
            saved_lines.push(OrderLineRow {
                id: lid,
                order_id: ord.id,
                description: l.description.clone(),
                qty: l.qty.max(1),
                unit_net_minor: l.unit_net_minor,
                vat_rate_bps: eff_vat,
                discount_bps: l.discount_bps,
                line_net_minor: net,
                line_gross_minor: gross,
            });
        }
        let mut ord_updated = ord;
        ord_updated.gross_total_minor = doc_summary.gross_total;
        Ok((ord_updated, saved_lines))
    }

    pub fn list_order_lines_for_company(
        &self,
        company_id: CompanyId,
        order_id: u64,
    ) -> Result<Vec<OrderLineRow>, StoreError> {
        let owner_cid: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT company_id FROM sales_orders WHERE id = ?1",
                params![to_i64(order_id)?],
                |r| r.get(0),
            )
            .optional()?;
        match owner_cid {
            Some(c) if c == to_i64(company_id)? => self.list_order_lines(order_id),
            _ => Err(StoreError::NotFound(format!(
                "sales order #{order_id} not found for company #{company_id}"
            ))),
        }
    }

    pub fn list_order_lines(&self, order_id: u64) -> Result<Vec<OrderLineRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, order_id, description, qty, unit_net_minor, vat_rate_bps, discount_bps, line_net_minor, line_gross_minor
             FROM order_lines WHERE order_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(order_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, oid, desc, qty, unit, vat, discount_bps, net, gross) = item?;
            out.push(OrderLineRow {
                id: to_u64(id)?,
                order_id: to_u64(oid)?,
                description: desc,
                qty: to_u64(qty)?,
                unit_net_minor: to_u64(unit)?,
                vat_rate_bps: to_u64(vat)?,
                discount_bps: to_u64(discount_bps)?,
                line_net_minor: to_u64(net)?,
                line_gross_minor: to_u64(gross)?,
            });
        }
        Ok(out)
    }

    pub fn list_all_order_lines(&self) -> Result<Vec<OrderLineRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, order_id, description, qty, unit_net_minor, vat_rate_bps, discount_bps, line_net_minor, line_gross_minor
             FROM order_lines ORDER BY order_id ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, oid, desc, qty, unit, vat, discount_bps, net, gross) = item?;
            out.push(OrderLineRow {
                id: to_u64(id)?,
                order_id: to_u64(oid)?,
                description: desc,
                qty: to_u64(qty)?,
                unit_net_minor: to_u64(unit)?,
                vat_rate_bps: to_u64(vat)?,
                discount_bps: to_u64(discount_bps)?,
                line_net_minor: to_u64(net)?,
                line_gross_minor: to_u64(gross)?,
            });
        }
        Ok(out)
    }

    /// Look up the owning company ID for a CRM contact row.
    pub fn contact_company_id(&self, contact_id: u64) -> Result<Option<CompanyId>, StoreError> {
        use rusqlite::OptionalExtension as _;
        let cid: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT company_id FROM crm_contacts WHERE id = ?1",
                params![to_i64(contact_id)?],
                |r| r.get(0),
            )
            .optional()?;
        Ok(cid.and_then(|v| u64::try_from(v).ok()))
    }

    /// Return true when a sales order's persisted SQLite state is `'credited'`.
    pub fn is_sales_order_credited(&self, company_id: CompanyId, order_id: u64) -> Result<bool, StoreError> {
        use rusqlite::OptionalExtension as _;
        let state: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT state FROM sales_orders WHERE id = ?1 AND company_id = ?2",
                params![to_i64(order_id)?, to_i64(company_id)?],
                |r| r.get(0),
            )
            .optional()?;
        Ok(state.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("credited")))
    }

    /// Issue a German Storno / Credit Note reversing an **invoiced** sales order across every exact VAT bucket (`D10`).
    pub fn issue_credit_note(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
        reason: &str,
    ) -> Result<u64, StoreError> {
        let ord = self
            .list_sales_orders(company_id)?
            .into_iter()
            .find(|o| o.id == order_id)
            .ok_or_else(|| StoreError::NotFound(format!("sales order {order_id}")))?;
        if !ord.invoiced {
            return Err(StoreError::Integrity(format!(
                "Cannot issue Storno / credit note for un-invoiced order {}",
                ord.reference
            )));
        }
        if self.is_sales_order_credited(company_id, order_id)? {
            return Err(StoreError::Conflict(format!("Order {} has already been credited", ord.reference)));
        }
        if let Some(orig_mid) = ord.invoice_move_id {
            let already_rev: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM journal_moves WHERE company_id = ?1 AND (reference LIKE ?2 OR reference = ?3)",
                params![to_i64(company_id)?, format!("REVERSAL OF #{orig_mid} %"), format!("STORNO-{}", ord.reference)],
                |r| r.get(0),
            )?;
            if already_rev > 0 {
                return Err(StoreError::Conflict(format!("Invoice move #{orig_mid} for order {} has already been reversed", ord.reference)));
            }
        }
        let lines = if let Some(orig_mid) = ord.invoice_move_id {
            let orig_move = self.get_journal_move(orig_mid)?;
            orig_move
                .lines
                .into_iter()
                .map(|l| JournalLine {
                    company_id,
                    account_id: l.account_id,
                    debit: l.credit,
                    credit: l.debit,
                    label: format!("Storno {} ({reason}) — {}", ord.reference, l.label),
                })
                .collect()
        } else {
            let stored_lines = self.list_order_lines(order_id)?;
            let mut inv_lines: Vec<InvoiceLine> = if stored_lines.is_empty() {
                vec![InvoiceLine {
                    description: format!("Order {}", ord.reference),
                    net_minor: ord.qty.saturating_mul(ord.unit_net_minor),
                    rate_bps: ord.vat_rate_bps,
                }]
            } else {
                stored_lines
                    .into_iter()
                    .map(|l| InvoiceLine {
                        description: l.description,
                        net_minor: l.line_net_minor,
                        rate_bps: l.vat_rate_bps,
                    })
                    .collect()
            };
            if self.get_company_legal_profile(company_id)?.kleinunternehmer_active {
                for l in &mut inv_lines { l.rate_bps = 0; }
            }
            let summary = summarize_de_invoice(&inv_lines);
            let ca = self.chart_accounts(company_id)?;
            let mut ls = Vec::new();
            if summary.net_19 > 0 { ls.push(JournalLine { company_id, account_id: ca.rev19, debit: summary.net_19, credit: 0, label: format!("Storno 19% {} ({reason})", ord.reference) }); }
            if summary.vat_19 > 0 { ls.push(JournalLine { company_id, account_id: ca.output_vat19, debit: summary.vat_19, credit: 0, label: format!("USt 19% Storno {}", ord.reference) }); }
            if summary.net_7 > 0 { ls.push(JournalLine { company_id, account_id: ca.rev7, debit: summary.net_7, credit: 0, label: format!("Storno 7% {} ({reason})", ord.reference) }); }
            if summary.vat_7 > 0 { ls.push(JournalLine { company_id, account_id: ca.output_vat7, debit: summary.vat_7, credit: 0, label: format!("USt 7% Storno {}", ord.reference) }); }
            if summary.net_0 > 0 { ls.push(JournalLine { company_id, account_id: ca.rev0, debit: summary.net_0, credit: 0, label: format!("Storno 0% {} ({reason})", ord.reference) }); }
            if summary.gross_total > 0 { ls.push(JournalLine { company_id, account_id: ca.ar, debit: 0, credit: summary.gross_total, label: format!("Credit Note {}", ord.buyer_name) }); }
            ls
        };
        let jm = JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("STORNO-{}", ord.reference),
            lines,
        };
        self.run_atomic_tx("issue_credit_note", |db| {
            let post = db.post_journal_move(&format!("credit-note:{company_id}:{order_id}"), &jm)?;
            db.conn_ref().execute(
                "UPDATE sales_orders SET state = 'credited' WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(order_id)?],
            )?;
            let _ = db.add_chatter(
                company_id,
                "order",
                order_id,
                "system",
                "Statera",
                &format!("Storno / Credit Note posted (Move #{:?}): {reason}", post.move_id),
                "",
            );
            Ok(post.move_id.unwrap_or(0))
        })
    }
}

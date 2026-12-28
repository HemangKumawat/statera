//! Products catalog and Order-to-Cash lifecycle with strict multi-company ownership checks.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::commerce::{
    OrderOutcome, OrderState, SalesOrder, confirm_order, deliver_order, invoice_order,
};
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::{CompanyId, LocationId, PeriodId};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::DeInvoiceSpec;

use super::{NewProduct, NewSalesOrder, OrderActionResult, OrderRow, ProductRow};

impl StateraDb {
    pub fn order_created_date(&self, company_id: CompanyId, order_id: u64) -> Option<String> {
        self.conn_ref()
            .query_row(
                "SELECT created_at FROM sales_orders WHERE id = ?1 AND company_id = ?2",
                params![to_i64(order_id).ok()?, to_i64(company_id).ok()?],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .map(|ts| crate::slice9::rfc3339_to_berlin_date(&ts))
            .filter(|d| d.len() >= 10)
    }

    pub fn create_product(&mut self, spec: &NewProduct<'_>) -> Result<ProductRow, StoreError> {
        crate::db::ledger::validate_de_vat_rate_bps(spec.vat_rate_bps)?;
        self.conn_ref().execute(
            "INSERT INTO products (company_id, sku, barcode_gs1, name, unit_price_minor, vat_rate_bps, standard_cost_minor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(spec.company_id)?,
                spec.sku,
                spec.barcode_gs1,
                spec.name,
                to_i64(spec.unit_price_minor)?,
                to_i64(spec.vat_rate_bps)?,
                to_i64(spec.standard_cost_minor)?
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(ProductRow {
            id,
            company_id: spec.company_id,
            sku: spec.sku.to_owned(),
            barcode_gs1: spec.barcode_gs1.to_owned(),
            name: spec.name.to_owned(),
            unit_price_minor: spec.unit_price_minor,
            vat_rate_bps: spec.vat_rate_bps,
            standard_cost_minor: spec.standard_cost_minor,
        })
    }

    pub fn list_products(&self, company_id: CompanyId) -> Result<Vec<ProductRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, sku, barcode_gs1, name, unit_price_minor, vat_rate_bps, standard_cost_minor
             FROM products WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, sku, bc, name, price, vat, cost) = r?;
            out.push(ProductRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                sku,
                barcode_gs1: bc,
                name,
                unit_price_minor: to_u64(price)?,
                vat_rate_bps: to_u64(vat)?,
                standard_cost_minor: to_u64(cost)?,
            });
        }
        Ok(out)
    }

    /// Create a draft quotation calculating exact EN 16931 document gross total.
    pub fn create_sales_order(&mut self, spec: &NewSalesOrder<'_>) -> Result<OrderRow, StoreError> {
        if !matches!(spec.vat_rate_bps, 0 | 700 | 1900) {
            return Err(StoreError::Integrity(format!("unsupported German VAT rate {} bps (allowed: 0, 700, 1900)", spec.vat_rate_bps)));
        }
        let net_total = spec.unit_net_minor.saturating_mul(spec.qty);
        let summary = summarize_de_invoice(&[InvoiceLine {
            description: spec.reference.to_owned(),
            net_minor: net_total,
            rate_bps: spec.vat_rate_bps,
        }]);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO sales_orders
             (company_id, reference, buyer_name, buyer_vat, product_id, qty, unit_net_minor, vat_rate_bps, gross_total_minor, state, delivered, invoiced, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'draft', 0, 0, ?10)",
            params![
                to_i64(spec.company_id)?,
                spec.reference,
                spec.buyer_name,
                spec.buyer_vat,
                to_i64(spec.product_id)?,
                to_i64(spec.qty)?,
                to_i64(spec.unit_net_minor)?,
                to_i64(spec.vat_rate_bps)?,
                to_i64(summary.gross_total)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.get_sales_order(id)
    }

    /// Bind an explicit verified/known buyer email to a sales order for OTP-gated customer lookup.
    pub fn set_sales_order_buyer_email(
        &self,
        company_id: CompanyId,
        order_id: u64,
        buyer_email: &str,
    ) -> Result<(), StoreError> {
        let email = buyer_email.trim().to_ascii_lowercase();
        self.conn_ref().execute(
            "UPDATE sales_orders SET buyer_email = ?1 WHERE company_id = ?2 AND id = ?3",
            params![email, to_i64(company_id)?, to_i64(order_id)?],
        )?;
        Ok(())
    }

    /// Bind optional `venue_name` (venue-scoped isolation), B2G `leitweg_id` (`BT-10`),
    /// and/or `catering_series_id` onto a company's sales order.
    pub fn set_sales_order_scope(
        &self,
        company_id: CompanyId,
        order_id: u64,
        venue_name: Option<&str>,
        leitweg_id: Option<&str>,
        catering_series_id: Option<u64>,
    ) -> Result<(), StoreError> {
        let n = self.conn_ref().execute(
            "UPDATE sales_orders
             SET venue_name = COALESCE(?1, venue_name),
                 leitweg_id = COALESCE(?2, leitweg_id),
                 catering_series_id = COALESCE(?3, catering_series_id)
             WHERE company_id = ?4 AND id = ?5",
            params![
                venue_name.map(|s| s.trim().to_owned()),
                leitweg_id.map(|s| s.trim().to_owned()),
                catering_series_id.map(to_i64).transpose()?,
                to_i64(company_id)?,
                to_i64(order_id)?,
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("sales order #{order_id}")));
        }
        Ok(())
    }

    pub fn get_sales_order(&self, order_id: u64) -> Result<OrderRow, StoreError> {
        struct RawOrder { cid: i64, reference: String, buyer_name: String, buyer_vat: String, pid: i64, qty: i64, unit_net: i64, vat_bps: i64, gross: i64, state: String, delivered: i64, invoiced: i64, inv_mid: Option<i64>, ku_exempt: i64, leitweg: String, venue: String, series_id: Option<i64> }
        let row: Option<RawOrder> = self.conn_ref().query_row(
            "SELECT company_id, reference, buyer_name, buyer_vat, product_id, qty, unit_net_minor,
                    vat_rate_bps, gross_total_minor, state, delivered, invoiced, invoice_move_id,
                    COALESCE(kleinunternehmer_exempt, 0), COALESCE(leitweg_id, ''),
                    COALESCE(venue_name, ''), catering_series_id
             FROM sales_orders WHERE id = ?1",
            params![to_i64(order_id)?],
            |r| Ok(RawOrder {
                cid: r.get(0)?, reference: r.get(1)?, buyer_name: r.get(2)?, buyer_vat: r.get(3)?,
                pid: r.get(4)?, qty: r.get(5)?, unit_net: r.get(6)?, vat_bps: r.get(7)?, gross: r.get(8)?,
                state: r.get(9)?, delivered: r.get(10)?, invoiced: r.get(11)?, inv_mid: r.get(12)?,
                ku_exempt: r.get(13)?, leitweg: r.get(14)?, venue: r.get(15)?, series_id: r.get(16)?,
            }),
        ).optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("sales order #{order_id}")))?;
        let state = match raw.state.as_str() {
            "sent" => OrderState::Sent,
            "confirmed" | "paid" | "partially_paid" => OrderState::Confirmed,
            "cancelled" | "credited" => OrderState::Cancelled,
            _ => OrderState::Draft,
        };
        Ok(OrderRow {
            id: order_id, company_id: to_u64(raw.cid)?, reference: raw.reference, buyer_name: raw.buyer_name,
            buyer_vat: raw.buyer_vat, product_id: to_u64(raw.pid)?, qty: to_u64(raw.qty)?,
            unit_net_minor: to_u64(raw.unit_net)?, vat_rate_bps: to_u64(raw.vat_bps)?,
            gross_total_minor: to_u64(raw.gross)?, state, delivered: raw.delivered != 0,
            invoiced: raw.invoiced != 0, invoice_move_id: raw.inv_mid.map(to_u64).transpose()?,
            kleinunternehmer_exempt: raw.ku_exempt != 0, leitweg_id: raw.leitweg,
            venue_name: raw.venue, catering_series_id: raw.series_id.map(to_u64).transpose()?,
        })
    }

    pub fn list_sales_orders(&self, company_id: CompanyId) -> Result<Vec<OrderRow>, StoreError> {
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM sales_orders WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_sales_order(id)).collect()
    }

    fn to_core_order(o: &OrderRow) -> SalesOrder {
        SalesOrder {
            id: o.id,
            company_id: o.company_id,
            state: o.state,
            ordered_qty: o.qty,
            gross_total_minor: o.gross_total_minor,
            delivered: o.delivered,
            invoiced: o.invoiced,
            invoice_count: u64::from(o.invoiced),
            delivery_count: u64::from(o.delivered),
        }
    }

    /// Confirm a sales order enforcing strict `company_id` ownership (`D7` IDOR fix).
    pub fn confirm_sales_order_for_company(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
    ) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        if row.company_id != company_id {
            return Err(StoreError::Forbidden(format!(
                "sales order #{order_id} does not belong to company #{company_id}"
            )));
        }
        self.confirm_sales_order(order_id)
    }

    pub fn confirm_sales_order(&mut self, order_id: u64) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        let (next, outcome) = confirm_order(&Self::to_core_order(&row));
        if outcome == OrderOutcome::Transitioned {
            let signer = self.audit_signer()?;
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let updated = tx.execute(
                "UPDATE sales_orders SET state = 'confirmed' WHERE id = ?1 AND state IN ('draft', 'sent')",
                params![to_i64(order_id)?],
            )?;
            if updated == 0 {
                return Err(StoreError::Conflict(format!("sales order #{order_id} cannot be confirmed in its current state")));
            }
            let payload = format!("order.confirm|id={order_id}|gross={}", row.gross_total_minor);
            signer.append_tx_company(&tx, row.company_id, "order.confirm", payload.as_bytes())?;
            tx.commit()?;
        }
        Ok(OrderActionResult {
            order_id,
            outcome,
            state: next.state,
            linked_move_id: row.invoice_move_id,
            xrechnung_xml: None,
        })
    }

    /// Deliver a confirmed order, executing double-entry stock transfer `src_loc -> dest_loc` idempotently.
    pub fn deliver_sales_order(
        &mut self,
        order_id: u64,
        src_loc: LocationId,
        dest_loc: LocationId,
    ) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        let (next, outcome) = deliver_order(&Self::to_core_order(&row));
        if outcome != OrderOutcome::Transitioned {
            return Ok(OrderActionResult {
                order_id,
                outcome,
                state: next.state,
                linked_move_id: None,
                xrechnung_xml: None,
            });
        }
        let idem_key = format!("order:deliver:{order_id}");
        self.run_atomic_tx("deliver_sales_order", |db| {
            let stock_res = db.execute_stock_move(
                &idem_key, row.company_id, row.product_id, src_loc, dest_loc, row.qty,
            )?;
            db.conn_ref().execute(
                "UPDATE sales_orders SET delivered = 1 WHERE id = ?1",
                params![to_i64(order_id)?],
            )?;
            Ok(OrderActionResult {
                order_id, outcome: OrderOutcome::Transitioned, state: next.state,
                linked_move_id: stock_res.move_id, xrechnung_xml: None,
            })
        })
    }

    /// Invoice a confirmed order idempotently using exact multi-line VAT when `order_lines` exist
    /// and the company's real legal VAT ID (`D10` fix).
    pub fn invoice_sales_order_for_company(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
        period_id: PeriodId,
    ) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        if row.company_id != company_id {
            return Err(StoreError::Forbidden(format!(
                "sales order #{order_id} does not belong to company #{company_id}"
            )));
        }
        self.invoice_sales_order(order_id, period_id)
    }

    pub fn invoice_sales_order(
        &mut self,
        order_id: u64,
        period_id: PeriodId,
    ) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        let (next, outcome) = invoice_order(&Self::to_core_order(&row));
        if outcome != OrderOutcome::Transitioned {
            return Ok(OrderActionResult {
                order_id,
                outcome,
                state: next.state,
                linked_move_id: row.invoice_move_id,
                xrechnung_xml: None,
            });
        }
        let company = self.get_company(row.company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT description, qty, line_net_minor, vat_rate_bps FROM order_lines WHERE order_id = ?1 ORDER BY id ASC",
        )?;
        let stored_rows: Vec<(InvoiceLine, u64)> = stmt
            .query_map(params![to_i64(order_id)?], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|(desc, qty, net, vat)| {
                Ok((InvoiceLine { description: desc, net_minor: to_u64(net)?, rate_bps: to_u64(vat)? }, to_u64(qty)?.max(1)))
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        drop(stmt);

        let (lines, line_quantities) = if stored_rows.is_empty() {
            (
                vec![InvoiceLine {
                    description: format!("Order {} (prod #{}, qty {})", row.reference, row.product_id, row.qty),
                    net_minor: row.unit_net_minor.saturating_mul(row.qty),
                    rate_bps: row.vat_rate_bps,
                }],
                vec![row.qty.max(1)],
            )
        } else {
            let qtys = stored_rows.iter().map(|(_, q)| *q).collect();
            let ls = stored_rows.into_iter().map(|(l, _)| l).collect();
            (ls, qtys)
        };

        let fallback_issue_date = crate::slice9::berlin_today_and_hhmm().0;
        let spec = DeInvoiceSpec {
            invoice_number: row.reference.clone(),
            issue_date: fallback_issue_date,
            seller_name: company.name.clone(),
            seller_vat_id: company.vat_id.clone(),
            buyer_name: row.buyer_name.clone(),
            buyer_vat_id: row.buyer_vat.clone(),
            buyer_reference: row.reference.clone(),
            lines,
        };
        let idem_key = format!("order:invoice:{order_id}");
        self.run_atomic_tx("invoice_sales_order", |db| {
            let (mut eff_spec, is_ku) = db.enforce_kleinunternehmer_invoice_for_period(row.company_id, period_id, &spec)?;
            let eff_gross = summarize_de_invoice(&eff_spec.lines).gross_total;
            let pre_dp = db.order_down_payments_minor(row.company_id, &row.reference)?;
            let (post_res, _) = db.post_de_invoice(&idem_key, row.company_id, period_id, &spec)?;
            let mut cleared_dp = pre_dp;
            if let Some(mid) = post_res.move_id {
                if let Some(bdate) = db.journal_move_booking_dates(row.company_id)?.get(&mid).filter(|d| d.len() >= 10) {
                    eff_spec.issue_date.clone_from(bdate);
                }
                cleared_dp = db.clear_down_payments_for_order_tx(row.company_id, &row.reference, period_id)?.max(pre_dp);
                if is_ku {
                    db.conn_ref().execute(
                        "UPDATE sales_orders SET invoiced = 1, invoice_move_id = ?1, vat_rate_bps = 0, gross_total_minor = ?2, kleinunternehmer_exempt = 1 WHERE id = ?3",
                        params![to_i64(mid)?, to_i64(eff_gross)?, to_i64(order_id)?],
                    )?;
                    db.conn_ref().execute(
                        "UPDATE order_lines SET vat_rate_bps = 0, line_gross_minor = line_net_minor WHERE order_id = ?1",
                        params![to_i64(order_id)?],
                    )?;
                } else {
                    db.conn_ref().execute(
                        "UPDATE sales_orders SET invoiced = 1, invoice_move_id = ?1, kleinunternehmer_exempt = 0 WHERE id = ?2",
                        params![to_i64(mid)?, to_i64(order_id)?],
                    )?;
                }
            }
            let due = chrono::NaiveDate::parse_from_str(&eff_spec.issue_date, "%Y-%m-%d")
                .map_or_else(|_| eff_spec.issue_date.clone(), |d| (d + chrono::Duration::days(14)).format("%Y-%m-%d").to_string());
            let mut ext = crate::german::DeInvoiceExtended::from_base(eff_spec);
            ext.due_date = due;
            ext.line_quantities.clone_from(&line_quantities);
            if is_ku { ext.zero_vat_category = crate::german::ZeroVatCategory::KleinunternehmerE; }
            else if statera_core::hospitality::is_eu_non_de_vat_id(&ext.base.buyer_vat_id) && ext.base.lines.iter().all(|l| l.rate_bps == 0) {
                ext.zero_vat_category = crate::german::ZeroVatCategory::IntraEuK;
            }
            if !company.street.trim().is_empty() { company.street.trim().clone_into(&mut ext.seller_street); }
            if !company.postal_code.trim().is_empty() { company.postal_code.trim().clone_into(&mut ext.seller_postal_code); }
            if !company.city.trim().is_empty() { company.city.trim().clone_into(&mut ext.seller_city); }
            if !company.country.trim().is_empty() { company.country.trim().clone_into(&mut ext.seller_country); }
            if !company.iban.trim().is_empty() { ext.seller_iban = company.iban.trim().replace(' ', ""); }
            if !company.phone.trim().is_empty() { company.phone.trim().clone_into(&mut ext.seller_contact_phone); }
            if !company.email.trim().is_empty() { company.email.trim().clone_into(&mut ext.seller_contact_email); }
            company.steuernummer.trim().clone_into(&mut ext.seller_tax_number);
            if !company.hrb_ref.trim().is_empty() { company.hrb_ref.trim().clone_into(&mut ext.seller_legal_id); }
            if ext.base.seller_vat_id.trim().is_empty() && ext.seller_legal_id.trim().is_empty() { ext.seller_id = format!("STATERA-CO-{}", company.id); }
            if let Ok(contacts) = db.list_crm_contacts(row.company_id)
                && let Some(c) = contacts.into_iter().find(|c| c.name.eq_ignore_ascii_case(&ext.base.buyer_name))
            {
                if !c.email_lower.trim().is_empty() { ext.buyer_email = c.email_lower; }
                if let Ok(metas) = db.list_contact_metas()
                    && let Some(meta) = metas.into_iter().find(|m| m.contact_id == c.id)
                    && let Ok(cf) = serde_json::from_str::<serde_json::Value>(&meta.custom_fields_json)
                {
                    if let Some(s) = cf.get("street").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_street); }
                    if let Some(s) = cf.get("city").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_city); }
                    if let Some(s) = cf.get("postal_code").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_postal_code); }
                }
            }
            ext.prepaid_minor = cleared_dp.min(eff_gross);
            let xrechnung_xml = match crate::german::validate_xrechnung_br_de(&ext) {
                Ok(()) => Some(crate::german::render_xrechnung_ubl_extended(&ext)),
                Err(msg) if db.is_latched_de_prod()? => return Err(StoreError::Integrity(msg)),
                Err(_) => None,
            };
            Ok(OrderActionResult {
                order_id, outcome: OrderOutcome::Transitioned, state: next.state,
                linked_move_id: post_res.move_id, xrechnung_xml,
            })
        })
    }
}

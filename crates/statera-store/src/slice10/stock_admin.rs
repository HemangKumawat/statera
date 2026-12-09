//! Stock & FIFO adjustments (strict error propagation, zero negative clamp `D11`),
//! purchase orders, fixed assets, loyalty, users, unified company entities, outbox, and attendance payroll (`D20`).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};
use statera_core::inventory::StockError;
use statera_core::valuation::ValOutcome;
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice10::{
    AppUserRow, CompanyEntityRow, OutboxDispatchRow, PayrollRow, PurchaseOrderRow, StockLevelRow,
};

impl StateraDb {
    pub fn list_stock_levels(&self, company_id: CompanyId) -> Result<Vec<StockLevelRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT p.id, p.sku, p.barcode_gs1, p.name, p.unit_price_minor, p.standard_cost_minor,
                    COALESCE((SELECT SUM(qty) FROM stock_quants q WHERE q.company_id = p.company_id AND q.product_id = p.id), 0) AS qoh,
                    COALESCE((SELECT SUM(rem_val_minor) FROM stock_valuation_layers l WHERE l.company_id = p.company_id AND l.product_id = p.id), 0) AS fifo_val
             FROM products p WHERE p.company_id = ?1 ORDER BY p.id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, sku, bc, name, price, cost, qoh, fval) = item?;
            out.push(StockLevelRow {
                product_id: to_u64(id)?,
                sku,
                barcode_gs1: bc,
                name,
                unit_price_minor: to_u64(price)?,
                standard_cost_minor: to_u64(cost)?,
                qty_on_hand: qoh,
                fifo_value_minor: to_u64(fval.max(0))?,
            });
        }
        Ok(out)
    }

    /// Adjust physical stock and FIFO valuation atomically with strict error propagation (`D11`).
    /// Never swallows FIFO failures and never silently clamps stock to zero on underflow.
    pub fn adjust_stock_and_fifo(
        &mut self,
        company_id: CompanyId,
        product_id: u64,
        qty_delta: i64,
        unit_cost_minor: u64,
    ) -> Result<(), StoreError> {
        let period_id = current_period_id();
        if qty_delta > 0 {
            let q = to_u64(qty_delta)?;
            let key = format!(
                "stock-in:{company_id}:{product_id}:{}",
                Utc::now().timestamp_nanos_opt().unwrap_or(0)
            );
            let _ = self.receive_fifo_layer(
                &key,
                company_id,
                product_id,
                q,
                q.saturating_mul(unit_cost_minor),
                period_id,
            )?;
            self.conn_ref().execute(
                "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
                 VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = qty + excluded.qty",
                params![to_i64(company_id)?, to_i64(product_id)?, qty_delta],
            )?;
        } else if qty_delta < 0 {
            let q = to_u64(qty_delta.saturating_neg())?;
            let current_qty: i64 = self
                .conn_ref()
                .query_row(
                    "SELECT qty FROM stock_quants WHERE company_id = ?1 AND product_id = ?2 AND location_id = 1",
                    params![to_i64(company_id)?, to_i64(product_id)?],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            if current_qty < to_i64(q)? {
                return Err(StoreError::Stock(StockError::InsufficientStock));
            }
            let key = format!(
                "stock-out:{company_id}:{product_id}:{}",
                Utc::now().timestamp_nanos_opt().unwrap_or(0)
            );
            let issued = self.issue_fifo_layer(&key, company_id, product_id, q, period_id)?;
            if issued.outcome != ValOutcome::Applied {
                return Err(StoreError::Integrity(format!(
                    "FIFO issue rejected: {:?}",
                    issued.outcome
                )));
            }
            self.conn_ref().execute(
                "UPDATE stock_quants SET qty = qty - ?1 WHERE company_id = ?2 AND product_id = ?3 AND location_id = 1",
                params![to_i64(q)?, to_i64(company_id)?, to_i64(product_id)?],
            )?;
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "purchase order fields map directly to table columns")]
    pub fn create_purchase_order(
        &mut self,
        company_id: CompanyId,
        reference: &str,
        supplier_name: &str,
        product_sku: &str,
        product_name: &str,
        qty: u64,
        unit_cost_minor: u64,
    ) -> Result<PurchaseOrderRow, StoreError> {
        let total = qty.saturating_mul(unit_cost_minor);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO purchase_orders (company_id, reference, supplier_name, product_sku, product_name, qty, unit_cost_minor, total_minor, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'ordered', ?9)",
            params![
                to_i64(company_id)?,
                reference.trim(),
                supplier_name.trim(),
                product_sku.trim(),
                product_name.trim(),
                to_i64(qty)?,
                to_i64(unit_cost_minor)?,
                to_i64(total)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(PurchaseOrderRow {
            id,
            company_id,
            reference: reference.to_owned(),
            supplier_name: supplier_name.to_owned(),
            product_sku: product_sku.to_owned(),
            product_name: product_name.to_owned(),
            qty,
            unit_cost_minor,
            total_minor: total,
            state: "ordered".to_owned(),
            created_at: now,
        })
    }

    pub fn list_purchase_orders(&self, company_id: CompanyId) -> Result<Vec<PurchaseOrderRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, reference, supplier_name, product_sku, product_name, qty, unit_cost_minor, total_minor, state, created_at
             FROM purchase_orders WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, r, s, sku, pn, q, uc, tot, st, ca) = item?;
            out.push(PurchaseOrderRow {
                id: to_u64(id)?,
                company_id,
                reference: r,
                supplier_name: s,
                product_sku: sku,
                product_name: pn,
                qty: to_u64(q)?,
                unit_cost_minor: to_u64(uc)?,
                total_minor: to_u64(tot)?,
                state: st,
                created_at: ca,
            });
        }
        Ok(out)
    }

    pub fn list_fixed_assets(&self, company_id: CompanyId) -> Result<Vec<crate::slice5::FixedAssetRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare("SELECT id FROM fixed_assets WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_fixed_asset(id)).collect()
    }

    pub fn list_loyalty_accounts(&self, company_id: CompanyId) -> Result<Vec<crate::slice8::LoyaltyAccountRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT contact_id, stamps, points, updated_at FROM loyalty_accounts WHERE company_id = ?1 ORDER BY points DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (cid, st, pts, ua) = item?;
            out.push(crate::slice8::LoyaltyAccountRow {
                contact_id: to_u64(cid)?,
                company_id,
                stamps: to_u64(st)?,
                points: to_u64(pts)?,
                updated_at: ua,
            });
        }
        Ok(out)
    }

    pub fn upsert_app_user(
        &mut self,
        email: &str,
        display_name: &str,
        role: &str,
    ) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "INSERT INTO app_users (email, display_name, role, passkey_enabled, active)
             VALUES (?1, ?2, ?3, 1, 1)
             ON CONFLICT(email) DO UPDATE SET display_name=excluded.display_name, role=excluded.role",
            params![email.trim().to_ascii_lowercase(), display_name.trim(), role.trim()],
        )?;
        Ok(())
    }

    pub fn list_app_users(&self) -> Result<Vec<AppUserRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, email, display_name, role, passkey_enabled, active FROM app_users ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, e, dn, role, pk, act) = item?;
            out.push(AppUserRow {
                id: to_u64(id)?,
                email: e,
                display_name: dn,
                role,
                passkey_enabled: pk != 0,
                active: act != 0,
            });
        }
        Ok(out)
    }

    /// Reads legal entities directly from the canonical `companies` table (`D6`).
    pub fn list_company_entities(&self) -> Result<Vec<CompanyEntityRow>, StoreError> {
        Ok(self
            .list_companies()?
            .into_iter()
            .map(|c| CompanyEntityRow {
                id: c.id,
                name: c.name,
                legal_form: c.legal_form,
                vat_id: c.vat_id,
                iban: c.iban,
                city: c.city,
                consolidation_mode: c.consolidation_mode,
                ownership_bps: c.ownership_bps,
            })
            .collect())
    }

    #[expect(clippy::too_many_arguments, reason = "transport outbox columns")]
    pub fn queue_transport_outbox(
        &mut self,
        company_id: CompanyId,
        channel: &str,
        recipient: &str,
        subject: &str,
        body: &str,
        mode: &str,
        status: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO transport_outbox (company_id, channel, recipient, subject, body, mode, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![to_i64(company_id)?, channel, recipient, subject, body, mode, status, now],
        )?;
        Ok(())
    }

    pub fn list_transport_outbox(&self, company_id: CompanyId) -> Result<Vec<OutboxDispatchRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, channel, recipient, subject, body, mode, status, created_at
             FROM transport_outbox WHERE company_id = ?1 AND channel != 'capi' ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, ch, rec, sub, body, mode, st, ca) = item?;
            out.push(OutboxDispatchRow {
                id: to_u64(id)?,
                channel: ch,
                recipient: rec,
                subject: sub,
                body,
                mode,
                status: st,
                created_at: ca,
            });
        }
        Ok(out)
    }

    /// Compute real payroll rows from completed `staff_attendance` (`check_in` -> `check_out`) intervals (`D20`).
    pub fn compute_payroll_rows_from_attendance(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<PayrollRow>, StoreError> {
        let employees = self.list_staff_employees(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT employee_id, check_in, check_out
             FROM staff_attendance
             WHERE company_id = ?1 AND check_out IS NOT NULL",
        )?;
        let pairs: Vec<(u64, String, String)> = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|(eid, ci, co)| Ok((to_u64(eid)?, ci, co)))
            .collect::<Result<Vec<_>, StoreError>>()?;
        drop(stmt);

        let mut out = Vec::with_capacity(employees.len());
        for emp in employees {
            let mut completed_sessions = 0_u64;
            let mut worked_minutes = 0_u64;
            for (eid, ci, co) in &pairs {
                if *eid != emp.id {
                    continue;
                }
                if let (Ok(t_in), Ok(t_out)) = (
                    DateTime::parse_from_rfc3339(ci),
                    DateTime::parse_from_rfc3339(co),
                ) {
                    let secs = (t_out.timestamp() - t_in.timestamp()).max(0);
                    let mins = u64::try_from(secs / 60).unwrap_or(0);
                    completed_sessions = completed_sessions.saturating_add(1);
                    worked_minutes = worked_minutes.saturating_add(mins);
                }
            }
            let gross_u128 =
                (u128::from(worked_minutes) * u128::from(emp.hourly_rate_minor) + 30) / 60;
            let gross_pay_minor = u64::try_from(gross_u128).map_err(|_| StoreError::IntConv)?;
            out.push(PayrollRow {
                employee_id: emp.id,
                name: emp.name,
                role: emp.role,
                venue_name: emp.venue_name,
                hourly_rate_minor: emp.hourly_rate_minor,
                completed_sessions,
                worked_minutes,
                gross_pay_minor,
            });
        }
        Ok(out)
    }
}

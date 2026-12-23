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
        self.run_atomic_tx("adjust_stock_fifo", |db| {
            if qty_delta > 0 {
                let q = to_u64(qty_delta)?;
                let key = format!("stock-in:{company_id}:{product_id}:{}", Utc::now().timestamp_nanos_opt().unwrap_or(0));
                let _ = db.receive_fifo_layer(&key, company_id, product_id, q, q.saturating_mul(unit_cost_minor), period_id)?;
                db.conn_ref().execute(
                    "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
                     VALUES (?1, ?2, 1, ?3)
                     ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = qty + excluded.qty",
                    params![to_i64(company_id)?, to_i64(product_id)?, qty_delta],
                )?;
            } else if qty_delta < 0 {
                let q = to_u64(qty_delta.saturating_neg())?;
                let current_qty: i64 = db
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
                let key = format!("stock-out:{company_id}:{product_id}:{}", Utc::now().timestamp_nanos_opt().unwrap_or(0));
                let issued = db.issue_fifo_layer(&key, company_id, product_id, q, period_id)?;
                if issued.outcome != ValOutcome::Applied {
                    return Err(StoreError::Integrity(format!("FIFO issue rejected: {:?}", issued.outcome)));
                }
                db.conn_ref().execute(
                    "UPDATE stock_quants SET qty = qty - ?1 WHERE company_id = ?2 AND product_id = ?3 AND location_id = 1",
                    params![to_i64(q)?, to_i64(company_id)?, to_i64(product_id)?],
                )?;
            }
            Ok(())
        })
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

    /// Atomically transition a purchase order from `'ordered'` -> `'received'` and post the
    /// matching FIFO inventory receipt so a PO can never be double-received.
    pub fn receive_purchase_order(
        &mut self,
        company_id: CompanyId,
        po_id: u64,
    ) -> Result<PurchaseOrderRow, StoreError> {
        let po = self
            .list_purchase_orders(company_id)?
            .into_iter()
            .find(|p| p.id == po_id)
            .ok_or_else(|| StoreError::NotFound(format!("purchase order #{po_id}")))?;
        if po.state == "received" {
            return Err(StoreError::Conflict(format!(
                "Purchase order {} was already received",
                po.reference
            )));
        }
        let prod_id: u64 = self
            .list_stock_levels(company_id)?
            .into_iter()
            .find(|s| s.sku.eq_ignore_ascii_case(&po.product_sku))
            .map(|s| s.product_id)
            .ok_or_else(|| {
                StoreError::NotFound(format!(
                    "SKU '{}' not found in inventory products",
                    po.product_sku
                ))
            })?;
        let qty_i64 = to_i64(po.qty)?;
        self.run_atomic_tx("receive_po", |db| {
            let updated = db.conn_ref().execute(
                "UPDATE purchase_orders SET state = 'received' WHERE id = ?1 AND company_id = ?2 AND state != 'received'",
                params![to_i64(po_id)?, to_i64(company_id)?],
            )?;
            if updated == 0 {
                return Err(StoreError::Conflict(format!("Purchase order {} was already received", po.reference)));
            }
            db.adjust_stock_and_fifo(company_id, prod_id, qty_i64, po.unit_cost_minor)?;
            Ok(())
        })?;
        Ok(PurchaseOrderRow { state: "received".to_owned(), ..po })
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
        let parsed = statera_core::banking::Role::parse(role)
            .ok_or_else(|| StoreError::Integrity(format!("unknown user role '{role}'")))?;
        let _ = self.upsert_auth_user(email, display_name, parsed, None, &[1])?;
        Ok(())
    }

    pub fn list_app_users(&self) -> Result<Vec<AppUserRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, email, display_name, role, passkey_enabled, active, COALESCE(allowed_companies_json, '[1]')
             FROM app_users ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, e, dn, role, pk, act, comps_json) = item?;
            let allowed_companies: Vec<CompanyId> = serde_json::from_str(&comps_json)
                .map_err(|err| StoreError::Integrity(format!("corrupt allowed_companies_json for user '{e}': {err}")))?;
            out.push(AppUserRow {
                id: to_u64(id)?,
                email: e,
                display_name: dn,
                role,
                passkey_enabled: pk != 0,
                active: act != 0,
                allowed_companies,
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
                street: c.street,
                postal_code: c.postal_code,
                phone: c.phone,
                email: c.email,
                hrb_ref: c.hrb_ref,
                managing_director: c.managing_director,
                registry_court: c.registry_court,
                beraternummer: c.beraternummer,
                mandantennummer: c.mandantennummer,
                steuernummer: c.steuernummer,
                consolidation_mode: c.consolidation_mode,
                ownership_bps: c.ownership_bps,
            })
            .collect())
    }

    /// Unified view over canonical `outbox_jobs` (polled by the live SMTP/OpenWA/webhook dispatcher).
    pub fn list_transport_outbox(&self, company_id: CompanyId) -> Result<Vec<OutboxDispatchRow>, StoreError> {
        let jobs = self.list_outbox_jobs(company_id, 50)?;
        Ok(jobs
            .into_iter()
            .map(|j| OutboxDispatchRow {
                id: j.id,
                channel: j.channel,
                recipient: j.destination,
                subject: j.subject,
                body: j.payload_json,
                mode: if j.status == "sent" { "live".to_owned() } else { "outbox_jobs".to_owned() },
                status: j.status,
                created_at: j.created_at,
            })
            .collect())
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

        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let mut out = Vec::with_capacity(employees.len());
        for emp in employees {
            let mut completed_sessions = 0_u64;
            let mut worked_nanos = 0_u128;
            for (eid, ci, co) in &pairs {
                if *eid != emp.id { continue; }
                let t_in = DateTime::parse_from_rfc3339(ci)
                    .map_err(|_| StoreError::Integrity(format!("Invalid RFC3339 attendance check_in '{ci}' for '{}'", emp.name)))?;
                let t_out = DateTime::parse_from_rfc3339(co)
                    .map_err(|_| StoreError::Integrity(format!("Invalid RFC3339 attendance check_out '{co}' for '{}'", emp.name)))?;
                if t_out < t_in {
                    return Err(StoreError::Integrity(format!("Inverted attendance timestamps (check_out < check_in) for '{}'", emp.name)));
                }
                // Check BOTH Europe/Berlin start & end local dates so midnight/year-boundary shifts (e.g. 2026-12-31 -> 2027-01-01) enforce the higher Mindestlohn.
                let work_date_in = crate::slice9::pos_floor::utc_to_berlin(t_in.with_timezone(&Utc)).format("%Y-%m-%d").to_string();
                let work_date_out = crate::slice9::pos_floor::utc_to_berlin(t_out.with_timezone(&Utc)).format("%Y-%m-%d").to_string();
                for wd in [&work_date_in, &work_date_out] {
                    if emp.hourly_rate_minor == 0
                        || statera_core::statutory_rules::eval_mindestlohn(&rp, wd, emp.hourly_rate_minor)
                            == statera_core::statutory_rules::WageCheckDecision::RejectBelowMindestlohn
                    {
                        let active = statera_core::statutory_rules::resolve_mindestlohn(&rp, wd);
                        return Err(StoreError::Integrity(format!(
                            "Payroll blocked for '{}': hourly rate €{:.2} below statutory Mindestlohn €{:.2}/h on {wd}",
                            emp.name,
                            f64::from(u32::try_from(emp.hourly_rate_minor).unwrap_or(u32::MAX)) / 100.0,
                            f64::from(u32::try_from(active.hourly_minor).unwrap_or(u32::MAX)) / 100.0
                        )));
                    }
                }
                let diff = t_out.signed_duration_since(t_in);
                let nanos = diff
                    .num_nanoseconds()
                    .and_then(|n| u128::try_from(n).ok())
                    .unwrap_or_else(|| u128::try_from(diff.num_seconds().max(0)).unwrap_or(0) * 1_000_000_000);
                completed_sessions = completed_sessions.saturating_add(1);
                worked_nanos = worked_nanos.saturating_add(nanos);
            }
            let worked_minutes = u64::try_from(worked_nanos.div_ceil(60_000_000_000)).map_err(|_| StoreError::IntConv)?;
            // Exact ceiling over accumulated nanoseconds so sub-second/minute fractions never underpay statutory Mindestlohn.
            let gross_u128 = (worked_nanos * u128::from(emp.hourly_rate_minor)).div_ceil(3_600_000_000_000);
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

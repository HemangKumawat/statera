//! Practical Real-Life Hospitality & German SMB Operational Automation:
//! 1. **Auto-86 Sold-Out Lock & Portion Countdown** (instant POS ↔ KDS ↔ Signage sync)
//! 2. **`GoBD` / `KassenSichV` Immutable Pre-Payment Void (`Storno`) Audit Trail** (`ML-DSA-65` chained)
//! 3. **KDS Course `Hold` vs `Fire`** (fire Starters now, hold Mains until ready, 1-tap release)
//! 4. **Live Ops Pulse**: Real-time Labor Cost % (`Personalkostenquote`) + Missing-Receipt `GoBD` Watchdog.

use chrono::Utc;
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice10::KitchenTicketRow;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosVoidAuditRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub table_id: u64,
    pub table_label: String,
    pub item_name: String,
    pub qty: u64,
    pub amount_minor: MinorUnits,
    pub seat_no: Option<u32>,
    pub reason_code: String,
    pub reason_text: String,
    pub actor_email: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingReceiptAlert {
    pub bank_tx_id: u64,
    pub booking_date: String,
    pub counterparty: String,
    pub remittance: String,
    pub amount_minor: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpsLivePulse {
    pub guests_inside_now: u64,
    pub total_pos_seats: u64,
    pub clocked_in_staff: u64,
    pub est_daily_labor_minor: MinorUnits,
    pub posted_sales_minor: MinorUnits,
    pub labor_cost_pct_tenths: u64,
    pub labor_health: String,
    pub sold_out_items_count: u64,
    pub held_kds_courses_count: u64,
    pub storno_voids_count: u64,
    pub missing_receipts: Vec<MissingReceiptAlert>,
}

impl StateraDb {
    /// Toggle **Auto-86** (`sold_out`) or set remaining `portions_left` on a menu dish.
    pub fn set_menu_item_86(
        &mut self,
        company_id: CompanyId,
        item_id: u64,
        sold_out: bool,
        portions_left: Option<u64>,
    ) -> Result<(), StoreError> {
        let effective_sold_out = sold_out || portions_left == Some(0);
        let p_i64 = portions_left.map(to_i64).transpose()?;
        let changed = self.conn_ref().execute(
            "UPDATE hospitality_menu_items SET sold_out = ?1, portions_left = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![i64::from(effective_sold_out), p_i64, to_i64(company_id)?, to_i64(item_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("menu item {item_id}")));
        }
        // Automatically cascade Auto-86 to Lieferando, Wolt, Uber Eats, Glovo, Bolt Food & Deliveroo!
        let _ = self.fanout_menu_item_86_to_delivery(company_id, item_id, effective_sold_out)?;
        let item_name: String = self
            .conn_ref()
            .query_row(
                "SELECT name FROM hospitality_menu_items WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(item_id)?],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| format!("item-{item_id}"));
        if let Err(e) = self.fire_omarchy_workflows_for_event(
            company_id,
            "menu.item.86d",
            &serde_json::json!({ "item_id": item_id, "item_name": item_name, "sold_out": effective_sold_out }),
        ) {
            eprintln!("[statera][workflow] menu.item.86d dispatch failed (company={company_id}): {e}");
        }
        Ok(())
    }

    /// Fire OR Hold a Kitchen Display ticket (`hold = true` creates status `'held'` so kitchen sees
    /// incoming mains while waiting for waiter's 1-tap `Fire Now`).
    pub fn fire_or_hold_kitchen_ticket(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        course: &str,
        notes: &str,
        hold: bool,
    ) -> Result<KitchenTicketRow, StoreError> {
        let table = self
            .list_pos_tables(company_id)?
            .into_iter()
            .find(|t| t.id == table_id)
            .ok_or_else(|| StoreError::NotFound(format!("pos table {table_id}")))?;
        if table.items.is_empty() {
            return Err(StoreError::Integrity("No items on table to send to kitchen".to_owned()));
        }
        let items_json = serde_json::to_string(&table.items)?;
        let status = if hold { "held" } else { "new" };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO pos_kitchen_tickets
             (company_id, table_id, table_label, venue_name, course, items_json, notes, status, guest_count, fired_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                to_i64(company_id)?,
                to_i64(table_id)?,
                table.label,
                table.venue_name,
                course.trim(),
                items_json,
                notes.trim(),
                status,
                to_i64(table.guest_count)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(KitchenTicketRow {
            id,
            company_id,
            table_id,
            table_label: table.label,
            venue_name: table.venue_name,
            course: course.to_owned(),
            items_json,
            notes: notes.to_owned(),
            status: status.to_owned(),
            guest_count: table.guest_count,
            fired_at: now.clone(),
            updated_at: now,
        })
    }

    /// `GoBD` / `KassenSichV` immutable pre-payment void (`Storno`) with mandatory reason code + `ML-DSA-65` audit chain.
    pub fn void_pos_table_item(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        item_index: usize,
        reason_code: &str,
        reason_text: &str,
        actor_email: &str,
    ) -> Result<PosVoidAuditRow, StoreError> {
        if reason_code.trim().is_empty() {
            return Err(StoreError::Integrity(
                "GoBD Storno requires a standardized reason_code (e.g. 101-105)".to_owned(),
            ));
        }
        let tables = self.list_pos_tables(company_id)?;
        let Some(table) = tables.into_iter().find(|t| t.id == table_id) else {
            return Err(StoreError::NotFound(format!("pos table {table_id}")));
        };
        let Some(voided) = table.items.get(item_index).cloned() else {
            return Err(StoreError::NotFound(format!("check line #{item_index}")));
        };
        let mut remaining = table.items;
        remaining.remove(item_index);
        let amount_minor = voided.unit_minor.saturating_mul(voided.qty);
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let next_items_json = serde_json::to_string(&remaining)?;
        let next_gc = if remaining.is_empty() { table.guest_count } else { table.guest_count.max(1) };
        let next_status = if remaining.is_empty() && next_gc == 0 { "free" } else { "occupied" };

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO pos_void_audit
             (company_id, table_id, table_label, item_name, qty, amount_minor, seat_no, reason_code, reason_text, actor_email, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                to_i64(company_id)?,
                to_i64(table_id)?,
                table.label,
                voided.name,
                to_i64(voided.qty)?,
                to_i64(amount_minor)?,
                voided.seat_no.map(i64::from),
                reason_code.trim(),
                reason_text.trim(),
                actor_email.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "UPDATE pos_table_checks SET guest_count = ?1, items_json = ?2, updated_at = ?3 WHERE table_id = ?4",
            params![to_i64(next_gc)?, next_items_json, now, to_i64(table_id)?],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next_status, to_i64(company_id)?, to_i64(table_id)?],
        )?;
        let audit_line = format!(
            "company={company_id}|table={table_id}|item={}|qty={}|minor={amount_minor}|code={}|actor={}",
            voided.name, voided.qty, reason_code.trim(), actor_email.trim()
        );
        signer.append_tx(&tx, "pos.storno_void", audit_line.as_bytes())?;
        tx.commit()?;
        Ok(PosVoidAuditRow {
            id,
            company_id,
            table_id,
            table_label: table.label,
            item_name: voided.name,
            qty: voided.qty,
            amount_minor,
            seat_no: voided.seat_no,
            reason_code: reason_code.trim().to_owned(),
            reason_text: reason_text.trim().to_owned(),
            actor_email: actor_email.trim().to_owned(),
            created_at: now,
        })
    }

    pub fn list_pos_void_audit(&self, company_id: CompanyId) -> Result<Vec<PosVoidAuditRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, table_id, table_label, item_name, qty, amount_minor, seat_no, reason_code, reason_text, actor_email, created_at
             FROM pos_void_audit WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, tid, tl, name, qty, amt, seat, rc, rt, actor, ca) = r?;
            out.push(PosVoidAuditRow {
                id: to_u64(id)?,
                company_id,
                table_id: to_u64(tid)?,
                table_label: tl,
                item_name: name,
                qty: to_u64(qty)?,
                amount_minor: to_u64(amt)?,
                seat_no: seat.and_then(|v| u32::try_from(v).ok()),
                reason_code: rc,
                reason_text: rt,
                actor_email: actor,
                created_at: ca,
            });
        }
        Ok(out)
    }

    /// Real-time Ops Pulse: Labor Cost % (`Personalkostenquote`), Missing-Receipt `GoBD` Watchdog,
    /// live headcount, Auto-86 count, Held KDS courses, and `GoBD` Storno count.
    pub fn compute_ops_live_pulse(&self, company_id: CompanyId) -> Result<OpsLivePulse, StoreError> {
        let has_pos = self.is_module_enabled(company_id, "hospitality-pos").unwrap_or(false);
        let has_hr = self.is_module_enabled(company_id, "team-hr-de").unwrap_or(false);
        let tables = if has_pos { self.list_pos_tables(company_id)? } else { Vec::new() };
        let guests_inside_now: u64 = tables
            .iter()
            .filter(|t| t.status == "occupied")
            .fold(0_u64, |acc, t| acc.saturating_add(t.guest_count));
        let total_pos_seats: u64 = tables.iter().fold(0_u64, |acc, t| acc.saturating_add(t.seats));

        let employees = if has_hr { self.list_staff_employees(company_id).unwrap_or_default() } else { Vec::new() };
        let clocked_in: Vec<_> = employees.iter().filter(|e| e.checked_in).collect();
        let clocked_in_staff = u64::try_from(clocked_in.len()).unwrap_or(0);
        let est_daily_labor_minor: u64 = if clocked_in.is_empty() {
            employees.iter().take(3).fold(0_u64, |a, e| a.saturating_add(e.hourly_rate_minor.saturating_mul(6)))
        } else {
            clocked_in.iter().fold(0_u64, |a, e| a.saturating_add(e.hourly_rate_minor.saturating_mul(6)))
        };

        let sessions = if has_pos { self.list_pos_sessions(company_id).unwrap_or_default() } else { Vec::new() };
        let pos_sales: u64 = sessions
            .iter()
            .fold(0_u64, |a, s| a.saturating_add(s.cash_sales_minor).saturating_add(s.card_sales_minor));
        let open_checks: u64 = tables.iter().fold(0_u64, |a, t| a.saturating_add(t.check_total_minor));
        let posted_sales_minor = pos_sales.saturating_add(open_checks);

        let labor_cost_pct_tenths = if posted_sales_minor > 0 {
            u64::try_from(
                (u128::from(est_daily_labor_minor) * 1000) / u128::from(posted_sales_minor),
            )
            .unwrap_or(0)
        } else {
            0
        };
        let labor_health = if posted_sales_minor == 0 {
            "idle"
        } else if labor_cost_pct_tenths <= 300 {
            "healthy"
        } else if labor_cost_pct_tenths <= 360 {
            "watch"
        } else {
            "high"
        }
        .to_owned();

        let menu = if has_pos { self.list_menu_items(company_id).unwrap_or_default() } else { Vec::new() };
        let sold_out_items_count = u64::try_from(menu.iter().filter(|m| m.sold_out).count()).unwrap_or(0);
        let tickets = if has_pos { self.list_kitchen_tickets(company_id).unwrap_or_default() } else { Vec::new() };
        let held_kds_courses_count = u64::try_from(tickets.iter().filter(|t| t.status == "held").count()).unwrap_or(0);
        let storno_voids_count = if has_pos {
            u64::try_from(self.list_pos_void_audit(company_id).unwrap_or_default().len()).unwrap_or(0)
        } else {
            0
        };

        let bank_txs = self.list_bank_transactions(company_id).unwrap_or_default();
        let missing_receipts: Vec<MissingReceiptAlert> = bank_txs
            .into_iter()
            .filter(|t| !t.is_credit && t.matched_ref.trim().is_empty())
            .map(|t| MissingReceiptAlert {
                bank_tx_id: t.id,
                booking_date: t.booking_date,
                counterparty: t.bank_account,
                remittance: t.remittance_info,
                amount_minor: -i64::try_from(t.amount_minor).unwrap_or(0),
            })
            .collect();

        Ok(OpsLivePulse {
            guests_inside_now,
            total_pos_seats,
            clocked_in_staff,
            est_daily_labor_minor,
            posted_sales_minor,
            labor_cost_pct_tenths,
            labor_health,
            sold_out_items_count,
            held_kds_courses_count,
            storno_voids_count,
            missing_receipts,
        })
    }
}

#[cfg(test)]
mod tests {
    use statera_core::hospitality::DiningMode;

    use crate::db::StateraDb;
    use crate::slice8::NewMenuItem;
    use crate::slice9::PosCheckItem;

    #[test]
    fn auto_86_kds_hold_fire_and_gobd_storno_audit_work_end_to_end() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("Gastro Ops GmbH", "DE", "skr03", "DE123456789").expect("init");
        let item = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "Bistro".to_owned(),
                    category: "Hauptgang".to_owned(),
                    name: "Heilbutt".to_owned(),
                    price_minor: 2890,
                    dining_mode: DiningMode::DineIn,
                    allergens: "D".to_owned(),
                },
            )
            .expect("item");

        // 1. Auto-86 toggle + portion countdown
        db.set_menu_item_86(1, item.id, false, Some(2)).expect("2 left");
        assert!(!db.list_menu_items(1).expect("m")[0].sold_out);
        db.set_menu_item_86(1, item.id, false, Some(0)).expect("0 left => auto 86");
        assert!(db.list_menu_items(1).expect("m")[0].sold_out);

        // 2. Server-side Auto-86 blocks ordering sold-out item, then restock -> KDS Hold -> Fire
        let tid = db.upsert_pos_table(1, "Bistro", "Main", 1, "T1", 4, 20, 20, "rect").expect("t");
        let check_items = [PosCheckItem {
            menu_item_id: item.id,
            name: item.name.clone(),
            qty: 1,
            unit_minor: item.price_minor,
            vat_bps: item.vat_bps,
            course: "Hauptgang".to_owned(),
            seat_no: Some(1),
        }];
        assert!(
            db.save_pos_table_check(1, tid, 2, "", &check_items).is_err(),
            "Auto-86 MUST reject ordering a sold-out dish"
        );
        db.set_menu_item_86(1, item.id, false, Some(5)).expect("restock 5");
        db.save_pos_table_check(1, tid, 2, "", &check_items).expect("check");
        let held = db.fire_or_hold_kitchen_ticket(1, tid, "Hauptgang", "Wait for starters", true).expect("hold");
        assert_eq!(held.status, "held");
        db.advance_kitchen_ticket(1, held.id, "new").expect("fire now");

        // 3. GoBD Storno void logs immutably in pos_void_audit + ML-DSA-65 chain
        let void_row = db
            .void_pos_table_item(1, tid, 0, "101", "Wrong guest order", "owner@statera.demo")
            .expect("void");
        assert_eq!(void_row.reason_code, "101");
        assert_eq!(db.list_pos_void_audit(1).expect("v").len(), 1);
        assert!(db.verify_all().expect("verify").ok);
    }
}

//! POS Kitchen Display System (KDS), table transfer, e-sign canvas/countersign, and opportunity extras.

use std::collections::HashMap;

use chrono::Utc;
use rusqlite::params;
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice10::{KitchenTicketRow, SignExtraRow};

impl StateraDb {
    pub fn fire_kitchen_ticket(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        course: &str,
        notes: &str,
    ) -> Result<KitchenTicketRow, StoreError> {
        let table = self
            .list_pos_tables(company_id)?
            .into_iter()
            .find(|t| t.id == table_id)
            .ok_or_else(|| StoreError::NotFound(format!("pos table {table_id}")))?;
        if table.items.is_empty() {
            return Err(StoreError::Integrity("No items on table to fire to kitchen".to_owned()));
        }
        let items_json = serde_json::to_string(&table.items)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO pos_kitchen_tickets
             (company_id, table_id, table_label, venue_name, course, items_json, notes, status, guest_count, fired_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'new', ?8, ?9, ?9)",
            params![
                to_i64(company_id)?,
                to_i64(table_id)?,
                table.label,
                table.venue_name,
                course.trim(),
                items_json,
                notes.trim(),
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
            status: "new".to_owned(),
            guest_count: table.guest_count,
            fired_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn advance_kitchen_ticket(
        &mut self,
        company_id: CompanyId,
        ticket_id: u64,
        next_status: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE pos_kitchen_tickets SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
            params![next_status, now, to_i64(company_id)?, to_i64(ticket_id)?],
        )?;
        Ok(())
    }

    pub fn list_kitchen_tickets(&self, company_id: CompanyId) -> Result<Vec<KitchenTicketRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, table_id, table_label, venue_name, course, items_json, notes, status, guest_count, fired_at, updated_at
             FROM pos_kitchen_tickets WHERE company_id = ?1 ORDER BY id DESC LIMIT 60",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, tid, lbl, v, c, ij, n, st, gc, fa, ua) = item?;
            out.push(KitchenTicketRow {
                id: to_u64(id)?,
                company_id,
                table_id: to_u64(tid)?,
                table_label: lbl,
                venue_name: v,
                course: c,
                items_json: ij,
                notes: n,
                status: st,
                guest_count: to_u64(gc)?,
                fired_at: fa,
                updated_at: ua,
            });
        }
        Ok(out)
    }

    pub fn transfer_pos_table(
        &mut self,
        company_id: CompanyId,
        from_table_id: u64,
        to_table_id: u64,
    ) -> Result<(), StoreError> {
        let tables = self.list_pos_tables(company_id)?;
        let src = tables
            .iter()
            .find(|t| t.id == from_table_id)
            .ok_or_else(|| StoreError::NotFound(format!("table {from_table_id}")))?;
        let dst = tables
            .iter()
            .find(|t| t.id == to_table_id)
            .ok_or_else(|| StoreError::NotFound(format!("table {to_table_id}")))?;
        let mut merged = dst.items.clone();
        merged.extend(src.items.clone());
        let guests = dst.guest_count.saturating_add(src.guest_count).max(1);
        self.save_pos_table_check(company_id, to_table_id, guests, &src.check_note, &merged)?;
        self.save_pos_table_check(company_id, from_table_id, 0, "", &[])?;
        Ok(())
    }

    pub fn store_sign_canvas_and_countersign(
        &mut self,
        request_id: u64,
        canvas_b64: &str,
        countersigner: Option<&str>,
    ) -> Result<(), StoreError> {
        let now = countersigner.map(|_| Utc::now().to_rfc3339());
        self.conn_ref().execute(
            "INSERT INTO sign_countersign (request_id, signature_image_b64, countersigner_name, countersigned_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(request_id) DO UPDATE SET
               signature_image_b64 = CASE WHEN excluded.signature_image_b64 != '' THEN excluded.signature_image_b64 ELSE sign_countersign.signature_image_b64 END,
               countersigner_name = CASE WHEN excluded.countersigner_name != '' THEN excluded.countersigner_name ELSE sign_countersign.countersigner_name END,
               countersigned_at = COALESCE(excluded.countersigned_at, sign_countersign.countersigned_at)",
            params![
                to_i64(request_id)?,
                canvas_b64,
                countersigner.unwrap_or(""),
                now
            ],
        )?;
        Ok(())
    }

    pub fn list_sign_extras(&self) -> Result<HashMap<u64, SignExtraRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT request_id, signature_image_b64, countersigner_name, countersigned_at FROM sign_countersign",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut map = HashMap::new();
        for item in rows {
            let (rid, img, cs_name, cs_at) = item?;
            map.insert(
                to_u64(rid)?,
                SignExtraRow {
                    signature_image_b64: img,
                    countersigner_name: cs_name,
                    countersigned_at: cs_at,
                },
            );
        }
        Ok(map)
    }

    /// Reads `expected_close` and `lost_reason` directly from unified `crm_opportunities` (`D6`).
    pub fn list_opp_extras(&self) -> Result<HashMap<u64, (String, String)>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, expected_close, lost_reason FROM crm_opportunities",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut map = HashMap::new();
        for item in rows {
            let (oid, close, reason) = item?;
            map.insert(to_u64(oid)?, (close, reason));
        }
        Ok(map)
    }
}

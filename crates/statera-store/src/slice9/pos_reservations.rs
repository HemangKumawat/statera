//! Live Dining Table Reservations & Cross-Entity Availability Helpers.
//!
//! Lifecycle:
//! - Guest books on `/book` -> `pos_table_reservations.status = 'booked'`, table marked `reserved`.
//! - Staff seats party -> `status = 'seated'`, table marked `occupied` with real `guest_count`.
//! - Table pays in full -> `checkout_pos_table` sets `guest_count = 0`, `status = 'free'`,
//!   and completes active reservations so the table is immediately bookable as empty.

use chrono::Utc;
use rusqlite::{OptionalExtension as _, TransactionBehavior, params};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::{BanquetBookingRow, NewTableReservation, PosTableReservationRow};

impl StateraDb {
    /// Atomically reserve a dining table if no overlapping active booking (or live seated table today) conflicts.
    pub fn book_pos_table(
        &mut self,
        company_id: CompanyId,
        spec: &NewTableReservation,
    ) -> Result<PosTableReservationRow, StoreError> {
        if spec.guest_name.trim().is_empty()
            || spec.res_date.trim().is_empty()
            || spec.start_time.trim().is_empty()
            || spec.end_time.trim() <= spec.start_time.trim()
        {
            return Err(StoreError::Integrity(
                "Table reservation requires guest_name, res_date, and valid start_time < end_time".to_owned(),
            ));
        }
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let tbl: Option<(String, String, i64, String)> = tx
            .query_row(
                "SELECT venue_name, label, seats, status FROM pos_tables WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(spec.table_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((venue_name, table_label, seats, cur_status)) = tbl else {
            return Err(StoreError::NotFound(format!("pos table {}", spec.table_id)));
        };
        if spec.party_size == 0 || spec.party_size > to_u64(seats)? {
            return Err(StoreError::Conflict(format!(
                "Party size {} exceeds table '{}' capacity ({} seats)",
                spec.party_size, table_label, seats
            )));
        }
        let overlap: Option<(i64, String, String, String)> = tx
            .query_row(
                "SELECT id, guest_name, start_time, end_time FROM pos_table_reservations
                 WHERE company_id = ?1 AND table_id = ?2 AND res_date = ?3
                   AND status IN ('booked', 'seated')
                   AND start_time < ?5 AND end_time > ?4
                 LIMIT 1",
                params![
                    to_i64(company_id)?,
                    to_i64(spec.table_id)?,
                    spec.res_date.trim(),
                    spec.start_time.trim(),
                    spec.end_time.trim()
                ],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if let Some((_, gname, s_t, e_t)) = overlap {
            return Err(StoreError::Conflict(format!(
                "Table '{table_label}' is already booked ({s_t}–{e_t}, {gname})"
            )));
        }
        tx.execute(
            "INSERT INTO pos_table_reservations
             (company_id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
              party_size, res_date, start_time, end_time, status, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'booked', ?12, ?13)",
            params![
                to_i64(company_id)?,
                to_i64(spec.table_id)?,
                venue_name,
                table_label,
                spec.guest_name.trim(),
                spec.guest_email.trim(),
                spec.guest_phone.trim(),
                to_i64(spec.party_size)?,
                spec.res_date.trim(),
                spec.start_time.trim(),
                spec.end_time.trim(),
                spec.notes.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        if spec.res_date.trim() == today && cur_status == "free" {
            tx.execute(
                "UPDATE pos_tables SET status = 'reserved' WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(spec.table_id)?],
            )?;
        }
        tx.commit()?;
        Ok(PosTableReservationRow {
            id,
            company_id,
            table_id: spec.table_id,
            venue_name,
            table_label,
            guest_name: spec.guest_name.trim().to_owned(),
            guest_email: spec.guest_email.trim().to_owned(),
            guest_phone: spec.guest_phone.trim().to_owned(),
            party_size: spec.party_size,
            res_date: spec.res_date.trim().to_owned(),
            start_time: spec.start_time.trim().to_owned(),
            end_time: spec.end_time.trim().to_owned(),
            status: "booked".to_owned(),
            notes: spec.notes.trim().to_owned(),
            created_at: now,
        })
    }

    pub fn list_pos_table_reservations(
        &self,
        company_id: CompanyId,
        date_filter: Option<&str>,
    ) -> Result<Vec<PosTableReservationRow>, StoreError> {
        let sql = if date_filter.is_some() {
            "SELECT id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
                    party_size, res_date, start_time, end_time, status, notes, created_at
             FROM pos_table_reservations
             WHERE company_id = ?1 AND res_date = ?2
             ORDER BY res_date ASC, start_time ASC, id ASC"
        } else {
            "SELECT id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
                    party_size, res_date, start_time, end_time, status, notes, created_at
             FROM pos_table_reservations
             WHERE company_id = ?1 AND status IN ('booked', 'seated')
             ORDER BY res_date ASC, start_time ASC, id ASC"
        };
        let mut stmt = self.conn_ref().prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<_> {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
            ))
        };
        let mut out = Vec::new();
        let rows: Vec<_> = if let Some(d) = date_filter {
            stmt.query_map(params![to_i64(company_id)?, d.trim()], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map(params![to_i64(company_id)?], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        };
        for (id, tid, vn, tl, gn, ge, gp, ps, rd, st, et, status, notes, ca) in rows {
            out.push(PosTableReservationRow {
                id: to_u64(id)?,
                company_id,
                table_id: to_u64(tid)?,
                venue_name: vn,
                table_label: tl,
                guest_name: gn,
                guest_email: ge,
                guest_phone: gp,
                party_size: to_u64(ps)?,
                res_date: rd,
                start_time: st,
                end_time: et,
                status,
                notes,
                created_at: ca,
            });
        }
        Ok(out)
    }

    /// Check in a booked reservation -> seats the table with real `guest_count` (`occupied`).
    pub fn seat_pos_table_reservation(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
        actual_guests: Option<u64>,
    ) -> Result<PosTableReservationRow, StoreError> {
        let all = self.list_pos_table_reservations(company_id, None)?;
        let Some(mut res) = all.into_iter().find(|r| r.id == reservation_id) else {
            return Err(StoreError::NotFound(format!("table reservation {reservation_id}")));
        };
        let covers = actual_guests.unwrap_or(res.party_size).max(1);
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE pos_table_reservations SET status = 'seated', party_size = ?1
             WHERE company_id = ?2 AND id = ?3",
            params![to_i64(covers)?, to_i64(company_id)?, to_i64(reservation_id)?],
        )?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, '[]', ?5)
             ON CONFLICT(table_id) DO UPDATE SET
               guest_count = excluded.guest_count,
               note = CASE WHEN pos_table_checks.note = '' THEN excluded.note ELSE pos_table_checks.note END,
               updated_at = excluded.updated_at",
            params![
                to_i64(res.table_id)?,
                to_i64(company_id)?,
                to_i64(covers)?,
                format!("Booked: {}", res.guest_name),
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = 'occupied' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(res.table_id)?],
        )?;
        tx.commit()?;
        "seated".clone_into(&mut res.status);
        res.party_size = covers;
        Ok(res)
    }

    pub fn cancel_pos_table_reservation(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let tid: Option<i64> = tx
            .query_row(
                "SELECT table_id FROM pos_table_reservations WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(reservation_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(table_id) = tid else {
            return Err(StoreError::NotFound(format!("table reservation {reservation_id}")));
        };
        tx.execute(
            "UPDATE pos_table_reservations SET status = 'cancelled' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(reservation_id)?],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = 'free'
             WHERE company_id = ?1 AND id = ?2 AND status = 'reserved'",
            params![to_i64(company_id)?, table_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Cross-entity banquet bookings query for `/book` so shared rooms booked by Entity #2 show busy on Entity #1.
    pub fn list_all_blocking_banquet_bookings(&self) -> Result<Vec<BanquetBookingRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, venue_name, room_name, title, contact_id, opportunity_id, contact_name,
                    event_type, guests, occ_from, occ_until, event_start, event_end, state, notes, created_at
             FROM banquet_bookings
             WHERE state IN ('option', 'bestaetigt')
             ORDER BY occ_from ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
                r.get::<_, String>(16)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, cid, vn, rn, title, contact_id, opp_id, cn, et, g, of, ou, es, ee, st, notes, ca) = row?;
            out.push(BanquetBookingRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                venue_name: vn,
                room_name: rn,
                title,
                contact_id: contact_id.map(to_u64).transpose()?,
                opportunity_id: opp_id.map(to_u64).transpose()?,
                contact_name: cn,
                event_type: et,
                guests: to_u64(g)?,
                occ_from: of,
                occ_until: ou,
                event_start: es,
                event_end: ee,
                state: st,
                notes,
                created_at: ca,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use statera_core::pos::PaymentMethod;

    use crate::db::{StateraDb, StoreError};
    use crate::slice9::{FiscalMode, NewTableReservation, PosCheckItem};

    #[test]
    fn table_booking_seating_seat_tags_and_auto_empty_on_payment() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("Auto Table GmbH", "DE", "skr03", "DE123456789")
            .expect("init");
        let tid = db
            .upsert_pos_table(1, "Bistro", "Main", 1, "Tisch 1", 4, 30, 30, "rect")
            .expect("table");
        let today = Utc::now().format("%Y-%m-%d").to_string();

        // 1. Online booking marks table reserved and rejects overlapping double-book
        let res = db
            .book_pos_table(
                1,
                &NewTableReservation {
                    table_id: tid,
                    guest_name: "Lukas Meyer".to_owned(),
                    guest_email: "lukas@demo.local".to_owned(),
                    guest_phone: String::new(),
                    party_size: 3,
                    res_date: today.clone(),
                    start_time: "18:00".to_owned(),
                    end_time: "20:00".to_owned(),
                    notes: String::new(),
                },
            )
            .expect("book");
        assert_eq!(db.list_pos_tables(1).expect("t")[0].status, "reserved");
        let dup = db.book_pos_table(
            1,
            &NewTableReservation {
                table_id: tid,
                guest_name: "Conflict".to_owned(),
                guest_email: String::new(),
                guest_phone: String::new(),
                party_size: 2,
                res_date: today.clone(),
                start_time: "19:00".to_owned(),
                end_time: "21:00".to_owned(),
                notes: String::new(),
            },
        );
        assert!(matches!(dup, Err(StoreError::Conflict(_))));

        // 2. Seat guests -> occupied + live guest_count = 3
        db.seat_pos_table_reservation(1, res.id, Some(3)).expect("seat");
        let seated = &db.list_pos_tables(1).expect("t")[0];
        assert_eq!(seated.status, "occupied");
        assert_eq!(seated.guest_count, 3);

        // 3. Ring seat-tagged dishes + fire KDS preserving seat_no & guest_count
        db.save_pos_table_check(
            1,
            tid,
            3,
            "Allergie: Nuesse",
            &[
                PosCheckItem {
                    menu_item_id: 1,
                    name: "Lachs".to_owned(),
                    qty: 1,
                    unit_minor: 2490,
                    vat_bps: 1900,
                    course: "Hauptgang".to_owned(),
                    seat_no: Some(1),
                },
                PosCheckItem {
                    menu_item_id: 2,
                    name: "Burger".to_owned(),
                    qty: 1,
                    unit_minor: 1790,
                    vat_bps: 1900,
                    course: "Hauptgang".to_owned(),
                    seat_no: Some(2),
                },
            ],
        )
        .expect("check");
        let tk = db.fire_kitchen_ticket(1, tid, "Hauptgang", "").expect("kds");
        assert_eq!(tk.guest_count, 3);
        assert!(tk.items_json.contains("\"seat_no\":1"));

        // 4. Full payment immediately marks table empty (`free`, guest_count=0) & completes reservation
        db.checkout_pos_table(1, tid, PaymentMethod::Card, 0, None, FiscalMode::DevSandbox, None)
            .expect("pay");
        let after = &db.list_pos_tables(1).expect("t")[0];
        assert_eq!(after.status, "free");
        assert_eq!(after.guest_count, 0);
        assert!(after.items.is_empty());
        assert!(after.active_reservation.is_none());

        // 5. Freed table is immediately bookable again for the same evening slot
        let rebooked = db
            .book_pos_table(
                1,
                &NewTableReservation {
                    table_id: tid,
                    guest_name: "Second Seating".to_owned(),
                    guest_email: String::new(),
                    guest_phone: String::new(),
                    party_size: 2,
                    res_date: today,
                    start_time: "18:00".to_owned(),
                    end_time: "20:00".to_owned(),
                    notes: String::new(),
                },
            )
            .expect("rebook after paid");
        assert_eq!(rebooked.status, "booked");
    }
}

//! Zenchef Reservation Stages, Guest Self-Service Lookup, Waitlist Auto-Fill & Verified Reviews.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::passkey_hospitality::{WaitlistPromoteOutcome, decide_waitlist_promotion};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::zenchef_store::{
    DiningReviewRow, DiningWaitlistRow, ZenchefReservationRow, hhmm_to_mins, mins_to_hhmm,
};

impl StateraDb {
    pub fn list_zenchef_reservations(
        &self,
        company_id: CompanyId,
        date_filter: Option<&str>,
        venue_filter: Option<&str>,
    ) -> Result<Vec<ZenchefReservationRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT r.id, r.table_id, r.combined_table_ids_json, r.venue_name, r.table_label,
                    r.guest_name, r.guest_email, r.guest_phone, r.party_size, r.res_date,
                    r.start_time, r.end_time, r.status, r.dining_stage, r.dietary_tags,
                    r.source, r.notes, r.manage_token, r.deposit_minor, r.created_at,
                    COALESCE(c.no_show_count, 0), COALESCE(c.visit_count, 0), COALESCE(c.vip_flag, 0)
             FROM pos_table_reservations r
             LEFT JOIN crm_contacts c
               ON c.company_id = r.company_id AND LOWER(r.guest_email) != '' AND c.email_lower = LOWER(r.guest_email)
             WHERE r.company_id = ?1
             ORDER BY r.res_date ASC, r.start_time ASC, r.id DESC",
        )?;
        let rows: Vec<ZenchefReservationRow> = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let comb_j: String = r.get(2)?;
                let combined: Vec<u64> = serde_json::from_str(&comb_j).unwrap_or_default();
                Ok(ZenchefReservationRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    table_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                    combined_table_ids: combined,
                    venue_name: r.get(3)?,
                    table_label: r.get(4)?,
                    guest_name: r.get(5)?,
                    guest_email: r.get(6)?,
                    guest_phone: r.get(7)?,
                    party_size: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(2),
                    res_date: r.get(9)?,
                    start_time: r.get(10)?,
                    end_time: r.get(11)?,
                    status: r.get(12)?,
                    dining_stage: r.get(13)?,
                    dietary_tags: r.get(14)?,
                    source: r.get(15)?,
                    notes: r.get(16)?,
                    manage_token: r.get(17)?,
                    deposit_minor: u64::try_from(r.get::<_, i64>(18)?).unwrap_or(0),
                    created_at: r.get(19)?,
                    guest_no_show_count: u64::try_from(r.get::<_, i64>(20)?).unwrap_or(0),
                    guest_visit_count: u64::try_from(r.get::<_, i64>(21)?).unwrap_or(0),
                    guest_vip: r.get::<_, i64>(22)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter(|r| date_filter.is_none_or(|d| d.is_empty() || r.res_date == d.trim()))
            .filter(|r| {
                venue_filter
                    .is_none_or(|v| v.is_empty() || v == "ALL" || r.venue_name.eq_ignore_ascii_case(v.trim()))
            })
            .collect())
    }

    /// Advance a reservation through Zenchef dining stages (`confirmed`, `arrived`, `seated`,
    /// `ordering`, `dessert`, `bill`, `completed`, `no_show`, `cancelled`) and keep POS tables synced.
    pub fn update_reservation_stage(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
        stage: &str,
        actual_guests: Option<u64>,
    ) -> Result<ZenchefReservationRow, StoreError> {
        let norm = stage.trim().to_ascii_lowercase();
        let mapped_status = match norm.as_str() {
            "booked" | "confirmed" | "arrived" => "booked",
            "seated" | "ordering" | "dessert" | "bill" => "seated",
            "completed" => "completed",
            "no_show" => "no_show",
            "cancelled" => "cancelled",
            other => {
                return Err(StoreError::Integrity(format!("unknown dining_stage '{other}'")));
            }
        };
        let target = self
            .list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == reservation_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))?;
        let covers = actual_guests.unwrap_or(target.party_size).max(1);
        let now = Utc::now().to_rfc3339();
        let all_tids: Vec<u64> = if target.combined_table_ids.is_empty() {
            vec![target.table_id]
        } else {
            target.combined_table_ids.clone()
        };

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE pos_table_reservations SET status = ?1, dining_stage = ?2, party_size = ?3
             WHERE company_id = ?4 AND id = ?5",
            params![
                mapped_status,
                norm,
                to_i64(covers)?,
                to_i64(company_id)?,
                to_i64(reservation_id)?
            ],
        )?;
        match mapped_status {
            "seated" => {
                tx.execute(
                    "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
                     VALUES (?1, ?2, ?3, ?4, '[]', ?5)
                     ON CONFLICT(table_id) DO UPDATE SET guest_count = excluded.guest_count, updated_at = excluded.updated_at",
                    params![
                        to_i64(target.table_id)?,
                        to_i64(company_id)?,
                        to_i64(covers)?,
                        if target.dietary_tags.is_empty() {
                            format!("Guest: {}", target.guest_name)
                        } else {
                            format!("{} · {}", target.guest_name, target.dietary_tags)
                        },
                        now
                    ],
                )?;
                for tid in &all_tids {
                    tx.execute(
                        "UPDATE pos_tables SET status = 'occupied' WHERE company_id = ?1 AND id = ?2",
                        params![to_i64(company_id)?, to_i64(*tid)?],
                    )?;
                }
            }
            "cancelled" | "no_show" | "completed" => {
                for tid in &all_tids {
                    tx.execute(
                        "UPDATE pos_tables SET status = 'free'
                         WHERE company_id = ?1 AND id = ?2 AND status IN ('reserved', 'occupied')",
                        params![to_i64(company_id)?, to_i64(*tid)?],
                    )?;
                }
                if norm == "no_show" && !target.guest_email.trim().is_empty() {
                    tx.execute(
                        "UPDATE crm_contacts SET no_show_count = no_show_count + 1
                         WHERE company_id = ?1 AND email_lower = ?2",
                        params![to_i64(company_id)?, target.guest_email.trim().to_ascii_lowercase()],
                    )?;
                }
            }
            _ => {}
        }
        tx.commit()?;
        self.list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == reservation_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))
    }

    pub fn get_reservation_by_manage_token(
        &self,
        token: &str,
    ) -> Result<Option<ZenchefReservationRow>, StoreError> {
        let found: Option<(i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, id FROM pos_table_reservations WHERE manage_token = ?1 AND manage_token != ''",
                params![token.trim()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((cid, rid)) = found else {
            return Ok(None);
        };
        let list = self.list_zenchef_reservations(to_u64(cid)?, None, None)?;
        let rid_u = to_u64(rid)?;
        Ok(list.into_iter().find(|r| r.id == rid_u))
    }

    #[expect(clippy::too_many_arguments, reason = "explicit waitlist entry fields")]
    pub fn add_waitlist_entry(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        res_date: &str,
        desired_time: &str,
        guest_name: &str,
        guest_email: &str,
        guest_phone: &str,
        party_size: u64,
        notes: &str,
    ) -> Result<DiningWaitlistRow, StoreError> {
        if guest_name.trim().is_empty() || party_size == 0 {
            return Err(StoreError::Integrity(
                "waitlist requires guest_name and party_size > 0".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO dining_waitlist
             (company_id, venue_name, res_date, desired_time, guest_name, guest_email, guest_phone,
              party_size, notes, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'waiting', ?10)",
            params![
                to_i64(company_id)?,
                venue_name.trim(),
                res_date.trim(),
                desired_time.trim(),
                guest_name.trim(),
                guest_email.trim(),
                guest_phone.trim(),
                to_i64(party_size)?,
                notes.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(DiningWaitlistRow {
            id,
            company_id,
            venue_name: venue_name.trim().to_owned(),
            res_date: res_date.trim().to_owned(),
            desired_time: desired_time.trim().to_owned(),
            guest_name: guest_name.trim().to_owned(),
            guest_email: guest_email.trim().to_owned(),
            guest_phone: guest_phone.trim().to_owned(),
            party_size,
            notes: notes.trim().to_owned(),
            status: "waiting".to_owned(),
            created_at: now,
        })
    }

    pub fn list_waitlist(
        &self,
        company_id: CompanyId,
        date_filter: Option<&str>,
    ) -> Result<Vec<DiningWaitlistRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, res_date, desired_time, guest_name, guest_email, guest_phone,
                    party_size, notes, status, created_at
             FROM dining_waitlist
             WHERE company_id = ?1 AND status IN ('waiting', 'notified')
             ORDER BY res_date ASC, desired_time ASC, id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(DiningWaitlistRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    venue_name: r.get(1)?,
                    res_date: r.get(2)?,
                    desired_time: r.get(3)?,
                    guest_name: r.get(4)?,
                    guest_email: r.get(5)?,
                    guest_phone: r.get(6)?,
                    party_size: u64::try_from(r.get::<_, i64>(7)?).unwrap_or(2),
                    notes: r.get(8)?,
                    status: r.get(9)?,
                    created_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match date_filter.filter(|d| !d.trim().is_empty()) {
            Some(d) => rows.into_iter().filter(|w| w.res_date == d.trim()).collect(),
            None => rows,
        })
    }

    /// Promote a waiting guest directly onto a freed POS table (Lean-4-proved `decide_waitlist_promotion`).
    pub fn promote_waitlist_to_table(
        &mut self,
        company_id: CompanyId,
        waitlist_id: u64,
        table_id: u64,
    ) -> Result<ZenchefReservationRow, StoreError> {
        let entry = self
            .list_waitlist(company_id, None)?
            .into_iter()
            .find(|w| w.id == waitlist_id)
            .ok_or_else(|| StoreError::NotFound(format!("waitlist #{waitlist_id}")))?;
        let table = self
            .list_pos_tables(company_id)?
            .into_iter()
            .find(|t| t.id == table_id)
            .ok_or_else(|| StoreError::NotFound(format!("pos table #{table_id}")))?;
        let decision = decide_waitlist_promotion(
            entry.party_size,
            table.seats,
            entry.status == "waiting" || entry.status == "notified",
        );
        if decision != WaitlistPromoteOutcome::Promote {
            return Err(StoreError::Conflict(format!(
                "Cannot promote waitlist party of {} onto '{}' ({} seats): {}",
                entry.party_size,
                table.label,
                table.seats,
                decision.as_str()
            )));
        }
        let end_time = hhmm_to_mins(&entry.desired_time)
            .map_or_else(|| "22:00".to_owned(), |m| mins_to_hhmm(m + 120));
        let manage_token = random_token_hex(16)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE dining_waitlist SET status = 'seated' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(waitlist_id)?],
        )?;
        tx.execute(
            "INSERT INTO pos_table_reservations
             (company_id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
              party_size, res_date, start_time, end_time, status, notes, created_at,
              manage_token, dining_stage, dietary_tags, source, deposit_minor, combined_table_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'seated', ?12, ?13, ?14, 'seated', '', 'waitlist', 0, ?15)",
            params![
                to_i64(company_id)?,
                to_i64(table_id)?,
                table.venue_name,
                table.label,
                entry.guest_name,
                entry.guest_email,
                entry.guest_phone,
                to_i64(entry.party_size)?,
                entry.res_date,
                entry.desired_time,
                end_time,
                entry.notes,
                now,
                manage_token,
                format!("[{table_id}]")
            ],
        )?;
        let res_id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, '[]', ?5)
             ON CONFLICT(table_id) DO UPDATE SET guest_count = excluded.guest_count, updated_at = excluded.updated_at",
            params![
                to_i64(table_id)?,
                to_i64(company_id)?,
                to_i64(entry.party_size)?,
                format!("Waitlist: {}", entry.guest_name),
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = 'occupied' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(table_id)?],
        )?;
        tx.commit()?;
        self.list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == res_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{res_id}")))
    }

    #[expect(clippy::too_many_arguments, reason = "explicit verified dining review fields")]
    pub fn submit_dining_review(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        reservation_id: Option<u64>,
        guest_name: &str,
        guest_email: &str,
        rating: u64,
        food_rating: u64,
        service_rating: u64,
        ambiance_rating: u64,
        comment: &str,
    ) -> Result<DiningReviewRow, StoreError> {
        let r = rating.clamp(1, 5);
        let fr = food_rating.clamp(1, 5);
        let sr = service_rating.clamp(1, 5);
        let ar = ambiance_rating.clamp(1, 5);
        let now = Utc::now().to_rfc3339();
        let res_i = reservation_id.map(to_i64).transpose()?;
        self.conn_ref().execute(
            "INSERT INTO dining_reviews
             (company_id, venue_name, reservation_id, guest_name, guest_email, rating,
              food_rating, service_rating, ambiance_rating, comment, owner_reply, public_visible, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, '', 1, ?11)",
            params![
                to_i64(company_id)?,
                venue_name.trim(),
                res_i,
                guest_name.trim(),
                guest_email.trim(),
                to_i64(r)?,
                to_i64(fr)?,
                to_i64(sr)?,
                to_i64(ar)?,
                comment.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(DiningReviewRow {
            id,
            company_id,
            venue_name: venue_name.trim().to_owned(),
            reservation_id,
            guest_name: guest_name.trim().to_owned(),
            rating: r,
            food_rating: fr,
            service_rating: sr,
            ambiance_rating: ar,
            comment: comment.trim().to_owned(),
            owner_reply: String::new(),
            public_visible: true,
            created_at: now,
        })
    }

    pub fn reply_dining_review(
        &mut self,
        company_id: CompanyId,
        review_id: u64,
        reply: &str,
    ) -> Result<(), StoreError> {
        let n = self.conn_ref().execute(
            "UPDATE dining_reviews SET owner_reply = ?1 WHERE company_id = ?2 AND id = ?3",
            params![reply.trim(), to_i64(company_id)?, to_i64(review_id)?],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("dining review #{review_id}")));
        }
        Ok(())
    }

    pub fn list_dining_reviews(
        &self,
        company_id: CompanyId,
        venue_filter: Option<&str>,
    ) -> Result<Vec<DiningReviewRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, reservation_id, guest_name, rating, food_rating,
                    service_rating, ambiance_rating, comment, owner_reply, public_visible, created_at
             FROM dining_reviews WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let res_id: Option<i64> = r.get(2)?;
                Ok(DiningReviewRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    venue_name: r.get(1)?,
                    reservation_id: res_id.and_then(|v| u64::try_from(v).ok()),
                    guest_name: r.get(3)?,
                    rating: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(5),
                    food_rating: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(5),
                    service_rating: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(5),
                    ambiance_rating: u64::try_from(r.get::<_, i64>(7)?).unwrap_or(5),
                    comment: r.get(8)?,
                    owner_reply: r.get(9)?,
                    public_visible: r.get::<_, i64>(10)? != 0,
                    created_at: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match venue_filter.filter(|v| !v.trim().is_empty() && *v != "ALL") {
            Some(v) => rows
                .into_iter()
                .filter(|x| x.venue_name.eq_ignore_ascii_case(v.trim()))
                .collect(),
            None => rows,
        })
    }
}

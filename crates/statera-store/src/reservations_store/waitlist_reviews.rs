//! Hospitality Service-Shift Weekday Matching, Waitlist Auto-Promotion & Verified Dining Reviews.

use chrono::{Datelike, NaiveDate, Utc, Weekday};
use rusqlite::{OptionalExtension as _, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::passkey_hospitality::{WaitlistPromoteOutcome, decide_waitlist_promotion};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::reservations_store::{
    DiningReviewRow, DiningWaitlistRow, DiningReservationRow, hhmm_to_mins, mins_to_hhmm, mins_to_hhmm_end,
};

fn weekday_idx(tok: &str) -> Option<u8> {
    match tok.trim().to_ascii_lowercase().as_str() {
        "mon" | "mo" => Some(0),
        "tue" | "di" => Some(1),
        "wed" | "mi" => Some(2),
        "thu" | "do" => Some(3),
        "fri" | "fr" => Some(4),
        "sat" | "sa" => Some(5),
        "sun" | "so" => Some(6),
        _ => None,
    }
}

/// Strict canonical ASCII `YYYY-MM-DD` date validator (rejects signs, whitespace, non-padded dates).
pub(crate) fn is_canonical_yyyy_mm_dd(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// Evaluate `days_mask` (`"Mon-Sun"`, `"Tue-Sat"`, `"Sat,Sun"`, `"Sun"`, `"*"`) against `YYYY-MM-DD`.
pub(crate) fn shift_matches_date(days_mask: &str, res_date: &str) -> bool {
    let d_clean = res_date.trim();
    if !is_canonical_yyyy_mm_dd(d_clean) {
        return false;
    }
    let mask = days_mask.trim();
    if mask.is_empty() || mask == "*" || mask.eq_ignore_ascii_case("mon-sun") || mask.eq_ignore_ascii_case("daily") {
        return true;
    }
    let Ok(date) = NaiveDate::parse_from_str(d_clean, "%Y-%m-%d") else {
        return false;
    };
    let day_num: u8 = match date.weekday() {
        Weekday::Mon => 0,
        Weekday::Tue => 1,
        Weekday::Wed => 2,
        Weekday::Thu => 3,
        Weekday::Fri => 4,
        Weekday::Sat => 5,
        Weekday::Sun => 6,
    };
    let mut parsed_any = false;
    for part in mask.split(',') {
        let part = part.trim();
        if let Some((a, b)) = part.split_once('-') {
            if let (Some(s), Some(e)) = (weekday_idx(a), weekday_idx(b)) {
                parsed_any = true;
                let in_range = if s <= e {
                    day_num >= s && day_num <= e
                } else {
                    day_num >= s || day_num <= e
                };
                if in_range {
                    return true;
                }
            }
        } else if let Some(d) = weekday_idx(part) {
            parsed_any = true;
            if day_num == d {
                return true;
            }
        }
    }
    !parsed_any
}

impl StateraDb {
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
        let d_clean = res_date.trim();
        let t_clean = desired_time.trim();
        if !is_canonical_yyyy_mm_dd(d_clean) {
            return Err(StoreError::Integrity("waitlist res_date must be canonical YYYY-MM-DD".to_owned()));
        }
        let mins = hhmm_to_mins(t_clean).ok_or_else(|| {
            StoreError::Integrity("waitlist desired_time must be zero-padded HH:MM".to_owned())
        })?;
        let norm_time = mins_to_hhmm(mins);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO dining_waitlist
             (company_id, venue_name, res_date, desired_time, guest_name, guest_email, guest_phone,
              party_size, notes, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'waiting', ?10)",
            params![
                to_i64(company_id)?,
                venue_name.trim(),
                d_clean,
                norm_time,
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
            res_date: d_clean.to_owned(),
            desired_time: norm_time,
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

    /// Promote a waiting guest directly onto a freed same-venue POS table (Lean-4-proved `decide_waitlist_promotion`).
    pub fn promote_waitlist_to_table(
        &mut self,
        company_id: CompanyId,
        waitlist_id: u64,
        table_id: u64,
    ) -> Result<DiningReservationRow, StoreError> {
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
        if !entry.venue_name.is_empty() && !table.venue_name.eq_ignore_ascii_case(&entry.venue_name) {
            return Err(StoreError::Conflict(format!(
                "Table '{}' belongs to '{}', not waitlist venue '{}'",
                table.label, table.venue_name, entry.venue_name
            )));
        }
        if table.status != "free" {
            return Err(StoreError::Conflict(format!(
                "Table '{}' is currently '{}' — choose a free table",
                table.label, table.status
            )));
        }
        let decision = decide_waitlist_promotion(
            entry.party_size,
            table.seats,
            entry.status == "waiting" || entry.status == "notified",
        );
        if decision != WaitlistPromoteOutcome::Promote {
            return Err(StoreError::Conflict(format!(
                "Cannot promote waitlist party of {} onto '{}' ({} seats): {}",
                entry.party_size, table.label, table.seats, decision.as_str()
            )));
        }
        let start_m = hhmm_to_mins(&entry.desired_time).ok_or_else(|| {
            StoreError::Integrity("waitlist entry has invalid desired_time (expected HH:MM)".to_owned())
        })?;
        let start_norm = mins_to_hhmm(start_m);
        let end_time = mins_to_hhmm_end(start_m + 120);
        let manage_token = random_token_hex(16)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let live_st: Option<String> = tx
            .query_row(
                "SELECT status FROM pos_tables WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(table_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if live_st.as_deref() != Some("free") {
            return Err(StoreError::Conflict(format!(
                "Table '{}' is no longer free",
                table.label
            )));
        }
        let mut ov_stmt = tx.prepare(
            "SELECT table_id, COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations
             WHERE company_id = ?1 AND res_date = ?2 AND status IN ('booked','seated')
               AND start_time < ?4 AND end_time > ?3",
        )?;
        let overlaps = ov_stmt
            .query_map(
                params![to_i64(company_id)?, entry.res_date, start_norm, end_time],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )?
            .collect::<Result<Vec<_>, _>>()?;
        drop(ov_stmt);
        let tid_i = to_i64(table_id)?;
        if overlaps.iter().any(|(ot, cj)| {
            *ot == tid_i || serde_json::from_str::<Vec<u64>>(cj).is_ok_and(|ids| ids.contains(&table_id))
        }) {
            return Err(StoreError::Conflict(format!(
                "Table '{}' already has an overlapping booking for {}-{}",
                table.label, entry.desired_time, end_time
            )));
        }
        let changed = tx.execute(
            "UPDATE dining_waitlist SET status = 'seated' WHERE company_id = ?1 AND id = ?2 AND status IN ('waiting','notified')",
            params![to_i64(company_id)?, to_i64(waitlist_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::Conflict("Waitlist entry already seated or cancelled".to_owned()));
        }
        tx.execute(
            "INSERT INTO pos_table_reservations
             (company_id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
              party_size, res_date, start_time, end_time, status, notes, created_at,
              manage_token, dining_stage, dietary_tags, source, deposit_minor, combined_table_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'seated', ?12, ?13, ?14, 'seated', '', 'waitlist', 0, ?15)",
            params![
                to_i64(company_id)?, to_i64(table_id)?, table.venue_name, table.label,
                entry.guest_name, entry.guest_email, entry.guest_phone, to_i64(entry.party_size)?,
                entry.res_date, start_norm, end_time, entry.notes, now, manage_token,
                format!("[{table_id}]")
            ],
        )?;
        let res_id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, '[]', ?5)
             ON CONFLICT(table_id) DO UPDATE SET guest_count = excluded.guest_count, note = excluded.note, items_json = '[]', updated_at = excluded.updated_at",
            params![
                to_i64(table_id)?, to_i64(company_id)?, to_i64(entry.party_size)?,
                format!("Waitlist: {}", entry.guest_name), now
            ],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = 'occupied' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(table_id)?],
        )?;
        tx.commit()?;
        self.list_dining_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == res_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{res_id}")))
    }

    /// Automatic waitlist promotion when a table clears or a reservation cancels (Lean-proved
    /// `decide_waitlist_promotion`): marks the first fitting same-venue waiting guest as `notified`,
    /// holds a `booked` reservation on the freed table, and enqueues a guest email notification.
    pub fn auto_promote_next_waitlist_for_table(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        res_date: &str,
        venue_name: &str,
    ) -> Result<Option<DiningReservationRow>, StoreError> {
        let Some(table) = self
            .list_pos_tables(company_id)?
            .into_iter()
            .find(|t| t.id == table_id)
        else {
            return Ok(None);
        };
        if !venue_name.is_empty() && !table.venue_name.eq_ignore_ascii_case(venue_name) {
            return Ok(None);
        }
        let candidates: Vec<DiningWaitlistRow> = self
            .list_waitlist(company_id, Some(res_date))?
            .into_iter()
            .filter(|w| {
                w.status == "waiting"
                    && (w.venue_name.is_empty() || w.venue_name.eq_ignore_ascii_case(&table.venue_name))
                    && decide_waitlist_promotion(w.party_size, table.seats, true)
                        == WaitlistPromoteOutcome::Promote
            })
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }
        let manage_token = random_token_hex(16)?;
        let now = Utc::now().to_rfc3339();
        let (today, _) = crate::slice9::pos_floor::berlin_today_and_hhmm();
        let tid_i = to_i64(table_id)?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut chosen: Option<(DiningWaitlistRow, String, String)> = None;
        for cand in candidates {
            let Some(m) = hhmm_to_mins(&cand.desired_time) else { continue; };
            let start_norm = mins_to_hhmm(m);
            let end_time = mins_to_hhmm_end(m + 120);
            let mut ov_stmt = tx.prepare(
                "SELECT table_id, COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations
                 WHERE company_id = ?1 AND res_date = ?2 AND status IN ('booked','seated')
                   AND start_time < ?4 AND end_time > ?3",
            )?;
            let overlaps = ov_stmt
                .query_map(
                    params![to_i64(company_id)?, res_date, start_norm, end_time],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )?
                .collect::<Result<Vec<_>, _>>()?;
            drop(ov_stmt);
            if overlaps.iter().any(|(ot, cj)| {
                *ot == tid_i || serde_json::from_str::<Vec<u64>>(cj).is_ok_and(|ids| ids.contains(&table_id))
            }) {
                continue;
            }
            let changed = tx.execute(
                "UPDATE dining_waitlist SET status = 'notified' WHERE company_id = ?1 AND id = ?2 AND status = 'waiting'",
                params![to_i64(company_id)?, to_i64(cand.id)?],
            )?;
            if changed == 1 {
                chosen = Some((cand, start_norm, end_time));
                break;
            }
        }
        let Some((entry, start_norm, end_time)) = chosen else {
            return Ok(None);
        };
        tx.execute(
            "INSERT INTO pos_table_reservations
             (company_id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
              party_size, res_date, start_time, end_time, status, notes, created_at,
              manage_token, dining_stage, dietary_tags, source, deposit_minor, combined_table_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'booked', ?12, ?13, ?14, 'booked', '', 'waitlist_auto', 0, ?15)",
            params![
                to_i64(company_id)?, to_i64(table_id)?, table.venue_name, table.label,
                entry.guest_name, entry.guest_email, entry.guest_phone, to_i64(entry.party_size)?,
                entry.res_date, start_norm, end_time,
                format!("Auto-promoted from waitlist: {}", entry.notes),
                now, manage_token, format!("[{table_id}]")
            ],
        )?;
        let res_id = to_u64(tx.last_insert_rowid())?;
        if res_date == today {
            tx.execute(
                "UPDATE pos_tables SET status = 'reserved' WHERE company_id = ?1 AND id = ?2 AND status = 'free'",
                params![to_i64(company_id)?, to_i64(table_id)?],
            )?;
        }
        tx.commit()?;
        if !entry.guest_email.trim().is_empty() {
            let payload = serde_json::json!({
                "type": "waitlist_auto_promoted",
                "guest_name": entry.guest_name,
                "venue_name": table.venue_name,
                "table_label": table.label,
                "res_date": entry.res_date,
                "start_time": start_norm,
                "manage_path": format!("/booking/{manage_token}"),
            });
            self.enqueue_outbox_job(&crate::transports::NewOutboxJob {
                company_id,
                channel: "email",
                contact_id: None,
                thread_key: &format!("waitlist:{}", entry.id),
                destination: entry.guest_email.trim(),
                subject: &format!("Ihr Tisch ist frei: {} ({})", table.venue_name, start_norm),
                payload_json: &payload.to_string(),
                idempotency_key: &format!("waitlist-auto:{}:{res_id}", entry.id),
                max_attempts: 3,
            })?;
        }
        let promoted = self
            .list_dining_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == res_id);
        Ok(promoted)
    }

    #[expect(clippy::too_many_arguments, reason = "explicit verified dining review fields")]
    pub fn submit_dining_review(
        &mut self, company_id: CompanyId, venue_name: &str, reservation_id: Option<u64>,
        guest_name: &str, guest_email: &str, rating: u64, food_rating: u64,
        service_rating: u64, ambiance_rating: u64, comment: &str,
    ) -> Result<DiningReviewRow, StoreError> {
        let (r, fr, sr, ar) = (rating.clamp(1, 5), food_rating.clamp(1, 5), service_rating.clamp(1, 5), ambiance_rating.clamp(1, 5));
        let now = Utc::now().to_rfc3339();
        let res_i = reservation_id.map(to_i64).transpose()?;
        self.conn_ref().execute(
            "INSERT INTO dining_reviews
             (company_id, venue_name, reservation_id, guest_name, guest_email, rating,
              food_rating, service_rating, ambiance_rating, comment, owner_reply, public_visible, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, '', 1, ?11)",
            params![to_i64(company_id)?, venue_name.trim(), res_i, guest_name.trim(), guest_email.trim(),
                    to_i64(r)?, to_i64(fr)?, to_i64(sr)?, to_i64(ar)?, comment.trim(), now],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(DiningReviewRow {
            id, company_id, venue_name: venue_name.trim().to_owned(), reservation_id,
            guest_name: guest_name.trim().to_owned(), rating: r, food_rating: fr, service_rating: sr,
            ambiance_rating: ar, comment: comment.trim().to_owned(), owner_reply: String::new(),
            public_visible: true, created_at: now,
        })
    }

    pub fn reply_dining_review(&mut self, company_id: CompanyId, review_id: u64, reply: &str) -> Result<(), StoreError> {
        let n = self.conn_ref().execute(
            "UPDATE dining_reviews SET owner_reply = ?1 WHERE company_id = ?2 AND id = ?3",
            params![reply.trim(), to_i64(company_id)?, to_i64(review_id)?],
        )?;
        if n == 0 { return Err(StoreError::NotFound(format!("dining review #{review_id}"))); }
        Ok(())
    }

    pub fn list_public_dining_reviews(&self, company_id: CompanyId, venue_filter: Option<&str>) -> Result<Vec<DiningReviewRow>, StoreError> {
        Ok(self.list_dining_reviews(company_id, venue_filter)?.into_iter().filter(|r| r.public_visible).collect())
    }

    pub fn list_dining_reviews(&self, company_id: CompanyId, venue_filter: Option<&str>) -> Result<Vec<DiningReviewRow>, StoreError> {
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
                    company_id, venue_name: r.get(1)?,
                    reservation_id: res_id.and_then(|v| u64::try_from(v).ok()),
                    guest_name: r.get(3)?, rating: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(5),
                    food_rating: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(5),
                    service_rating: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(5),
                    ambiance_rating: u64::try_from(r.get::<_, i64>(7)?).unwrap_or(5),
                    comment: r.get(8)?, owner_reply: r.get(9)?, public_visible: r.get::<_, i64>(10)? != 0,
                    created_at: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match venue_filter.filter(|v| !v.trim().is_empty() && *v != "ALL") {
            Some(v) => rows.into_iter().filter(|x| x.venue_name.eq_ignore_ascii_case(v.trim())).collect(),
            None => rows,
        })
    }
}

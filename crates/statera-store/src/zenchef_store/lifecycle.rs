//! Zenchef Reservation Stages & Guest Self-Service Lookup.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::zenchef_store::ZenchefReservationRow;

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
        let (today, _) = crate::slice9::pos_floor::berlin_today_and_hhmm();
        let all_tids: Vec<u64> = if target.combined_table_ids.is_empty() {
            vec![target.table_id]
        } else {
            target.combined_table_ids.clone()
        };

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Re-read authoritative status inside Immediate transaction to prevent TOCTOU stage corruption.
        let current_status: String = tx
            .query_row(
                "SELECT status FROM pos_table_reservations WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(reservation_id)?],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))?;
        if matches!(current_status.as_str(), "cancelled" | "no_show" | "completed") {
            return Err(StoreError::Conflict(format!(
                "Reservation #{reservation_id} is in terminal state '{current_status}' and cannot transition to '{norm}'"
            )));
        }
        if current_status == "seated" && mapped_status == "booked" {
            return Err(StoreError::Conflict(format!(
                "Seated reservation #{reservation_id} cannot revert to '{norm}' (close or cancel check properly)"
            )));
        }
        if mapped_status == "seated" && current_status != "seated" {
            for tid in &all_tids {
                let st_row: Option<String> = tx
                    .query_row(
                        "SELECT status FROM pos_tables WHERE company_id = ?1 AND id = ?2",
                        params![to_i64(company_id)?, to_i64(*tid)?],
                        |r| r.get(0),
                    )
                    .optional()?;
                if st_row.as_deref() == Some("occupied") {
                    return Err(StoreError::Conflict(format!(
                        "Table #{tid} is currently occupied by another party — close or transfer its check first"
                    )));
                }
            }
        }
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
        let mut freed_for_waitlist = false;
        match mapped_status {
            "seated" => {
                let note = if target.dietary_tags.is_empty() {
                    format!("Guest: {}", target.guest_name)
                } else {
                    format!("{} · {}", target.guest_name, target.dietary_tags)
                };
                if current_status == "seated" {
                    tx.execute(
                        "UPDATE pos_table_checks SET guest_count = ?1, updated_at = ?2 WHERE company_id = ?3 AND table_id = ?4",
                        params![to_i64(covers)?, now, to_i64(company_id)?, to_i64(target.table_id)?],
                    )?;
                } else {
                    tx.execute(
                        "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
                         VALUES (?1, ?2, ?3, ?4, '[]', ?5)
                         ON CONFLICT(table_id) DO UPDATE SET guest_count = excluded.guest_count, note = excluded.note, items_json = '[]', updated_at = excluded.updated_at",
                        params![to_i64(target.table_id)?, to_i64(company_id)?, to_i64(covers)?, note, now],
                    )?;
                }
                for tid in &all_tids {
                    tx.execute(
                        "UPDATE pos_tables SET status = 'occupied' WHERE company_id = ?1 AND id = ?2",
                        params![to_i64(company_id)?, to_i64(*tid)?],
                    )?;
                }
            }
            "cancelled" | "no_show" | "completed" => {
                // Only touch live POS tables if this reservation was actively seated, or is a today-hold (never wipe a live occupied table when cancelling a future booking).
                if current_status == "seated" {
                    // Block clearing a seated reservation if unpaid items remain on the POS check;
                    // otherwise reset pos_table_checks so tables & live guest occupancy clear cleanly!
                    for tid in &all_tids {
                        let existing_items: String = tx
                            .query_row(
                                "SELECT COALESCE(items_json, '[]') FROM pos_table_checks WHERE company_id = ?1 AND table_id = ?2",
                                params![to_i64(company_id)?, to_i64(*tid)?],
                                |r| r.get(0),
                            )
                            .optional()?
                            .unwrap_or_else(|| "[]".to_owned());
                        let parsed: Vec<serde_json::Value> = serde_json::from_str(&existing_items).unwrap_or_default();
                        if !parsed.is_empty() {
                            return Err(StoreError::Integrity(format!(
                                "Table #{tid} still has open POS check items; checkout or GoBD Storno void items before marking reservation '{norm}'"
                            )));
                        }
                        tx.execute(
                            "UPDATE pos_table_checks SET guest_count = 0, note = '', items_json = '[]', updated_at = ?1
                             WHERE company_id = ?2 AND table_id = ?3",
                            params![now, to_i64(company_id)?, to_i64(*tid)?],
                        )?;
                        tx.execute(
                            "UPDATE pos_tables SET status = 'free' WHERE company_id = ?1 AND id = ?2 AND status IN ('reserved', 'occupied')",
                            params![to_i64(company_id)?, to_i64(*tid)?],
                        )?;
                    }
                    freed_for_waitlist = true;
                } else if target.res_date == today {
                    for tid in &all_tids {
                        tx.execute(
                            "UPDATE pos_tables SET status = 'free' WHERE company_id = ?1 AND id = ?2 AND status = 'reserved'",
                            params![to_i64(company_id)?, to_i64(*tid)?],
                        )?;
                    }
                    freed_for_waitlist = true;
                } else {
                    freed_for_waitlist = target.res_date >= today;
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
        if freed_for_waitlist && norm != "no_show" {
            let _ = self.auto_promote_next_waitlist_for_table(
                company_id,
                target.table_id,
                &target.res_date,
                &target.venue_name,
            );
        }
        self.list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == reservation_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))
    }

    /// Atomically modify an existing reservation inside one transaction without triggering
    /// premature waitlist-steal or double-booking on conflict.
    pub fn modify_zenchef_reservation(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
        new_date_opt: &str,
        start_time: &str,
        party_size: u64,
        dietary_tags: Option<&str>,
    ) -> Result<ZenchefReservationRow, StoreError> {
        if party_size == 0 || start_time.trim().is_empty() {
            return Err(StoreError::Integrity("start_time and party_size > 0 required".to_owned()));
        }
        let existing = self
            .list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == reservation_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))?;
        if matches!(existing.status.as_str(), "seated" | "completed" | "cancelled" | "no_show") {
            return Err(StoreError::Conflict(format!(
                "Cannot modify reservation in status '{}'",
                existing.status
            )));
        }
        let target_date = if new_date_opt.trim().is_empty() {
            existing.res_date.clone()
        } else {
            let clean = new_date_opt.trim();
            if !crate::zenchef_store::waitlist_reviews::is_canonical_yyyy_mm_dd(clean) {
                return Err(StoreError::Integrity(
                    "new_date must be canonical YYYY-MM-DD".to_owned(),
                ));
            }
            clean.to_owned()
        };
        let avail = self.query_zenchef_availability_excluding(
            company_id,
            &existing.venue_name,
            &target_date,
            party_size,
            Some(reservation_id),
        )?;
        let slot = avail
            .into_iter()
            .find(|s| s.start == start_time.trim())
            .ok_or_else(|| StoreError::Conflict(format!("No active dining service slot at {}", start_time.trim())))?;
        if !slot.available {
            return Err(StoreError::Conflict(format!("Slot {} is unavailable ({})", slot.start, slot.outcome)));
        }
        let new_tid = slot
            .assigned_table_ids
            .first()
            .copied()
            .ok_or_else(|| StoreError::Conflict("no free table available".to_owned()))?;
        let new_combined = slot.assigned_table_ids.clone();
        let new_label = if slot.assigned_table_label.is_empty() {
            format!("Tisch #{new_tid}")
        } else {
            slot.assigned_table_label.clone()
        };
        let new_token = statera_pqc::random_token_hex(16)?;
        let new_dietary = dietary_tags.unwrap_or(&existing.dietary_tags).trim().to_owned();
        let (today, _) = crate::slice9::pos_floor::berlin_today_and_hhmm();
        let old_tids: Vec<u64> = if existing.combined_table_ids.is_empty() {
            vec![existing.table_id]
        } else {
            existing.combined_table_ids.clone()
        };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let cur_status: String = tx
                .query_row(
                    "SELECT status FROM pos_table_reservations WHERE company_id = ?1 AND id = ?2",
                    params![to_i64(company_id)?, to_i64(reservation_id)?],
                    |r| r.get(0),
                )
                .map_err(|_| StoreError::NotFound(format!("reservation #{reservation_id}")))?;
            if matches!(cur_status.as_str(), "seated" | "completed" | "cancelled" | "no_show") {
                return Err(StoreError::Conflict(format!(
                    "Cannot modify reservation in state '{cur_status}'"
                )));
            }
            let mut cstmt = tx.prepare(
                "SELECT id, table_id, combined_table_ids_json, party_size, start_time, end_time, venue_name
                 FROM pos_table_reservations
                 WHERE company_id = ?1 AND res_date = ?2 AND id != ?3
                   AND status NOT IN ('cancelled', 'no_show', 'completed')",
            )?;
            let active_rows = cstmt.query_map(
                params![to_i64(company_id)?, target_date, to_i64(reservation_id)?],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?)),
            )?;
            let mut slot_covers: u64 = 0;
            for row in active_rows {
                let (_rid, tid_i, comb_raw, psize_i, st_s, en_s, vname) = row?;
                if st_s.as_str() == slot.start.as_str() && vname.eq_ignore_ascii_case(&existing.venue_name) {
                    slot_covers = slot_covers.saturating_add(u64::try_from(psize_i).unwrap_or(0));
                }
                if st_s.as_str() < slot.end.as_str() && slot.start.as_str() < en_s.as_str() {
                    let mut taken = vec![u64::try_from(tid_i).unwrap_or(0)];
                    if let Ok(extra) = serde_json::from_str::<Vec<u64>>(&comb_raw) {
                        taken.extend(extra);
                    }
                    if new_combined.iter().any(|want| taken.contains(want)) {
                        return Err(StoreError::Conflict(format!(
                            "Selected table(s) were just booked for {}–{}; please refresh availability",
                            slot.start, slot.end
                        )));
                    }
                }
            }
            if slot_covers.saturating_add(party_size) > slot.max_covers_per_slot {
                return Err(StoreError::Conflict(format!(
                    "Service slot {} pacing capacity reached ({}/{})",
                    slot.start, slot_covers, slot.max_covers_per_slot
                )));
            }
        }
        tx.execute(
            "UPDATE pos_table_reservations
             SET table_id = ?1, table_label = ?2, combined_table_ids_json = ?3,
                 res_date = ?4, start_time = ?5, end_time = ?6, party_size = ?7,
                 dietary_tags = ?8, deposit_minor = ?9, manage_token = ?10
             WHERE company_id = ?11 AND id = ?12",
            params![
                to_i64(new_tid)?, new_label, serde_json::to_string(&new_combined)?,
                target_date, slot.start, slot.end, to_i64(party_size)?,
                new_dietary, to_i64(slot.no_show_fee_minor)?, new_token,
                to_i64(company_id)?, to_i64(reservation_id)?
            ],
        )?;
        if existing.res_date == today {
            for tid in &old_tids {
                if target_date != today || !new_combined.contains(tid) {
                    tx.execute(
                        "UPDATE pos_tables SET status = 'free' WHERE company_id = ?1 AND id = ?2 AND status = 'reserved'",
                        params![to_i64(company_id)?, to_i64(*tid)?],
                    )?;
                }
            }
        }
        if target_date == today {
            for tid in &new_combined {
                tx.execute(
                    "UPDATE pos_tables SET status = 'reserved' WHERE company_id = ?1 AND id = ?2 AND status = 'free'",
                    params![to_i64(company_id)?, to_i64(*tid)?],
                )?;
            }
        }
        tx.commit()?;
        if (existing.table_id != new_tid || existing.res_date != target_date) && existing.res_date >= today {
            let _ = self.auto_promote_next_waitlist_for_table(company_id, existing.table_id, &existing.res_date, &existing.venue_name);
        }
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

    pub fn get_zenchef_reservation_venue(&self, company_id: CompanyId, id: u64) -> Result<String, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM pos_table_reservations WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{id}")))
    }

    pub fn get_waitlist_entry_venue(&self, company_id: CompanyId, id: u64) -> Result<String, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM dining_waitlist WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("waitlist #{id}")))
    }

    pub fn get_dining_review_venue(&self, company_id: CompanyId, id: u64) -> Result<String, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM dining_reviews WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("dining review #{id}")))
    }
}

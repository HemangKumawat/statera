//! Full Hospitality Hospitality Engine:
//! - Configurable Service Shifts & Kitchen Arrival Pacing (`Lunch`, `Dinner`, `Brunch`)
//! - Best-Fit Table Auto-Assignment & Same-Floor Table Combination (Lean-4-proved `admit_service_slot`)
//! - Live Dining-Stage Lifecycle (`booked -> confirmed -> arrived -> seated -> bill -> completed | no_show`)
//! - Guest Self-Service Link (`/booking/{manage_token}`), Waitlist Auto-Fill & Verified Reviews

mod lifecycle;
pub(crate) mod waitlist_reviews;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::passkey_hospitality::{
    ServiceSlotOutcome, TableCandidate, admit_service_slot, select_tables_for_party,
};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiningServiceShiftRow {
    pub id: u64, pub company_id: CompanyId, pub venue_name: String, pub name: String,
    pub days_mask: String, pub start_time: String, pub end_time: String,
    pub slot_interval_mins: u64, pub turn_duration_mins: u64, pub max_covers_per_slot: u64,
    pub min_party_size: u64, pub max_party_size: u64, pub no_show_fee_minor: u64, pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiningSlotView {
    pub service_name: String, pub date: String, pub start: String, pub end: String,
    pub turn_duration_mins: u64, pub available: bool, pub outcome: String,
    pub booked_covers_in_slot: u64, pub max_covers_per_slot: u64, pub assigned_table_ids: Vec<u64>,
    pub assigned_table_label: String, pub combined_seats: u64,
    pub waitlist_available: bool, pub no_show_fee_minor: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiningReservationRow {
    pub id: u64, pub company_id: CompanyId, pub table_id: u64, pub combined_table_ids: Vec<u64>,
    pub venue_name: String, pub table_label: String, pub guest_name: String,
    pub guest_email: String, pub guest_phone: String, pub party_size: u64,
    pub res_date: String, pub start_time: String, pub end_time: String,
    pub status: String, pub dining_stage: String, pub dietary_tags: String,
    pub source: String, pub notes: String, pub manage_token: String, pub deposit_minor: u64,
    pub guest_no_show_count: u64, pub guest_visit_count: u64, pub guest_vip: bool, pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiningBookRequest {
    pub venue_name: String, pub res_date: String, pub start_time: String,
    pub party_size: u64, pub guest_name: String,
    #[serde(default)] pub guest_email: String,
    #[serde(default)] pub guest_phone: String,
    #[serde(default)] pub dietary_tags: String,
    #[serde(default)] pub notes: String,
    #[serde(default = "default_source_online")] pub source: String,
    #[serde(default)] pub preferred_table_id: Option<u64>,
}

fn default_source_online() -> String { "online".to_owned() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiningWaitlistRow {
    pub id: u64, pub company_id: CompanyId, pub venue_name: String, pub res_date: String,
    pub desired_time: String, pub guest_name: String, pub guest_email: String,
    pub guest_phone: String, pub party_size: u64, pub notes: String,
    pub status: String, pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiningReviewRow {
    pub id: u64, pub company_id: CompanyId, pub venue_name: String, pub reservation_id: Option<u64>,
    pub guest_name: String, pub rating: u64, pub food_rating: u64, pub service_rating: u64,
    pub ambiance_rating: u64, pub comment: String, pub owner_reply: String,
    pub public_visible: bool, pub created_at: String,
}

pub(crate) fn hhmm_to_mins(hhmm: &str) -> Option<u64> {
    let b = hhmm.trim().as_bytes();
    if b.len() != 5 || b[2] != b':' || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() || !b[3].is_ascii_digit() || !b[4].is_ascii_digit() { return None; }
    let hrs = u64::from((b[0] - b'0') * 10 + (b[1] - b'0'));
    let mins = u64::from((b[3] - b'0') * 10 + (b[4] - b'0'));
    (hrs < 24 && mins < 60).then_some(hrs * 60 + mins)
}

pub(crate) fn hhmm_to_mins_end(hhmm: &str) -> Option<u64> {
    if hhmm.trim() == "24:00" { return Some(24 * 60); }
    hhmm_to_mins(hhmm)
}

pub(crate) fn mins_to_hhmm(total: u64) -> String {
    let capped = total.min(23 * 60 + 59);
    format!("{:02}:{:02}", capped / 60, capped % 60)
}

/// Format an end-of-slot timestamp capped at `"24:00"` (`> "23:59"`) so late-night slots never collapse to zero width.
pub(crate) fn mins_to_hhmm_end(total: u64) -> String {
    if total >= 24 * 60 { return "24:00".to_owned(); }
    format!("{:02}:{:02}", total / 60, total % 60)
}

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "explicit dining service shift settings")]
    pub fn upsert_dining_service_shift(
        &mut self, company_id: CompanyId, venue_name: &str, name: &str, days_mask: &str,
        start_time: &str, end_time: &str, slot_interval_mins: u64, turn_duration_mins: u64,
        max_covers_per_slot: u64, min_party_size: u64, max_party_size: u64, no_show_fee_minor: u64,
    ) -> Result<DiningServiceShiftRow, StoreError> {
        let s_m = hhmm_to_mins(start_time).ok_or_else(|| StoreError::Integrity("shift start_time must be canonical HH:MM".to_owned()))?;
        let e_m = hhmm_to_mins(end_time).ok_or_else(|| StoreError::Integrity("shift end_time must be canonical HH:MM".to_owned()))?;
        if e_m < s_m { return Err(StoreError::Integrity("shift end_time must be >= start_time".to_owned())); }
        let (interval, turn, min_p) = (slot_interval_mins.clamp(15, 120), turn_duration_mins.clamp(45, 240), min_party_size.max(1));
        let max_p = max_party_size.max(min_p);
        self.conn_ref().execute(
            "INSERT INTO dining_service_shifts
             (company_id, venue_name, name, days_mask, start_time, end_time, slot_interval_mins,
              turn_duration_mins, max_covers_per_slot, min_party_size, max_party_size, no_show_fee_minor, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1)
             ON CONFLICT(company_id, venue_name, name) DO UPDATE SET
               days_mask = excluded.days_mask, start_time = excluded.start_time, end_time = excluded.end_time,
               slot_interval_mins = excluded.slot_interval_mins, turn_duration_mins = excluded.turn_duration_mins,
               max_covers_per_slot = excluded.max_covers_per_slot, min_party_size = excluded.min_party_size,
               max_party_size = excluded.max_party_size, no_show_fee_minor = excluded.no_show_fee_minor, active = 1",
            params![
                to_i64(company_id)?, venue_name.trim(), name.trim(), days_mask.trim(), start_time.trim(), end_time.trim(),
                to_i64(interval)?, to_i64(turn)?, to_i64(max_covers_per_slot.max(2))?,
                to_i64(min_p)?, to_i64(max_p)?, to_i64(no_show_fee_minor)?
            ],
        )?;
        self.list_dining_service_shifts(company_id, Some(venue_name))?
            .into_iter().find(|s| s.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| StoreError::NotFound(name.to_owned()))
    }

    pub fn list_dining_service_shifts(
        &self,
        company_id: CompanyId,
        venue_filter: Option<&str>,
    ) -> Result<Vec<DiningServiceShiftRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, name, days_mask, start_time, end_time, slot_interval_mins,
                    turn_duration_mins, max_covers_per_slot, min_party_size, max_party_size,
                    no_show_fee_minor, active
             FROM dining_service_shifts
             WHERE company_id = ?1 AND active = 1
             ORDER BY venue_name ASC, start_time ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(DiningServiceShiftRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    venue_name: r.get(1)?,
                    name: r.get(2)?,
                    days_mask: r.get(3)?,
                    start_time: r.get(4)?,
                    end_time: r.get(5)?,
                    slot_interval_mins: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(30),
                    turn_duration_mins: u64::try_from(r.get::<_, i64>(7)?).unwrap_or(120),
                    max_covers_per_slot: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(24),
                    min_party_size: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(1),
                    max_party_size: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(12),
                    no_show_fee_minor: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(0),
                    active: r.get::<_, i64>(12)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match venue_filter.filter(|v| !v.trim().is_empty() && *v != "ALL") {
            Some(vf) => rows
                .into_iter()
                .filter(|s| s.venue_name.eq_ignore_ascii_case(vf.trim()))
                .collect(),
            None => rows,
        })
    }

    /// Compute Hospitality-grade paced arrival slots with automatic best-fit & same-floor table combos.
    pub fn query_reservation_availability(
        &self,
        company_id: CompanyId,
        venue_name: &str,
        res_date: &str,
        party_size: u64,
    ) -> Result<Vec<DiningSlotView>, StoreError> {
        self.query_reservation_availability_excluding(company_id, venue_name, res_date, party_size, None)
    }

    pub(crate) fn query_reservation_availability_excluding(
        &self,
        company_id: CompanyId,
        venue_name: &str,
        res_date: &str,
        party_size: u64,
        exclude_reservation_id: Option<u64>,
    ) -> Result<Vec<DiningSlotView>, StoreError> {
        if !waitlist_reviews::is_canonical_yyyy_mm_dd(res_date.trim()) {
            return Err(StoreError::Integrity("res_date must be canonical YYYY-MM-DD".to_owned()));
        }
        let mut shifts = self.list_dining_service_shifts(company_id, Some(venue_name))?;
        if shifts.is_empty() {
            shifts = vec![
                DiningServiceShiftRow {
                    id: 0, company_id, venue_name: venue_name.to_owned(), name: "Mittag / Lunch".to_owned(),
                    days_mask: "Mon-Sun".to_owned(), start_time: "12:00".to_owned(), end_time: "14:00".to_owned(),
                    slot_interval_mins: 30, turn_duration_mins: 90, max_covers_per_slot: 24,
                    min_party_size: 1, max_party_size: 12, no_show_fee_minor: 0, active: true,
                },
                DiningServiceShiftRow {
                    id: 0, company_id, venue_name: venue_name.to_owned(), name: "Abend / Dinner".to_owned(),
                    days_mask: "Mon-Sun".to_owned(), start_time: "18:00".to_owned(), end_time: "21:00".to_owned(),
                    slot_interval_mins: 30, turn_duration_mins: 120, max_covers_per_slot: 28,
                    min_party_size: 1, max_party_size: 14, no_show_fee_minor: 0, active: true,
                },
            ];
        }
        let all_tables = self.list_pos_tables(company_id)?;
        let venue_tables: Vec<_> = all_tables
            .into_iter()
            .filter(|t| venue_name.is_empty() || t.venue_name.eq_ignore_ascii_case(venue_name))
            .collect();
        let day_res: Vec<_> = self
            .list_dining_reservations(company_id, Some(res_date), Some(venue_name))?
            .into_iter()
            .filter(|r| exclude_reservation_id != Some(r.id))
            .collect();
        let (today, now_hhmm) = crate::slice9::pos_floor::berlin_today_and_hhmm();
        let now_m = hhmm_to_mins(&now_hhmm).unwrap_or(0);

        let mut slots = Vec::new();
        for sh in shifts {
            if !waitlist_reviews::shift_matches_date(&sh.days_mask, res_date) {
                continue;
            }
            let Some(s_min) = hhmm_to_mins(&sh.start_time) else { continue };
            let Some(e_min) = hhmm_to_mins(&sh.end_time) else { continue };
            let step = sh.slot_interval_mins.max(15);
            let mut cur = s_min;
            while cur <= e_min {
                let start = mins_to_hhmm(cur);
                let end = mins_to_hhmm_end(cur.saturating_add(sh.turn_duration_mins));
                let booked_in_slot: u64 = day_res
                    .iter()
                    .filter(|r| {
                        r.start_time == start
                            && !matches!(r.status.as_str(), "cancelled" | "no_show" | "completed")
                    })
                    .map(|r| r.party_size)
                    .fold(0_u64, u64::saturating_add);
                let free_candidates: Vec<TableCandidate> = venue_tables
                    .iter()
                    .filter(|t| {
                        // Live occupied table only blocks slots overlapping the current service window, never tonight's dinner from lunch.
                        let live_occ = res_date == today
                            && t.status == "occupied"
                            && cur < now_m.saturating_add(sh.turn_duration_mins)
                            && now_m < cur.saturating_add(sh.turn_duration_mins);
                        let overlaps = day_res.iter().any(|r| {
                            !matches!(r.status.as_str(), "cancelled" | "no_show" | "completed")
                                && (r.table_id == t.id || r.combined_table_ids.contains(&t.id))
                                && r.start_time.as_str() < end.as_str()
                                && start.as_str() < r.end_time.as_str()
                        });
                        !live_occ && !overlaps
                    })
                    .map(|t| TableCandidate {
                        id: t.id,
                        floor_name: t.floor_name.clone(),
                        label: t.label.clone(),
                        seats: t.seats,
                    })
                    .collect();
                let assigned = select_tables_for_party(&free_candidates, party_size);
                let decision = admit_service_slot(
                    party_size,
                    sh.min_party_size,
                    sh.max_party_size,
                    booked_in_slot,
                    sh.max_covers_per_slot,
                    assigned.is_some(),
                    true,
                );
                let (ids, lbl, cap) = match assigned {
                    Some(list) => {
                        let ids = list.iter().map(|t| t.id).collect();
                        let lbl = list.iter().map(|t| t.label.as_str()).collect::<Vec<_>>().join(" + ");
                        let cap = list.iter().map(|t| t.seats).fold(0_u64, u64::saturating_add);
                        (ids, lbl, cap)
                    }
                    None => (Vec::new(), String::new(), 0),
                };
                slots.push(DiningSlotView {
                    service_name: sh.name.clone(),
                    date: res_date.to_owned(),
                    start,
                    end,
                    turn_duration_mins: sh.turn_duration_mins,
                    available: decision == ServiceSlotOutcome::Admitted,
                    outcome: decision.as_str().to_owned(),
                    booked_covers_in_slot: booked_in_slot,
                    max_covers_per_slot: sh.max_covers_per_slot,
                    assigned_table_ids: ids,
                    assigned_table_label: lbl,
                    combined_seats: cap,
                    waitlist_available: matches!(
                        decision,
                        ServiceSlotOutcome::RejectedPacingFull | ServiceSlotOutcome::RejectedNoTable
                    ),
                    no_show_fee_minor: sh.no_show_fee_minor,
                });
                cur = cur.saturating_add(step);
            }
        }
        Ok(slots)
    }

    /// Book a hospitality-style table reservation (auto best-fit or same-floor table combination) with
    /// guest self-service `manage_token` and automatic guestbook visit linking.
    pub fn book_dining_reservation(
        &mut self,
        company_id: CompanyId,
        req: &DiningBookRequest,
    ) -> Result<DiningReservationRow, StoreError> {
        if req.guest_name.trim().is_empty() || req.party_size == 0 {
            return Err(StoreError::Integrity(
                "guest_name and party_size > 0 required".to_owned(),
            ));
        }
        let avail = self.query_reservation_availability(company_id, &req.venue_name, &req.res_date, req.party_size)?;
        let slot = avail.into_iter().find(|s| s.start == req.start_time.trim()).ok_or_else(|| {
            StoreError::Conflict(format!("No active dining service slot at {} for '{}'", req.start_time, req.venue_name))
        })?;
        if !slot.available {
            return Err(StoreError::Conflict(format!("Slot {} is unavailable ({}) — guest may join the waitlist", slot.start, slot.outcome)));
        }
        let (today, now_hhmm) = crate::slice9::pos_floor::berlin_today_and_hhmm();
        let (primary_table_id, combined_ids, table_label) = if let Some(pref_tid) = req.preferred_table_id {
            let tbl = self
                .list_pos_tables(company_id)?
                .into_iter()
                .find(|t| t.id == pref_tid)
                .ok_or_else(|| StoreError::NotFound(format!("pos table #{pref_tid}")))?;
            if !req.venue_name.trim().is_empty() && !tbl.venue_name.eq_ignore_ascii_case(req.venue_name.trim()) {
                return Err(StoreError::Conflict(format!("Table '{}' belongs to '{}', not '{}'", tbl.label, tbl.venue_name, req.venue_name)));
            }
            if tbl.seats < req.party_size {
                return Err(StoreError::Conflict(format!("Table '{}' seats {}, party needs {}", tbl.label, tbl.seats, req.party_size)));
            }
            let day_res = self.list_dining_reservations(company_id, Some(&req.res_date), Some(&tbl.venue_name))?;
            let conflicts = day_res.iter().any(|r| {
                !matches!(r.status.as_str(), "cancelled" | "no_show" | "completed")
                    && (r.table_id == pref_tid || r.combined_table_ids.contains(&pref_tid))
                    && r.start_time.as_str() < slot.end.as_str()
                    && slot.start.as_str() < r.end_time.as_str()
            });
            let slot_m = hhmm_to_mins(&slot.start).unwrap_or(0);
            let now_m = hhmm_to_mins(&now_hhmm).unwrap_or(0);
            let live_occ = req.res_date.trim() == today && tbl.status == "occupied"
                && slot_m < now_m.saturating_add(slot.turn_duration_mins)
                && now_m < slot_m.saturating_add(slot.turn_duration_mins);
            if conflicts || live_occ {
                return Err(StoreError::Conflict(format!("Preferred table '{}' is unavailable for {}–{}", tbl.label, slot.start, slot.end)));
            }
            (pref_tid, vec![pref_tid], tbl.label)
        } else {
            let tid = slot.assigned_table_ids.first().copied().ok_or_else(|| StoreError::Conflict("no free table available".to_owned()))?;
            let lbl = if slot.assigned_table_label.is_empty() { format!("Tisch #{tid}") } else { slot.assigned_table_label.clone() };
            (tid, slot.assigned_table_ids.clone(), lbl)
        };
        let combined_json = serde_json::to_string(&combined_ids)?;
        let manage_token = random_token_hex(16)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut cstmt = tx.prepare(
                "SELECT table_id, combined_table_ids_json, party_size, start_time, end_time, venue_name
                 FROM pos_table_reservations
                 WHERE company_id = ?1 AND res_date = ?2
                   AND status NOT IN ('cancelled', 'no_show', 'completed')",
            )?;
            let active_rows = cstmt.query_map(params![to_i64(company_id)?, req.res_date.trim()], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?;
            let mut slot_covers: u64 = 0;
            for row in active_rows {
                let (tid_i, comb_raw, psize_i, st_s, en_s, vname) = row?;
                if st_s.as_str() == slot.start.as_str()
                    && (req.venue_name.trim().is_empty() || vname.eq_ignore_ascii_case(req.venue_name.trim()))
                {
                    slot_covers = slot_covers.saturating_add(u64::try_from(psize_i).unwrap_or(0));
                }
                if st_s.as_str() < slot.end.as_str() && slot.start.as_str() < en_s.as_str() {
                    let mut taken = vec![u64::try_from(tid_i).unwrap_or(0)];
                    if let Ok(extra) = serde_json::from_str::<Vec<u64>>(&comb_raw) {
                        taken.extend(extra);
                    }
                    if combined_ids.iter().any(|want| taken.contains(want)) {
                        return Err(StoreError::Conflict(format!(
                            "Selected table(s) were just booked for {}–{}; please refresh availability",
                            slot.start, slot.end
                        )));
                    }
                }
            }
            if req.res_date.trim() == today {
                let slot_m = hhmm_to_mins(&slot.start).unwrap_or(0);
                let now_m = hhmm_to_mins(&now_hhmm).unwrap_or(0);
                if slot_m < now_m.saturating_add(slot.turn_duration_mins)
                    && now_m < slot_m.saturating_add(slot.turn_duration_mins)
                {
                    for tid in &combined_ids {
                        let st_now: String = tx
                            .query_row(
                                "SELECT status FROM pos_tables WHERE company_id = ?1 AND id = ?2",
                                params![to_i64(company_id)?, to_i64(*tid)?],
                                |r| r.get(0),
                            )
                            .unwrap_or_default();
                        if st_now == "occupied" {
                            return Err(StoreError::Conflict(format!(
                                "Table #{tid} is currently occupied for {}–{}",
                                slot.start, slot.end
                            )));
                        }
                    }
                }
            }
            if slot_covers.saturating_add(req.party_size) > slot.max_covers_per_slot {
                return Err(StoreError::Conflict(format!(
                    "Service slot {} pacing capacity reached ({}/{})",
                    slot.start, slot_covers, slot.max_covers_per_slot
                )));
            }
        }
        let canonical_venue: String = tx
            .query_row("SELECT venue_name FROM pos_tables WHERE company_id = ?1 AND id = ?2", params![to_i64(company_id)?, to_i64(primary_table_id)?], |r| r.get(0))
            .optional()?.filter(|v: &String| !v.trim().is_empty()).unwrap_or_else(|| req.venue_name.trim().to_owned());
        tx.execute(
            "INSERT INTO pos_table_reservations
             (company_id, table_id, venue_name, table_label, guest_name, guest_email, guest_phone,
              party_size, res_date, start_time, end_time, status, notes, created_at,
              manage_token, dining_stage, dietary_tags, source, deposit_minor, combined_table_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'booked', ?12, ?13, ?14, 'booked', ?15, ?16, ?17, ?18)",
            params![
                to_i64(company_id)?, to_i64(primary_table_id)?, canonical_venue, table_label,
                req.guest_name.trim(), req.guest_email.trim(), req.guest_phone.trim(), to_i64(req.party_size)?,
                req.res_date.trim(), slot.start, slot.end, req.notes.trim(), now, manage_token,
                req.dietary_tags.trim(), req.source.trim(), to_i64(slot.no_show_fee_minor)?, combined_json
            ],
        )?;
        let res_id = to_u64(tx.last_insert_rowid())?;
        if req.res_date.trim() == today {
            for tid in &combined_ids {
                tx.execute(
                    "UPDATE pos_tables SET status = 'reserved' WHERE company_id = ?1 AND id = ?2 AND status = 'free'",
                    params![to_i64(company_id)?, to_i64(*tid)?],
                )?;
            }
        }
        if !req.guest_email.trim().is_empty() && !req.source.trim().eq_ignore_ascii_case("online") {
            let em = req.guest_email.trim().to_ascii_lowercase();
            tx.execute(
                "UPDATE crm_contacts SET visit_count = visit_count + 1,
                 dietary_notes = CASE WHEN ?1 != '' THEN ?1 ELSE dietary_notes END
                 WHERE company_id = ?2 AND email_lower = ?3",
                params![req.dietary_tags.trim(), to_i64(company_id)?, em],
            )?;
        }
        tx.commit()?;
        if let Err(e) = self.fire_omarchy_workflows_for_event(
            company_id, "reservation.created",
            &serde_json::json!({
                "reservation_id": res_id, "guest_name": req.guest_name.trim(), "guest_email": req.guest_email.trim(),
                "party_size": req.party_size, "res_date": req.res_date.trim(),
                "start_time": slot.start, "venue_name": canonical_venue,
            }),
        ) {
            eprintln!("[statera][workflow] reservation.created dispatch failed (company={company_id}): {e}");
        }
        self.list_dining_reservations(company_id, Some(&req.res_date), None)?
            .into_iter().find(|r| r.id == res_id).ok_or_else(|| StoreError::NotFound(format!("reservation #{res_id}")))
    }
}

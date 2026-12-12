//! Universal record chatter/activities and cross-entity shared-room banquet occupancy guard.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::{BanquetBookingRow, ChatterRow, NewBanquetBooking};

fn is_blocking_banquet_state(s: &str) -> bool {
    matches!(s, "option" | "bestaetigt")
}

fn normalize_banquet_state(s: &str) -> Result<&'static str, StoreError> {
    match s.trim().to_ascii_lowercase().as_str() {
        "anfrage" | "enquiry" => Ok("anfrage"),
        "option" => Ok("option"),
        "bestaetigt" | "bestätigt" | "confirmed" => Ok("bestaetigt"),
        "storniert" | "cancelled" => Ok("storniert"),
        other => Err(StoreError::Integrity(format!(
            "Invalid banquet booking state '{other}' (use anfrage, option, bestaetigt, storniert)"
        ))),
    }
}

pub(crate) fn shared_space_key(venue_name: &str, room_name: &str) -> String {
    format!(
        "{}::{}",
        venue_name.trim().to_ascii_lowercase(),
        room_name.trim().to_ascii_lowercase()
    )
}

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "explicit chatter message/activity columns")]
    pub fn add_chatter(
        &mut self,
        company_id: CompanyId,
        record_type: &str,
        record_id: u64,
        kind: &str,
        author: &str,
        body: &str,
        due_date: &str,
    ) -> Result<ChatterRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO record_chatter
             (company_id, record_type, record_id, kind, author, body, due_date, done, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![
                to_i64(company_id)?,
                record_type,
                to_i64(record_id)?,
                kind,
                author,
                body,
                due_date,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.commit()?;
        Ok(ChatterRow {
            id,
            company_id,
            record_type: record_type.to_owned(),
            record_id,
            kind: kind.to_owned(),
            author: author.to_owned(),
            body: body.to_owned(),
            due_date: due_date.to_owned(),
            done: false,
            created_at: now,
        })
    }

    pub fn list_chatter(
        &self,
        company_id: CompanyId,
        record_type: &str,
        record_id: u64,
    ) -> Result<Vec<ChatterRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, record_type, record_id, kind, author, body, due_date, done, created_at
             FROM record_chatter
             WHERE company_id = ?1 AND record_type = ?2 AND record_id = ?3
             ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(
            params![to_i64(company_id)?, record_type, to_i64(record_id)?],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                ))
            },
        )?;
        let mut out = Vec::new();
        for item in rows {
            let (id, rt, rid, kind, author, body, due_date, done, created_at) = item?;
            out.push(ChatterRow {
                id: to_u64(id)?,
                company_id,
                record_type: rt,
                record_id: to_u64(rid)?,
                kind,
                author,
                body,
                due_date,
                done: done != 0,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn toggle_chatter_done(
        &mut self,
        company_id: CompanyId,
        chatter_id: u64,
    ) -> Result<bool, StoreError> {
        let cur: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT done FROM record_chatter WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(chatter_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(c) = cur else {
            return Err(StoreError::NotFound(format!("chatter {chatter_id}")));
        };
        let next = i64::from(c == 0);
        self.conn_ref().execute(
            "UPDATE record_chatter SET done = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next, to_i64(company_id)?, to_i64(chatter_id)?],
        )?;
        Ok(next != 0)
    }
}

/// Split a banquet room name into normalized atomic halls so combinable rooms
/// (e.g. `"Palais + Galerie"` vs `"Palais"` or `"Galerie"`) block each other deterministically.
#[must_use]
pub fn banquet_rooms_conflict(room_a: &str, room_b: &str) -> bool {
    let na = room_a.trim().to_ascii_lowercase();
    let nb = room_b.trim().to_ascii_lowercase();
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    let parts = |s: &str| -> Vec<String> {
        s.split(['+', '&', '/'])
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect()
    };
    let pa = parts(&na);
    let pb = parts(&nb);
    pa.iter().any(|a| pb.iter().any(|b| a == b))
}

pub(crate) type BanquetConflictTuple = (i64, String, String, String, String);

pub(crate) fn find_banquet_room_conflict(
    tx: &rusqlite::Transaction<'_>,
    exclude_booking_id: Option<i64>,
    venue_name: &str,
    room_name: &str,
    occ_from: &str,
    occ_until: &str,
) -> Result<Option<BanquetConflictTuple>, StoreError> {
    let mut stmt = tx.prepare(
        "SELECT id, company_id, room_name, title, occ_from, occ_until, state
         FROM banquet_bookings
         WHERE LOWER(TRIM(venue_name)) = LOWER(TRIM(?1))
           AND state IN ('option', 'bestaetigt')
           AND occ_from < ?3
           AND occ_until > ?2",
    )?;
    let rows = stmt.query_map(params![venue_name, occ_from, occ_until], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    for row in rows {
        let (id, owner_co, existing_room, ctitle, cfrom, cuntil, cstate) = row?;
        if exclude_booking_id == Some(id) {
            continue;
        }
        if banquet_rooms_conflict(room_name, &existing_room) {
            return Ok(Some((owner_co, ctitle, cfrom, cuntil, cstate)));
        }
    }
    Ok(None)
}

impl StateraDb {
    /// Create a banquet booking enforcing **cross-entity shared-room & combinable-hall** half-open overlap guard (`D2`).
    pub fn create_banquet_booking(
        &mut self,
        company_id: CompanyId,
        spec: &NewBanquetBooking,
    ) -> Result<BanquetBookingRow, StoreError> {
        let state = normalize_banquet_state(&spec.state)?;
        if spec.occ_from.trim().is_empty()
            || spec.occ_until.trim().is_empty()
            || spec.occ_until <= spec.occ_from
        {
            return Err(StoreError::Integrity(
                "Invalid occupancy window: end time must be strictly after start time".to_owned(),
            ));
        }
        let space_key = shared_space_key(&spec.venue_name, &spec.room_name);
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if is_blocking_banquet_state(state)
            && let Some((owner_co, ctitle, cfrom, cuntil, cstate)) = find_banquet_room_conflict(
                &tx,
                None,
                &spec.venue_name,
                &spec.room_name,
                &spec.occ_from,
                &spec.occ_until,
            )?
        {
            return Err(StoreError::Conflict(format!(
                "Shared room conflict in {} / {} (company #{owner_co}): overlaps '{ctitle}' ({cfrom} – {cuntil}, {cstate})",
                spec.venue_name, spec.room_name
            )));
        }
        let event_start = if spec.event_start.trim().is_empty() {
            spec.occ_from.clone()
        } else {
            spec.event_start.clone()
        };
        let event_end = if spec.event_end.trim().is_empty() {
            spec.occ_until.clone()
        } else {
            spec.event_end.clone()
        };
        if event_end <= event_start || event_start < spec.occ_from || event_end > spec.occ_until {
            return Err(StoreError::Integrity(
                "Guest event window must have event_start < event_end and stay inside setup/teardown occupancy".to_owned(),
            ));
        }
        let event_type = if spec.event_type.trim().is_empty() {
            "Event"
        } else {
            spec.event_type.as_str()
        };
        let option_expires_at = spec.option_expires_at.trim().to_owned();
        tx.execute(
            "INSERT INTO banquet_bookings
             (company_id, shared_space_key, venue_name, room_name, title, contact_id, opportunity_id, contact_name,
              event_type, guests, occ_from, occ_until, event_start, event_end, state, option_expires_at, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                to_i64(company_id)?,
                space_key,
                spec.venue_name,
                spec.room_name,
                spec.title,
                spec.contact_id.map(to_i64).transpose()?,
                spec.opportunity_id.map(to_i64).transpose()?,
                spec.contact_name,
                event_type,
                to_i64(spec.guests)?,
                spec.occ_from,
                spec.occ_until,
                event_start,
                event_end,
                state,
                option_expires_at,
                spec.notes,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "banquet.create|id={id}|co={company_id}|room={}/{}|{}..{}|state={state}",
            spec.venue_name, spec.room_name, spec.occ_from, spec.occ_until
        );
        signer.append_tx(&tx, "banquet.create", audit.as_bytes())?;
        tx.commit()?;
        Ok(BanquetBookingRow {
            id,
            company_id,
            venue_name: spec.venue_name.clone(),
            room_name: spec.room_name.clone(),
            title: spec.title.clone(),
            contact_id: spec.contact_id,
            opportunity_id: spec.opportunity_id,
            contact_name: spec.contact_name.clone(),
            event_type: event_type.to_owned(),
            guests: spec.guests,
            occ_from: spec.occ_from.clone(),
            occ_until: spec.occ_until.clone(),
            event_start,
            event_end,
            state: state.to_owned(),
            option_expires_at,
            notes: spec.notes.clone(),
            created_at: now,
        })
    }

    pub fn transition_banquet_booking(
        &mut self,
        company_id: CompanyId,
        booking_id: u64,
        next_state_raw: &str,
    ) -> Result<BanquetBookingRow, StoreError> {
        let next_state = normalize_banquet_state(next_state_raw)?;
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let cur: Option<(String, String, String, String, String)> = tx
            .query_row(
                "SELECT venue_name, room_name, occ_from, occ_until, title
                 FROM banquet_bookings WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(booking_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((venue, room, occ_from, occ_until, title)) = cur else {
            return Err(StoreError::NotFound(format!("banquet booking {booking_id}")));
        };
        if is_blocking_banquet_state(next_state)
            && let Some((owner_co, ctitle, cfrom, cuntil, _)) = find_banquet_room_conflict(
                &tx,
                Some(to_i64(booking_id)?),
                &venue,
                &room,
                &occ_from,
                &occ_until,
            )?
        {
            return Err(StoreError::Conflict(format!(
                "Cannot set '{title}' to {next_state}: overlaps '{ctitle}' ({cfrom} – {cuntil}, company #{owner_co}) in {venue} / {room}"
            )));
        }
        tx.execute(
            "UPDATE banquet_bookings SET state = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next_state, to_i64(company_id)?, to_i64(booking_id)?],
        )?;
        let audit = format!("banquet.state|id={booking_id}|state={next_state}");
        signer.append_tx(&tx, "banquet.state", audit.as_bytes())?;
        tx.commit()?;
        let all = self.list_banquet_bookings(company_id)?;
        all.into_iter()
            .find(|b| b.id == booking_id)
            .ok_or_else(|| StoreError::NotFound(format!("banquet booking {booking_id}")))
    }

    pub fn list_banquet_bookings(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<BanquetBookingRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, room_name, title, contact_id, opportunity_id, contact_name,
                    event_type, guests, occ_from, occ_until, event_start, event_end, state,
                    COALESCE(option_expires_at, ''), notes, created_at
             FROM banquet_bookings
             WHERE company_id = ?1 AND occ_from != ''
             ORDER BY occ_from ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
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
        for item in rows {
            let (
                id, venue_name, room_name, title, contact_id, opportunity_id, contact_name,
                event_type, guests, occ_from, occ_until, event_start, event_end, state,
                option_expires_at, notes, created_at,
            ) = item?;
            out.push(BanquetBookingRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                room_name,
                title,
                contact_id: contact_id.map(to_u64).transpose()?,
                opportunity_id: opportunity_id.map(to_u64).transpose()?,
                contact_name,
                event_type,
                guests: to_u64(guests)?,
                occ_from,
                occ_until,
                event_start,
                event_end,
                state,
                option_expires_at,
                notes,
                created_at,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::banquet_rooms_conflict;

    #[test]
    fn combinable_halls_block_parent_and_child_rooms() {
        assert!(banquet_rooms_conflict("Palais + Galerie", "Palais"));
        assert!(banquet_rooms_conflict("Galerie", "Palais + Galerie"));
        assert!(banquet_rooms_conflict("Seesaal", "Seesaal"));
        assert!(!banquet_rooms_conflict("Palais", "Kleiner Saal"));
    }
}

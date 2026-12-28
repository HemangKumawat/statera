//! Phase 33 (`v0.17.0`) Lossless Banquet Events Batch Migrator:
//! - Idempotent on `(company_id, source_model, source_id)` (updates existing row instead of duplicating)
//! - Upserts and links real `crm_contacts.id` without duplicating email-less contacts
//! - Resolves multi-room `parent_va_number` -> `parent_event_id` links across batch & existing DB rows
//! - Imports historical (`abgeschlossen`) & cancelled (`storniert`) records without active-room overlap conflicts
//! - Persists all extended BEO, deposit, contract deadline, and portal-clawback fields.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;

use crate::bridges::pms_banquet_parsers::{normalize_migration_state, normalize_window};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::{NewBanquetBooking, UpdateBanquetExtended, evaluate_portal_clawback_warning};
use crate::slice10::UpdateBookingFields;

pub use crate::bridges::pms_banquet_parsers::{
    BanquetMigrationRecord, parse_banquet_schedule_xlsx, parse_pms_banquet_csv,
    parse_pms_banquet_json,
};

/// Summary report returned by `StateraDb::migrate_banquet_events_batch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BanquetMigrationReport {
    pub source_model: String,
    pub total_records: u64,
    pub created: u64,
    pub updated: u64,
    pub contacts_linked: u64,
    pub sub_functions_linked: u64,
    pub booking_ids: Vec<u64>,
    pub warnings: Vec<String>,
}

impl StateraDb {
    fn resolve_migration_contact(
        &mut self,
        company_id: CompanyId,
        name: &str,
        email: &str,
        phone: &str,
        source_model: &str,
    ) -> Result<Option<u64>, StoreError> {
        let (nm, em, ph) = (name.trim(), email.trim(), phone.trim());
        if nm.is_empty() && em.is_empty() && ph.is_empty() {
            return Ok(None);
        }
        if em.is_empty() && ph.is_empty() {
            let existing: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM crm_contacts WHERE company_id = ?1 AND LOWER(TRIM(name)) = LOWER(TRIM(?2)) LIMIT 1",
                    params![to_i64(company_id)?, nm],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                return Ok(Some(to_u64(id)?));
            }
        }
        let eff_name = if nm.is_empty() { if em.is_empty() { ph } else { em } } else { nm };
        let row = self.upsert_crm_contact(company_id, eff_name, em, ph, source_model, None)?;
        Ok(Some(row.id))
    }

    /// Idempotently migrate a batch of legacy PMS / Excel banquet events into `banquet_bookings`:
    /// - Deduplicates & updates on `(company_id, source_model, source_id)`
    /// - Links real `crm_contacts.id`, resolves multi-room `parent_va_number -> parent_event_id`
    /// - Imports historical (`abgeschlossen`) & cancelled (`storniert`) rows without active overlap conflicts
    /// - Persists all extended BEO, deposit, contract deadline, and portal-clawback fields.
    pub fn migrate_banquet_events_batch(
        &mut self,
        company_id: CompanyId,
        source_model: &str,
        records: &[BanquetMigrationRecord],
    ) -> Result<BanquetMigrationReport, StoreError> {
        let src_model = if source_model.trim().is_empty() { "pms_banquet" } else { source_model.trim() };
        let (mut created, mut updated, mut contacts_linked, mut sub_functions_linked) = (0_u64, 0_u64, 0_u64, 0_u64);
        let mut booking_ids = Vec::with_capacity(records.len());
        let mut warnings = Vec::new();
        let mut seen_source_ids: BTreeSet<String> = BTreeSet::new();
        let mut va_index: BTreeMap<String, u64> = BTreeMap::new();
        let mut pending_parents: Vec<(u64, String)> = Vec::new();

        for existing in self.list_banquet_bookings(company_id)? {
            let va_k = existing.ext.va_number.trim().to_ascii_lowercase();
            if !va_k.is_empty() && existing.ext.parent_event_id.is_none() {
                va_index.entry(va_k).or_insert(existing.id);
            }
        }

        for rec in records {
            let venue = if rec.venue_name.trim().is_empty() { "Main Venue" } else { rec.venue_name.trim() };
            let room = if rec.room_name.trim().is_empty() { "Main Hall" } else { rec.room_name.trim() };
            let title = if rec.title.trim().is_empty() { "Migrated Event" } else { rec.title.trim() };
            let (occ_from, occ_until, event_start, event_end) = normalize_window(rec)?;
            let state = normalize_migration_state(&rec.state);
            let va_trim = rec.va_number.trim();
            let parent_va_trim = rec.parent_va_number.trim();
            let slot_hash = sha3_256_hex(format!("{venue}|{room}|{occ_from}|{occ_until}|{title}|{}", rec.contact_name.trim()).as_bytes());
            let source_id = if !va_trim.is_empty() && !va_trim.eq_ignore_ascii_case(parent_va_trim) && !seen_source_ids.contains(va_trim) {
                va_trim.to_owned()
            } else if !va_trim.is_empty() {
                format!("{va_trim}::{}", &slot_hash[..8])
            } else {
                format!("hash-{}", &slot_hash[..16])
            };
            seen_source_ids.insert(source_id.clone());

            let contact_id = self.resolve_migration_contact(company_id, &rec.contact_name, &rec.contact_email, &rec.contact_phone, src_model)?;
            if contact_id.is_some() { contacts_linked += 1; }
            let eff_contact_name = if rec.contact_name.trim().is_empty() { rec.contact_email.trim() } else { rec.contact_name.trim() };
            let eff_type = if rec.event_type.trim().is_empty() { "Event" } else { rec.event_type.trim() };

            let booking_id = if let Some(existing_id) = self.find_banquet_by_source(company_id, src_model, &source_id)? {
                let _ = self.update_banquet_booking(
                    company_id,
                    existing_id,
                    &UpdateBookingFields {
                        venue_name: venue.to_owned(), room_name: room.to_owned(), title: title.to_owned(),
                        contact_name: eff_contact_name.to_owned(), event_type: eff_type.to_owned(),
                        guests: rec.guests, occ_from, occ_until, event_start, event_end,
                        state: state.to_owned(), option_expires_at: String::new(), notes: rec.notes.clone(),
                    },
                )?;
                if let Some(cid) = contact_id {
                    self.conn_ref().execute(
                        "UPDATE banquet_bookings SET contact_id = ?1 WHERE company_id = ?2 AND id = ?3",
                        params![to_i64(cid)?, to_i64(company_id)?, to_i64(existing_id)?],
                    )?;
                }
                updated += 1;
                existing_id
            } else {
                let row = self.create_banquet_booking(
                    company_id,
                    &NewBanquetBooking {
                        venue_name: venue.to_owned(), room_name: room.to_owned(), title: title.to_owned(),
                        contact_id, opportunity_id: None, contact_name: eff_contact_name.to_owned(),
                        event_type: eff_type.to_owned(), guests: rec.guests, occ_from, occ_until,
                        event_start, event_end, state: state.to_owned(),
                        option_expires_at: String::new(), notes: rec.notes.clone(),
                    },
                )?;
                self.conn_ref().execute(
                    "UPDATE banquet_bookings SET source_model = ?1, source_id = ?2 WHERE company_id = ?3 AND id = ?4",
                    params![src_model, source_id, to_i64(company_id)?, to_i64(row.id)?],
                )?;
                created += 1;
                row.id
            };

            let eff_va = if va_trim.is_empty() { format!("VA-{booking_id}") } else { va_trim.to_owned() };
            let clawback = evaluate_portal_clawback_warning(&rec.lead_portal_source, &rec.notes);
            let _ = self.update_banquet_extended(
                company_id,
                booking_id,
                &UpdateBanquetExtended {
                    va_number: Some(eff_va.clone()),
                    seating_style: (!rec.seating_style.trim().is_empty()).then(|| rec.seating_style.trim().to_owned()),
                    run_of_show_json: (!rec.run_of_show_json.trim().is_empty()).then(|| rec.run_of_show_json.clone()),
                    menu_spec_json: (!rec.menu_spec_json.trim().is_empty()).then(|| rec.menu_spec_json.clone()),
                    av_equipment_json: (!rec.av_equipment_json.trim().is_empty()).then(|| rec.av_equipment_json.clone()),
                    deposit_minor: (rec.deposit_minor > 0).then_some(rec.deposit_minor),
                    deposit_due_date: (!rec.deposit_due_date.trim().is_empty()).then(|| rec.deposit_due_date.trim().to_owned()),
                    deposit_paid_at: (!rec.deposit_paid_at.trim().is_empty()).then(|| rec.deposit_paid_at.trim().to_owned()),
                    deposit_payment_method: (!rec.deposit_payment_method.trim().is_empty()).then(|| rec.deposit_payment_method.trim().to_owned()),
                    cancel_free_until: (!rec.cancel_free_until.trim().is_empty()).then(|| rec.cancel_free_until.trim().to_owned()),
                    headcount_deadline: (!rec.headcount_deadline.trim().is_empty()).then(|| rec.headcount_deadline.trim().to_owned()),
                    lead_portal_source: (!rec.lead_portal_source.trim().is_empty()).then(|| rec.lead_portal_source.trim().to_owned()),
                    portal_clawback_warning: (!clawback.is_empty()).then_some(clawback),
                    ..UpdateBanquetExtended::default()
                },
            )?;
            if parent_va_trim.is_empty() {
                va_index.entry(eff_va.to_ascii_lowercase()).or_insert(booking_id);
            } else {
                pending_parents.push((booking_id, parent_va_trim.to_owned()));
            }
            booking_ids.push(booking_id);
        }

        for (child_id, parent_va) in pending_parents {
            if let Some(&parent_id) = va_index.get(&parent_va.to_ascii_lowercase()) && parent_id != child_id {
                let _ = self.update_banquet_extended(
                    company_id,
                    child_id,
                    &UpdateBanquetExtended { parent_event_id: Some(Some(parent_id)), ..UpdateBanquetExtended::default() },
                )?;
                sub_functions_linked += 1;
            } else {
                warnings.push(format!("Booking #{child_id}: parent_va_number '{parent_va}' not found"));
            }
        }

        Ok(BanquetMigrationReport {
            source_model: src_model.to_owned(),
            total_records: u64::try_from(records.len()).unwrap_or(0),
            created,
            updated,
            contacts_linked,
            sub_functions_linked,
            booking_ids,
            warnings,
        })
    }
}

//! Operational DSGVO Art. 17 erasure, persisted statutory legal holds,
//! `GoBD` / BEG IV (§ 147 AO) 8-year fiscal retention gating, and applicant retention purge.

use chrono::{NaiveDate, Utc};
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::crm_parity::{ErasureOutcome, RetentionClass, evaluate_hard_delete};

use crate::db::{StateraDb, StoreError, to_i64};

pub(super) const SHRED: &str = "[DSGVO-ART17-SHREDDED]";

pub(super) fn effective_contact_name(name: &str) -> &str {
    let t = name.trim();
    if t.is_empty() || t == SHRED || t == "[ERASED-DSGVO-ART17]" { "" } else { t }
}

pub(super) fn effective_doc_retention_years(yrs: i64) -> (i64, RetentionClass) {
    if yrs >= 10 { (10, RetentionClass::Books10y) }
    else if yrs >= 8 { (8, RetentionClass::Voucher8yBegIv) }
    else if yrs >= 6 { (6, RetentionClass::Letter6y) }
    else { (yrs.max(2), RetentionClass::General2y) }
}

pub(super) fn parse_year_str(s: &str) -> Option<i32> {
    s.trim().get(0..4)?.parse::<i32>().ok().filter(|&y| (1970..=2200).contains(&y))
}

impl StateraDb {
    /// Persist or release a statutory legal hold on a CRM contact (`Art. 17 Abs. 3 lit. e DSGVO`) with signed audit trail.
    pub fn set_contact_legal_hold(&mut self, company_id: CompanyId, contact_id: u64, legal_hold: bool, actor_email: &str) -> Result<(), StoreError> {
        self.run_atomic_tx("dsgvo_set_legal_hold", |db| {
            let n = db.conn.execute(
                "UPDATE crm_contacts SET legal_hold = ?1 WHERE company_id = ?2 AND id = ?3",
                params![i64::from(legal_hold), to_i64(company_id)?, to_i64(contact_id)?],
            )?;
            if n == 0 { return Err(StoreError::NotFound(format!("contact #{contact_id}"))); }
            db.record_audit_event("dsgvo.art17.legal_hold", &format!("c={company_id}|cid={contact_id}|hold={legal_hold}|actor={actor_email}"))?;
            Ok(())
        })
    }

    /// Purge/crypto-shred non-hired applicants past their 6-month DSGVO retention date (audit-sealed).
    /// Strictly validates `today_yyyy_mm_dd` as `YYYY-MM-DD` and refuses future cutoff dates.
    pub fn purge_expired_applicants(
        &mut self,
        company_id: CompanyId,
        today_yyyy_mm_dd: &str,
    ) -> Result<u64, StoreError> {
        let cutoff = today_yyyy_mm_dd.trim();
        let parsed = NaiveDate::parse_from_str(cutoff, "%Y-%m-%d").map_err(|_| {
            StoreError::Integrity(format!(
                "invalid as_of_date '{cutoff}': expected strict YYYY-MM-DD"
            ))
        })?;
        let canonical = parsed.format("%Y-%m-%d").to_string();
        if cutoff.len() != 10 || canonical != cutoff {
            return Err(StoreError::Integrity(format!(
                "invalid as_of_date '{cutoff}': expected zero-padded YYYY-MM-DD"
            )));
        }
        let today = crate::slice9::berlin_now().date_naive();
        if parsed > today {
            return Err(StoreError::Forbidden(format!(
                "refusing DSGVO applicant purge with future cutoff date '{canonical}' (today is {today})"
            )));
        }
        self.run_atomic_tx("dsgvo_purge_applicants", |db| {
            let changed = db.conn.execute(
                "UPDATE recruitment_applicants
                 SET full_name = '[DSGVO-SHREDDED]', email_lower = '', shredded = 1
                 WHERE company_id = ?1 AND shredded = 0 AND LOWER(stage) != 'hired' AND purge_after_date <= ?2",
                params![to_i64(company_id)?, canonical],
            )?;
            let n = u64::try_from(changed).unwrap_or(0);
            db.record_audit_event(
                "dsgvo.applicants.purge",
                &format!("c={company_id}|cutoff={canonical}|purged={n}"),
            )?;
            Ok(n)
        })
    }

    /// BEG IV-safe DSGVO Art. 17 Contact PII Crypto-Shredding across all linked tables.
    pub fn crypto_shred_contact_pii(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
    ) -> Result<(), StoreError> {
        let _ = self.execute_dsgvo_contact_erasure(company_id, contact_id, false, false, "system")?;
        Ok(())
    }

    /// Operational DSGVO Art. 17 erasure gate enforcing persisted/request legal holds & GoBD/BEG IV retention (`§ 147 AO`):
    /// - Refuses with a signed audit entry if persisted `crm_contacts.legal_hold == 1` OR `input_legal_hold == true`.
    /// - Computes `§ 147 Abs. 3-4 AO` retention age from the LATEST linked fiscal record across
    ///   `banquet_bookings`, `crm_opportunities`, `sales_orders`, `voucher_orders`, and `delivery_orders`.
    /// - Blocks `hard_delete` while statutory retention is active (`BlockedActiveRetention`).
    /// - Otherwise atomically shreds PII across all linked tables while keeping ledger totals intact,
    ///   hard-deleting the contact row ONLY when `request_hard_delete == true` and retention permits.
    pub fn execute_dsgvo_contact_erasure(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        request_hard_delete: bool,
        input_legal_hold: bool,
        actor_email: &str,
    ) -> Result<(ErasureOutcome, usize), StoreError> {
        let (comp_i, contact_i) = (to_i64(company_id)?, to_i64(contact_id)?);
        let res = self.run_atomic_tx("dsgvo_contact_erasure", |db| {
            let pre_row: Option<(String, String, String, String, i64, i64)> = db
                .conn
                .query_row(
                    "SELECT name, email_lower, phone_e164, created_at, COALESCE(legal_hold, 0), COALESCE(fiscal_retention_until_year, 0)
                     FROM crm_contacts WHERE company_id = ?1 AND id = ?2",
                    params![comp_i, contact_i],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .optional()?;
            let Some((orig_name, orig_email, orig_phone, created_at, db_hold, persisted_until_year)) = pre_row else {
                return Err(StoreError::NotFound(format!("contact #{contact_id}")));
            };
            if input_legal_hold || db_hold != 0 {
                db.record_audit_event(
                    "dsgvo.art17.legal_hold_blocked",
                    &format!(
                        "c={company_id}|cid={contact_id}|db_hold={}|req_hold={input_legal_hold}|actor={actor_email}",
                        db_hold != 0
                    ),
                )?;
                return Ok(None);
            }
            let em = orig_email.trim();
            let ph = orig_phone.trim();
            let nm = orig_name.trim();
            let (fiscal_links, computed_until, max_ret_class) = db.fiscal_retention_summary(comp_i, contact_i, em, ph, nm, &created_at)?;
            let now_year: i32 = crate::slice9::berlin_today_ymd().0;
            let effective_until = persisted_until_year.max(computed_until);
            if effective_until > persisted_until_year {
                db.conn.execute(
                    "UPDATE crm_contacts SET fiscal_retention_until_year = ?1 WHERE company_id = ?2 AND id = ?3",
                    params![effective_until, comp_i, contact_i],
                )?;
            }
            let effective_fiscal = fiscal_links > 0 || effective_until > 0;
            let class_years: i64 = match max_ret_class {
                RetentionClass::Books10y => 10,
                RetentionClass::Voucher8yBegIv => 8,
                RetentionClass::Letter6y => 6,
                RetentionClass::General2y => 2,
            };
            // § 147 Abs. 4 AO: retention runs until end of calendar year `effective_until`;
            // subtract exact `class_years` (never `.max(6)`) so age_years >= class_years <=> now_year > effective_until!
            let eff_latest_year = if effective_until > 0 {
                i32::try_from(effective_until - class_years).unwrap_or(now_year)
            } else {
                now_year
            };
            let age_years = u64::try_from((now_year - eff_latest_year - 1).max(0)).unwrap_or(0);
            let retention_dec = if effective_fiscal {
                evaluate_hard_delete(max_ret_class, age_years)
            } else {
                ErasureOutcome::HardDeleted
            };
            let active_gobd_retention = effective_fiscal && retention_dec == ErasureOutcome::BlockedActiveRetention;
            if request_hard_delete && active_gobd_retention {
                db.record_audit_event(
                    "dsgvo.art17.blocked",
                    &format!("c={company_id}|cid={contact_id}|fiscal_links={fiscal_links}|until={effective_until}|age_y={age_years}|actor={actor_email}"),
                )?;
                return Ok(Some((ErasureOutcome::BlockedActiveRetention, 0, Vec::new())));
            }
            let (mut touched, pending_unlinks) = db.shred_contact_linked_tables(comp_i, contact_i, em, ph, nm, active_gobd_retention, now_year)?;
            let outcome = if request_hard_delete && retention_dec == ErasureOutcome::HardDeleted {
                touched += db.hard_delete_contact_row(comp_i, contact_i)?;
                ErasureOutcome::HardDeleted
            } else {
                ErasureOutcome::CryptoShreddedPiiOnly
            };
            db.record_audit_event(
                "dsgvo.art17.erase",
                &format!(
                    "c={company_id}|cid={contact_id}|outcome={}|gobd_retained={active_gobd_retention}|rows={touched}|actor={actor_email}",
                    outcome.as_str()
                ),
            )?;
            Ok(Some((outcome, touched, pending_unlinks)))
        })?;
        let (outcome, touched, pending_unlinks) = res.ok_or_else(|| {
            StoreError::Forbidden(
                "DSGVO Art. 17 erasure blocked by active statutory legal hold (Art. 17 Abs. 3 lit. e DSGVO)"
                    .to_owned(),
            )
        })?;
        // Unlink expired doc_vault disk artifacts STRICTLY AFTER SQLite COMMIT with symlink + canonical-root containment checks.
        let mut unlink_errs = Vec::new();
        for (root, full) in pending_unlinks {
            match super::dsgvo_links::verify_vault_unlink_target(&root, &full) {
                Ok(true) => match std::fs::remove_file(&full) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        eprintln!("[statera][DSGVO_ERASE_ALERT] failed to unlink erased doc_vault file {}: {e}", full.display());
                        unlink_errs.push(format!("{}: {e}", full.display()));
                    }
                },
                Ok(false) => {}
                Err(e) => {
                    eprintln!("[statera][DSGVO_ERASE_ALERT] blocked unsafe doc_vault unlink {}: {e}", full.display());
                    unlink_errs.push(format!("{}: {e}", full.display()));
                }
            }
        }
        if !unlink_errs.is_empty() {
            return Err(StoreError::Io(format!(
                "DSGVO Art. 17 SQLite rows shredded, but doc_vault disk unlink failed: {}",
                unlink_errs.join("; ")
            )));
        }
        Ok((outcome, touched))
    }

    fn fiscal_retention_summary(
        &self,
        comp_i: i64,
        contact_i: i64,
        email: &str,
        phone: &str,
        name: &str,
        _contact_created_at: &str,
    ) -> Result<(i64, i64, RetentionClass), StoreError> {
        let fallback_year: i32 = crate::slice9::berlin_today_ymd().0;
        let eff_name = effective_contact_name(name);
        let mut total = 0_i64;
        let mut max_until = 0_i64;
        let mut max_class = RetentionClass::Voucher8yBegIv;
        let cls_yrs = |c: RetentionClass| match c {
            RetentionClass::Books10y => 10_i64,
            RetentionClass::Voucher8yBegIv => 8,
            RetentionClass::Letter6y => 6,
            RetentionClass::General2y => 2,
        };
        let mut bump = |cnt: i64, max_ts: Option<String>, yrs: i64, cls: RetentionClass| {
            if cnt > 0 {
                total += cnt;
                let y = max_ts.as_deref().and_then(parse_year_str).unwrap_or(fallback_year);
                let until = i64::from(y) + yrs;
                // Strict tie-break: never let a shorter class (e.g., General2y) overwrite a stricter class (Voucher8y/Books10y).
                if until > max_until || (until == max_until && cls_yrs(cls) > cls_yrs(max_class)) {
                    max_until = until;
                    max_class = cls;
                }
            }
        };
        let (cnt_b, max_b): (i64, Option<String>) = self.conn.query_row(
            "SELECT COUNT(*), MAX(created_at) FROM banquet_bookings WHERE company_id = ?1 AND (
                 contact_id = ?2
                 OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2)
                 OR (?3 != '' AND contact_id IS NULL AND LOWER(contact_name) = LOWER(?3))
             )",
            params![comp_i, contact_i, eff_name], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        bump(cnt_b, max_b, 8, RetentionClass::Voucher8yBegIv);
        let (cnt_o, max_o): (i64, Option<String>) = self.conn.query_row(
            "SELECT COUNT(*), MAX(COALESCE(s.created_at, o.created_at))
             FROM crm_opportunities o LEFT JOIN sales_orders s ON s.id = o.converted_order_id AND s.company_id = o.company_id
             WHERE o.company_id = ?1 AND o.contact_id = ?2 AND o.converted_order_id IS NOT NULL",
            params![comp_i, contact_i], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        bump(cnt_o, max_o, 8, RetentionClass::Voucher8yBegIv);
        let (cnt_sr_opp, max_sr_opp): (i64, Option<String>) = self.conn.query_row(
            "SELECT COUNT(*), MAX(COALESCE(NULLIF(signed_at, ''), created_at)) FROM sign_requests
             WHERE company_id = ?1 AND (
                 opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2)
                 OR (?3 != '' AND LOWER(signer_email) = LOWER(?3))
             )",
            params![comp_i, contact_i, email], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        bump(cnt_sr_opp, max_sr_opp, 6, RetentionClass::Letter6y);
        if !eff_name.is_empty() {
            let (cnt_gv, max_gv): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM gift_vouchers WHERE company_id = ?1 AND LOWER(recipient_name) = LOWER(?2)",
                params![comp_i, eff_name], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_gv, max_gv, 8, RetentionClass::Voucher8yBegIv);
            let (cnt_zpp, max_zpp): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(issued_at) FROM ngo_zpp_packets WHERE company_id = ?1 AND LOWER(participant_name) = LOWER(?2)",
                params![comp_i, eff_name], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_zpp, max_zpp, 8, RetentionClass::Voucher8yBegIv);
        }
        if !email.is_empty() {
            let (cnt_s, max_s): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM sales_orders WHERE company_id = ?1 AND LOWER(buyer_email) = LOWER(?2)",
                params![comp_i, email], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_s, max_s, 8, RetentionClass::Voucher8yBegIv);
            let (cnt_v, max_v): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM voucher_orders WHERE company_id = ?1 AND (LOWER(buyer_email) = LOWER(?2) OR LOWER(recipient_email) = LOWER(?2))",
                params![comp_i, email], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_v, max_v, 8, RetentionClass::Voucher8yBegIv);
            let (cnt_n, max_n): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM ngo_donations WHERE company_id = ?1 AND LOWER(donor_email) = LOWER(?2)",
                params![comp_i, email], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_n, max_n, 8, RetentionClass::Voucher8yBegIv);
            let (cnt_et, max_et): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM event_tickets WHERE company_id = ?1 AND LOWER(buyer_email) = LOWER(?2)",
                params![comp_i, email], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_et, max_et, 8, RetentionClass::Voucher8yBegIv);
            let (cnt_wdr, max_wdr): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM electronic_withdrawals WHERE company_id = ?1 AND LOWER(consumer_email) = LOWER(?2)",
                params![comp_i, email], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_wdr, max_wdr, 6, RetentionClass::Letter6y);
        }
        if !phone.is_empty() {
            let (cnt_d, max_d): (i64, Option<String>) = self.conn.query_row(
                "SELECT COUNT(*), MAX(created_at) FROM delivery_orders WHERE company_id = ?1 AND customer_phone = ?2",
                params![comp_i, phone], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            bump(cnt_d, max_d, 8, RetentionClass::Voucher8yBegIv);
        }
        // Locked GoBD documents in doc_vault (match raw + sanitize_slug(28) + sign_requests.vault_doc_id; per-row retention math).
        let name_slug = if eff_name.is_empty() { String::new() } else { statera_core::docvault::sanitize_slug(eff_name, 28) };
        let email_slug = if email.is_empty() { String::new() } else { statera_core::docvault::sanitize_slug(email, 28) };
        {
            let mut st = self.conn.prepare(
                "SELECT COALESCE(NULLIF(doc_date, ''), created_at), retention_years
                 FROM doc_vault WHERE company_id = ?1 AND gobd_locked = 1 AND (
                     id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'doc_vault')
                     OR id IN (SELECT doc_vault_id FROM crm_inbox_messages WHERE company_id = ?1 AND contact_id = ?2 AND doc_vault_id IS NOT NULL)
                     OR id IN (SELECT vault_doc_id FROM sign_requests WHERE company_id = ?1 AND vault_doc_id IS NOT NULL AND ((?3 != '' AND LOWER(signer_email) = LOWER(?3)) OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2) OR id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sign_requests')))
                     OR (?3 != '' AND LOWER(counterparty) = LOWER(?3))
                     OR (?4 != '' AND LOWER(counterparty) = LOWER(?4))
                     OR (?5 != '' AND LOWER(counterparty) = LOWER(?5))
                     OR (?6 != '' AND LOWER(counterparty) = LOWER(?6))
                 )",
            )?;
            let rows = st.query_map(params![comp_i, contact_i, email, eff_name, email_slug, name_slug], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (ts, yrs) = row?;
                let (eff_y, cls) = effective_doc_retention_years(yrs);
                bump(1, Some(ts), eff_y, cls);
            }
        }
        Ok((total, max_until, max_class))
    }

    #[expect(clippy::too_many_arguments, reason = "erasure pass needs company, contact, normalized identifiers, retention flag, and year")]
    fn shred_contact_linked_tables(
        &self,
        comp_i: i64,
        contact_i: i64,
        email: &str,
        phone: &str,
        name: &str,
        active_gobd_retention: bool,
        now_year: i32,
    ) -> Result<(usize, Vec<(std::path::PathBuf, std::path::PathBuf)>), StoreError> {
        let mut n = 0_usize;
        // Record zero-PII integer row IDs BEFORE clearing crm_contacts so Pass 2 after GoBD expiry never orphans PII.
        self.snapshot_pending_erasure_links(comp_i, contact_i, email, phone, name)?;
        let now_s = Utc::now().to_rfc3339();
        n += self.conn.execute(
            "UPDATE crm_contacts
             SET name = ?3, email_lower = '', phone_e164 = '', vat_id = '', tax_number = '',
                 peppol_id = '', company_name = '', notes = '', dietary_notes = '',
                 tags_json = '[]', custom_fields_json = '{}', erased_at = ?4,
                 global_dnd = 1, email_dnd = 'permanent', sms_dnd = 'permanent', whatsapp_dnd = 'permanent'
             WHERE company_id = ?1 AND id = ?2",
            params![comp_i, contact_i, SHRED, now_s],
        )?;
        n += self.conn.execute(
            "UPDATE outbox_jobs
             SET destination = '', subject = ?3, payload_json = '{}', last_error = '',
                 status = CASE WHEN status IN ('pending', 'retrying', 'safe_draft') THEN 'cancelled_erased' ELSE status END
             WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND LOWER(destination) = LOWER(?4)) OR (?5 != '' AND destination = ?5))",
            params![comp_i, contact_i, SHRED, email, phone],
        )?;
        n += self.conn.execute("DELETE FROM crm_contact_click_ids WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM crm_attribution WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("UPDATE crm_link_clicks SET attribution_json = '{}' WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM crm_inbox_inline_media WHERE company_id = ?1 AND message_id IN (SELECT id FROM crm_inbox_messages WHERE company_id = ?1 AND contact_id = ?2)", params![comp_i, contact_i])?;
        n += self.conn.execute("UPDATE crm_inbox_messages SET body = ?3, body_html = '', subject = ?3, cc_addresses = '', thread_key = 'erased', in_reply_to = '', external_ref = '' WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i, SHRED])?;
        n += self.conn.execute(
            "UPDATE transport_outbox
             SET destination = '', recipient = ?3, subject = ?3, body = ?3, payload_json = '{}',
                 email_sha256 = '', phone_sha256 = '', click_id = ''
             WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND (LOWER(destination) = LOWER(?4) OR LOWER(recipient) = LOWER(?4))) OR (?5 != '' AND (destination = ?5 OR recipient = ?5)))",
            params![comp_i, contact_i, SHRED, email, phone],
        )?;
        n += self.conn.execute("UPDATE crm_opportunities SET title = ?3, lost_reason = '' WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i, SHRED])?;
        n += self.conn.execute("UPDATE crm_consent SET evidence = ?3 WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i, SHRED])?;
        let eff_name = effective_contact_name(name);
        n += self.conn.execute(
            "UPDATE record_chatter SET body = ?3 WHERE company_id = ?1 AND (
                (record_type = 'contact' AND record_id = ?2)
                OR (record_type IN ('opportunity', 'deal') AND record_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2))
                OR (record_type IN ('banquet', 'booking', 'banquet_booking') AND (
                    record_id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'banquet_bookings')
                    OR record_id IN (SELECT id FROM banquet_bookings WHERE company_id = ?1 AND (contact_id = ?2 OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2) OR (?5 != '' AND contact_id IS NULL AND LOWER(contact_name) = LOWER(?5))))
                ))
                OR (record_type IN ('order', 'sales_order') AND (
                    record_id IN (SELECT converted_order_id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2 AND converted_order_id IS NOT NULL)
                    OR record_id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sales_orders')
                    OR (?4 != '' AND record_id IN (SELECT id FROM sales_orders WHERE company_id = ?1 AND LOWER(buyer_email) = LOWER(?4)))
                ))
                OR (record_type IN ('ticket', 'support_ticket') AND record_id IN (SELECT id FROM support_tickets WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND LOWER(requester_email) = LOWER(?4)) OR session_id IN (SELECT id FROM support_sessions WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND (LOWER(visitor_email) = LOWER(?4) OR LOWER(otp_verified_email) = LOWER(?4))) OR (?6 != '' AND visitor_phone = ?6))))))
             )",
            params![comp_i, contact_i, SHRED, email, eff_name, phone],
        )?;
        n += self.conn.execute("UPDATE workflow_enrollments SET vars_json = '{}', trace_json = '[]', last_error = '' WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("UPDATE workflow_runs SET trace_json = '[]' WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute(
            "UPDATE omarchy_workflow_runs SET event_payload_json = '{}', actions_executed_json = '[]'
             WHERE company_id = ?1 AND (
                (json_valid(event_payload_json) AND json_extract(event_payload_json, '$.contact_id') = ?2)
                OR (json_valid(event_payload_json) AND json_extract(event_payload_json, '$.opportunity_id') IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2))
                OR (?3 != '' AND (INSTR(LOWER(event_payload_json), LOWER(?3)) > 0 OR INSTR(LOWER(actions_executed_json), LOWER(?3)) > 0))
                OR (?4 != '' AND (INSTR(event_payload_json, ?4) > 0 OR INSTR(actions_executed_json, ?4) > 0))
                OR (?5 != '' AND (INSTR(LOWER(event_payload_json), LOWER(?5)) > 0 OR INSTR(LOWER(actions_executed_json), LOWER(?5)) > 0))
             )",
            params![comp_i, contact_i, email, phone, eff_name],
        )?;
        n += self.conn.execute("UPDATE calm_mail_message_state SET sender_key = '' WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND LOWER(sender_key) = LOWER(?3)))", params![comp_i, contact_i, email])?;
        n += self.conn.execute("DELETE FROM meeting_chunks_fts WHERE rowid IN (SELECT id FROM meeting_chunks WHERE company_id = ?1 AND meeting_id IN (SELECT meeting_id FROM meeting_participants WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND LOWER(email_lower) = LOWER(?3)))))", params![comp_i, contact_i, email])?;
        n += self.conn.execute("UPDATE meeting_chunks SET chunk_text = ?4 WHERE company_id = ?1 AND meeting_id IN (SELECT meeting_id FROM meeting_participants WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND LOWER(email_lower) = LOWER(?3))))", params![comp_i, contact_i, email, SHRED])?;
        n += self.conn.execute("UPDATE meetings SET title = ?4, transcript = ?4, summary = ?4, decisions_json = '[]', topics_json = '[]', tags_json = '[]' WHERE company_id = ?1 AND id IN (SELECT meeting_id FROM meeting_participants WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND LOWER(email_lower) = LOWER(?3))))", params![comp_i, contact_i, email, SHRED])?;
        n += self.conn.execute("UPDATE meeting_scorecards SET coaching = '', hesitations_json = '[]' WHERE company_id = ?1 AND meeting_id IN (SELECT meeting_id FROM meeting_participants WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND LOWER(email_lower) = LOWER(?3))))", params![comp_i, contact_i, email])?;
        n += self.conn.execute("UPDATE meeting_promises SET owner_name = ?3, text = ?3 WHERE company_id = ?1 AND (contact_id = ?2 OR meeting_id IN (SELECT meeting_id FROM meeting_participants WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND LOWER(email_lower) = LOWER(?4)))))", params![comp_i, contact_i, SHRED, email])?;
        n += self.conn.execute("UPDATE meeting_participants SET display_name = ?3, email_lower = '' WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND LOWER(email_lower) = LOWER(?4)))", params![comp_i, contact_i, SHRED, email])?;
        n += self.conn.execute("UPDATE support_messages SET body = ?3 WHERE company_id = ?1 AND session_id IN (SELECT id FROM support_sessions WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND (LOWER(visitor_email) = LOWER(?4) OR LOWER(otp_verified_email) = LOWER(?4))) OR (?5 != '' AND visitor_phone = ?5)))", params![comp_i, contact_i, SHRED, email, phone])?;
        n += self.conn.execute("DELETE FROM support_unanswered WHERE company_id = ?1 AND session_id IN (SELECT id FROM support_sessions WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND (LOWER(visitor_email) = LOWER(?3) OR LOWER(otp_verified_email) = LOWER(?3))) OR (?4 != '' AND visitor_phone = ?4)))", params![comp_i, contact_i, email, phone])?;
        n += self.conn.execute("DELETE FROM support_otp_challenges WHERE company_id = ?1 AND ((?3 != '' AND LOWER(email_lower) = LOWER(?3)) OR session_id IN (SELECT id FROM support_sessions WHERE company_id = ?1 AND (contact_id = ?2 OR (?3 != '' AND (LOWER(visitor_email) = LOWER(?3) OR LOWER(otp_verified_email) = LOWER(?3))) OR (?4 != '' AND visitor_phone = ?4))) OR LOWER(email_lower) IN (SELECT LOWER(otp_verified_email) FROM support_sessions WHERE company_id = ?1 AND otp_verified_email != '' AND (contact_id = ?2 OR (?3 != '' AND (LOWER(visitor_email) = LOWER(?3) OR LOWER(otp_verified_email) = LOWER(?3))) OR (?4 != '' AND visitor_phone = ?4))))", params![comp_i, contact_i, email, phone])?;
        n += self.conn.execute("UPDATE support_ticket_replies SET author_name = ?3, body = ?3 WHERE company_id = ?1 AND ticket_id IN (SELECT id FROM support_tickets WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND LOWER(requester_email) = LOWER(?4)) OR session_id IN (SELECT id FROM support_sessions WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND (LOWER(visitor_email) = LOWER(?4) OR LOWER(otp_verified_email) = LOWER(?4))) OR (?5 != '' AND visitor_phone = ?5)))))", params![comp_i, contact_i, SHRED, email, phone])?;
        n += self.conn.execute("UPDATE support_tickets SET requester_name = ?3, requester_email = '', subject = ?3, body = ?3 WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND LOWER(requester_email) = LOWER(?4)) OR session_id IN (SELECT id FROM support_sessions WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND (LOWER(visitor_email) = LOWER(?4) OR LOWER(otp_verified_email) = LOWER(?4))) OR (?5 != '' AND visitor_phone = ?5))))", params![comp_i, contact_i, SHRED, email, phone])?;
        n += self.conn.execute("UPDATE support_sessions SET visitor_name = ?3, visitor_email = '', visitor_phone = '', otp_verified_email = '', escalation_reason = '' WHERE company_id = ?1 AND (contact_id = ?2 OR (?4 != '' AND (LOWER(visitor_email) = LOWER(?4) OR LOWER(otp_verified_email) = LOWER(?4))) OR (?5 != '' AND visitor_phone = ?5))", params![comp_i, contact_i, SHRED, email, phone])?;
        // Non-fiscal intake_items & operational logs (never mutate statutory vendor_bill/invoice/payroll records under GoBD retention)
        n += self.conn.execute("UPDATE intake_items SET title = ?3, summary = ?3, source_path = '', reasoning = '', raw_excerpt = '', proposed_payload_json = '{}' WHERE company_id = ?1 AND target_domain NOT IN ('vendor_bill', 'invoice', 'payroll') AND ((committed_entity_type = 'crm_contacts' AND committed_entity_id = ?2) OR (?4 != '' AND (INSTR(LOWER(proposed_payload_json), LOWER(?4)) > 0 OR INSTR(LOWER(raw_excerpt), LOWER(?4)) > 0)) OR (?5 != '' AND (INSTR(proposed_payload_json, ?5) > 0 OR INSTR(raw_excerpt, ?5) > 0)))", params![comp_i, contact_i, SHRED, email, phone])?;
        if !email.is_empty() {
            n += self.conn.execute("DELETE FROM calm_mail_sender_rules WHERE company_id = ?1 AND LOWER(sender_key) = LOWER(?2)", params![comp_i, email])?;
            n += self.conn.execute("DELETE FROM calm_mail_image_prefs WHERE company_id = ?1 AND LOWER(sender_key) = LOWER(?2)", params![comp_i, email])?;
            n += self.conn.execute("UPDATE dining_reviews SET guest_name = ?3, guest_email = '', comment = ?3, owner_reply = '' WHERE company_id = ?1 AND LOWER(guest_email) = LOWER(?2)", params![comp_i, email, SHRED])?;
            n += self.conn.execute("UPDATE chat_widget_sessions SET visitor_name = ?3, visitor_email = '', messages_json = '[]' WHERE company_id = ?1 AND LOWER(visitor_email) = LOWER(?2)", params![comp_i, email, SHRED])?;
            n += self.conn.execute("UPDATE survey_responses SET contact_email = '', answers_json = '{}' WHERE company_id = ?1 AND LOWER(contact_email) = LOWER(?2)", params![comp_i, email])?;
            n += self.conn.execute("UPDATE caldav_events SET attendee_email = '', title = ?3 WHERE company_id = ?1 AND LOWER(attendee_email) = LOWER(?2)", params![comp_i, email, SHRED])?;
            n += self.conn.execute("UPDATE mail_triage_items SET sender_email = '', subject = ?3, summary = ?3, facts_json = '{}' WHERE company_id = ?1 AND LOWER(sender_email) = LOWER(?2)", params![comp_i, email, SHRED])?;
            n += self.conn.execute("UPDATE blackbox_reports SET user_email = '', title = ?3, transcript = '', replay_json = '[]', audio_data_url = '', pre_client_logs_json = '[]', post_client_logs_json = '[]', pre_server_logs_json = '[]', post_server_logs_json = '[]' WHERE company_id = ?1 AND LOWER(user_email) = LOWER(?2)", params![comp_i, email, SHRED])?;
            n += self.conn.execute("DELETE FROM adaptive_surfaces WHERE company_id = ?1 AND LOWER(owner_email) = LOWER(?2)", params![comp_i, email])?;
            n += self.conn.execute("UPDATE ngo_outreach_orgs SET contact_name = ?3, normalized_contact = '', contact_email = '', notes = '' WHERE company_id = ?1 AND LOWER(contact_email) = LOWER(?2)", params![comp_i, email, SHRED])?;
        }
        if !email.is_empty() || !phone.is_empty() {
            n += self.conn.execute("UPDATE pos_table_reservations SET guest_name = ?4, guest_email = '', guest_phone = '', notes = '', dietary_tags = '', manage_token = '' WHERE company_id = ?1 AND ((?2 != '' AND LOWER(guest_email) = LOWER(?2)) OR (?3 != '' AND guest_phone = ?3))", params![comp_i, email, phone, SHRED])?;
            n += self.conn.execute("UPDATE dining_waitlist SET guest_name = ?4, guest_email = '', guest_phone = '', notes = '' WHERE company_id = ?1 AND ((?2 != '' AND LOWER(guest_email) = LOWER(?2)) OR (?3 != '' AND guest_phone = ?3))", params![comp_i, email, phone, SHRED])?;
        }
        if !phone.is_empty() {
            n += self.conn.execute("UPDATE sip_calls SET from_e164 = '', to_e164 = '', recording_url = '' WHERE company_id = ?1 AND (from_e164 = ?2 OR to_e164 = ?2)", params![comp_i, phone])?;
        }
        if !eff_name.is_empty() {
            n += self.conn.execute("UPDATE subscription_contracts SET customer_name = ?3 WHERE company_id = ?1 AND LOWER(customer_name) = LOWER(?2)", params![comp_i, eff_name, SHRED])?;
            n += self.conn.execute("UPDATE field_worksheets SET customer_name = ?3 WHERE company_id = ?1 AND LOWER(customer_name) = LOWER(?2)", params![comp_i, eff_name, SHRED])?;
            n += self.conn.execute("UPDATE ngo_partner_checkins SET member_name = ?3 WHERE company_id = ?1 AND LOWER(member_name) = LOWER(?2)", params![comp_i, eff_name, SHRED])?;
            n += self.conn.execute("UPDATE guest_complaint_register SET subject = ?3, action_taken = '', follow_up = '', gesture_offered = '' WHERE company_id = ?1 AND linked_review_id IN (SELECT id FROM sentiment_reviews WHERE company_id = ?1 AND LOWER(author_name) = LOWER(?2))", params![comp_i, eff_name, SHRED])?;
            n += self.conn.execute("UPDATE sentiment_reviews SET author_name = ?3, review_text = ?3, reply_draft = '', aspects_json = '[]', urgent_flags_json = '[]', source_url = '' WHERE company_id = ?1 AND LOWER(author_name) = LOWER(?2)", params![comp_i, eff_name, SHRED])?;
            n += self.conn.execute("UPDATE dining_reviews SET guest_name = ?3, comment = ?3, owner_reply = '' WHERE company_id = ?1 AND TRIM(guest_email) = '' AND LOWER(guest_name) = LOWER(?2)", params![comp_i, eff_name, SHRED])?;
        }
        // Per-row GoBD retention on doc_vault (filenames, paths, FTS, and post-commit disk artifacts) + two-pass fiscal & NGO scrubbing.
        let (vault_n, pending_unlinks) = self.shred_doc_vault_per_row(comp_i, contact_i, email, name, now_year)?;
        n += vault_n;
        n += self.shred_fiscal_and_members(comp_i, contact_i, email, phone, name, active_gobd_retention)?;
        Ok((n, pending_unlinks))
    }

    fn hard_delete_contact_row(&self, comp_i: i64, contact_i: i64) -> Result<usize, StoreError> {
        let mut n = 0_usize;
        n += self.conn.execute("DELETE FROM crm_inbox_messages WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM crm_consent WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute(
            "DELETE FROM crm_channel_dnd_ext WHERE contact_id = ?2 AND EXISTS (SELECT 1 FROM crm_contacts WHERE id = ?2 AND company_id = ?1)",
            params![comp_i, contact_i],
        )?;
        n += self.conn.execute("DELETE FROM loyalty_accounts WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM calm_mail_message_state WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("UPDATE workflow_runs SET contact_id = NULL, trace_json = '[]' WHERE company_id = ?1 AND contact_id = ?2", params![comp_i, contact_i])?;
        n += self.conn.execute("DELETE FROM crm_contacts WHERE company_id = ?1 AND id = ?2", params![comp_i, contact_i])?;
        Ok(n)
    }
}

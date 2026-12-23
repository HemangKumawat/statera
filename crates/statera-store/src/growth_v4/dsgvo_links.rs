//! Zero-PII two-pass DSGVO Art. 17 retention linkage & per-row `GoBD` `doc_vault` shredding.
//!
//! When Pass 1 pseudonymizes `crm_contacts` while statutory `GoBD` retention is still active,
//! `snapshot_pending_erasure_links` records ONLY integer `(company_id, contact_id, table_name, row_id)`
//! tuples (zero personal data) so Pass 2 after statutory expiry deterministically scrubs every
//! retained fiscal row, `doc_vault` filename/disk artifact, `sign_countersign`, and `ngo_members`.

use std::path::{Component, Path, PathBuf};

use rusqlite::params;

use crate::db::{StateraDb, StoreError};

use super::dsgvo_erasure::{SHRED, effective_contact_name, effective_doc_retention_years, parse_year_str};

pub(super) fn safe_vault_file_path(db_path: Option<&str>, rel_path: &str) -> Option<(PathBuf, PathBuf)> {
    let raw = db_path.map(str::trim).filter(|s| !s.is_empty() && *s != ":memory:")?;
    let trimmed = rel_path.trim();
    let rel = Path::new(trimmed);
    if trimmed.is_empty() || trimmed.contains('\\') || rel.is_absolute() {
        return None;
    }
    let mut normals = 0_usize;
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => normals += 1,
            _ => return None,
        }
    }
    if normals == 0 {
        return None;
    }
    let root = Path::new(raw)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("vault"), |p| p.join("vault"));
    let full = root.join(rel);
    Some((root, full))
}

/// Fail-closed symlink and canonical-root containment verifier prior to unlinking an erased `doc_vault` file.
pub(super) fn verify_vault_unlink_target(root: &Path, full: &Path) -> Result<bool, StoreError> {
    let root_meta = match std::fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(StoreError::Io(format!("stat vault root failed: {e}"))),
    };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Err(StoreError::Io(format!("refusing DSGVO unlink: vault root {} is a symlink or non-directory", root.display())));
    }
    let Ok(rel) = full.strip_prefix(root) else {
        return Err(StoreError::Io("refusing DSGVO unlink: path escapes vault root".to_owned()));
    };
    let mut cur = root.to_path_buf();
    let comps: Vec<_> = rel.components().collect();
    for (idx, comp) in comps.iter().enumerate() {
        let Component::Normal(seg) = comp else {
            return Err(StoreError::Io("refusing DSGVO unlink: non-normal path component".to_owned()));
        };
        cur.push(seg);
        let meta = match std::fs::symlink_metadata(&cur) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(StoreError::Io(format!("stat vault entry failed: {e}"))),
        };
        if meta.file_type().is_symlink() {
            return Err(StoreError::Io(format!("refusing DSGVO unlink: symlink detected at {}", cur.display())));
        }
        let is_leaf = idx + 1 == comps.len();
        if !is_leaf && !meta.file_type().is_dir() {
            return Err(StoreError::Io(format!("refusing DSGVO unlink: non-directory ancestor {}", cur.display())));
        }
        if is_leaf && !meta.file_type().is_file() {
            return Err(StoreError::Io(format!("refusing DSGVO unlink: target {} is not a regular file", cur.display())));
        }
    }
    let canon_root = std::fs::canonicalize(root)
        .map_err(|e| StoreError::Io(format!("canonicalize vault root failed: {e}")))?;
    let parent = full.parent().ok_or_else(|| StoreError::Io("vault unlink target missing parent".to_owned()))?;
    let canon_parent = std::fs::canonicalize(parent)
        .map_err(|e| StoreError::Io(format!("canonicalize vault parent failed: {e}")))?;
    if !canon_parent.starts_with(&canon_root) {
        return Err(StoreError::Io("refusing DSGVO unlink: canonical parent escapes vault root".to_owned()));
    }
    Ok(true)
}

impl StateraDb {
    /// Snapshot integer row IDs of retained fiscal / vault / e-sign / NGO rows BEFORE Pass 1 clears
    /// `crm_contacts.email_lower`/`phone_e164`/`name`. Stores ZERO PII.
    pub(super) fn snapshot_pending_erasure_links(
        &self,
        comp_i: i64,
        contact_i: i64,
        email: &str,
        phone: &str,
        name: &str,
    ) -> Result<(), StoreError> {
        let eff_name = effective_contact_name(name);
        let name_slug = if eff_name.is_empty() { String::new() } else { statera_core::docvault::sanitize_slug(eff_name, 28) };
        let email_slug = if email.is_empty() { String::new() } else { statera_core::docvault::sanitize_slug(email, 28) };
        let link_sql = |tbl: &str, sub: &str| {
            format!("INSERT OR IGNORE INTO dsgvo_erasure_pending_links (company_id, contact_id, table_name, row_id) SELECT ?1, ?2, '{tbl}', id FROM ({sub})")
        };
        if !email.is_empty() {
            for (tbl, sub) in [
                ("sales_orders", "SELECT id FROM sales_orders WHERE company_id = ?1 AND LOWER(buyer_email) = LOWER(?3)"),
                ("voucher_orders_buyer", "SELECT id FROM voucher_orders WHERE company_id = ?1 AND LOWER(buyer_email) = LOWER(?3)"),
                ("event_tickets", "SELECT id FROM event_tickets WHERE company_id = ?1 AND LOWER(buyer_email) = LOWER(?3)"),
                ("ngo_donations", "SELECT id FROM ngo_donations WHERE company_id = ?1 AND LOWER(donor_email) = LOWER(?3)"),
                ("sign_requests", "SELECT id FROM sign_requests WHERE company_id = ?1 AND LOWER(signer_email) = LOWER(?3)"),
                ("electronic_withdrawals", "SELECT id FROM electronic_withdrawals WHERE company_id = ?1 AND LOWER(consumer_email) = LOWER(?3)"),
                ("ngo_members", "SELECT id FROM ngo_members WHERE company_id = ?1 AND LOWER(email) = LOWER(?3)"),
            ] {
                self.conn.execute(&link_sql(tbl, sub), params![comp_i, contact_i, email])?;
            }
            for (tbl, sub) in [
                ("voucher_orders_recipient", "SELECT id FROM voucher_orders WHERE company_id = ?1 AND (LOWER(recipient_email) = LOWER(?3) OR (LOWER(buyer_email) = LOWER(?3) AND (TRIM(recipient_email) = '' OR (?4 != '' AND LOWER(recipient_name) = LOWER(?4)))))"),
                ("gift_vouchers", "SELECT gv.id FROM gift_vouchers gv JOIN voucher_orders vo ON vo.company_id = gv.company_id AND vo.voucher_code = gv.code WHERE gv.company_id = ?1 AND (LOWER(vo.recipient_email) = LOWER(?3) OR (LOWER(vo.buyer_email) = LOWER(?3) AND (TRIM(vo.recipient_email) = '' OR (?4 != '' AND LOWER(vo.recipient_name) = LOWER(?4)))))"),
            ] {
                self.conn.execute(&link_sql(tbl, sub), params![comp_i, contact_i, email, eff_name])?;
            }
        }
        // Snapshot sales orders, banquet bookings & e-sign requests linked via CRM opportunities / contact_id / name.
        self.conn.execute(
            &link_sql("sales_orders", "SELECT converted_order_id AS id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2 AND converted_order_id IS NOT NULL"),
            params![comp_i, contact_i],
        )?;
        self.conn.execute(
            &link_sql("banquet_bookings", "SELECT id FROM banquet_bookings WHERE company_id = ?1 AND (contact_id = ?2 OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2) OR (?3 != '' AND contact_id IS NULL AND LOWER(contact_name) = LOWER(?3)))"),
            params![comp_i, contact_i, eff_name],
        )?;
        self.conn.execute(
            &link_sql("sign_requests", "SELECT id FROM sign_requests WHERE company_id = ?1 AND opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2)"),
            params![comp_i, contact_i],
        )?;
        if !eff_name.is_empty() {
            self.conn.execute(
                &link_sql("sign_countersign", "SELECT request_id AS id FROM sign_countersign WHERE request_id IN (SELECT id FROM sign_requests WHERE company_id = ?1) AND LOWER(countersigner_name) = LOWER(?3)"),
                params![comp_i, contact_i, eff_name],
            )?;
            self.conn.execute(
                &link_sql("gift_vouchers", "SELECT id FROM gift_vouchers WHERE company_id = ?1 AND LOWER(recipient_name) = LOWER(?3)"),
                params![comp_i, contact_i, eff_name],
            )?;
            self.conn.execute(
                &link_sql("ngo_zpp_packets", "SELECT id FROM ngo_zpp_packets WHERE company_id = ?1 AND LOWER(participant_name) = LOWER(?3)"),
                params![comp_i, contact_i, eff_name],
            )?;
            self.conn.execute(
                &link_sql("sepa_mandates", "SELECT id FROM sepa_mandates WHERE company_id = ?1 AND (LOWER(debtor_name) = LOWER(?3) OR mandate_ref IN (SELECT sepa_mandate_ref FROM ngo_members WHERE company_id = ?1 AND sepa_mandate_ref != '' AND LOWER(full_name) = LOWER(?3)))"),
                params![comp_i, contact_i, eff_name],
            )?;
        }
        if !email.is_empty() {
            self.conn.execute(
                &link_sql("sepa_mandates", "SELECT id FROM sepa_mandates WHERE company_id = ?1 AND mandate_ref IN (SELECT sepa_mandate_ref FROM ngo_members WHERE company_id = ?1 AND sepa_mandate_ref != '' AND LOWER(email) = LOWER(?3))"),
                params![comp_i, contact_i, email],
            )?;
        }
        if !phone.is_empty() {
            self.conn.execute(
                &link_sql("delivery_orders", "SELECT id FROM delivery_orders WHERE company_id = ?1 AND customer_phone = ?3"),
                params![comp_i, contact_i, phone],
            )?;
        }
        self.conn.execute(
            &link_sql(
                "doc_vault",
                "SELECT id FROM doc_vault WHERE company_id = ?1 AND (
                    id IN (SELECT doc_vault_id FROM crm_inbox_messages WHERE company_id = ?1 AND contact_id = ?2 AND doc_vault_id IS NOT NULL)
                    OR id IN (SELECT vault_doc_id FROM sign_requests WHERE company_id = ?1 AND vault_doc_id IS NOT NULL AND ((?3 != '' AND LOWER(signer_email) = LOWER(?3)) OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2) OR id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sign_requests')))
                    OR (?3 != '' AND LOWER(counterparty) = LOWER(?3))
                    OR (?4 != '' AND LOWER(counterparty) = LOWER(?4))
                    OR (?5 != '' AND LOWER(counterparty) = LOWER(?5))
                    OR (?6 != '' AND LOWER(counterparty) = LOWER(?6))
                 )",
            ),
            params![comp_i, contact_i, email, eff_name, email_slug, name_slug],
        )?;
        Ok(())
    }

    /// Evaluate per-row `GoBD` retention on every matching `doc_vault` row: unlocked rows AND locked
    /// rows whose individual `doc_year + retention_years < now_year` are scrubbed (metadata, FTS,
    /// filenames/paths, and physical vault file), while locked rows still under statutory retention remain intact.
    pub(super) fn shred_doc_vault_per_row(
        &self,
        comp_i: i64,
        contact_i: i64,
        email: &str,
        name: &str,
        now_year: i32,
    ) -> Result<(usize, Vec<(PathBuf, PathBuf)>), StoreError> {
        let eff_name = effective_contact_name(name);
        let name_slug = if eff_name.is_empty() { String::new() } else { statera_core::docvault::sanitize_slug(eff_name, 28) };
        let email_slug = if email.is_empty() { String::new() } else { statera_core::docvault::sanitize_slug(email, 28) };
        let rows: Vec<(i64, String, i64, i64, String)> = {
            let mut st = self.conn.prepare(
                "SELECT id, COALESCE(NULLIF(doc_date, ''), created_at), retention_years, gobd_locked, canonical_rel_path
                 FROM doc_vault WHERE company_id = ?1 AND (
                    id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'doc_vault')
                    OR id IN (SELECT doc_vault_id FROM crm_inbox_messages WHERE company_id = ?1 AND contact_id = ?2 AND doc_vault_id IS NOT NULL)
                    OR id IN (SELECT vault_doc_id FROM sign_requests WHERE company_id = ?1 AND vault_doc_id IS NOT NULL AND ((?3 != '' AND LOWER(signer_email) = LOWER(?3)) OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2) OR id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sign_requests')))
                    OR (?3 != '' AND LOWER(counterparty) = LOWER(?3))
                    OR (?4 != '' AND LOWER(counterparty) = LOWER(?4))
                    OR (?5 != '' AND LOWER(counterparty) = LOWER(?5))
                    OR (?6 != '' AND LOWER(counterparty) = LOWER(?6))
                 )",
            )?;
            st.query_map(params![comp_i, contact_i, email, eff_name, email_slug, name_slug], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?.collect::<Result<Vec<_>, _>>()?
        };
        let mut n = 0_usize;
        let mut pending_unlinks = Vec::new();
        let db_path = self.conn.path();
        for (doc_id, ts, yrs, locked, rel_path) in rows {
            let doc_y = parse_year_str(&ts).unwrap_or(now_year);
            let (eff_yrs, _) = effective_doc_retention_years(yrs);
            let until_y = i64::from(doc_y) + eff_yrs;
            let expired = locked == 0 || i64::from(now_year) > until_y;
            if !expired {
                continue;
            }
            n += self.conn.execute("DELETE FROM doc_vault_fts WHERE company_id = ?1 AND doc_id = ?2", params![comp_i, doc_id])?;
            n += self.conn.execute(
                "UPDATE doc_vault SET counterparty = ?3, summary = ?3, extracted_text = '',
                    original_name = ?3, canonical_filename = ?3, canonical_rel_path = ''
                 WHERE company_id = ?1 AND id = ?2",
                params![comp_i, doc_id, SHRED],
            )?;
            self.conn.execute(
                "DELETE FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'doc_vault' AND row_id = ?3",
                params![comp_i, contact_i, doc_id],
            )?;
            if let Some(pair) = safe_vault_file_path(db_path, &rel_path) {
                pending_unlinks.push(pair);
            }
        }
        Ok((n, pending_unlinks))
    }

    /// Scrub non-GoBD-retained `ngo_members` immediately, and scrub all retained fiscal tables +
    /// `sign_countersign` once statutory retention has elapsed (using both live PII and Pass-1 row-ID links).
    pub(super) fn shred_fiscal_and_members(
        &self,
        comp_i: i64,
        contact_i: i64,
        email: &str,
        phone: &str,
        name: &str,
        active_gobd_retention: bool,
    ) -> Result<usize, StoreError> {
        let mut n = 0_usize;
        let eff_name = effective_contact_name(name);
        // Non-fiscal membership directory PII scrubbed immediately (using email, name, or Pass-1 link)
        n += self.conn.execute(
            "UPDATE ngo_members SET full_name = ?3, normalized_name = '', email = '', sepa_mandate_ref = ''
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'ngo_members')
                OR (?4 != '' AND LOWER(email) = LOWER(?4))
                OR (?5 != '' AND LOWER(full_name) = LOWER(?5))
             )",
            params![comp_i, contact_i, SHRED, email, eff_name],
        )?;
        if active_gobd_retention {
            return Ok(n);
        }
        n += self.conn.execute(
            "UPDATE banquet_bookings SET contact_name = ?3, title = ?3, notes = ''
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'banquet_bookings')
                OR contact_id = ?2
                OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2)
                OR (?4 != '' AND contact_id IS NULL AND LOWER(contact_name) = LOWER(?4))
             )",
            params![comp_i, contact_i, SHRED, eff_name],
        )?;
        n += self.conn.execute(
            "UPDATE electronic_withdrawals SET consumer_name = ?3, consumer_email = '', reason = ''
             WHERE company_id = ?1 AND (id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'electronic_withdrawals') OR (?4 != '' AND LOWER(consumer_email) = LOWER(?4)))",
            params![comp_i, contact_i, SHRED, email],
        )?;
        n += self.conn.execute(
            "UPDATE sign_countersign SET signature_image_b64 = '', countersigner_name = ?3
             WHERE request_id IN (
                SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sign_countersign'
             ) OR request_id IN (
                SELECT id FROM sign_requests WHERE company_id = ?1 AND (
                    id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sign_requests')
                    OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2)
                    OR (?4 != '' AND LOWER(signer_email) = LOWER(?4))
                )
             ) OR (?5 != '' AND LOWER(countersigner_name) = LOWER(?5) AND request_id IN (SELECT id FROM sign_requests WHERE company_id = ?1))",
            params![comp_i, contact_i, SHRED, email, eff_name],
        )?;
        n += self.conn.execute(
            "UPDATE sign_requests SET title = ?3, signer_name = ?3, signer_email = '', signature_text = ?3, signed_body_markdown = ?3
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sign_requests')
                OR opportunity_id IN (SELECT id FROM crm_opportunities WHERE company_id = ?1 AND contact_id = ?2)
                OR (?4 != '' AND LOWER(signer_email) = LOWER(?4))
             )",
            params![comp_i, contact_i, SHRED, email],
        )?;
        n += self.conn.execute(
            "UPDATE event_tickets SET buyer_name = ?3, buyer_email = ''
             WHERE company_id = ?1 AND (id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'event_tickets') OR (?4 != '' AND LOWER(buyer_email) = LOWER(?4)))",
            params![comp_i, contact_i, SHRED, email],
        )?;
        n += self.conn.execute(
            "UPDATE voucher_orders SET buyer_name = ?3, buyer_email = '', greeting_message = ''
             WHERE company_id = ?1 AND (id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'voucher_orders_buyer') OR (?4 != '' AND LOWER(buyer_email) = LOWER(?4)))",
            params![comp_i, contact_i, SHRED, email],
        )?;
        n += self.conn.execute(
            "UPDATE gift_vouchers SET recipient_name = ?3
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'gift_vouchers')
                OR (?5 != '' AND LOWER(recipient_name) = LOWER(?5))
                OR code IN (SELECT voucher_code FROM voucher_orders WHERE company_id = ?1 AND voucher_code != '' AND (
                    id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'voucher_orders_recipient')
                    OR (?4 != '' AND (LOWER(recipient_email) = LOWER(?4) OR (LOWER(buyer_email) = LOWER(?4) AND (TRIM(recipient_email) = '' OR (?5 != '' AND LOWER(recipient_name) = LOWER(?5))))))
                ))
             )",
            params![comp_i, contact_i, SHRED, email, eff_name],
        )?;
        n += self.conn.execute(
            "UPDATE voucher_orders SET recipient_name = ?3, recipient_email = '', greeting_message = ''
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'voucher_orders_recipient')
                OR (?4 != '' AND (LOWER(recipient_email) = LOWER(?4) OR (LOWER(buyer_email) = LOWER(?4) AND (TRIM(recipient_email) = '' OR (?5 != '' AND LOWER(recipient_name) = LOWER(?5))))))
             )",
            params![comp_i, contact_i, SHRED, email, eff_name],
        )?;
        n += self.conn.execute(
            "UPDATE ngo_zpp_packets SET participant_name = ?3, participant_dob = '', participant_address = '', insurer_name = ''
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'ngo_zpp_packets')
                OR (?4 != '' AND LOWER(participant_name) = LOWER(?4))
             )",
            params![comp_i, contact_i, SHRED, eff_name],
        )?;
        n += self.conn.execute(
            "UPDATE sales_orders SET buyer_name = ?3, buyer_email = '', buyer_vat = ''
             WHERE company_id = ?1 AND (id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sales_orders') OR (?4 != '' AND LOWER(buyer_email) = LOWER(?4)))",
            params![comp_i, contact_i, SHRED, email],
        )?;
        n += self.conn.execute(
            "UPDATE ngo_donations SET donor_name = ?3, donor_email = ''
             WHERE company_id = ?1 AND (id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'ngo_donations') OR (?4 != '' AND LOWER(donor_email) = LOWER(?4)))",
            params![comp_i, contact_i, SHRED, email],
        )?;
        n += self.conn.execute(
            "UPDATE delivery_orders SET customer_name = ?3, customer_phone = '', delivery_address = '', allergy_note = '', raw_payload_json = '{}'
             WHERE company_id = ?1 AND (id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'delivery_orders') OR (?4 != '' AND customer_phone = ?4))",
            params![comp_i, contact_i, SHRED, phone],
        )?;
        n += self.conn.execute(
            "UPDATE sepa_mandates SET debtor_name = ?3, debtor_iban = '', debtor_bic = '', active = 0
             WHERE company_id = ?1 AND (
                id IN (SELECT row_id FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name = 'sepa_mandates')
                OR (?4 != '' AND LOWER(debtor_name) = LOWER(?4))
             )",
            params![comp_i, contact_i, SHRED, eff_name],
        )?;
        self.conn.execute(
            "DELETE FROM dsgvo_erasure_pending_links WHERE company_id = ?1 AND contact_id = ?2 AND table_name != 'doc_vault'",
            params![comp_i, contact_i],
        )?;
        Ok(n)
    }
}

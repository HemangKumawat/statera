//! Multi-entity company management & HGB § 290 / § 311 consolidation control scope.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use statera_core::CompanyId;
use statera_core::security::ConsolidationMode;

use crate::db::{CompanyRow, StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize)]
pub struct PosReceiptPrintRow {
    pub id: u64,
    pub session_id: u64,
    pub amount_minor: u64,
    pub method: String,
    pub vat_rate_bps: u64,
    pub tse_provider: String,
    pub tse_serial: String,
    pub tse_tx_number: u64,
    pub tse_sig_counter: u64,
    pub tse_sig_value: String,
    pub certified_bsi: bool,
    pub created_at: String,
}

pub(crate) fn validate_quote_template_lines_json(lines_json: &str) -> Result<(), StoreError> {
    let arr: Vec<serde_json::Value> = serde_json::from_str(lines_json).map_err(|e| StoreError::Integrity(format!("invalid quote template lines_json: {e}")))?;
    if let Some(bps) = arr.iter().filter_map(|i| i.get("vat_rate_bps").or_else(|| i.get("rate_bps")).and_then(serde_json::Value::as_u64)).find(|b| !matches!(b, 0 | 700 | 1900)) {
        return Err(StoreError::Integrity(format!("unsupported German VAT rate {bps} bps in quote template (allowed: 0, 700, 1900)")));
    }
    Ok(())
}

impl StateraDb {
    /// Create or update an additional legal entity with explicit HGB § 290/§ 311 consolidation mode.
    #[expect(clippy::too_many_arguments, reason = "legal entity metadata columns")]
    pub fn upsert_company_entity(
        &mut self,
        name: &str,
        legal_form: &str,
        vat_id: &str,
        iban: &str,
        city: &str,
        consolidation_mode: ConsolidationMode,
        ownership_bps: u32,
    ) -> Result<CompanyRow, StoreError> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err(StoreError::Integrity("company name cannot be empty".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        let mode_str = consolidation_mode.as_str();
        let own_i = i64::from(ownership_bps.min(10_000));
        let existing_ci: Option<(i64, String)> = self.conn.query_row(
            "SELECT id, preset FROM companies WHERE LOWER(TRIM(name)) = LOWER(?1) ORDER BY id ASC LIMIT 1",
            params![clean_name], |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        let (id, existing_preset): (u64, String) = if let Some((id_i, pr)) = existing_ci {
            self.conn.execute(
                "UPDATE companies SET legal_form = ?2, vat_id = ?3, iban = ?4, city = ?5, consolidation_mode = ?6, ownership_bps = ?7 WHERE id = ?1",
                params![id_i, legal_form, vat_id, iban, city, mode_str, own_i],
            )?;
            (to_u64(id_i)?, pr)
        } else {
            self.conn.execute(
                "INSERT INTO companies (name, country, preset, legal_form, vat_id, iban, city, consolidation_mode, ownership_bps, created_at)
                 VALUES (?1, 'DE', 'de_skr03', ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![clean_name, legal_form, vat_id, iban, city, mode_str, own_i, now],
            )?;
            let id_i = self.conn.last_insert_rowid();
            (to_u64(id_i)?, "de_skr03".to_owned())
        };
        let existing_acct_count: i64 = self.conn.query_row("SELECT COUNT(*) FROM accounts WHERE company_id = ?1", params![to_i64(id)?], |r| r.get(0))?;
        if existing_acct_count == 0 {
            for acc in crate::german::clean_room_accounts_for_preset(&existing_preset) {
                self.conn.execute(
                    "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![to_i64(id)?, to_i64(acc.code)?, acc.parent_code.map(to_i64).transpose()?, acc.name_en, acc.name_de, acc.kind],
                )?;
            }
        }
        self.get_company(id)
    }

    pub fn get_company(&self, company_id: CompanyId) -> Result<CompanyRow, StoreError> {
        self.conn
            .query_row(
                "SELECT id, name, country, preset, legal_form, vat_id, iban, city, consolidation_mode, ownership_bps,
                        street, postal_code, phone, email, hrb_ref, managing_director, registry_court,
                        COALESCE(beraternummer, ''), COALESCE(mandantennummer, ''), COALESCE(steuernummer, ''), COALESCE(voucher_liability_account, 0)
                 FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| {
                    let id: i64 = r.get(0)?;
                    let mode_s: String = r.get(8)?;
                    let own: i64 = r.get(9)?;
                    let vch: i64 = r.get(20)?;
                    Ok(CompanyRow {
                        id: u64::try_from(id).unwrap_or(0),
                        name: r.get(1)?, country: r.get(2)?, preset: r.get(3)?, legal_form: r.get(4)?,
                        vat_id: r.get(5)?, iban: r.get(6)?, city: r.get(7)?,
                        consolidation_mode: ConsolidationMode::parse(&mode_s),
                        ownership_bps: u32::try_from(own.max(0)).unwrap_or(10_000),
                        street: r.get(10)?, postal_code: r.get(11)?, phone: r.get(12)?, email: r.get(13)?,
                        hrb_ref: r.get(14)?, managing_director: r.get(15)?, registry_court: r.get(16)?,
                        beraternummer: r.get(17)?, mandantennummer: r.get(18)?, steuernummer: r.get(19)?,
                        voucher_liability_account: u64::try_from(vch.max(0)).unwrap_or(0),
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("company #{company_id}")))
    }

    pub fn list_companies(&self) -> Result<Vec<CompanyRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, country, preset, legal_form, vat_id, iban, city, consolidation_mode, ownership_bps,
                    street, postal_code, phone, email, hrb_ref, managing_director, registry_court,
                    COALESCE(beraternummer, ''), COALESCE(mandantennummer, ''), COALESCE(steuernummer, ''), COALESCE(voucher_liability_account, 0)
             FROM companies ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let id: i64 = r.get(0)?;
                let mode_s: String = r.get(8)?;
                let own: i64 = r.get(9)?;
                let vch: i64 = r.get(20)?;
                Ok(CompanyRow {
                    id: u64::try_from(id).unwrap_or(0),
                    name: r.get(1)?, country: r.get(2)?, preset: r.get(3)?, legal_form: r.get(4)?,
                    vat_id: r.get(5)?, iban: r.get(6)?, city: r.get(7)?,
                    consolidation_mode: ConsolidationMode::parse(&mode_s),
                    ownership_bps: u32::try_from(own.max(0)).unwrap_or(10_000),
                    street: r.get(10)?, postal_code: r.get(11)?, phone: r.get(12)?, email: r.get(13)?,
                    hrb_ref: r.get(14)?, managing_director: r.get(15)?, registry_court: r.get(16)?,
                    beraternummer: r.get(17)?, mandantennummer: r.get(18)?, steuernummer: r.get(19)?,
                    voucher_liability_account: u64::try_from(vch.max(0)).unwrap_or(0),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Update German § 35a `GmbHG` letterhead metadata on a company (street, postal, contact, HRB, GF).
    #[expect(clippy::too_many_arguments, reason = "German § 35a GmbHG statutory letterhead columns")]
    pub fn update_company_letterhead(
        &mut self, company_id: CompanyId, street: &str, postal_code: &str, phone: &str,
        email: &str, hrb_ref: &str, managing_director: &str, registry_court: &str,
    ) -> Result<CompanyRow, StoreError> {
        self.conn.execute(
            "UPDATE companies SET street = ?1, postal_code = ?2, phone = ?3, email = ?4, hrb_ref = ?5, managing_director = ?6, registry_court = ?7 WHERE id = ?8",
            params![street.trim(), postal_code.trim(), phone.trim(), email.trim(), hrb_ref.trim(), managing_director.trim(), registry_court.trim(), to_i64(company_id)?],
        )?;
        self.get_company(company_id)
    }

    /// Update German Steuerberater tax identifiers (`Beraternummer`, `Mandantennummer`, `Steuernummer`).
    pub fn update_company_tax_ids(
        &mut self,
        company_id: CompanyId,
        beraternummer: &str,
        mandantennummer: &str,
        steuernummer: &str,
    ) -> Result<CompanyRow, StoreError> {
        self.conn.execute(
            "UPDATE companies SET beraternummer = ?1, mandantennummer = ?2, steuernummer = ?3 WHERE id = ?4",
            params![beraternummer.trim(), mandantennummer.trim(), steuernummer.trim(), to_i64(company_id)?],
        )?;
        self.get_company(company_id)
    }

    /// Append a signed `ML-DSA-65` audit entry inside the active transaction/savepoint.
    pub fn record_audit_event(&mut self, event_type: &str, payload: &str) -> Result<u64, StoreError> {
        let signer = self.audit_signer()?;
        let tx = self.conn.savepoint()?;
        let seq = signer.append_tx(&tx, event_type, payload.as_bytes())?;
        tx.commit()?;
        Ok(seq)
    }

    /// Load a `quote_templates` row (`name`, `display_mode`, `lines_json`) for this company.
    pub fn get_quote_template_raw(
        &self,
        company_id: CompanyId,
        template_id: u64,
    ) -> Result<Option<(String, String, String)>, StoreError> {
        self.conn
            .query_row(
                "SELECT name, display_mode, lines_json FROM quote_templates
                 WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(template_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// Derive the companion `vault/` directory next to an on-disk `SQLite` database file (`None` for `:memory:`).
    pub fn default_vault_dir(&self) -> Option<std::path::PathBuf> {
        let p = self.conn.path().filter(|s| !s.is_empty())?;
        let parent = std::path::Path::new(p)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map_or_else(|| std::path::PathBuf::from("."), std::path::Path::to_path_buf);
        Some(parent.join("vault"))
    }

    /// Create a reusable banquet/sales quote template (`lines_json` holds itemized lines).
    pub fn create_quote_template(
        &mut self,
        company_id: CompanyId,
        name: &str,
        display_mode: &str,
        lines_json: &str,
    ) -> Result<u64, StoreError> {
        validate_quote_template_lines_json(lines_json)?;
        self.conn.execute(
            "INSERT INTO quote_templates (company_id, name, display_mode, lines_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![to_i64(company_id)?, name.trim(), display_mode.trim(), lines_json, chrono::Utc::now().to_rfc3339()],
        )?;
        Ok(u64::try_from(self.conn.last_insert_rowid()).unwrap_or(0))
    }

    /// Return IDs of entities legally admissible into HGB § 290 `Vollkonsolidierung`
    /// (honoring `entity_consolidation_links` including control agreements and § 311 exclusions).
    pub fn controlled_company_ids(&self) -> Result<Vec<CompanyId>, StoreError> {
        self.controlled_company_ids_with_links()
    }

    pub fn company_name(&self, company_id: CompanyId) -> Result<String, StoreError> {
        let name: Option<String> = self
            .conn
            .query_row(
                "SELECT name FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| r.get(0),
            )
            .optional()?;
        Ok(name.unwrap_or_else(|| "Statera Company".to_owned()))
    }

    /// Update the active company's master data (Owner Setup Wizard) and seal into the `ML-DSA-65` audit chain.
    pub fn update_company_profile(
        &mut self,
        company_id: CompanyId,
        name: &str,
        legal_form: &str,
        vat_id: &str,
        iban: &str,
        city: &str,
    ) -> Result<CompanyRow, StoreError> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err(StoreError::Integrity("Company name is required".to_owned()));
        }
        let signer = self.audit_signer()?;
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE companies
             SET name = ?1, legal_form = ?2, vat_id = ?3, iban = ?4, city = ?5
             WHERE id = ?6",
            params![
                clean_name,
                legal_form.trim(),
                vat_id.trim(),
                iban.trim(),
                city.trim(),
                to_i64(company_id)?
            ],
        )?;
        let payload = format!(
            "company={company_id}|name={clean_name}|vat={}|iban={}",
            vat_id.trim(),
            iban.trim()
        );
        signer.append_tx(&tx, "company.profile_updated", payload.as_bytes())?;
        tx.commit()?;
        self.get_company(company_id)
    }

    /// Record physical cash drawer count & variance during `Z-Abschluss` into the immutable `ML-DSA-65` audit chain.
    pub fn record_z_drawer_count(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        expected_minor: u64,
        counted_minor: u64,
        note: &str,
    ) -> Result<i64, StoreError> {
        let variance_i64 = to_i64(counted_minor)? - to_i64(expected_minor)?;
        let signer = self.audit_signer()?;
        let tx = self.conn.savepoint()?;
        let payload = format!(
            "company={company_id}|session={session_id}|expected={expected_minor}|counted={counted_minor}|variance={variance_i64}|note={}",
            note.trim()
        );
        signer.append_tx(&tx, "pos.z_drawer_count", payload.as_bytes())?;
        tx.commit()?;
        Ok(variance_i64)
    }

    pub fn list_recent_pos_receipts(
        &self,
        company_id: CompanyId,
        limit: usize,
    ) -> Result<Vec<PosReceiptPrintRow>, StoreError> {
        let cap = i64::try_from(limit.clamp(1, 100)).unwrap_or(25);
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.session_id, r.amount_minor, r.method, r.vat_rate_bps,
                    r.tse_provider, r.tse_serial, r.tse_tx_number, r.tse_sig_counter,
                    r.tse_sig_value, r.certified_bsi, r.created_at
             FROM pos_receipts r
             JOIN pos_sessions s ON s.id = r.session_id
             WHERE s.company_id = ?1
             ORDER BY r.id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, cap], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, i64>(10)? != 0,
                r.get::<_, String>(11)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, sid, amt, method, bps, prov, ser, tx_no, sc, sig, cert, ca) = item?;
            out.push(PosReceiptPrintRow {
                id: to_u64(id)?,
                session_id: to_u64(sid)?,
                amount_minor: to_u64(amt)?,
                method,
                vat_rate_bps: to_u64(bps)?,
                tse_provider: prov,
                tse_serial: ser,
                tse_tx_number: to_u64(tx_no)?,
                tse_sig_counter: to_u64(sc)?,
                tse_sig_value: sig,
                certified_bsi: cert,
                created_at: ca,
            });
        }
        Ok(out)
    }

    fn fetch_pos_receipt_by_id(
        &self,
        company_id: CompanyId,
        target_id: u64,
    ) -> Result<Option<(PosReceiptPrintRow, String)>, StoreError> {
        let row = self.conn.query_row(
            "SELECT r.id, r.session_id, r.amount_minor, r.method, r.vat_rate_bps,
                    r.tse_provider, r.tse_serial, r.tse_tx_number, r.tse_sig_counter,
                    r.tse_sig_value, r.certified_bsi, r.created_at, r.idempotency_key
             FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id
             WHERE s.company_id = ?1 AND r.id = ?2",
            params![to_i64(company_id)?, to_i64(target_id)?],
            |r| Ok((
                r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?, r.get::<_, String>(9)?, r.get::<_, i64>(10)? != 0, r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
            )),
        ).optional()?;
        row.map(|(id, sid, amt, method, bps, prov, ser, tx_no, sc, sig, cert, ca, ikey)| {
            Ok((PosReceiptPrintRow {
                id: to_u64(id)?, session_id: to_u64(sid)?, amount_minor: to_u64(amt)?, method,
                vat_rate_bps: to_u64(bps)?, tse_provider: prov, tse_serial: ser,
                tse_tx_number: to_u64(tx_no)?, tse_sig_counter: to_u64(sc)?,
                tse_sig_value: sig, certified_bsi: cert, created_at: ca,
            }, ikey))
        }).transpose()
    }

    fn prefer_primary_sibling_in_checkout(&self, company_id: CompanyId, latest: PosReceiptPrintRow) -> Result<PosReceiptPrintRow, StoreError> {
        let meta: Option<(i64, String)> = self.conn.query_row(
            "SELECT is_tip, idempotency_key FROM pos_receipts WHERE id = ?1",
            params![to_i64(latest.id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        if let Some((1, ikey)) = meta && let Some(base) = ikey.strip_suffix("-tip") {
            let like_pat = format!("{base}-%");
            let sib: Option<i64> = self.conn.query_row(
                "SELECT r.id FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id
                 WHERE s.company_id = ?1 AND r.is_tip = 0 AND r.idempotency_key LIKE ?2 ORDER BY r.id DESC LIMIT 1",
                params![to_i64(company_id)?, like_pat],
                |r| r.get(0),
            ).optional()?;
            if let Some(sid) = sib && let Ok(uid) = to_u64(sid)
                && let Some((row, _)) = self.fetch_pos_receipt_by_id(company_id, uid)?
            {
                return Ok(row);
            }
        }
        Ok(latest)
    }

    pub fn get_pos_receipt_for_print(
        &self,
        company_id: CompanyId,
        receipt_id: Option<u64>,
    ) -> Result<Option<PosReceiptPrintRow>, StoreError> {
        if let Some(target_id) = receipt_id {
            return Ok(self.fetch_pos_receipt_by_id(company_id, target_id)?.map(|(r, _)| r));
        }
        match self.list_recent_pos_receipts(company_id, 1)?.into_iter().next() {
            Some(latest) => Ok(Some(self.prefer_primary_sibling_in_checkout(company_id, latest)?)),
            None => Ok(None),
        }
    }

    /// Return a printable POS receipt restricted to tables in `allowed_venues` (when non-empty).
    pub fn get_pos_receipt_for_print_scoped(
        &self,
        company_id: CompanyId,
        receipt_id: Option<u64>,
        allowed_venues: &[String],
    ) -> Result<Option<PosReceiptPrintRow>, StoreError> {
        if allowed_venues.is_empty() {
            return self.get_pos_receipt_for_print(company_id, receipt_id);
        }
        let allowed_tids: std::collections::HashSet<u64> = self
            .list_pos_tables(company_id)?
            .into_iter()
            .filter(|t| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&t.venue_name)))
            .map(|t| t.id)
            .collect();
        let belongs_to_venue = |ikey: &str| {
            ikey.strip_prefix("pos-table-")
                .or_else(|| ikey.strip_prefix("pos-split-"))
                .and_then(|rest| rest.split('-').next())
                .and_then(|num| num.parse::<u64>().ok())
                .is_some_and(|tid| allowed_tids.contains(&tid))
        };
        if let Some(target_id) = receipt_id {
            return Ok(self
                .fetch_pos_receipt_by_id(company_id, target_id)?
                .filter(|(_, ikey)| belongs_to_venue(ikey))
                .map(|(r, _)| r));
        }
        for r in self.list_recent_pos_receipts(company_id, 50)? {
            let ikey: Option<String> = self
                .conn
                .query_row("SELECT idempotency_key FROM pos_receipts WHERE id = ?1", params![to_i64(r.id)?], |row| row.get(0))
                .optional()?;
            if ikey.as_deref().is_some_and(belongs_to_venue) {
                return Ok(Some(self.prefer_primary_sibling_in_checkout(company_id, r)?));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::StateraDb;

    #[test]
    fn onboarding_profile_and_z_drawer_count_seal_audit_chain() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("Old Name GmbH", "DE", "skr03", "DE000000000").expect("init");
        let updated = db
            .update_company_profile(1, "Bistro Nord GmbH", "GmbH", "DE123456789", "DE02100500000000000001", "Berlin")
            .expect("update");
        assert_eq!(updated.name, "Bistro Nord GmbH");
        assert_eq!(updated.city, "Berlin");

        let s = db.open_pos_session(1, 20_000).expect("open session");
        let variance = db
            .record_z_drawer_count(1, s.id, 20_000, 19_850, "1.50 short test")
            .expect("drawer count");
        assert_eq!(variance, -150);
        assert!(db.verify_all().expect("verify").ok);
    }
}

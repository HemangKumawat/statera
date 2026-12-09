//! Multi-entity company management & HGB § 290 / § 311 consolidation control scope.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use statera_core::CompanyId;
use statera_core::security::ConsolidationMode;

use crate::db::{CompanyRow, StateraDb, StoreError, to_i64, to_u64};
use crate::german::clean_room_de_skr03_accounts;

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
        let now = Utc::now().to_rfc3339();
        let mode_str = consolidation_mode.as_str();
        let own_i = i64::from(ownership_bps.min(10_000));
        self.conn.execute(
            "INSERT INTO companies
             (name, country, preset, legal_form, vat_id, iban, city, consolidation_mode, ownership_bps, created_at)
             VALUES (?1, 'DE', 'de_skr03', ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(name) DO UPDATE SET
               legal_form = excluded.legal_form,
               vat_id = excluded.vat_id,
               iban = excluded.iban,
               city = excluded.city,
               consolidation_mode = excluded.consolidation_mode,
               ownership_bps = excluded.ownership_bps",
            params![name, legal_form, vat_id, iban, city, mode_str, own_i, now],
        )?;
        let id = to_u64(self.conn.query_row(
            "SELECT id FROM companies WHERE name = ?1",
            params![name],
            |r| r.get::<_, i64>(0),
        )?)?;
        for acc in clean_room_de_skr03_accounts() {
            let code_i = to_i64(acc.code)?;
            let parent_i = acc.parent_code.map(to_i64).transpose()?;
            self.conn.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![to_i64(id)?, code_i, parent_i, acc.name_en, acc.name_de, acc.kind],
            )?;
        }
        self.get_company(id)
    }

    pub fn get_company(&self, company_id: CompanyId) -> Result<CompanyRow, StoreError> {
        self.conn
            .query_row(
                "SELECT id, name, country, preset, legal_form, vat_id, iban, city, consolidation_mode, ownership_bps
                 FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| {
                    let id: i64 = r.get(0)?;
                    let mode_s: String = r.get(8)?;
                    let own: i64 = r.get(9)?;
                    Ok(CompanyRow {
                        id: u64::try_from(id).unwrap_or(0),
                        name: r.get(1)?,
                        country: r.get(2)?,
                        preset: r.get(3)?,
                        legal_form: r.get(4)?,
                        vat_id: r.get(5)?,
                        iban: r.get(6)?,
                        city: r.get(7)?,
                        consolidation_mode: ConsolidationMode::parse(&mode_s),
                        ownership_bps: u32::try_from(own.max(0)).unwrap_or(10_000),
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("company #{company_id}")))
    }

    pub fn list_companies(&self) -> Result<Vec<CompanyRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, country, preset, legal_form, vat_id, iban, city, consolidation_mode, ownership_bps
             FROM companies ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let id: i64 = r.get(0)?;
                let mode_s: String = r.get(8)?;
                let own: i64 = r.get(9)?;
                Ok(CompanyRow {
                    id: u64::try_from(id).unwrap_or(0),
                    name: r.get(1)?,
                    country: r.get(2)?,
                    preset: r.get(3)?,
                    legal_form: r.get(4)?,
                    vat_id: r.get(5)?,
                    iban: r.get(6)?,
                    city: r.get(7)?,
                    consolidation_mode: ConsolidationMode::parse(&mode_s),
                    ownership_bps: u32::try_from(own.max(0)).unwrap_or(10_000),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Return IDs of entities legally admissible into HGB § 290 `Vollkonsolidierung`
    /// (strictly excluding minority/associate stakes like 29% per § 311 HGB and personal portfolios).
    pub fn controlled_company_ids(&self) -> Result<Vec<CompanyId>, StoreError> {
        Ok(self
            .list_companies()?
            .into_iter()
            .filter(|c| c.consolidation_mode.included_in_full_consolidation(c.ownership_bps))
            .map(|c| c.id)
            .collect())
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
        let tx = self.conn.transaction()?;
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
        let tx = self.conn.transaction()?;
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

    pub fn get_pos_receipt_for_print(
        &self,
        company_id: CompanyId,
        receipt_id: Option<u64>,
    ) -> Result<Option<PosReceiptPrintRow>, StoreError> {
        let list = self.list_recent_pos_receipts(company_id, 50)?;
        if let Some(target_id) = receipt_id {
            Ok(list.into_iter().find(|r| r.id == target_id))
        } else {
            Ok(list.into_iter().next())
        }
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

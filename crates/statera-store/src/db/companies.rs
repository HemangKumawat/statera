//! Multi-entity company management & HGB § 290 / § 311 consolidation control scope.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::security::ConsolidationMode;

use crate::db::{CompanyRow, StateraDb, StoreError, to_i64, to_u64};
use crate::german::clean_room_de_skr03_accounts;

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
}

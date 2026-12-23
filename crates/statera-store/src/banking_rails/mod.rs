//! Wave 1.3b Multi-Rail Open Banking Suite — ALL rails ship simultaneously in Ring 1 Core
//! and are selected at runtime per bank account (`bank_rail_configs`):
//! 1. `FinTs3Hbci` (`FinTS 3.0` / `HBCI` German Sparkasse/Volksbank/VR-Bank/DKB/Commerzbank)
//! 2. `Ebics3` (`EBICS 3.0` `H005`/`H006` German corporate treasury & multi-bank)
//! 3. `Psd2OpenBanking` (Berlin Group `NextGenPSD2` / `GoCardless` / `Tink` `OAuth2` AIS/PIS)
//! 4. `FileImport` (universal `CAMT.053`, `CAMT.054`, SWIFT `MT940`, CSV fallback)

pub mod ebics;
pub mod fints;
pub mod mt940;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

pub use ebics::{
    EbicsResponseSummary, build_ebics_btd_request, build_ebics_btu_request, parse_ebics_response,
};
pub use fints::{
    FinTsAuthSpec, FinTsResponse, build_fints_hkcaz_request, build_fints_hkccs_sepa_request,
    build_fints_hkkaz_request, build_fints_sync_dialog, parse_fints_response,
};
pub use mt940::parse_mt940_entries;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BankRailKind {
    FinTs3Hbci,
    Ebics3,
    Psd2OpenBanking,
    AqBankingBridge,
    FileImport,
}

impl BankRailKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fints_3_hbci" | "fints" | "hbci" => Self::FinTs3Hbci,
            "ebics_3" | "ebics" => Self::Ebics3,
            "psd2_open_banking" | "psd2" | "open_banking" => Self::Psd2OpenBanking,
            "aqbanking_bridge" | "aqbanking" | "hibiscus" | "hibiscus_bridge" => {
                Self::AqBankingBridge
            }
            _ => Self::FileImport,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FinTs3Hbci => "fints_3_hbci",
            Self::Ebics3 => "ebics_3",
            Self::Psd2OpenBanking => "psd2_open_banking",
            Self::AqBankingBridge => "aqbanking_bridge",
            Self::FileImport => "file_import",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankRailConfigRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub account_label: String,
    pub iban: String,
    pub bic: String,
    pub rail_kind: BankRailKind,
    pub endpoint: String,
    pub bank_code: String,
    pub user_id: String,
    pub customer_id: String,
    pub config_json: String,
    pub last_sync_at: Option<String>,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewBankRailConfig {
    pub account_label: String,
    pub iban: String,
    #[serde(default)]
    pub bic: String,
    pub rail_kind: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub bank_code: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub customer_id: String,
    #[serde(default = "default_json_obj")]
    pub config_json: String,
}

fn default_json_obj() -> String {
    "{}".to_owned()
}

fn config_has_redacted_marker(raw: &str) -> bool {
    crate::vault_pq::config_json_contains_redacted_marker(raw)
}

fn redact_rail_config_json(raw: &str) -> String {
    crate::vault_pq::redact_config_json_secrets(raw)
}

impl StateraDb {
    /// Configure or update a per-account banking rail (`FinTS 3.0`, `EBICS 3.0`, `PSD2`, or `FileImport`).
    pub fn upsert_bank_rail_config(
        &mut self,
        company_id: CompanyId,
        spec: &NewBankRailConfig,
    ) -> Result<BankRailConfigRow, StoreError> {
        let iban = spec.iban.replace(' ', "").to_ascii_uppercase();
        if !statera_core::bank_drivers::validate_iban_checksum(&iban) {
            return Err(StoreError::Integrity(format!("invalid IBAN Mod-97 checksum: '{iban}'")));
        }
        let kind = BankRailKind::parse(&spec.rail_kind);
        let existing: Option<(String, String)> = self.conn_ref().query_row(
            "SELECT endpoint, rail_kind FROM bank_rail_configs WHERE company_id = ?1 AND iban = ?2",
            params![to_i64(company_id)?, iban],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        let norm_ep = spec.endpoint.trim().trim_end_matches('/');
        let same_target = existing.as_ref().is_some_and(|(ep, rk)| {
            rk == kind.as_str() && ep.trim().trim_end_matches('/') == norm_ep
        });
        let has_marker = config_has_redacted_marker(&spec.config_json);
        if !same_target && has_marker {
            return Err(StoreError::Forbidden(
                "Bank rail credentials cannot be preserved with [REDACTED]/[VAULT] when changing or initializing endpoint or rail_kind".to_owned(),
            ));
        }
        let stored_cfg = if let Some(vdir) = self.default_vault_dir() {
            let slot = format!("bank_rail:{iban}");
            crate::vault_pq::seal_config_json_secrets_to_vault_reset(&vdir, company_id, &slot, &spec.config_json, !same_target)?
        } else {
            spec.config_json.clone()
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO bank_rail_configs
             (company_id, account_label, iban, bic, rail_kind, endpoint, bank_code, user_id, customer_id, config_json, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11)
             ON CONFLICT(company_id, iban) DO UPDATE SET
               account_label = excluded.account_label,
               bic = excluded.bic,
               rail_kind = excluded.rail_kind,
               endpoint = excluded.endpoint,
               bank_code = excluded.bank_code,
               user_id = excluded.user_id,
               customer_id = excluded.customer_id,
               config_json = excluded.config_json,
               active = 1",
            params![
                to_i64(company_id)?,
                spec.account_label.trim(),
                iban,
                spec.bic.trim().to_ascii_uppercase(),
                kind.as_str(),
                spec.endpoint.trim(),
                spec.bank_code.trim(),
                spec.user_id.trim(),
                spec.customer_id.trim(),
                stored_cfg,
                now
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM bank_rail_configs WHERE company_id = ?1 AND iban = ?2",
            params![to_i64(company_id)?, iban],
            |r| r.get(0),
        )?;
        let mut row = self
            .get_bank_rail_config(company_id, to_u64(id)?)?
            .ok_or_else(|| StoreError::NotFound(format!("bank rail {id}")))?;
        row.config_json = redact_rail_config_json(&row.config_json);
        Ok(row)
    }

    pub fn get_bank_rail_config(
        &self,
        company_id: CompanyId,
        rail_id: u64,
    ) -> Result<Option<BankRailConfigRow>, StoreError> {
        let row = self.conn_ref()
            .query_row(
                "SELECT id, account_label, iban, bic, rail_kind, endpoint, bank_code,
                        user_id, customer_id, config_json, last_sync_at, active, created_at
                 FROM bank_rail_configs WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(rail_id)?],
                |r| {
                    let k: String = r.get(4)?;
                    let act: i64 = r.get(11)?;
                    Ok(BankRailConfigRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id,
                        account_label: r.get(1)?,
                        iban: r.get(2)?,
                        bic: r.get(3)?,
                        rail_kind: BankRailKind::parse(&k),
                        endpoint: r.get(5)?,
                        bank_code: r.get(6)?,
                        user_id: r.get(7)?,
                        customer_id: r.get(8)?,
                        config_json: r.get(9)?,
                        last_sync_at: r.get(10)?,
                        active: act != 0,
                        created_at: r.get(12)?,
                    })
                },
            )
            .optional()?;
        match (row, self.default_vault_dir()) {
            (Some(mut cfg), Some(vdir)) => {
                cfg.config_json = crate::vault_pq::rehydrate_config_json_secrets_from_vault(&vdir, company_id, &format!("bank_rail:{}", cfg.iban), &cfg.config_json)?;
                Ok(Some(cfg))
            }
            (r, _) => Ok(r),
        }
    }

    pub fn list_bank_rail_configs(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<BankRailConfigRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, account_label, iban, bic, rail_kind, endpoint, bank_code,
                    user_id, customer_id, config_json, last_sync_at, active, created_at
             FROM bank_rail_configs WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let k: String = r.get(4)?;
                let act: i64 = r.get(11)?;
                Ok(BankRailConfigRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    account_label: r.get(1)?,
                    iban: r.get(2)?,
                    bic: r.get(3)?,
                    rail_kind: BankRailKind::parse(&k),
                    endpoint: r.get(5)?,
                    bank_code: r.get(6)?,
                    user_id: r.get(7)?,
                    customer_id: r.get(8)?,
                    config_json: redact_rail_config_json(&r.get::<_, String>(9)?),
                    last_sync_at: r.get(10)?,
                    active: act != 0,
                    created_at: r.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_bank_rail_synced(
        &mut self,
        company_id: CompanyId,
        rail_id: u64,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE bank_rail_configs SET last_sync_at = ?1 WHERE company_id = ?2 AND id = ?3",
            params![now, to_i64(company_id)?, to_i64(rail_id)?],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mt940_fints_and_ebics_roundtrip() {
        let mt = ":20:STMT20261209\r\n:25:10050000/1234567890\r\n:60F:C261209EUR1000,00\r\n\
                  :61:2612091209C1725,00NTRFNONREF//BANK-MT-01\r\n\
                  :86:166?00SEPA UEBERWEISUNG?20RE-2026-0042?32MUSTERKUNDE AG\r\n\
                  :61:2612091209D45,50NTRFREF-FEE\r\n\
                  :86:Bankgebuehr\r\n\
                  :62F:C261209EUR2679,50\r\n";
        let entries = parse_mt940_entries(mt).expect("valid mt940");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].amount_minor, 172_500);
        assert!(entries[0].is_credit);
        assert_eq!(entries[0].booking_date, "2026-12-09");
        assert!(entries[0].remittance_info.contains("RE-2026-0042"));
        assert!(!entries[1].is_credit);
        assert_eq!(entries[1].amount_minor, 4_550);

        let fints_req = build_fints_hkcaz_request(
            &FinTsAuthSpec {
                bank_code: "10050000".to_owned(),
                user_id: "user1".to_owned(),
                pin: "12345".to_owned(),
                product_id: "STATERA-FINTS".to_owned(),
                dialog_id: "DLG-1".to_owned(),
                system_id: "SYS-1".to_owned(),
                tan_process: "4".to_owned(),
            },
            "DE89370400440532013000",
            "BELADEBEXXX",
            "20261201",
            "20261209",
        );
        assert_ne!(fints_req, "");

        let resp_raw = format!(
            "HNHBK:1:3+000000000100+300+DLG-1+2'\
             HIRMG:2:2+0010::Nachricht entgegengenommen'\
             HICAZ:3:1:3+@{len}@{mt}'\
             HNHBS:4:1+2'",
            len = mt.len()
        );
        let parsed = parse_fints_response(&resp_raw);
        assert_eq!(parsed.dialog_id, "DLG-1");
        assert!(parsed.return_codes.contains(&"0010".to_owned()));
        assert_eq!(parsed.binary_payloads.len(), 1);

        let btd = build_ebics_btd_request("HOSTDE", "PARTNER1", "USER1", "C53", "2026-12-01", "2026-12-09");
        assert!(btd.contains("ebicsRequest"));
        assert!(btd.contains("C53"));
        let btu = build_ebics_btu_request("HOSTDE", "PARTNER1", "USER1", "CCT", b"<Document/>");
        assert!(btu.contains("BTU"));
    }
}

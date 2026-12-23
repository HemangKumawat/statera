//! Persistent Swappable German Bank Mini-Module Registry (`installed_bank_drivers`)
//! + One-Click IBAN-to-Rail Account Connection.

use std::collections::HashMap;

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::bank_drivers::{
    BankDriverManifest, builtin_german_bank_drivers, detect_german_bank_from_iban,
    validate_bank_driver_manifest,
};
use statera_pqc::sha3_256_hex;

use crate::banking_rails::{BankRailConfigRow, NewBankRailConfig};
use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankDriverStatusRow {
    pub manifest: BankDriverManifest,
    pub installed: bool,
    pub source_kind: String,
    pub source_url: String,
    pub manifest_sha3_hex: String,
    pub sig_verified: bool,
    pub installed_at: String,
}

impl StateraDb {
    pub fn list_bank_drivers_status(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<BankDriverStatusRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT slug, source_kind, source_url, manifest_json, manifest_sha3_hex, sig_verified, installed_at
             FROM installed_bank_drivers WHERE company_id = ?1 ORDER BY slug ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut installed_map: HashMap<String, (String, String, BankDriverManifest, String, bool, String)> =
            HashMap::new();
        for row in rows {
            let (slug, sk, su, mj, sha, sv, ts) = row?;
            if let Ok(m) = serde_json::from_str::<BankDriverManifest>(&mj) {
                installed_map.insert(slug, (sk, su, m, sha, sv, ts));
            }
        }
        let mut out = Vec::new();
        for m in builtin_german_bank_drivers() {
            if let Some((sk, su, inst_m, sha, sv, ts)) = installed_map.remove(&m.slug) {
                out.push(BankDriverStatusRow {
                    manifest: inst_m,
                    installed: true,
                    source_kind: sk,
                    source_url: su,
                    manifest_sha3_hex: sha,
                    sig_verified: sv,
                    installed_at: ts,
                });
            } else {
                out.push(BankDriverStatusRow {
                    manifest: m,
                    installed: false,
                    source_kind: "catalog".to_owned(),
                    source_url: String::new(),
                    manifest_sha3_hex: String::new(),
                    sig_verified: false,
                    installed_at: String::new(),
                });
            }
        }
        for (_, (sk, su, inst_m, sha, sv, ts)) in installed_map {
            out.push(BankDriverStatusRow {
                manifest: inst_m,
                installed: true,
                source_kind: sk,
                source_url: su,
                manifest_sha3_hex: sha,
                sig_verified: sv,
                installed_at: ts,
            });
        }
        Ok(out)
    }

    /// Install or swap a German bank mini-module (`bundled` or `github` fetched + verified).
    pub fn install_bank_driver(
        &mut self,
        company_id: CompanyId,
        manifest: &BankDriverManifest,
        source_kind: &str,
        source_url: &str,
        raw_bytes: &[u8],
        sig_verified: bool,
    ) -> Result<BankDriverStatusRow, StoreError> {
        validate_bank_driver_manifest(manifest).map_err(StoreError::Integrity)?;
        let manifest_json = serde_json::to_string(manifest)?;
        let sha = sha3_256_hex(if raw_bytes.is_empty() {
            manifest_json.as_bytes()
        } else {
            raw_bytes
        });
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO installed_bank_drivers
             (company_id, slug, name, version, source_kind, source_url, manifest_json, manifest_sha3_hex, sig_verified, installed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(company_id, slug) DO UPDATE SET
               name = excluded.name, version = excluded.version, source_kind = excluded.source_kind,
               source_url = excluded.source_url, manifest_json = excluded.manifest_json,
               manifest_sha3_hex = excluded.manifest_sha3_hex, sig_verified = excluded.sig_verified,
               installed_at = excluded.installed_at",
            params![
                to_i64(company_id)?,
                manifest.slug,
                manifest.name,
                manifest.version,
                source_kind,
                source_url,
                manifest_json,
                sha,
                i64::from(sig_verified),
                now
            ],
        )?;
        Ok(BankDriverStatusRow {
            manifest: manifest.clone(),
            installed: true,
            source_kind: source_kind.to_owned(),
            source_url: source_url.to_owned(),
            manifest_sha3_hex: sha,
            sig_verified,
            installed_at: now,
        })
    }

    pub fn remove_bank_driver(&mut self, company_id: CompanyId, slug: &str) -> Result<(), StoreError> {
        let changed = self.conn_ref().execute(
            "DELETE FROM installed_bank_drivers WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug.trim().to_ascii_lowercase()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("installed bank driver '{slug}'")));
        }
        Ok(())
    }

    /// Connect a German bank account directly from an installed bank mini-module + IBAN.
    #[expect(clippy::too_many_arguments, reason = "explicit bank rail connection parameters")]
    pub fn connect_bank_account_with_driver(
        &mut self,
        company_id: CompanyId,
        driver: &BankDriverManifest,
        account_label: &str,
        iban: &str,
        rail_override: Option<&str>,
        endpoint_override: Option<&str>,
        user_id: &str,
        customer_id: &str,
    ) -> Result<BankRailConfigRow, StoreError> {
        let detected = detect_german_bank_from_iban(iban);
        let rail = rail_override
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&driver.primary_rail);
        let endpoint = endpoint_override
            .filter(|s| !s.trim().is_empty())
            .map_or_else(
                || {
                    if rail.contains("ebics") {
                        driver.ebics_url.clone()
                    } else if rail == "aqbanking_bridge" {
                        let fl = driver.fints_url.trim().to_ascii_lowercase();
                        if fl.starts_with("http://127.0.0.1:") || fl.starts_with("http://localhost:") || fl.starts_with("http://[::1]:") {
                            driver.fints_url.clone()
                        } else {
                            String::new()
                        }
                    } else {
                        driver.fints_url.clone()
                    }
                },
                str::to_owned,
            );
        if !detected.iban_valid_checksum {
            return Err(StoreError::Integrity(
                "IBAN failed ISO 7064 Mod-97 checksum validation — verify account IBAN before connecting bank rail".to_owned(),
            ));
        }
        let cfg_json = serde_json::json!({
            "driver_slug": driver.slug,
            "driver_version": driver.version,
            "ebics_host_id": driver.ebics_host_id,
            "ebics_version": driver.ebics_version,
            "tan_methods": driver.tan_methods,
            "iban_checksum_valid": detected.iban_valid_checksum,
        })
        .to_string();
        let label = if account_label.trim().is_empty() {
            driver.name.clone()
        } else {
            account_label.trim().to_owned()
        };
        self.upsert_bank_rail_config(
            company_id,
            &NewBankRailConfig {
                account_label: label,
                iban: detected.iban_normalized,
                bic: driver.bic_prefix.clone(),
                rail_kind: rail.to_owned(),
                endpoint,
                bank_code: detected.blz,
                user_id: user_id.trim().to_owned(),
                customer_id: customer_id.trim().to_owned(),
                config_json: cfg_json,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use statera_core::bank_drivers::builtin_german_bank_drivers;

    use crate::db::StateraDb;

    #[test]
    fn install_swap_and_connect_sparkasse_and_commerzbank_drivers() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("Gastro Bank GmbH", "DE", "skr03", "DE123456789").expect("init");
        let drivers = builtin_german_bank_drivers();
        let cb = drivers.iter().find(|d| d.slug == "de-commerzbank").expect("cb");
        let bsk = drivers.iter().find(|d| d.slug == "de-sparkasse-berlin").expect("bsk");

        db.install_bank_driver(1, cb, "github", "https://raw.githubusercontent.com/statera/banks/de-commerzbank/bank.toml", b"test", true)
            .expect("install cb");
        db.install_bank_driver(1, bsk, "bundled", "", b"", true)
            .expect("install bsk");

        let rail_cb = db
            .connect_bank_account_with_driver(
                1,
                cb,
                "Commerzbank Betriebskonto",
                "DE89 3704 0044 0532 0130 00",
                Some("ebics_3"),
                None,
                "CB-USER-1",
                "CB-CUST-1",
            )
            .expect("connect cb");
        assert_eq!(rail_cb.bank_code, "37040044");
        assert_eq!(rail_cb.endpoint, "https://ebicsveu.commerzbank.com/ebicsweb/ebicsweb");

        let rail_bsk = db
            .connect_bank_account_with_driver(
                1,
                bsk,
                "Berliner Sparkasse Kasse",
                "DE73 1005 0000 0000 0000 01",
                None,
                None,
                "SPK-USER",
                "SPK-CUST",
            )
            .expect("connect bsk");
        assert_eq!(rail_bsk.bank_code, "10050000");
        assert_eq!(rail_bsk.endpoint, "https://banking-be3.s-fints-pt-be.de/fints30");
    }
}

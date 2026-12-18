//! Wave 1.3b Multi-TSE Adapter Suite (`Fiskaly Cloud v2`, `Swissbit USB Local`,
//! `NonFiscal`, `DevSandbox`) — selectable per physical `Kasse` (`fiscal_registers`),
//! strictly enforcing ONE unique `client_id` per physical cash register (`§ 146a AO`),
//! plus `DSFinV-K 2.3/3.0` ZIP & 1-Click `§ 146b AO` `Kassennachschau` bundle generation.

pub mod dsfinvk;
pub mod kassenmeldung;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::pos::{TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

pub use dsfinvk::{
    build_dsfinvk_zip, build_kassennachschau_zip, render_dsfinvk_index_xml,
};
pub use kassenmeldung::{
    KassenmeldungRegisterEntry, KassenmeldungReport, render_kassenmeldung_brutto_xml,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TseAdapterKind {
    FiskalyCloudV2,
    SwissbitUsbLocal,
    NonFiscal,
    DevSandbox,
}

impl TseAdapterKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fiskaly_cloud_v2" | "fiskaly" => Self::FiskalyCloudV2,
            "swissbit_usb_local" | "swissbit" => Self::SwissbitUsbLocal,
            "non_fiscal" | "international" => Self::NonFiscal,
            _ => Self::DevSandbox,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FiskalyCloudV2 => "fiskaly_cloud_v2",
            Self::SwissbitUsbLocal => "swissbit_usb_local",
            Self::NonFiscal => "non_fiscal",
            Self::DevSandbox => "dev_sandbox",
        }
    }

    pub const fn to_provider_kind(self) -> TseProviderKind {
        match self {
            Self::FiskalyCloudV2 => TseProviderKind::FiskalyCloudV2,
            Self::SwissbitUsbLocal => TseProviderKind::SwissbitLocal,
            Self::NonFiscal | Self::DevSandbox => TseProviderKind::SandboxUnverified,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FiscalRegisterRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub register_code: String,
    pub venue_name: String,
    pub adapter_kind: TseAdapterKind,
    pub tss_id: String,
    pub client_id: String,
    pub endpoint: String,
    pub config_json: String,
    pub registered_elster: bool,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewFiscalRegister {
    pub register_code: String,
    #[serde(default)]
    pub venue_name: String,
    pub adapter_kind: String,
    #[serde(default)]
    pub tss_id: String,
    pub client_id: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default = "default_json_obj")]
    pub config_json: String,
    #[serde(default)]
    pub registered_elster: bool,
}

fn default_json_obj() -> String {
    "{}".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TseTransactionRow {
    pub id: u64, pub company_id: CompanyId, pub register_id: u64, pub client_id: String, pub tx_id: String,
    pub tx_number: u64, pub adapter_kind: TseAdapterKind, pub certified_bsi: bool, pub process_type: String,
    pub process_data: String, pub gross_minor: MinorUnits, pub vat19_minor: MinorUnits, pub vat7_minor: MinorUnits,
    pub vat0_minor: MinorUnits, pub signature_b64: String, pub signature_counter: u64, pub log_time_start: String,
    pub log_time_end: String, pub serial_number: String,
}

#[derive(Debug, Clone)]
pub struct NewTseTransaction {
    pub register_id: u64, pub client_id: String, pub tx_id: String, pub tx_number: u64, pub adapter_kind: TseAdapterKind,
    pub certified_bsi: bool, pub process_type: String, pub process_data: String, pub gross_minor: MinorUnits,
    pub vat19_minor: MinorUnits, pub vat7_minor: MinorUnits, pub vat0_minor: MinorUnits, pub signature_b64: String,
    pub signature_counter: u64, pub log_time_start: String, pub log_time_end: String, pub serial_number: String,
}

impl TseTransactionRow {
    pub fn to_stamp(&self) -> TseStamp {
        TseStamp {
            provider: self.adapter_kind.to_provider_kind(),
            tse_serial: self.serial_number.clone(),
            transaction_number: self.tx_number,
            signature_counter: self.signature_counter,
            signature_value: self.signature_b64.clone(),
            certified_bsi: self.certified_bsi,
        }
    }
}

fn redact_tse_value_recursive(val: &mut serde_json::Value) {
    match val {
        serde_json::Value::Object(obj) => {
            for (k, v) in obj.iter_mut() {
                let kl = k.to_ascii_lowercase();
                let is_sensitive = kl.contains("secret")
                    || kl.contains("key")
                    || kl.contains("pin")
                    || kl.contains("puk")
                    || kl.contains("pass")
                    || kl.contains("token");
                if is_sensitive {
                    let empty_str = v.as_str().is_some_and(str::is_empty);
                    if !v.is_null() && !empty_str {
                        *v = serde_json::Value::String("[REDACTED]".to_owned());
                    }
                } else {
                    redact_tse_value_recursive(v);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                redact_tse_value_recursive(item);
            }
        }
        _ => {}
    }
}

fn redact_tse_config_json(raw: &str) -> String {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return "{}".to_owned();
    };
    redact_tse_value_recursive(&mut val);
    val.to_string()
}

fn json_contains_redacted_marker(val: &serde_json::Value) -> bool {
    match val {
        serde_json::Value::String(s) => s.contains("[REDACTED]"),
        serde_json::Value::Array(arr) => arr.iter().any(json_contains_redacted_marker),
        serde_json::Value::Object(obj) => obj.values().any(json_contains_redacted_marker),
        _ => false,
    }
}

fn norm_tse_endpoint(kind: TseAdapterKind, ep: &str) -> &str {
    let s = ep.trim().trim_end_matches('/');
    if kind == TseAdapterKind::FiskalyCloudV2 { s.trim_end_matches("/api/v2").trim_end_matches('/') } else { s }
}

fn merge_preserved_value_recursive(inc: &mut serde_json::Value, ex: &serde_json::Value) {
    if let (Some(iobj), Some(eobj)) = (inc.as_object_mut(), ex.as_object()) {
        for (k, v) in iobj.iter_mut() {
            if v.as_str() == Some("[REDACTED]") && let Some(prev) = eobj.get(k) {
                *v = prev.clone();
            } else if let Some(prev) = eobj.get(k) {
                merge_preserved_value_recursive(v, prev);
            }
        }
        for (k, v) in eobj {
            if !iobj.contains_key(k) {
                iobj.insert(k.clone(), v.clone());
            }
        }
    }
}

fn merge_preserved_tse_secrets(existing_json: Option<&str>, incoming_json: &str) -> String {
    let Ok(mut inc) = serde_json::from_str::<serde_json::Value>(incoming_json) else { return incoming_json.to_owned(); };
    let Some(ex_raw) = existing_json else { return incoming_json.to_owned(); };
    let Ok(ex) = serde_json::from_str::<serde_json::Value>(ex_raw) else { return incoming_json.to_owned(); };
    merge_preserved_value_recursive(&mut inc, &ex);
    inc.to_string()
}

impl StateraDb {
    /// Register or update a physical `Kasse` (`fiscal_registers`) enforcing one unique `client_id`
    /// per physical register (`§ 146a AO`).
    pub fn upsert_fiscal_register(
        &mut self,
        company_id: CompanyId,
        spec: &NewFiscalRegister,
    ) -> Result<FiscalRegisterRow, StoreError> {
        let client_id = spec.client_id.trim();
        let reg_code = spec.register_code.trim();
        if client_id.is_empty() || reg_code.is_empty() {
            return Err(StoreError::Integrity("register_code and unique physical client_id are required".to_owned()));
        }
        let existing: Option<(String, String, String)> = self.conn_ref().query_row(
            "SELECT endpoint, adapter_kind, config_json FROM fiscal_registers WHERE company_id = ?1 AND client_id = ?2",
            params![to_i64(company_id)?, client_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        let has_redacted_marker = spec.config_json.contains("[REDACTED]")
            || serde_json::from_str::<serde_json::Value>(&spec.config_json).is_ok_and(|v| json_contains_redacted_marker(&v));
        let kind = TseAdapterKind::parse(&spec.adapter_kind);
        let norm_ep = norm_tse_endpoint(kind, &spec.endpoint);
        let same_target = existing.as_ref().is_some_and(|(ep, ak, _)| {
            ak == kind.as_str() && norm_tse_endpoint(kind, ep) == norm_ep
        });
        if existing.is_some() && !same_target && has_redacted_marker {
            return Err(StoreError::Forbidden(
                "TSE credentials cannot be preserved with [REDACTED] when changing the register endpoint or adapter".to_owned(),
            ));
        }
        let existing_cfg = existing.map(|(_, _, c)| c);
        let merged_cfg = if same_target {
            merge_preserved_tse_secrets(existing_cfg.as_deref(), &spec.config_json)
        } else {
            spec.config_json.clone()
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO fiscal_registers
             (company_id, register_code, venue_name, adapter_kind, tss_id, client_id, endpoint, config_json, registered_elster, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)
             ON CONFLICT(company_id, client_id) DO UPDATE SET
               register_code = excluded.register_code,
               venue_name = excluded.venue_name,
               adapter_kind = excluded.adapter_kind,
               tss_id = excluded.tss_id,
               endpoint = excluded.endpoint,
               config_json = excluded.config_json,
               registered_elster = excluded.registered_elster,
               active = 1",
            params![
                to_i64(company_id)?, reg_code, spec.venue_name.trim(), kind.as_str(),
                spec.tss_id.trim(), client_id, norm_ep, merged_cfg, i64::from(spec.registered_elster), now
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM fiscal_registers WHERE company_id = ?1 AND client_id = ?2",
            params![to_i64(company_id)?, client_id],
            |r| r.get(0),
        )?;
        self.get_fiscal_register(company_id, to_u64(id)?)?
            .ok_or_else(|| StoreError::NotFound(format!("fiscal register {id}")))
    }

    /// Internal-only unredacted lookup for live TSE signing adapters (never expose over HTTP).
    pub fn get_fiscal_register_raw(
        &self,
        company_id: CompanyId,
        register_id: u64,
    ) -> Result<Option<FiscalRegisterRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, register_code, venue_name, adapter_kind, tss_id, client_id, endpoint,
                        config_json, registered_elster, active, created_at
                 FROM fiscal_registers WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(register_id)?],
                |r| {
                    let id: i64 = r.get(0)?;
                    let k: String = r.get(3)?;
                    let el: i64 = r.get(8)?;
                    let act: i64 = r.get(9)?;
                    Ok(FiscalRegisterRow {
                        id: u64::try_from(id).unwrap_or(0),
                        company_id,
                        register_code: r.get(1)?,
                        venue_name: r.get(2)?,
                        adapter_kind: TseAdapterKind::parse(&k),
                        tss_id: r.get(4)?,
                        client_id: r.get(5)?,
                        endpoint: r.get(6)?,
                        config_json: r.get(7)?,
                        registered_elster: el != 0,
                        active: act != 0,
                        created_at: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn get_fiscal_register(
        &self,
        company_id: CompanyId,
        register_id: u64,
    ) -> Result<Option<FiscalRegisterRow>, StoreError> {
        Ok(self.get_fiscal_register_raw(company_id, register_id)?.map(|mut r| {
            r.config_json = redact_tse_config_json(&r.config_json);
            r
        }))
    }

    pub fn list_fiscal_registers(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<FiscalRegisterRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, register_code, venue_name, adapter_kind, tss_id, client_id, endpoint,
                    config_json, registered_elster, active, created_at
             FROM fiscal_registers WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let id: i64 = r.get(0)?;
                let k: String = r.get(3)?;
                let el: i64 = r.get(8)?;
                let act: i64 = r.get(9)?;
                let raw_cfg: String = r.get(7)?;
                Ok(FiscalRegisterRow {
                    id: u64::try_from(id).unwrap_or(0),
                    company_id,
                    register_code: r.get(1)?,
                    venue_name: r.get(2)?,
                    adapter_kind: TseAdapterKind::parse(&k),
                    tss_id: r.get(4)?,
                    client_id: r.get(5)?,
                    endpoint: r.get(6)?,
                    config_json: redact_tse_config_json(&raw_cfg),
                    registered_elster: el != 0,
                    active: act != 0,
                    created_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Server-authoritative BSI TSE verification for German `de_prod` checkout (`KassenSichV`):
    /// refuses any client-fabricated `TseStamp` not minted by a live server-recorded
    /// `certified_bsi = 1` row in `tse_transactions` matching `company_id` & `expected_gross_minor`, and refuses replays.
    pub fn verify_server_certified_tse_stamp(
        &self,
        company_id: CompanyId,
        stamp: &TseStamp,
        expected_gross_minor: u64,
    ) -> Result<(), StoreError> {
        if !stamp.certified_bsi
            || stamp.provider == TseProviderKind::SandboxUnverified
            || stamp.tse_serial.trim().is_empty()
            || stamp.signature_counter == 0
            || stamp.signature_value.trim().is_empty()
        {
            return Err(StoreError::Forbidden(
                "Uncertified or sandbox TSE stamp rejected in de_prod mode".to_owned(),
            ));
        }
        let recorded: Option<(i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT gross_minor, consumed FROM tse_transactions
                 WHERE company_id = ?1 AND certified_bsi = 1
                   AND serial_number = ?2 AND tx_number = ?3
                   AND signature_counter = ?4 AND signature_b64 = ?5
                 LIMIT 1",
                params![
                    to_i64(company_id)?,
                    stamp.tse_serial.trim(),
                    to_i64(stamp.transaction_number)?,
                    to_i64(stamp.signature_counter)?,
                    stamp.signature_value.trim(),
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((rec_gross, consumed)) = recorded else {
            return Err(StoreError::Forbidden(
                "TSE stamp not verified against a live server-signed BSI tse_transactions record".to_owned(),
            ));
        };
        if consumed != 0 {
            return Err(StoreError::Conflict(
                "TSE stamp has already been consumed by a prior checkout".to_owned(),
            ));
        }
        if to_u64(rec_gross)? != expected_gross_minor {
            return Err(StoreError::Forbidden(format!(
                "TSE stamp signed gross {rec_gross} does not match checkout gross {expected_gross_minor}"
            )));
        }
        let used: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM pos_receipts
             WHERE tse_serial = ?1 AND tse_sig_counter = ?2 AND tse_sig_value = ?3",
            params![
                stamp.tse_serial.trim(),
                to_i64(stamp.signature_counter)?,
                stamp.signature_value.trim(),
            ],
            |r| r.get(0),
        )?;
        if used > 0 {
            return Err(StoreError::Conflict(
                "TSE stamp has already been consumed by a prior POS receipt".to_owned(),
            ));
        }
        Ok(())
    }

    /// Atomically consume a verified `DeProd` BSI TSE stamp (prevents replay on 100%-voucher checkouts).
    pub fn mark_tse_stamp_consumed(
        &self,
        company_id: CompanyId,
        stamp: &TseStamp,
    ) -> Result<(), StoreError> {
        let n = self.conn_ref().execute(
            "UPDATE tse_transactions SET consumed = 1
             WHERE company_id = ?1 AND certified_bsi = 1 AND consumed = 0
               AND serial_number = ?2 AND tx_number = ?3
               AND signature_counter = ?4 AND signature_b64 = ?5",
            params![
                to_i64(company_id)?,
                stamp.tse_serial.trim(),
                to_i64(stamp.transaction_number)?,
                to_i64(stamp.signature_counter)?,
                stamp.signature_value.trim(),
            ],
        )?;
        if n == 0 {
            return Err(StoreError::Conflict(
                "TSE stamp was already consumed concurrently".to_owned(),
            ));
        }
        Ok(())
    }

    pub fn record_tse_transaction(&mut self, company_id: CompanyId, spec: &NewTseTransaction) -> Result<TseTransactionRow, StoreError> {
        self.conn_ref().execute(
            "INSERT INTO tse_transactions (company_id, register_id, client_id, tx_id, tx_number, adapter_kind, certified_bsi, process_type, process_data, gross_minor, vat19_minor, vat7_minor, vat0_minor, signature_b64, signature_counter, log_time_start, log_time_end, serial_number)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
            params![
                to_i64(company_id)?, to_i64(spec.register_id)?, spec.client_id, spec.tx_id, to_i64(spec.tx_number)?,
                spec.adapter_kind.as_str(), i64::from(spec.certified_bsi), spec.process_type, spec.process_data,
                to_i64(spec.gross_minor)?, to_i64(spec.vat19_minor)?, to_i64(spec.vat7_minor)?, to_i64(spec.vat0_minor)?,
                spec.signature_b64, to_i64(spec.signature_counter)?, spec.log_time_start, spec.log_time_end, spec.serial_number,
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(TseTransactionRow {
            id, company_id, register_id: spec.register_id, client_id: spec.client_id.clone(), tx_id: spec.tx_id.clone(),
            tx_number: spec.tx_number, adapter_kind: spec.adapter_kind, certified_bsi: spec.certified_bsi,
            process_type: spec.process_type.clone(), process_data: spec.process_data.clone(), gross_minor: spec.gross_minor,
            vat19_minor: spec.vat19_minor, vat7_minor: spec.vat7_minor, vat0_minor: spec.vat0_minor,
            signature_b64: spec.signature_b64.clone(), signature_counter: spec.signature_counter,
            log_time_start: spec.log_time_start.clone(), log_time_end: spec.log_time_end.clone(), serial_number: spec.serial_number.clone(),
        })
    }

    pub fn list_tse_transactions(&self, company_id: CompanyId) -> Result<Vec<TseTransactionRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, register_id, client_id, tx_id, tx_number, adapter_kind, certified_bsi, process_type, process_data, gross_minor, vat19_minor, vat7_minor, vat0_minor, signature_b64, signature_counter, log_time_start, log_time_end, serial_number
             FROM tse_transactions WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let (k, cert): (String, i64) = (r.get(5)?, r.get(6)?);
                Ok(TseTransactionRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0), company_id,
                    register_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0), client_id: r.get(2)?, tx_id: r.get(3)?,
                    tx_number: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0), adapter_kind: TseAdapterKind::parse(&k),
                    certified_bsi: cert != 0, process_type: r.get(7)?, process_data: r.get(8)?,
                    gross_minor: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(0), vat19_minor: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(0),
                    vat7_minor: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(0), vat0_minor: u64::try_from(r.get::<_, i64>(12)?).unwrap_or(0),
                    signature_b64: r.get(13)?, signature_counter: u64::try_from(r.get::<_, i64>(14)?).unwrap_or(0),
                    log_time_start: r.get(15)?, log_time_end: r.get(16)?, serial_number: r.get(17)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

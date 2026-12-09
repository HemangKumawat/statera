//! Wave 1.3b Multi-TSE Adapter Suite (`Fiskaly Cloud v2`, `Swissbit USB Local`,
//! `NonFiscal`, `DevSandbox`) — selectable per physical `Kasse` (`fiscal_registers`),
//! strictly enforcing ONE unique `client_id` per physical cash register (`§ 146a AO`),
//! plus `DSFinV-K 2.3/3.0` ZIP & 1-Click `§ 146b AO` `Kassennachschau` bundle generation.

pub mod dsfinvk;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::pos::{TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

pub use dsfinvk::{
    build_dsfinvk_zip, build_kassennachschau_zip, render_dsfinvk_index_xml,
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
    pub id: u64,
    pub company_id: CompanyId,
    pub register_id: u64,
    pub client_id: String,
    pub tx_id: String,
    pub tx_number: u64,
    pub adapter_kind: TseAdapterKind,
    pub certified_bsi: bool,
    pub process_type: String,
    pub process_data: String,
    pub gross_minor: MinorUnits,
    pub vat19_minor: MinorUnits,
    pub vat7_minor: MinorUnits,
    pub vat0_minor: MinorUnits,
    pub signature_b64: String,
    pub signature_counter: u64,
    pub log_time_start: String,
    pub log_time_end: String,
    pub serial_number: String,
}

#[derive(Debug, Clone)]
pub struct NewTseTransaction {
    pub register_id: u64,
    pub client_id: String,
    pub tx_id: String,
    pub tx_number: u64,
    pub adapter_kind: TseAdapterKind,
    pub certified_bsi: bool,
    pub process_type: String,
    pub process_data: String,
    pub gross_minor: MinorUnits,
    pub vat19_minor: MinorUnits,
    pub vat7_minor: MinorUnits,
    pub vat0_minor: MinorUnits,
    pub signature_b64: String,
    pub signature_counter: u64,
    pub log_time_start: String,
    pub log_time_end: String,
    pub serial_number: String,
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
            return Err(StoreError::Integrity(
                "register_code and unique physical client_id are required".to_owned(),
            ));
        }
        let kind = TseAdapterKind::parse(&spec.adapter_kind);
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
                to_i64(company_id)?,
                reg_code,
                spec.venue_name.trim(),
                kind.as_str(),
                spec.tss_id.trim(),
                client_id,
                spec.endpoint.trim(),
                spec.config_json,
                i64::from(spec.registered_elster),
                now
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

    pub fn get_fiscal_register(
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
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn record_tse_transaction(
        &mut self,
        company_id: CompanyId,
        spec: &NewTseTransaction,
    ) -> Result<TseTransactionRow, StoreError> {
        self.conn_ref().execute(
            "INSERT INTO tse_transactions
             (company_id, register_id, client_id, tx_id, tx_number, adapter_kind, certified_bsi,
              process_type, process_data, gross_minor, vat19_minor, vat7_minor, vat0_minor,
              signature_b64, signature_counter, log_time_start, log_time_end, serial_number)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                to_i64(company_id)?,
                to_i64(spec.register_id)?,
                spec.client_id,
                spec.tx_id,
                to_i64(spec.tx_number)?,
                spec.adapter_kind.as_str(),
                i64::from(spec.certified_bsi),
                spec.process_type,
                spec.process_data,
                to_i64(spec.gross_minor)?,
                to_i64(spec.vat19_minor)?,
                to_i64(spec.vat7_minor)?,
                to_i64(spec.vat0_minor)?,
                spec.signature_b64,
                to_i64(spec.signature_counter)?,
                spec.log_time_start,
                spec.log_time_end,
                spec.serial_number,
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(TseTransactionRow {
            id,
            company_id,
            register_id: spec.register_id,
            client_id: spec.client_id.clone(),
            tx_id: spec.tx_id.clone(),
            tx_number: spec.tx_number,
            adapter_kind: spec.adapter_kind,
            certified_bsi: spec.certified_bsi,
            process_type: spec.process_type.clone(),
            process_data: spec.process_data.clone(),
            gross_minor: spec.gross_minor,
            vat19_minor: spec.vat19_minor,
            vat7_minor: spec.vat7_minor,
            vat0_minor: spec.vat0_minor,
            signature_b64: spec.signature_b64.clone(),
            signature_counter: spec.signature_counter,
            log_time_start: spec.log_time_start.clone(),
            log_time_end: spec.log_time_end.clone(),
            serial_number: spec.serial_number.clone(),
        })
    }

    pub fn list_tse_transactions(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<TseTransactionRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, register_id, client_id, tx_id, tx_number, adapter_kind, certified_bsi,
                    process_type, process_data, gross_minor, vat19_minor, vat7_minor, vat0_minor,
                    signature_b64, signature_counter, log_time_start, log_time_end, serial_number
             FROM tse_transactions WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let k: String = r.get(5)?;
                let cert: i64 = r.get(6)?;
                Ok(TseTransactionRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    register_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                    client_id: r.get(2)?,
                    tx_id: r.get(3)?,
                    tx_number: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                    adapter_kind: TseAdapterKind::parse(&k),
                    certified_bsi: cert != 0,
                    process_type: r.get(7)?,
                    process_data: r.get(8)?,
                    gross_minor: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(0),
                    vat19_minor: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(0),
                    vat7_minor: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(0),
                    vat0_minor: u64::try_from(r.get::<_, i64>(12)?).unwrap_or(0),
                    signature_b64: r.get(13)?,
                    signature_counter: u64::try_from(r.get::<_, i64>(14)?).unwrap_or(0),
                    log_time_start: r.get(15)?,
                    log_time_end: r.get(16)?,
                    serial_number: r.get(17)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

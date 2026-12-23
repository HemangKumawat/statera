//! `Pons` Tier-1 Deterministic Pack Compiler (`statera pons pack`).
//!
//! Compiles external Legacy ERP declarative localization CSVs (`account.account-*.csv`,
//! `account.tax-*.csv`) into `ML-DSA-65`-signed, zero-Python Statera data packs,
//! gated by `statera_core::extensions::check_extension` (`proof/ExtensionSafety.lean`).
//! No LGPL source code is bundled in Statera; users run this locally on their own files.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use statera_core::extensions::{
    ExtensionManifest, ExtensionVerdict, PluginCap, check_extension,
};
use statera_pqc::{AuditKeypair, PqcError, sign_detached, verify_detached};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PonsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("CSV parse error: {0}")]
    Csv(#[from] csv::Error),
    #[error("TOML serialize error: {0}")]
    Toml(#[from] toml::ser::Error),
    #[error("cryptographic signing error: {0}")]
    Pqc(#[from] PqcError),
    #[error("extension safety gate rejected pack: {0:?}")]
    ExtensionRejected(ExtensionVerdict),
    #[error("no account.account-*.csv files found under {0}")]
    NoTemplates(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledAccount {
    pub xml_id: String,
    pub code: String,
    pub name: String,
    pub name_local: String,
    pub account_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledTax {
    pub xml_id: String,
    pub name: String,
    pub amount: String,
    pub tax_use: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledPackPayload {
    pub pack_name: String,
    pub namespace_prefix: String,
    pub source_format: String,
    pub accounts: Vec<CompiledAccount>,
    pub taxes: Vec<CompiledTax>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedStateraPack {
    pub payload: CompiledPackPayload,
    pub public_key_hex: String,
    pub ml_dsa_65_signature_hex: String,
}

/// Compile any Legacy ERP `l10n_*` folder (`data/template/*.csv`) into a signed Statera pack.
pub fn compile_erp_l10n_dir(
    addon_dir: &Path,
    keypair: &AuditKeypair,
) -> Result<SignedStateraPack, PonsError> {
    let pack_name = addon_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("l10n_custom")
        .to_owned();
    let namespace_prefix = format!("pack_{pack_name}");

    let template_dir = addon_dir.join("data").join("template");
    let scan_dir = if template_dir.is_dir() {
        template_dir
    } else {
        addon_dir.to_path_buf()
    };

    let mut accounts = Vec::new();
    let mut taxes = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(&scan_dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();

    for path in entries {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let is_csv = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"));
        if fname.starts_with("account.account") && is_csv {
            let mut rdr = csv::ReaderBuilder::new().flexible(true).from_path(&path)?;
            let headers = rdr.headers()?.clone();
            let idx = |name: &str| headers.iter().position(|h| h == name);
            let i_id = idx("id");
            let i_code = idx("code");
            let i_name = idx("name");
            let i_type = idx("account_type");
            let i_local = headers.iter().position(|h| h.starts_with("name@"));
            for rec in rdr.records() {
                let r = rec?;
                let code = i_code.and_then(|i| r.get(i)).unwrap_or("").trim();
                let name = i_name.and_then(|i| r.get(i)).unwrap_or("").trim();
                if code.is_empty() || name.is_empty() {
                    continue;
                }
                accounts.push(CompiledAccount {
                    xml_id: i_id.and_then(|i| r.get(i)).unwrap_or("").trim().to_owned(),
                    code: code.to_owned(),
                    name: name.to_owned(),
                    name_local: i_local
                        .and_then(|i| r.get(i))
                        .unwrap_or(name)
                        .trim()
                        .to_owned(),
                    account_type: i_type
                        .and_then(|i| r.get(i))
                        .unwrap_or("other")
                        .trim()
                        .to_owned(),
                });
            }
        } else if fname.starts_with("account.tax") && !fname.contains("group") && is_csv {
            let mut rdr = csv::ReaderBuilder::new().flexible(true).from_path(&path)?;
            let headers = rdr.headers()?.clone();
            let idx = |name: &str| headers.iter().position(|h| h == name);
            let i_id = idx("id");
            let i_name = idx("name");
            let i_amt = idx("amount");
            let i_use = idx("type_tax_use");
            for rec in rdr.records() {
                let r = rec?;
                let xml_id = i_id.and_then(|i| r.get(i)).unwrap_or("").trim();
                let name = i_name.and_then(|i| r.get(i)).unwrap_or("").trim();
                if xml_id.is_empty() || name.is_empty() {
                    continue;
                }
                taxes.push(CompiledTax {
                    xml_id: xml_id.to_owned(),
                    name: name.to_owned(),
                    amount: i_amt.and_then(|i| r.get(i)).unwrap_or("0").trim().to_owned(),
                    tax_use: i_use
                        .and_then(|i| r.get(i))
                        .unwrap_or("sale")
                        .trim()
                        .to_owned(),
                });
            }
        }
    }

    if accounts.is_empty() {
        return Err(PonsError::NoTemplates(scan_dir.display().to_string()));
    }

    let manifest = ExtensionManifest {
        name: pack_name.clone(),
        namespace_prefix: namespace_prefix.clone(),
        requested_caps: vec![PluginCap::ReadModel],
        added_fields: Vec::new(),
        dropped_non_empty_fields: Vec::new(),
        signed_ml_dsa_65: true,
    };
    let verdict = check_extension(&manifest);
    if verdict != ExtensionVerdict::Admit {
        return Err(PonsError::ExtensionRejected(verdict));
    }

    let payload = CompiledPackPayload {
        pack_name,
        namespace_prefix,
        source_format: "legacy-erp-l10n-csv".to_owned(),
        accounts,
        taxes,
    };
    let canonical = toml::to_string(&payload)?;
    let sig = sign_detached(keypair, canonical.as_bytes())?;
    Ok(SignedStateraPack {
        payload,
        public_key_hex: keypair.public_key_hex.clone(),
        ml_dsa_65_signature_hex: sig,
    })
}

pub fn verify_signed_pack(pack: &SignedStateraPack) -> Result<bool, PonsError> {
    let canonical = toml::to_string(&pack.payload)?;
    Ok(verify_detached(
        &pack.public_key_hex,
        canonical.as_bytes(),
        &pack.ml_dsa_65_signature_hex,
    )?)
}

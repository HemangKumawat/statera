//! Serializable Odoo 19/20 core-books migration bundle & `O9` hazard report types.

use serde::{Deserialize, Serialize};
use statera_core::MinorUnits;

#[derive(Debug, Clone, Deserialize)]
pub struct OdooCompanyDump {
    pub source_id: String,
    pub name: String,
    #[serde(default = "default_de")]
    pub country: String,
    #[serde(default)]
    pub vat_id: String,
    #[serde(default)]
    pub iban: String,
    #[serde(default)]
    pub city: String,
}

fn default_de() -> String { "DE".to_owned() }

#[derive(Debug, Clone, Deserialize)]
pub struct OdooPartnerDump {
    pub source_id: String,
    pub company_source_id: String,
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub vat_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooProductDump {
    pub source_id: String,
    pub company_source_id: String,
    pub sku: String,
    pub name: String,
    pub price_minor: MinorUnits,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
}

const fn default_vat19() -> u64 { 1900 }

#[derive(Debug, Clone, Deserialize)]
pub struct OdooOppDump {
    pub source_id: String,
    pub company_source_id: String,
    pub partner_source_id: String,
    pub title: String,
    pub stage_name: String,
    pub expected_minor: MinorUnits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooChatterDump {
    pub source_id: String,
    pub company_source_id: String,
    pub record_type: String,
    pub record_id: u64,
    pub author: String,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooMoveLineDump {
    pub account_code: u64,
    pub debit_minor: MinorUnits,
    pub credit_minor: MinorUnits,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooMoveDump {
    pub source_id: String,
    pub company_source_id: String,
    pub period_id: u64,
    pub reference: String,
    pub lines: Vec<OdooMoveLineDump>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooBankLineDump {
    pub source_id: String,
    pub company_source_id: String,
    pub bank_account: String,
    pub booking_date: String,
    pub amount_minor: MinorUnits,
    pub is_credit: bool,
    pub remittance: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooQuoteTemplateDump {
    pub source_id: String,
    pub company_source_id: String,
    pub name: String,
    pub display_mode: String,
    pub lines_json: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooAttachmentDump {
    pub source_id: String,
    pub company_source_id: String,
    pub filename: String,
    pub rel_path: String,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OdooHazardsDump {
    #[serde(default)]
    pub ir_rules: Vec<String>,
    #[serde(default)]
    pub studio_fields: Vec<String>,
    #[serde(default)]
    pub qweb_mail_templates: Vec<String>,
    #[serde(default)]
    pub psp_payment_tokens: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooCoreBooksBundle {
    pub companies: Vec<OdooCompanyDump>,
    #[serde(default)]
    pub partners: Vec<OdooPartnerDump>,
    #[serde(default)]
    pub products: Vec<OdooProductDump>,
    #[serde(default)]
    pub opportunities: Vec<OdooOppDump>,
    #[serde(default)]
    pub chatter: Vec<OdooChatterDump>,
    #[serde(default)]
    pub journal_moves: Vec<OdooMoveDump>,
    #[serde(default)]
    pub bank_lines: Vec<OdooBankLineDump>,
    #[serde(default)]
    pub quote_templates: Vec<OdooQuoteTemplateDump>,
    #[serde(default)]
    pub attachments: Vec<OdooAttachmentDump>,
    #[serde(default)]
    pub hazards: OdooHazardsDump,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdooMigrationReport {
    pub scope: String,
    pub companies_imported: u64,
    pub partners_imported: u64,
    pub products_imported: u64,
    pub opportunities_imported: u64,
    pub chatter_imported: u64,
    pub moves_imported: u64,
    pub moves_skipped_duplicate: u64,
    pub bank_lines_imported: u64,
    pub quote_templates_imported: u64,
    pub filestore_verified: u64,
    pub filestore_sha256_mismatches: Vec<String>,
    pub source_total_debit_minor: u128,
    pub source_total_credit_minor: u128,
    pub trial_balance_diff_minor: i128,
    pub hazard_cedar_diffs: Vec<String>,
    pub hazard_studio_extensions: Vec<String>,
    pub hazard_qweb_templates: Vec<String>,
    pub hazard_non_portable_psp_tokens: Vec<String>,
}

//! Serializable Legacy ERP core-books migration bundle & `O9` hazard report types.

use serde::{Deserialize, Serialize};
use statera_core::MinorUnits;

#[derive(Debug, Clone, Deserialize)]
pub struct ErpCompanyDump {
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
pub struct ErpPartnerDump {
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
pub struct ErpProductDump {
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
pub struct ErpOppDump {
    pub source_id: String,
    pub company_source_id: String,
    pub partner_source_id: String,
    pub title: String,
    pub stage_name: String,
    pub expected_minor: MinorUnits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErpChatterDump {
    pub source_id: String,
    pub company_source_id: String,
    pub record_type: String,
    pub record_id: u64,
    pub author: String,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErpMoveLineDump {
    pub account_code: u64,
    pub debit_minor: MinorUnits,
    pub credit_minor: MinorUnits,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErpMoveDump {
    pub source_id: String,
    pub company_source_id: String,
    pub period_id: u64,
    pub reference: String,
    pub lines: Vec<ErpMoveLineDump>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErpBankLineDump {
    pub source_id: String,
    pub company_source_id: String,
    pub bank_account: String,
    pub booking_date: String,
    pub amount_minor: MinorUnits,
    pub is_credit: bool,
    pub remittance: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErpQuoteTemplateDump {
    pub source_id: String,
    pub company_source_id: String,
    pub name: String,
    pub display_mode: String,
    pub lines_json: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ErpAttachmentDump {
    pub source_id: String,
    pub company_source_id: String,
    pub filename: String,
    pub rel_path: String,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ErpHazardsDump {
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
pub struct ErpCoreBooksBundle {
    pub companies: Vec<ErpCompanyDump>,
    #[serde(default)]
    pub partners: Vec<ErpPartnerDump>,
    #[serde(default)]
    pub products: Vec<ErpProductDump>,
    #[serde(default)]
    pub opportunities: Vec<ErpOppDump>,
    #[serde(default)]
    pub chatter: Vec<ErpChatterDump>,
    #[serde(default)]
    pub journal_moves: Vec<ErpMoveDump>,
    #[serde(default)]
    pub bank_lines: Vec<ErpBankLineDump>,
    #[serde(default)]
    pub quote_templates: Vec<ErpQuoteTemplateDump>,
    #[serde(default)]
    pub attachments: Vec<ErpAttachmentDump>,
    #[serde(default)]
    pub hazards: ErpHazardsDump,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpMigrationReport {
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

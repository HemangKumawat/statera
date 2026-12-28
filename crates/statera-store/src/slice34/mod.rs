//! Slice S3 & S4 persistence: Products, Sales Orders, POS Sessions & Receipts
//! (German `KassenSichV` BSI TSE enforcement, Cash-Drawer Conservation, Z-Report Ledger Booking,
//! `DSFinV-K` Export), and Passkey/WebAuthn + Scoped Bearer Auth.

mod commerce;
mod pos;
mod tokens;

pub use tokens::VerifiedBearerToken;

use serde::{Deserialize, Serialize};
use statera_core::commerce::{OrderOutcome, OrderState};
use statera_core::pos::{PaymentMethod, PosOutcome};
use statera_core::{CompanyId, MinorUnits, ProductId, Qty};

use crate::db::{StateraDb, StoreError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductRow {
    pub id: ProductId,
    pub company_id: CompanyId,
    pub sku: String,
    pub barcode_gs1: String,
    pub name: String,
    pub unit_price_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub standard_cost_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub reference: String,
    pub buyer_name: String,
    pub buyer_vat: String,
    pub product_id: ProductId,
    pub qty: Qty,
    pub unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub gross_total_minor: MinorUnits,
    pub state: OrderState,
    pub delivered: bool,
    pub invoiced: bool,
    pub invoice_move_id: Option<u64>,
    #[serde(default)]
    pub kleinunternehmer_exempt: bool,
    #[serde(default)]
    pub leitweg_id: String,
    #[serde(default)]
    pub venue_name: String,
    #[serde(default)]
    pub catering_series_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderActionResult {
    pub order_id: u64,
    pub outcome: OrderOutcome,
    pub state: OrderState,
    pub linked_move_id: Option<u64>,
    pub xrechnung_xml: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosReceiptRow {
    pub id: u64,
    pub session_id: u64,
    pub amount_minor: MinorUnits,
    pub method: PaymentMethod,
    pub vat_rate_bps: u64,
    pub tse_serial: String,
    pub tse_tx_number: u64,
    pub tse_sig_counter: u64,
    pub tse_sig_value: String,
    pub certified_bsi: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosCloseResult {
    pub session_id: u64,
    pub outcome: PosOutcome,
    pub expected_drawer_cash_minor: MinorUnits,
    pub total_sales_minor: MinorUnits,
    pub z_report_move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DsfinvkExportReport {
    pub out_dir: String,
    pub sessions_exported: u64,
    pub receipts_exported: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyRecord {
    pub credential_id: String,
    pub user_email: String,
    pub role: String,
    pub public_key_hex: String,
    pub sign_count: u64,
}

#[derive(Debug, Clone)]
pub struct NewProduct<'a> {
    pub company_id: CompanyId,
    pub sku: &'a str,
    pub barcode_gs1: &'a str,
    pub name: &'a str,
    pub unit_price_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub standard_cost_minor: MinorUnits,
}

#[derive(Debug, Clone)]
pub struct NewSalesOrder<'a> {
    pub company_id: CompanyId,
    pub reference: &'a str,
    pub buyer_name: &'a str,
    pub buyer_vat: &'a str,
    pub product_id: ProductId,
    pub qty: Qty,
    pub unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
}

impl StateraDb {
    pub fn ensure_slice34_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

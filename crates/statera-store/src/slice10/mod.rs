//! Slice S10 Persistence: Multi-line quotes/invoices, credit notes, vendor bills,
//! inline editing, KDS, split-bill POS, campaigns, custom forms, inventory/POs,
//! real attendance payroll, RFC 5545 `Europe/Berlin` `.ics`, and `GoBD` PDF/manifest rendering.

mod bills_edits;
mod campaigns_forms;
mod catering_sammelrechnung;
mod kds_sign;
mod orders;
mod pos_split_tasks;
mod render;
mod stock_admin;

use serde::{Deserialize, Serialize};
use statera_core::security::ConsolidationMode;
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError};

pub use catering_sammelrechnung::{
    CateringDeliveryRow, CateringSeriesRow, NewCateringDelivery, NewCateringSeries,
    SammelrechnungResult,
};
pub use render::render_simple_pdf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignExtraRow {
    pub signature_image_b64: String,
    pub countersigner_name: String,
    pub countersigned_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderLineRow {
    pub id: u64,
    pub order_id: u64,
    pub description: String,
    pub qty: u64,
    pub unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub discount_bps: u64,
    pub line_net_minor: MinorUnits,
    pub line_gross_minor: MinorUnits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewOrderLine {
    pub description: String,
    #[serde(default = "default_one")]
    pub qty: u64,
    pub unit_net_minor: MinorUnits,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
    #[serde(default)]
    pub discount_bps: u64,
}

fn default_one() -> u64 {
    1
}
fn default_vat19() -> u64 {
    1900
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VendorBillRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub reference: String,
    pub supplier_name: String,
    pub venue_name: String,
    pub bill_date: String,
    pub due_date: String,
    pub net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub gross_minor: MinorUnits,
    pub state: String,
    pub doc_vault_id: Option<u64>,
    pub move_id: Option<u64>,
    #[serde(default)]
    pub supplier_iban: String,
    #[serde(default)]
    pub einvoice_format: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KitchenTicketRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub table_id: u64,
    pub table_label: String,
    pub venue_name: String,
    pub course: String,
    pub items_json: String,
    pub notes: String,
    pub status: String,
    #[serde(default)]
    pub guest_count: u64,
    pub fired_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectTaskRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub project_name: String,
    pub venue_name: String,
    pub title: String,
    pub description: String,
    pub assignee: String,
    pub priority: String,
    pub stage: String,
    pub due_date: String,
    pub linked_booking_id: Option<u64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailCampaignRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub channel: String,
    pub segment: String,
    pub subject: String,
    pub body: String,
    pub status: String,
    pub sent_count: u64,
    pub blocked_dnd_count: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomFormRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub fields_json: String,
    pub submissions_count: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchaseOrderRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub reference: String,
    pub supplier_name: String,
    pub product_sku: String,
    pub product_name: String,
    pub qty: u64,
    pub unit_cost_minor: MinorUnits,
    pub total_minor: MinorUnits,
    pub state: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockLevelRow {
    pub product_id: u64,
    pub sku: String,
    pub barcode_gs1: String,
    pub name: String,
    pub unit_price_minor: MinorUnits,
    pub standard_cost_minor: MinorUnits,
    pub qty_on_hand: i64,
    pub fifo_value_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppUserRow {
    pub id: u64,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub passkey_enabled: bool,
    pub active: bool,
    #[serde(default)]
    pub allowed_companies: Vec<CompanyId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyEntityRow {
    pub id: u64,
    pub name: String,
    pub legal_form: String,
    pub vat_id: String,
    pub iban: String,
    pub city: String,
    pub street: String,
    pub postal_code: String,
    pub phone: String,
    pub email: String,
    pub hrb_ref: String,
    pub managing_director: String,
    pub registry_court: String,
    pub beraternummer: String,
    pub mandantennummer: String,
    pub steuernummer: String,
    pub consolidation_mode: ConsolidationMode,
    pub ownership_bps: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxDispatchRow {
    pub id: u64,
    pub channel: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub mode: String,
    pub status: String,
    pub created_at: String,
}

/// Real attendance-computed payroll row (`D20` — replaces fabricated `shift_count * 8`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayrollRow {
    pub employee_id: u64,
    pub name: String,
    pub role: String,
    pub venue_name: String,
    pub hourly_rate_minor: MinorUnits,
    pub completed_sessions: u64,
    pub worked_minutes: u64,
    pub gross_pay_minor: MinorUnits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateDealFields {
    pub title: String,
    pub stage_name: String,
    pub monetary_value_minor: u64,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub lost_reason: String,
    #[serde(default)]
    pub expected_close: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateBookingFields {
    pub venue_name: String,
    pub room_name: String,
    pub title: String,
    pub contact_name: String,
    pub event_type: String,
    pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    pub event_start: String,
    pub event_end: String,
    pub state: String,
    #[serde(default)]
    pub option_expires_at: String,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateDocMeta {
    pub folder: String,
    pub venue: String,
    pub counterparty: String,
    pub doc_date: String,
    pub doc_ref: String,
    pub amount_minor: u64,
    pub summary: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewVendorBill {
    pub reference: String,
    pub supplier_name: String,
    pub venue_name: String,
    pub bill_date: String,
    pub due_date: String,
    pub net_minor: u64,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
    #[serde(default)]
    pub doc_vault_id: Option<u64>,
}

impl StateraDb {
    /// Unified schema is applied once on `StateraDb::open`; retained as a compatibility no-op.
    pub const fn ensure_slice10_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::growth::{Channel, ConsentBasis, DndStatus};

    #[test]
    fn slice10_multiline_invoice_storno_vendor_bill_campaign_consent_ics_and_pdf_e2e() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Example Gastro GmbH", "DE", "hospitality", "DE299112233")
            .expect("init");

        // 1. Multi-line banquet order (Hall 19% + Takeaway 7% + 10% discount)
        let (ord, lines) = db
            .create_multiline_order(
                1,
                "QT-2026-900",
                "Familie Test",
                "",
                &[
                    NewOrderLine {
                        description: "Saal Raummiete".to_owned(),
                        qty: 1,
                        unit_net_minor: 150_000,
                        vat_rate_bps: 1900,
                        discount_bps: 0,
                    },
                    NewOrderLine {
                        description: "Kuchenbox Takeaway".to_owned(),
                        qty: 10,
                        unit_net_minor: 1000,
                        vat_rate_bps: 700,
                        discount_bps: 1000,
                    },
                ],
            )
            .expect("multiline");
        assert_eq!(lines.len(), 2);
        // Un-invoiced order MUST reject credit note (D10)
        assert!(db.issue_credit_note(1, ord.id, "Too early").is_err());

        db.confirm_sales_order(ord.id).expect("confirm");
        db.invoice_sales_order(ord.id, 202_612).expect("inv");
        let storno_mid = db
            .issue_credit_note(1, ord.id, "Full cancellation")
            .expect("storno");
        assert!(storno_mid > 0);
        // Every AR / revenue / VAT account must net back to 0 cents!
        let tb = db.trial_balance(1).expect("tb");
        for row in &tb {
            assert_eq!(
                row.debit_minor, row.credit_minor,
                "account {} not zeroed after full storno",
                row.code
            );
        }

        // 2. Vendor Bill -> Posted balanced SKR03 move
        let bill = db
            .create_vendor_bill(
                1,
                &NewVendorBill {
                    reference: "METRO-991".to_owned(),
                    supplier_name: "Metro Berlin".to_owned(),
                    venue_name: "North Hall".to_owned(),
                    bill_date: "2026-12-08".to_owned(),
                    due_date: "2026-12-22".to_owned(),
                    net_minor: 100_000,
                    vat_rate_bps: 1900,
                    doc_vault_id: None,
                },
            )
            .expect("bill");
        let posted = db.post_vendor_bill(1, bill.id).expect("post bill");
        assert_eq!(posted.state, "posted");
        assert!(posted.move_id.is_some());

        // 3. Campaign strictly enforces crm_consent (not !global_dnd)
        let c1 = db
            .upsert_crm_contact(1, "OptIn Guest", "in@example.de", "+49151111", "web", None)
            .expect("c1");
        db.record_crm_consent(c1.id, Channel::Email, ConsentBasis::Consent, true, "ok")
            .expect("cons");
        let c2 = db
            .upsert_crm_contact(1, "NoConsent Guest", "no@example.de", "+49151222", "web", None)
            .expect("c2");
        let _ = c2;
        let c3 = db
            .upsert_crm_contact(1, "Dnd Guest", "dnd@example.de", "+49151333", "web", None)
            .expect("c3");
        db.set_contact_dnd(
            c3.id,
            true,
            DndStatus::Permanent,
            DndStatus::Permanent,
            DndStatus::Permanent,
        )
        .expect("dnd");
        let camp = db
            .create_and_send_campaign_with_quiet(
                1,
                "Winter Menu",
                "email",
                "All",
                "Neues Wintermenü",
                "Willkommen!",
                Some(false),
            )
            .expect("camp");
        assert_eq!(camp.sent_count, 1);
        assert_eq!(camp.blocked_dnd_count, 2);

        // 4. ICS feed uses TZID=Europe/Berlin (never UTC Z on Berlin local times)
        let _ = db
            .create_banquet_booking(
                1,
                &crate::slice9::NewBanquetBooking {
                    venue_name: "North Hall".to_owned(),
                    room_name: "Seesaal".to_owned(),
                    title: "Gala".to_owned(),
                    contact_id: None,
                    opportunity_id: None,
                    contact_name: "Gast".to_owned(),
                    event_type: "Gala".to_owned(),
                    guests: 60,
                    occ_from: "2026-12-12T14:00".to_owned(),
                    occ_until: "2026-12-12T20:00".to_owned(),
                    event_start: String::new(),
                    event_end: String::new(),
                    state: "bestaetigt".to_owned(),
                    option_expires_at: String::new(),
                    notes: String::new(),
                },
            )
            .expect("bk");
        let ics = db.render_banquet_ics(1, None).expect("ics");
        assert!(ics.contains("DTSTART;TZID=Europe/Berlin:20261212T140000"));
        assert!(!ics.contains("20261212T140000Z"));

        // 5. Pure-Rust PDF 1.4 generator
        let pdf = render_simple_pdf(
            "DIN 5008 Rechnung",
            &["Example Gastro GmbH".to_owned(), "Summe: 1.420,50 €".to_owned()],
        );
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));

        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
    }
}

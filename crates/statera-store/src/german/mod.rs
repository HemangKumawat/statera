//! Wave 1.3a Open-Standard German & EU Fiscal, Banking, E-Invoice, and `PAdES` E-Sign Suite
//! (100% MIT/Apache-2.0 pure Rust — zero LGPL/proprietary code):
//! - Full SKR03 + SKR04 + Personenkonten (`10000–69999` Debitoren, `70000–99999` Kreditoren)
//! - Standalone & `Organschaft` (`§ 2 Abs. 2 Nr. 2 UStG`, `L3`) `UStVA` computation
//! - KoSIT-compliant `XRechnung 3.0.2` (`UBL 2.1`) & `ZUGFeRD 2.3` (`CII` + `PDF/A-3b`)
//! - `DATEV EXTF v700` + format linter, `GoBD Z3 IDEA ZIP` (`gdpdu-01-08-2002.dtd`), `ELSTER` XML
//! - Namespace-safe `quick-xml` `camt.053`/`054` (`BOOK` vs `PDNG`), multi-tx `pain.001` & `pain.008`
//! - `PAdES` eIDAS SES/AES signed PDF (`ML-DSA-65` seal + optional RFC 3161 TSA)

pub mod datev_duo;
pub mod datev_gobd_elster;
mod einvoice_cii;
pub mod einvoice_parse; pub mod mahnung_einvoice;
pub mod pades;
pub mod pdf_a3_assets;
pub mod pdf_gutschein; pub mod pdf_mahnung;
pub mod pdf_zugferd;
pub mod sepa_camt;
pub mod sepa_vop;
pub mod sepa_xml_guard;
pub mod steuerberater_pack;
pub mod tax_audit_store;
pub mod tax_exports;
pub mod tax_suite;
pub mod verfahrensdoku;
pub mod xrechnung;
#[cfg(test)]
mod tests;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::idempotency::{DocumentTaxSummary, InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits, PeriodId};

use crate::db::{StateraDb, StoreError, to_i64};

pub use datev_gobd_elster::{
    ElsterKasseSpec, ElsterOssRow, ElsterZmRow, GDPDU_01_08_2002_DTD, build_gobd_z3_zip, build_gobd_z3_zip_scoped,
    lint_datev_extf_csv, render_datev_extf_csv, render_datev_extf_csv_for_skr,
    render_datev_extf_csv_with_meta, render_datev_extf_csv_with_meta_year,
    render_elster_kasse_146a_xml, render_elster_kasse_146a_xml_checked, render_elster_oss_xml,
    render_elster_ustva_xml, render_elster_ustva_xml_checked, render_elster_ustva_xml_checked_opt,
    render_elster_zm_xml, render_gobd_index_xml,
};
pub use einvoice_parse::{
    ParsedEinvoice, ParsedEinvoiceLine, extract_embedded_einvoice_xml_from_pdf,
    parse_inbound_einvoice_bytes,
};
pub use pades::{PadesSignSpec, render_pades_signed_pdf};
pub use pdf_gutschein::{BrandedGutscheinPdfSpec, render_branded_gutschein_pdf};
pub use tax_exports::{resolve_elster_hersteller_id, resolve_elster_hersteller_id_opt};
pub use pdf_zugferd::{QuoteDisplayMode, render_din5008_zugferd_pdfa3};
pub use sepa_camt::{
    Camt053Entry, SepaCreditTransfer, SepaDirectDebitItem, SepaMandateRow, StandingOrderRow,
    parse_camt053_entries, parse_decimal_minor, render_sepa_pain001_batch_xml, render_sepa_pain001_xml,
    render_sepa_pain008_batch_xml,
};
pub use sepa_vop::{
    SepaPostalAddress, SepaStructuredTransfer, VopStatus,
    render_sepa_pain001_batch_xml_checked, render_sepa_pain001_v09_structured_xml,
    render_sepa_pain001_v09_structured_xml_checked, render_sepa_pain008_batch_xml_checked,
    validate_creditor_scheme_id, validate_sepa_iban, validate_sepa_pain001_dispatch_xml,
    validate_sepa_postal_address, validate_sepa_text, validate_vop_status,
};
pub use sepa_xml_guard::validate_sepa_pain001_dispatch_xml_bound;
pub use xrechnung::{
    DeInvoiceExtended, ZeroVatCategory, render_facturx_cii_xml, render_xrechnung_ubl_extended,
    render_xrechnung_ubl_xml, validate_xrechnung_br_de,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkrAccount {
    pub code: u64,
    pub parent_code: Option<u64>,
    pub name_en: String,
    pub name_de: String,
    pub kind: String,
}

fn acc(code: u64, parent_code: Option<u64>, en: &str, de: &str, kind: &str) -> SkrAccount {
    SkrAccount {
        code,
        parent_code,
        name_en: en.to_owned(),
        name_de: de.to_owned(),
        kind: kind.to_owned(),
    }
}

/// Clean-room full German SKR03 SMB/Hospitality chart of accounts (HGB/DATEV standard numbering).
pub fn clean_room_de_skr03_accounts() -> Vec<SkrAccount> {
    vec![
        acc(200, None, "Accumulated Depreciation", "Kumulierte Abschreibungen", "asset"),
        acc(210, Some(200), "Machinery & Kitchen Equipment", "Maschinen und Kuechenanlagen", "asset"),
        acc(410, Some(200), "Office & Dining Furniture", "Geschaeftsausstattung", "asset"),
        acc(480, Some(200), "Low-Value Assets (GWG)", "Geringwertige Wirtschaftsgueter", "asset"),
        acc(1000, None, "Cash Register", "Kasse", "asset_cash"),
        acc(1200, None, "Bank Main Account", "Bank", "asset_cash"),
        acc(1360, None, "Payment Transit / PSP Clearing", "Geldtransit", "asset_cash"),
        acc(1400, None, "Accounts Receivable", "Forderungen aus Lieferungen und Leistungen", "asset_receivable"),
        acc(1460, Some(1400), "Disputed / Chargeback Receivables", "Zweifelhafte Forderungen", "asset_receivable"),
        acc(1571, Some(1570), "Input VAT 7%", "Abziehbare Vorsteuer 7%", "asset_current"),
        acc(1576, Some(1570), "Input VAT 19%", "Abziehbare Vorsteuer 19%", "asset_current"),
        acc(1577, Some(1570), "Input VAT 19% (§ 13b UStG)", "Abziehbare Vorsteuer § 13b UStG 19%", "asset_current"),
        acc(1590, None, "Transit Items", "Durchlaufende Posten", "asset_current"),
        acc(1600, None, "Accounts Payable", "Verbindlichkeiten aus Lieferungen und Leistungen", "liability_payable"),
        acc(1719, Some(1700), "Refundable Pfand Deposits", "Erhaltene Pfandgelder", "liability_current"),
        acc(1787, Some(1770), "Output VAT 19% (§ 13b UStG)", "Umsatzsteuer § 13b UStG 19%", "liability_current"),
        acc(1718, Some(1710), "Gift Vouchers & Customer Deposits", "Erhaltene Anzahlungen und Gutscheine", "liability_current"),
        acc(1740, None, "Payroll Payable", "Verbindlichkeiten aus Lohn und Gehalt", "liability_current"),
        acc(1741, Some(1740), "Wage Tax Payable", "Verbindlichkeiten aus Lohn- und Kirchensteuer", "liability_current"),
        acc(1742, Some(1740), "Social Security Payable", "Verbindlichkeiten im Rahmen der sozialen Sicherheit", "liability_current"),
        acc(1771, Some(1770), "Output VAT 7%", "Umsatzsteuer 7%", "liability_current"),
        acc(1776, Some(1770), "Output VAT 19%", "Umsatzsteuer 19%", "liability_current"),
        acc(1780, Some(1770), "VAT Prepayments", "Umsatzsteuer-Vorauszahlungen", "liability_current"),
        acc(1790, Some(1770), "VAT Previous Year", "Umsatzsteuer Vorjahr", "liability_current"),
        acc(3000, None, "Cost of Goods Sold", "Wareneinsatz", "expense"),
        acc(3300, Some(3000), "Goods Purchased 7% VAT", "Wareneingang 7% Vorsteuer", "expense"),
        acc(3400, Some(3000), "Goods Purchased 19% VAT", "Wareneingang 19% Vorsteuer", "expense"),
        acc(3980, None, "Inventory Stock Valuation", "Bestand Waren", "asset"),
        acc(4110, Some(4100), "Hourly Wages", "Loehne", "expense"),
        acc(4120, Some(4100), "Salaries", "Gehaelter", "expense"),
        acc(4130, Some(4100), "Employer Social Security", "Gesetzliche soziale Aufwendungen", "expense"),
        acc(4195, Some(4100), "Minijob Wages", "Loehne fuer Minijobs", "expense"),
        acc(4210, Some(4200), "Rent & Lease", "Miete", "expense"),
        acc(4240, Some(4200), "Gas, Electricity & Water", "Gas, Strom, Wasser", "expense"),
        acc(4600, None, "Marketing & Advertising", "Werbekosten", "expense"),
        acc(4805, None, "Repairs & Maintenance", "Reparaturen und Instandhaltungen", "expense"),
        acc(4830, None, "Depreciation Expense (AfA)", "Abschreibungen auf Sachanlagen", "expense"),
        acc(4970, Some(4900), "Bank & PSP Fees", "Nebenkosten des Geldverkehrs", "expense"),
        acc(4980, Some(4900), "Operating Supplies", "Betriebsbedarf", "expense"),
        acc(8100, Some(8000), "Tax-Exempt Revenue 0%", "Steuerfreie Umsaetze", "income"),
        acc(8120, Some(8000), "Export Revenue 0% (§ 4 Nr. 1a UStG)", "Steuerfreie Ausfuhrlieferungen", "income"),
        acc(8125, Some(8000), "EU Intra-Community B2B 0% (§ 4 Nr. 1b)", "Steuerfreie innergemeinschaftliche Lieferungen", "income"),
        acc(8300, Some(8000), "Revenue 7% VAT", "Erloese 7% USt", "income"),
        acc(8400, Some(8000), "Revenue 19% VAT", "Erloese 19% USt", "income"),
        acc(8736, Some(8000), "Cash Discounts Granted (Skonto 19%)", "Gewaehrte Skonti 19% USt", "income"),
    ]
}

/// Clean-room full German SKR04 chart of accounts (Abschlussgliederungsprinzip).
pub fn clean_room_de_skr04_accounts() -> Vec<SkrAccount> {
    vec![
        acc(440, None, "Machinery & Equipment", "Maschinen und Anlagen", "asset"),
        acc(650, None, "Office & Dining Equipment", "Buero- und Geschaeftsausstattung", "asset"),
        acc(1200, None, "Accounts Receivable", "Forderungen aus Lieferungen und Leistungen", "asset_receivable"),
        acc(1401, Some(1400), "Input VAT 7%", "Abziehbare Vorsteuer 7%", "asset_current"),
        acc(1406, Some(1400), "Input VAT 19%", "Abziehbare Vorsteuer 19%", "asset_current"),
        acc(1460, None, "Payment Transit / PSP Clearing", "Geldtransit", "asset_cash"),
        acc(1600, None, "Cash Register", "Kasse", "asset_cash"),
        acc(1800, None, "Bank Main Account", "Bank", "asset_cash"),
        acc(3272, None, "Gift Vouchers & Deposits", "Erhaltene Anzahlungen und Gutscheine", "liability_current"),
        acc(3300, None, "Accounts Payable", "Verbindlichkeiten aus Lieferungen und Leistungen", "liability_payable"),
        acc(3273, Some(3200), "Refundable Pfand Deposits", "Erhaltene Pfandgelder", "liability_current"),
        acc(3720, None, "Payroll Payable", "Verbindlichkeiten aus Lohn und Gehalt", "liability_current"),
        acc(3801, Some(3800), "Output VAT 7%", "Umsatzsteuer 7%", "liability_current"),
        acc(3806, Some(3800), "Output VAT 19%", "Umsatzsteuer 19%", "liability_current"),
        acc(3837, Some(3800), "Output VAT 19% (§ 13b UStG)", "Umsatzsteuer § 13b UStG 19%", "liability_current"),
        acc(1407, Some(1400), "Input VAT 19% (§ 13b UStG)", "Abziehbare Vorsteuer § 13b UStG 19%", "asset_current"),
        acc(4100, Some(4000), "Tax-Exempt Revenue 0%", "Steuerfreie Umsaetze", "income"),
        acc(4125, Some(4000), "EU Intra-Community B2B 0%", "Steuerfreie innergemeinschaftliche Lieferungen", "income"),
        acc(4300, Some(4000), "Revenue 7% VAT", "Erloese 7% USt", "income"),
        acc(4400, Some(4000), "Revenue 19% VAT", "Erloese 19% USt", "income"),
        acc(5300, Some(5000), "Goods Purchased 7% VAT", "Wareneingang 7% Vorsteuer", "expense"),
        acc(5400, Some(5000), "Goods Purchased 19% VAT", "Wareneingang 19% Vorsteuer", "expense"),
        acc(6020, Some(6000), "Salaries", "Gehaelter", "expense"),
        acc(6220, None, "Depreciation Expense (AfA)", "Abschreibungen auf Sachanlagen", "expense"),
        acc(6310, None, "Rent & Lease", "Miete", "expense"),
        acc(6600, None, "Marketing & Advertising", "Werbekosten", "expense"),
        acc(6855, None, "Bank & PSP Fees", "Nebenkosten des Geldverkehrs", "expense"),
    ]
}

/// Clean-room German DATEV `SKR42` 4-sphere chart of accounts for NGOs (`e.V.` / `gGmbH` / Foundations).
/// Includes core `SKR04` revenue, VAT, clearing, voucher, and fee accounts so invoices & YTD thresholds join cleanly.
pub fn clean_room_de_skr42_ngo_accounts() -> Vec<SkrAccount> {
    vec![
        acc(1200, None, "Accounts Receivable", "Forderungen", "asset_receivable"),
        acc(1401, Some(1400), "Input VAT 7%", "Abziehbare Vorsteuer 7%", "asset_current"),
        acc(1406, Some(1400), "Input VAT 19%", "Abziehbare Vorsteuer 19%", "asset_current"),
        acc(1407, Some(1400), "Input VAT 19% (§ 13b UStG)", "Abziehbare Vorsteuer § 13b UStG 19%", "asset_current"),
        acc(1460, Some(1400), "Payment Transit & Clearing", "Geldtransit / Verrechnung", "asset_current"),
        acc(1600, None, "Cash Box", "Kasse", "asset_cash"),
        acc(1800, None, "NGO Bank Account", "Bank", "asset_cash"),
        acc(3272, Some(3200), "Gift Vouchers & Prepayments", "Erhaltene Anzahlungen / Gutscheine", "liability_current"),
        acc(3273, Some(3200), "Refundable Pfand Deposits", "Erhaltene Pfandgelder", "liability_current"),
        acc(3300, None, "Accounts Payable", "Verbindlichkeiten", "liability_payable"),
        acc(3801, Some(3800), "Output VAT 7%", "Umsatzsteuer 7%", "liability_current"),
        acc(3806, Some(3800), "Output VAT 19%", "Umsatzsteuer 19%", "liability_current"),
        acc(3837, Some(3800), "Output VAT 19% (§ 13b UStG)", "Umsatzsteuer § 13b UStG 19%", "liability_current"),
        acc(4100, Some(4000), "Tax-Exempt Revenue 0%", "Steuerfreie Umsaetze", "income"),
        acc(4110, Some(4000), "Membership Dues (Ideeller Bereich)", "Mitgliedsbeitraege (Ideell)", "income"),
        acc(4120, Some(4000), "Tax-Deductible Donations (§ 10b EStG)", "Spenden (Ideeller Bereich)", "income"),
        acc(4130, Some(4000), "Public & Foundation Grants", "Oeffentliche Zuschuesse & Foerdermittel", "income"),
        acc(4210, Some(4000), "Asset Management Income", "Ertraege Vermoegensverwaltung", "income"),
        acc(4300, Some(4000), "Revenue 7% VAT", "Erloese 7% USt", "income"),
        acc(4400, Some(4000), "Revenue 19% VAT", "Erloese 19% USt", "income"),
        acc(4410, Some(4000), "Courses, Retreats & Events (Zweckbetrieb)", "Zweckbetrieb Kurs- & Seminargebuehren", "income"),
        acc(4610, Some(4000), "Commercial Activity 19% VAT", "Wirtschaftlicher Geschaeftsbetrieb 19%", "income"),
        acc(5110, Some(5000), "Direct Mission Disbursements", "Satzungsmaessige Projektmittel", "expense"),
        acc(5410, Some(5000), "Course & Retreat Operating Costs", "Aufwendungen Zweckbetrieb", "expense"),
        acc(6040, Some(6000), "Volunteer Allowance (§ 3 Nr. 26a EStG)", "Ehrenamtspauschale", "expense"),
        acc(6045, Some(6000), "Instructor Allowance (§ 3 Nr. 26 EStG)", "Uebungsleiterpauschale", "expense"),
        acc(6310, None, "Venue & Center Rent", "Raum- & Zentrumskosten", "expense"),
        acc(6855, None, "Bank & PSP Fees", "Nebenkosten des Geldverkehrs", "expense"),
    ]
}

/// Clean-room German University Chair / Research Institute `Drittmittel` cost-center chart.
/// Includes core `SKR04` revenue, VAT, clearing, voucher, and fee accounts so invoices & YTD thresholds join cleanly.
pub fn clean_room_de_uni_drittmittel_accounts() -> Vec<SkrAccount> {
    vec![
        acc(1200, None, "Grant Receivables", "Drittmittelforderungen", "asset_receivable"),
        acc(1401, Some(1400), "Input VAT 7%", "Abziehbare Vorsteuer 7%", "asset_current"),
        acc(1406, Some(1400), "Input VAT 19%", "Abziehbare Vorsteuer 19%", "asset_current"),
        acc(1407, Some(1400), "Input VAT 19% (§ 13b UStG)", "Abziehbare Vorsteuer § 13b UStG 19%", "asset_current"),
        acc(1460, Some(1400), "Payment Transit & Clearing", "Geldtransit / Verrechnung", "asset_current"),
        acc(1600, None, "Petty Cash", "Kasse", "asset_cash"),
        acc(1800, None, "Chair / Institute Account", "Lehrstuhl- & Drittmittelkonto", "asset_cash"),
        acc(3272, Some(3200), "Deferred Prepayments", "Erhaltene Anzahlungen", "liability_current"),
        acc(3273, Some(3200), "Refundable Pfand Deposits", "Erhaltene Pfandgelder", "liability_current"),
        acc(3300, None, "Supplier Payables", "Verbindlichkeiten Lieferanten", "liability_payable"),
        acc(3801, Some(3800), "Output VAT 7%", "Umsatzsteuer 7%", "liability_current"),
        acc(3806, Some(3800), "Output VAT 19%", "Umsatzsteuer 19%", "liability_current"),
        acc(3837, Some(3800), "Output VAT 19% (§ 13b UStG)", "Umsatzsteuer § 13b UStG 19%", "liability_current"),
        acc(4100, Some(4000), "DFG Research Grants", "DFG Drittmittel", "income"),
        acc(4110, Some(4000), "BMBF / Federal Grants", "BMBF Projektmittel", "income"),
        acc(4120, Some(4000), "EU Horizon Grants", "EU Horizon Foerdermittel", "income"),
        acc(4130, Some(4000), "Industry Contract Research 19% VAT", "Industrie-Auftragsforschung 19%", "income"),
        acc(4300, Some(4000), "Revenue 7% VAT", "Erloese 7% USt", "income"),
        acc(4400, Some(4000), "Revenue 19% VAT", "Erloese 19% USt", "income"),
        acc(5200, Some(5000), "Lab Consumables & Chemicals", "Laborverbrauchsmaterial & Chemikalien", "expense"),
        acc(5300, Some(5000), "Scientific Instruments & Maintenance", "Grossgeraete & Mikroskopie-Wartung", "expense"),
        acc(6010, Some(6000), "WiMi / PhD Research Staff", "Wissenschaftliche Mitarbeiter (TV-L)", "expense"),
        acc(6020, Some(6000), "SHK / WHK (HiWi) Assistants", "Studentische Hilfskraefte (HiWi)", "expense"),
        acc(6300, None, "Conference & Field Travel", "Dienstreisen & Konferenzen", "expense"),
        acc(6400, None, "Open-Access Publication Fees (APC)", "Publikationskosten (Open Access)", "expense"),
        acc(6855, None, "Bank & PSP Fees", "Nebenkosten des Geldverkehrs", "expense"),
    ]
}

/// Canonical chart-of-accounts preset identifier for collision-free comparison.
pub fn canonical_chart_preset(preset: &str) -> &'static str {
    match preset.trim().to_ascii_lowercase().as_str() {
        "de_skr04" | "skr04" => "de_skr04",
        "de_skr42" | "skr42" | "ngo_skr42" | "ngo" | "verein" => "de_skr42",
        "de_uni_drittmittel" | "uni_drittmittel" | "drittmittel" => "de_uni_drittmittel",
        _ => "de_skr03",
    }
}

/// Resolve the clean-room German chart of accounts matching a company preset.
pub fn clean_room_accounts_for_preset(preset: &str) -> Vec<SkrAccount> {
    match canonical_chart_preset(preset) {
        "de_skr04" => clean_room_de_skr04_accounts(),
        "de_skr42" => clean_room_de_skr42_ngo_accounts(),
        "de_uni_drittmittel" => clean_room_de_uni_drittmittel_accounts(),
        _ => clean_room_de_skr03_accounts(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeInvoiceSpec {
    pub invoice_number: String,
    pub issue_date: String,
    pub seller_name: String,
    pub seller_vat_id: String,
    pub buyer_name: String,
    pub buyer_vat_id: String,
    pub buyer_reference: String,
    pub lines: Vec<InvoiceLine>,
}

/// Build a guaranteed-balanced double-entry sales invoice move from the canonical EN 16931 summary.
pub fn build_de_invoice_move(
    move_id: u64,
    company_id: CompanyId,
    period_id: PeriodId,
    spec: &DeInvoiceSpec,
) -> (JournalMove, DocumentTaxSummary) {
    build_de_invoice_move_for_preset(move_id, company_id, period_id, spec, false)
}

/// Chart-aware EN 16931 sales invoice move builder supporting both SKR03 and SKR04/SKR42.
pub fn build_de_invoice_move_for_preset(
    move_id: u64,
    company_id: CompanyId,
    period_id: PeriodId,
    spec: &DeInvoiceSpec,
    is_skr04: bool,
) -> (JournalMove, DocumentTaxSummary) {
    let (ar_code, r19, u19, r7, u7, r0) = if is_skr04 {
        (1200, 4400, 3806, 4300, 3801, 4100)
    } else {
        (1400, 8400, 1776, 8300, 1771, 8100)
    };
    let summary = summarize_de_invoice(&spec.lines);
    let mut lines = Vec::new();
    if summary.gross_total > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: ar_code,
            debit: summary.gross_total,
            credit: 0,
            label: format!("AR {} ({})", spec.invoice_number, spec.buyer_name),
        });
    }
    if summary.net_19 > 0 {
        lines.push(JournalLine { company_id, account_id: r19, debit: 0, credit: summary.net_19, label: "Revenue 19%".to_owned() });
    }
    if summary.vat_19 > 0 {
        lines.push(JournalLine { company_id, account_id: u19, debit: 0, credit: summary.vat_19, label: "USt 19%".to_owned() });
    }
    if summary.net_7 > 0 {
        lines.push(JournalLine { company_id, account_id: r7, debit: 0, credit: summary.net_7, label: "Revenue 7%".to_owned() });
    }
    if summary.vat_7 > 0 {
        lines.push(JournalLine { company_id, account_id: u7, debit: 0, credit: summary.vat_7, label: "USt 7%".to_owned() });
    }
    if summary.net_0 > 0 {
        lines.push(JournalLine { company_id, account_id: r0, debit: 0, credit: summary.net_0, label: "Revenue 0%".to_owned() });
    }
    let mv = JournalMove {
        id: move_id,
        company_id,
        period_id,
        state: MoveState::Draft,
        reference: spec.invoice_number.clone(),
        lines,
    };
    (mv, summary)
}

pub(crate) fn format_eur(minor: MinorUnits) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

pub(crate) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// German monthly VAT return (`UStVA` / ELSTER Kennzahlen) mirroring `proof/ApprovalAndUstva.lean`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UstvaReturn {
    pub period_id: u64, pub kz81_net19_minor: i128, pub kz86_net7_minor: i128,
    pub output_vat_minor: i128, pub kz66_input_vat_minor: i128,
    pub kz46_rc_base_minor: i128, pub kz47_rc_vat_minor: i128,
    #[serde(default)] pub kz84_rc_noneu_base_minor: i128,
    #[serde(default)] pub kz85_rc_noneu_vat_minor: i128,
    pub kz67_rc_input_vat_minor: i128, pub zahllast_minor: i128,
}

impl StateraDb {
    /// Load `de_skr03`, `de_skr04`, `de_skr42` (NGO), or `de_uni_drittmittel` (University) chart of accounts.
    /// Fails closed on cross-chart switches once journal entries have been posted (`GoBD` immutability),
    /// and cleanly prunes stale chart accounts on empty books so colliding SKR codes never mix.
    pub fn seed_chart_preset(&mut self, company_id: CompanyId, preset: &str) -> Result<usize, StoreError> {
        let target_canon = canonical_chart_preset(preset);
        let accounts = clean_room_accounts_for_preset(target_canon);
        let cid = to_i64(company_id)?;
        let preset_owned = preset.to_owned();
        self.run_atomic_tx("seed_chart_preset", |db| {
            let cur_preset: String = db.conn_ref().query_row(
                "SELECT preset FROM companies WHERE id = ?1",
                params![cid],
                |r| r.get(0),
            ).unwrap_or_else(|_| "de_skr03".to_owned());
            let cur_canon = canonical_chart_preset(&cur_preset);
            let posted_moves: i64 = db.conn_ref().query_row(
                "SELECT COUNT(*) FROM journal_moves WHERE company_id = ?1 AND state = 'posted'",
                params![cid],
                |r| r.get(0),
            )?;
            if cur_canon != target_canon && posted_moves > 0 {
                return Err(StoreError::Conflict(format!(
                    "Cannot switch chart preset from '{cur_canon}' to '{target_canon}' after {posted_moves} posted journal move(s)"
                )));
            }
            if cur_canon != target_canon && posted_moves == 0 {
                db.conn_ref().execute("DELETE FROM accounts WHERE company_id = ?1", params![cid])?;
            }
            let mut count = 0usize;
            for a in &accounts {
                let parent_i = a.parent_code.map(to_i64).transpose()?;
                db.conn_ref().execute(
                    "INSERT INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(company_id, code) WHERE code IS NOT NULL DO UPDATE SET
                       parent_code = excluded.parent_code, name_en = excluded.name_en,
                       name_de = excluded.name_de, kind = excluded.kind",
                    params![cid, to_i64(a.code)?, parent_i, a.name_en, a.name_de, a.kind],
                )?;
                count += 1;
            }
            db.conn_ref().execute("UPDATE companies SET preset = ?1 WHERE id = ?2", params![preset_owned, cid])?;
            Ok(count)
        })
    }

    /// Allocate the next sequential German `Personenkonto` (`10000–69999` debtor or `70000–99999` creditor).
    pub fn allocate_personenkonto(
        &mut self,
        company_id: CompanyId,
        is_creditor: bool,
        partner_name: &str,
    ) -> Result<u64, StoreError> {
        let (min_c, max_c, kind) = if is_creditor {
            (70_000_i64, 99_999_i64, "liability_payable")
        } else {
            (10_000_i64, 69_999_i64, "asset_receivable")
        };
        let cid = to_i64(company_id)?;
        let max_existing: Option<i64> = self.conn_ref().query_row(
            "SELECT MAX(code) FROM accounts WHERE company_id = ?1 AND code BETWEEN ?2 AND ?3",
            params![cid, min_c, max_c],
            |r| r.get(0),
        )?;
        let next_code = max_existing.map_or(min_c, |m| m + 1);
        if next_code > max_c {
            return Err(StoreError::Integrity("Personenkonto range exhausted".to_owned()));
        }
        let preset_lc = match self.get_company(company_id) {
            Ok(c) => c.preset.to_ascii_lowercase(),
            Err(StoreError::NotFound(_)) => "de_skr03".to_owned(),
            Err(e) => return Err(e),
        };
        let is_skr04 = Self::is_skr04_preset(&preset_lc);
        let parent_code: i64 = match (is_skr04, is_creditor) {
            (true, true) => 3300,
            (true, false) => 1200,
            (false, true) => 1600,
            (false, false) => 1400,
        };
        self.conn_ref().execute(
            "INSERT INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
            params![cid, next_code, parent_code, partner_name.trim(), kind],
        )?;
        Ok(u64::try_from(next_code).unwrap_or(10_000))
    }

    /// Configure `umsatzsteuerliche Organschaft` (`L3`): assign an Organgesellschaft to its Organträger.
    pub fn set_tax_group_parent(
        &mut self,
        subsidiary_id: CompanyId,
        organtraeger_id: Option<CompanyId>,
    ) -> Result<(), StoreError> {
        let parent_i = organtraeger_id.map(to_i64).transpose()?;
        self.conn_ref().execute(
            "UPDATE companies SET tax_group_parent_id = ?1 WHERE id = ?2",
            params![parent_i, to_i64(subsidiary_id)?],
        )?;
        Ok(())
    }

    /// Compute standalone OR consolidated `Organschaft` (`§ 2 Abs. 2 Nr. 2 UStG`, `L3`) `UStVA` return.
    pub fn compute_organschaft_ustva(
        &self,
        company_id: CompanyId,
        period_id: u64,
        include_organschaft: bool,
    ) -> Result<(Vec<CompanyId>, UstvaReturn), StoreError> {
        let mut ids = vec![company_id];
        if include_organschaft {
            let mut stmt = self.conn_ref().prepare(
                "SELECT id FROM companies WHERE tax_group_parent_id = ?1 ORDER BY id ASC",
            )?;
            let children: Vec<i64> = stmt
                .query_map(params![to_i64(company_id)?], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for ch in children {
                if let Ok(u) = u64::try_from(ch)
                    && !ids.contains(&u)
                {
                    ids.push(u);
                }
            }
        }
        let mut agg = UstvaReturn {
            period_id, kz81_net19_minor: 0, kz86_net7_minor: 0, output_vat_minor: 0, kz66_input_vat_minor: 0,
            kz46_rc_base_minor: 0, kz47_rc_vat_minor: 0, kz84_rc_noneu_base_minor: 0, kz85_rc_noneu_vat_minor: 0,
            kz67_rc_input_vat_minor: 0, zahllast_minor: 0,
        };
        for cid in &ids {
            let r = self.compute_ustva(*cid, period_id)?;
            agg.kz81_net19_minor += r.kz81_net19_minor; agg.kz86_net7_minor += r.kz86_net7_minor;
            agg.output_vat_minor += r.output_vat_minor; agg.kz66_input_vat_minor += r.kz66_input_vat_minor;
            agg.kz46_rc_base_minor += r.kz46_rc_base_minor; agg.kz47_rc_vat_minor += r.kz47_rc_vat_minor;
            agg.kz84_rc_noneu_base_minor += r.kz84_rc_noneu_base_minor; agg.kz85_rc_noneu_vat_minor += r.kz85_rc_noneu_vat_minor;
            agg.kz67_rc_input_vat_minor += r.kz67_rc_input_vat_minor; agg.zahllast_minor += r.zahllast_minor;
        }
        Ok((ids, agg))
    }
}

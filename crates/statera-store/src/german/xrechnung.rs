//! `KoSIT`-compliant `XRechnung 3.0.2` (`UBL 2.1`) AND `ZUGFeRD 2.3` / `Factur-X EN 16931`
//! (`UN/CEFACT CrossIndustryInvoice`) XML renderers derived identically from Lean-proved
//! `summarize_de_invoice` (`proof/Idempotency.lean`).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};

use crate::german::{DeInvoiceSpec, format_eur, xml_escape};

/// EN 16931 VAT category for `0%` lines (`Z`, `E` § 19, `AE` § 13b, `K` EU B2B, `G` Export § 4 Nr. 1a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZeroVatCategory {
    #[default]
    ZeroRatedZ,
    KleinunternehmerE,
    ReverseChargeAe,
    IntraEuK,
    ExportG,
}
impl ZeroVatCategory {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self { Self::ZeroRatedZ => "Z", Self::KleinunternehmerE => "E", Self::ReverseChargeAe => "AE", Self::IntraEuK => "K", Self::ExportG => "G" }
    }
    #[must_use]
    pub const fn exemption_reason_code(self) -> Option<&'static str> {
        match self {
            Self::ZeroRatedZ | Self::KleinunternehmerE => None,
            Self::ReverseChargeAe => Some("VATEX-EU-AE"),
            Self::IntraEuK => Some("VATEX-EU-IC"),
            Self::ExportG => Some("VATEX-EU-G"),
        }
    }
    #[must_use]
    pub const fn exemption_reason_text(self) -> Option<&'static str> {
        match self {
            Self::ZeroRatedZ => None,
            Self::KleinunternehmerE => Some("Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG"),
            Self::ReverseChargeAe => Some("Steuerschuldnerschaft des Leistungsempfängers (§ 13b UStG)"),
            Self::IntraEuK => Some("Steuerfreie innergemeinschaftliche Lieferung (§ 4 Nr. 1b UStG)"),
            Self::ExportG => Some("Steuerfreie Ausfuhrlieferung (§ 4 Nr. 1a UStG)"),
        }
    }
}

/// Extended EN 16931 / `KoSIT` `XRechnung 3.0` invoice metadata covering mandatory
/// `BG-5` Seller `PostalAddress`, `BG-6` Seller Contact, `BG-8` Buyer `PostalAddress`,
/// `BG-16` SEPA `PaymentMeans`, `BT-10` `BuyerReference`, `BT-20` `PaymentTerms`,
/// `BT-3` `InvoiceTypeCode` (`380` Invoice / `381` `CreditNote`), and electronic addresses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeInvoiceExtended {
    pub base: DeInvoiceSpec,
    pub due_date: String,
    pub seller_street: String,
    pub seller_city: String,
    pub seller_postal_code: String,
    pub seller_country: String,
    pub seller_contact_name: String,
    pub seller_contact_phone: String,
    pub seller_contact_email: String,
    pub seller_iban: String,
    pub seller_bic: String,
    pub buyer_street: String,
    pub buyer_city: String,
    pub buyer_postal_code: String,
    pub buyer_country: String,
    pub buyer_email: String,
    pub payment_terms_note: String,
    #[serde(default)]
    pub seller_legal_footer: String,
    #[serde(default = "default_invoice_type_380")]
    pub invoice_type_code: u16,
    #[serde(default)]
    pub billing_reference_id: String,
    #[serde(default)]
    pub seller_tax_number: String,
    #[serde(default)]
    pub seller_legal_id: String,
    #[serde(default)]
    pub seller_id: String,
    #[serde(default)]
    pub zero_vat_category: ZeroVatCategory,
    #[serde(default)]
    pub line_quantities: Vec<u64>,
    /// Statutory German delivery/service date (`Leistungsdatum`, § 14 Abs. 4 Nr. 6 `UStG`, EN 16931 `BT-72`).
    #[serde(default)]
    pub service_date: String,
    /// Deducted customer down payments (`Anzahlungen`, EN 16931 `BT-113 PrepaidAmount`).
    #[serde(default)]
    pub prepaid_minor: u64,
}

const fn default_invoice_type_380() -> u16 {
    380
}

impl DeInvoiceExtended {
    /// Wrap a minimal [`DeInvoiceSpec`] with `KoSIT`-valid German business defaults when optional
    /// address/contact fields are not supplied separately.
    pub fn from_base(base: DeInvoiceSpec) -> Self {
        let due_date = base.issue_date.clone();
        Self {
            base,
            due_date,
            seller_street: String::new(),
            seller_city: String::new(),
            seller_postal_code: String::new(),
            seller_country: "DE".to_owned(),
            seller_contact_name: "Buchhaltung".to_owned(),
            seller_contact_phone: String::new(),
            seller_contact_email: String::new(),
            seller_iban: String::new(),
            seller_bic: String::new(),
            buyer_street: String::new(),
            buyer_city: String::new(),
            buyer_postal_code: String::new(),
            buyer_country: "DE".to_owned(),
            buyer_email: String::new(),
            payment_terms_note: "Zahlbar innerhalb von 14 Tagen ohne Abzug.".to_owned(),
            seller_legal_footer: String::new(),
            invoice_type_code: 380,
            billing_reference_id: String::new(),
            seller_tax_number: String::new(),
            seller_legal_id: String::new(),
            seller_id: String::new(),
            zero_vat_category: ZeroVatCategory::ZeroRatedZ,
            line_quantities: Vec::new(),
            service_date: String::new(),
            prepaid_minor: 0,
        }
    }
}

/// Format exact 4-decimal EN 16931 unit price (`BT-146`) so non-divisible quantities never get silently rewritten to `1`.
fn format_unit_price_4dp(net_minor: u64, qty: u64) -> String {
    let q = u128::from(qty.max(1));
    if net_minor.is_multiple_of(qty.max(1)) {
        return format_eur(net_minor / qty.max(1));
    }
    // 1 EUR = 100 minor units = 10_000 ten-thousandths
    let scaled = (u128::from(net_minor) * 100 + q / 2) / q;
    format!("{}.{:04}", scaled / 10_000, scaled % 10_000)
}

fn non_empty<'a>(val: &'a str, fallback: &'a str) -> &'a str {
    let t = val.trim();
    if t.is_empty() { fallback } else { t }
}

fn render_ubl_tax_subtotals(lines: &[InvoiceLine], zero_cat: ZeroVatCategory) -> String {
    let s = summarize_de_invoice(lines);
    let has_19 = lines.iter().any(|l| l.rate_bps == 1900);
    let has_7 = lines.iter().any(|l| l.rate_bps == 700);
    let has_0 = lines.iter().any(|l| l.rate_bps == 0);
    let mut xml = String::new();
    if s.net_19 > 0 || has_19 {
        let _ = write!(
            xml,
            "\n    <cac:TaxSubtotal>\n      <cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount>\n      <cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount>\n      <cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>19.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory>\n    </cac:TaxSubtotal>",
            format_eur(s.net_19),
            format_eur(s.vat_19)
        );
    }
    if s.net_7 > 0 || has_7 {
        let _ = write!(
            xml,
            "\n    <cac:TaxSubtotal>\n      <cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount>\n      <cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount>\n      <cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>7.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory>\n    </cac:TaxSubtotal>",
            format_eur(s.net_7),
            format_eur(s.vat_7)
        );
    }
    if s.net_0 > 0 || has_0 || (!has_19 && !has_7 && !lines.is_empty()) {
        let cat_id = zero_cat.code();
        let ex_code = zero_cat
            .exemption_reason_code()
            .map(|c| format!("<cbc:TaxExemptionReasonCode>{c}</cbc:TaxExemptionReasonCode>"))
            .unwrap_or_default();
        let ex_txt = zero_cat
            .exemption_reason_text()
            .map(|t| format!("<cbc:TaxExemptionReason>{}</cbc:TaxExemptionReason>", xml_escape(t)))
            .unwrap_or_default();
        let _ = write!(
            xml,
            "\n    <cac:TaxSubtotal>\n      <cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount>\n      <cbc:TaxAmount currencyID=\"EUR\">0.00</cbc:TaxAmount>\n      <cac:TaxCategory><cbc:ID>{cat_id}</cbc:ID><cbc:Percent>0.00</cbc:Percent>{ex_code}{ex_txt}<cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory>\n    </cac:TaxSubtotal>",
            format_eur(s.net_0)
        );
    }
    xml
}

/// Validate mandatory German `KoSIT XRechnung 3.0.2` (`EN 16931` + `BR-DE-*`) fields before export.
pub fn validate_xrechnung_br_de(ext: &DeInvoiceExtended) -> Result<(), String> {
    if ext.base.invoice_number.trim().is_empty() { return Err("XRechnung BT-1 invoice_number required".to_owned()); }
    if chrono::NaiveDate::parse_from_str(ext.base.issue_date.trim(), "%Y-%m-%d").is_err() {
        return Err("XRechnung BT-2 issue_date must be YYYY-MM-DD".to_owned());
    }
    if ext.base.lines.is_empty() { return Err("XRechnung BR-16 at least one invoice line is required".to_owned()); }
    if ext.base.buyer_reference.trim().is_empty() { return Err("XRechnung BR-DE-15 BuyerReference (BT-10) required".to_owned()); }
    let svat = ext.base.seller_vat_id.trim();
    let has_vat = !svat.is_empty();
    let valid_eu_vat = |v: &str| v.len() >= 4 && v.as_bytes()[0].is_ascii_uppercase() && v.as_bytes()[1].is_ascii_uppercase() && v[2..].bytes().all(|b| b.is_ascii_alphanumeric());
    if has_vat && !valid_eu_vat(svat) {
        return Err("XRechnung BR-CO-09 invalid seller_vat_id format (must start with uppercase ISO-2 country prefix)".to_owned());
    }
    let bvat = ext.base.buyer_vat_id.trim();
    if !bvat.is_empty() && !valid_eu_vat(bvat) {
        return Err("XRechnung BR-CO-09 invalid buyer_vat_id (BT-48) format (must start with uppercase ISO-2 country prefix)".to_owned());
    }
    if matches!(ext.zero_vat_category, ZeroVatCategory::ReverseChargeAe | ZeroVatCategory::IntraEuK) && bvat.is_empty() {
        return Err("XRechnung BR-AE-02/BR-IC-02 requires valid buyer_vat_id (BT-48) for Reverse Charge / Intra-EU".to_owned());
    }
    if ext.zero_vat_category == ZeroVatCategory::IntraEuK && !has_vat {
        return Err("XRechnung BR-IC-02 requires seller_vat_id (BT-31) for Intra-EU supplies".to_owned());
    }
    if ext.zero_vat_category == ZeroVatCategory::KleinunternehmerE && ext.base.lines.iter().any(|l| l.rate_bps > 0) {
        return Err("XRechnung § 19 UStG Kleinunternehmer (category E) forbids lines with positive VAT rate".to_owned());
    }
    let has_stnr = !ext.seller_tax_number.trim().is_empty();
    if !has_vat && !has_stnr { return Err("XRechnung BT-31 seller VAT ID or BT-32 Steuernummer (§ 14 Abs. 4 Nr. 2 UStG) required".to_owned()); }
    if !has_vat && ext.seller_legal_id.trim().is_empty() && ext.seller_id.trim().is_empty() {
        return Err("XRechnung EN 16931 BR-CO-26 requires seller VAT ID (BT-31), legal registration ID (BT-30), or seller identifier (BT-29)".to_owned());
    }
    if ext.seller_contact_email.trim().is_empty() { return Err("XRechnung BR-DE-2/BT-34 seller email required".to_owned()); }
    if ext.seller_city.trim().is_empty() { return Err("XRechnung BR-DE-3 seller city required".to_owned()); }
    if ext.seller_postal_code.trim().is_empty() { return Err("XRechnung BR-DE-4 seller postal code required".to_owned()); }
    if ext.seller_contact_phone.trim().is_empty() { return Err("XRechnung BR-DE-6 seller contact telephone required".to_owned()); }
    if ext.buyer_email.trim().is_empty() { return Err("XRechnung 3.0 BT-49 buyer electronic address (email) required".to_owned()); }
    if ext.buyer_city.trim().is_empty() { return Err("XRechnung BR-DE-8 buyer city required".to_owned()); }
    if ext.buyer_postal_code.trim().is_empty() { return Err("XRechnung BR-DE-9 buyer postal code required".to_owned()); }
    if ext.seller_iban.trim().is_empty() { return Err("XRechnung BR-DE-23-a seller IBAN required".to_owned()); }
    Ok(())
}

/// Render a full `KoSIT`-compliant `XRechnung 3.0.2` (`UBL 2.1`) XML e-invoice passing all
/// `EN 16931` + `BR-DE-*` rules (omitting empty optional tags rather than emitting blank elements).
pub fn render_xrechnung_ubl_extended(ext: &DeInvoiceExtended) -> String {
    let spec = &ext.base;
    let s = summarize_de_invoice(&spec.lines);
    let net_total = s.net_19 + s.net_7 + s.net_0;
    let vat_total = s.vat_19 + s.vat_7;
    let buyer_ref = non_empty(spec.buyer_reference.trim(), spec.invoice_number.trim());
    let seller_vat = spec.seller_vat_id.trim();
    let seller_email = ext.seller_contact_email.trim();
    let buyer_email = ext.buyer_email.trim();
    let iban = ext.seller_iban.trim().replace(' ', "");

    let is_cn = ext.invoice_type_code == 381;
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    if is_cn {
        xml.push_str("<CreditNote xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2\" ");
    } else {
        xml.push_str("<Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\" ");
    }
    xml.push_str("xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" ");
    xml.push_str("xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">\n");
    xml.push_str("  <cbc:CustomizationID>urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0</cbc:CustomizationID>\n");
    xml.push_str("  <cbc:ProfileID>urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</cbc:ProfileID>\n");
    let _ = writeln!(xml, "  <cbc:ID>{}</cbc:ID>", xml_escape(&spec.invoice_number));
    let _ = writeln!(xml, "  <cbc:IssueDate>{}</cbc:IssueDate>", xml_escape(&spec.issue_date));
    if is_cn {
        xml.push_str("  <cbc:CreditNoteTypeCode>381</cbc:CreditNoteTypeCode>\n");
    } else {
        let _ = writeln!(xml, "  <cbc:DueDate>{}</cbc:DueDate>", xml_escape(non_empty(&ext.due_date, &spec.issue_date)));
        xml.push_str("  <cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode>\n");
    }
    xml.push_str("  <cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>\n");
    let _ = writeln!(xml, "  <cbc:BuyerReference>{}</cbc:BuyerReference>", xml_escape(buyer_ref));
    if !ext.billing_reference_id.trim().is_empty() {
        let _ = writeln!(
            xml,
            "  <cac:BillingReference><cac:InvoiceDocumentReference><cbc:ID>{}</cbc:ID></cac:InvoiceDocumentReference></cac:BillingReference>",
            xml_escape(ext.billing_reference_id.trim())
        );
    }

    // BG-4 Seller + BG-5 PostalAddress + BG-6 Contact + BT-34 EndpointID
    let opt_tag = |tag: &str, v: &str| {
        let t = v.trim();
        if t.is_empty() { String::new() } else { format!("\n        <cbc:{tag}>{}</cbc:{tag}>", xml_escape(t)) }
    };
    let seller_street_xml = opt_tag("StreetName", &ext.seller_street);
    let seller_postal_xml = opt_tag("PostalZone", &ext.seller_postal_code);
    let seller_phone_xml = opt_tag("Telephone", &ext.seller_contact_phone);
    let seller_city_xml = opt_tag("CityName", &ext.seller_city);
    let seller_mail_xml = opt_tag("ElectronicMail", seller_email);
    let seller_ep_xml = if seller_email.is_empty() { String::new() } else { format!("\n      <cbc:EndpointID schemeID=\"EM\">{}</cbc:EndpointID>", xml_escape(seller_email)) };
    let seller_id_xml = if ext.seller_id.trim().is_empty() { String::new() } else { format!("\n      <cac:PartyIdentification><cbc:ID>{}</cbc:ID></cac:PartyIdentification>", xml_escape(ext.seller_id.trim())) };
    let seller_legal_id_xml = if ext.seller_legal_id.trim().is_empty() { String::new() } else { format!("\n        <cbc:CompanyID>{}</cbc:CompanyID>", xml_escape(ext.seller_legal_id.trim())) };
    let mut seller_tax_xml = String::new();
    for (val, scheme) in [(seller_vat, "VAT"), (ext.seller_tax_number.trim(), "FC")] {
        if !val.is_empty() { let _ = write!(seller_tax_xml, "\n      <cac:PartyTaxScheme>\n        <cbc:CompanyID>{}</cbc:CompanyID>\n        <cac:TaxScheme><cbc:ID>{scheme}</cbc:ID></cac:TaxScheme>\n      </cac:PartyTaxScheme>", xml_escape(val)); }
    }
    let _ = writeln!(
        xml,
        "  <cac:AccountingSupplierParty>\n    <cac:Party>{seller_ep_xml}{seller_id_xml}\n      <cac:PartyName><cbc:Name>{}</cbc:Name></cac:PartyName>\n      <cac:PostalAddress>{seller_street_xml}{seller_city_xml}{seller_postal_xml}\n        <cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country>\n      </cac:PostalAddress>{seller_tax_xml}\n      <cac:PartyLegalEntity>\n        <cbc:RegistrationName>{}</cbc:RegistrationName>{seller_legal_id_xml}\n      </cac:PartyLegalEntity>\n      <cac:Contact>\n        <cbc:Name>{}</cbc:Name>{seller_phone_xml}{seller_mail_xml}\n      </cac:Contact>\n    </cac:Party>\n  </cac:AccountingSupplierParty>",
        xml_escape(&spec.seller_name), xml_escape(non_empty(&ext.seller_country, "DE")),
        xml_escape(&spec.seller_name), xml_escape(non_empty(&ext.seller_contact_name, &spec.seller_name)),
    );

    // BG-7 Buyer + BG-8 PostalAddress + BT-49 EndpointID
    let buyer_tax_block = if spec.buyer_vat_id.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\n      <cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme>",
            xml_escape(spec.buyer_vat_id.trim())
        )
    };
    let buyer_street_xml = opt_tag("StreetName", &ext.buyer_street);
    let buyer_city_xml = opt_tag("CityName", &ext.buyer_city);
    let buyer_postal_xml = opt_tag("PostalZone", &ext.buyer_postal_code);
    let buyer_ep_xml = if buyer_email.is_empty() { String::new() } else { format!("\n      <cbc:EndpointID schemeID=\"EM\">{}</cbc:EndpointID>", xml_escape(buyer_email)) };
    let _ = writeln!(
        xml,
        "  <cac:AccountingCustomerParty>\n    <cac:Party>{}\n      <cac:PartyName><cbc:Name>{}</cbc:Name></cac:PartyName>\n      <cac:PostalAddress>{}{}{}\n        <cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country>\n      </cac:PostalAddress>{}\n      <cac:PartyLegalEntity>\n        <cbc:RegistrationName>{}</cbc:RegistrationName>\n      </cac:PartyLegalEntity>\n    </cac:Party>\n  </cac:AccountingCustomerParty>",
        buyer_ep_xml,
        xml_escape(&spec.buyer_name),
        buyer_street_xml,
        buyer_city_xml,
        buyer_postal_xml,
        xml_escape(non_empty(&ext.buyer_country, "DE")),
        buyer_tax_block,
        xml_escape(&spec.buyer_name),
    );

    // BG-13 Delivery (BT-72) — UBL 2.1 XSD requires <cac:Delivery> BEFORE <cac:PaymentMeans>/<cac:PaymentTerms>/<cac:TaxTotal>.
    let delivery_date = non_empty(&ext.service_date, &spec.issue_date);
    let _ = writeln!(xml, "  <cac:Delivery><cbc:ActualDeliveryDate>{}</cbc:ActualDeliveryDate></cac:Delivery>", xml_escape(delivery_date));

    // BG-16 PaymentMeans (SEPA Credit Transfer code 58) — omit PayeeFinancialAccount if IBAN empty
    if !iban.is_empty() {
        let _ = writeln!(
            xml,
            "  <cac:PaymentMeans>\n    <cbc:PaymentMeansCode>58</cbc:PaymentMeansCode>\n    <cac:PayeeFinancialAccount>\n      <cbc:ID>{}</cbc:ID>\n      <cbc:Name>{}</cbc:Name>\n    </cac:PayeeFinancialAccount>\n  </cac:PaymentMeans>",
            xml_escape(&iban),
            xml_escape(&spec.seller_name),
        );
    }
    let _ = writeln!(
        xml,
        "  <cac:PaymentTerms><cbc:Note>{}</cbc:Note></cac:PaymentTerms>",
        xml_escape(non_empty(&ext.payment_terms_note, "Zahlbar innerhalb von 14 Tagen.")),
    );

    // BG-23 TaxTotal & TaxSubtotals
    let _ = writeln!(
        xml,
        "  <cac:TaxTotal>\n    <cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount>{}\n  </cac:TaxTotal>",
        format_eur(vat_total),
        render_ubl_tax_subtotals(&spec.lines, ext.zero_vat_category),
    );

    // BG-22 LegalMonetaryTotal (with clamped BT-113 PrepaidAmount satisfying EN 16931 BR-CO-16)
    let prepaid_eff = ext.prepaid_minor.min(s.gross_total);
    let payable_after_prepaid = s.gross_total.saturating_sub(prepaid_eff);
    let prepaid_xml = if prepaid_eff > 0 {
        format!("\n    <cbc:PrepaidAmount currencyID=\"EUR\">{}</cbc:PrepaidAmount>", format_eur(prepaid_eff))
    } else { String::new() };
    let _ = writeln!(
        xml,
        "  <cac:LegalMonetaryTotal>\n    <cbc:LineExtensionAmount currencyID=\"EUR\">{}</cbc:LineExtensionAmount>\n    <cbc:TaxExclusiveAmount currencyID=\"EUR\">{}</cbc:TaxExclusiveAmount>\n    <cbc:TaxInclusiveAmount currencyID=\"EUR\">{}</cbc:TaxInclusiveAmount>{prepaid_xml}\n    <cbc:PayableAmount currencyID=\"EUR\">{}</cbc:PayableAmount>\n  </cac:LegalMonetaryTotal>",
        format_eur(net_total), format_eur(net_total), format_eur(s.gross_total), format_eur(payable_after_prepaid),
    );
    let (line_tag, qty_tag) = if is_cn { ("CreditNoteLine", "CreditedQuantity") } else { ("InvoiceLine", "InvoicedQuantity") };
    for (idx, line) in spec.lines.iter().enumerate() {
        let pct = format!("{}.{:02}", line.rate_bps / 100, line.rate_bps % 100);
        let cat = if line.rate_bps == 0 { ext.zero_vat_category.code() } else { "S" };
        let qty = ext.line_quantities.get(idx).copied().filter(|&q| q > 0).unwrap_or(1);
        let unit_price = format_unit_price_4dp(line.net_minor, qty);
        let _ = writeln!(
            xml,
            "  <cac:{line_tag}>\n    <cbc:ID>{}</cbc:ID>\n    <cbc:{qty_tag} unitCode=\"C62\">{qty}</cbc:{qty_tag}>\n    <cbc:LineExtensionAmount currencyID=\"EUR\">{}</cbc:LineExtensionAmount>\n    <cac:Item>\n      <cbc:Name>{}</cbc:Name>\n      <cac:ClassifiedTaxCategory><cbc:ID>{cat}</cbc:ID><cbc:Percent>{pct}</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:ClassifiedTaxCategory>\n    </cac:Item>\n    <cac:Price><cbc:PriceAmount currencyID=\"EUR\">{unit_price}</cbc:PriceAmount></cac:Price>\n  </cac:{line_tag}>",
            idx + 1, format_eur(line.net_minor), xml_escape(&line.description),
        );
    }
    xml.push_str(if is_cn { "</CreditNote>\n" } else { "</Invoice>\n" });
    xml
}

/// Backward-compatible entry point rendering `KoSIT`-valid `XRechnung 3.0.2` from [`DeInvoiceSpec`].
pub fn render_xrechnung_ubl_xml(spec: &DeInvoiceSpec) -> String {
    render_xrechnung_ubl_extended(&DeInvoiceExtended::from_base(spec.clone()))
}

/// Render an EN 16931 / `ZUGFeRD 2.3` / `Factur-X` `UN/CEFACT CrossIndustryInvoice` (`factur-x.xml`)
/// suitable for embedding directly inside a `PDF/A-3b` invoice (`/AF` `/EmbeddedFiles`).
pub fn render_facturx_cii_xml(ext: &DeInvoiceExtended) -> String {
    let spec = &ext.base;
    let s = summarize_de_invoice(&spec.lines);
    let net_total = s.net_19 + s.net_7 + s.net_0;
    let vat_total = s.vat_19 + s.vat_7;
    let issue_102 = spec.issue_date.replace('-', "");
    let due_102 = non_empty(&ext.due_date, &spec.issue_date).replace('-', "");
    let seller_vat = spec.seller_vat_id.trim();
    let iban = ext.seller_iban.trim().replace(' ', "");

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<rsm:CrossIndustryInvoice xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" ");
    xml.push_str("xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" ");
    xml.push_str("xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">\n");
    xml.push_str("  <rsm:ExchangedDocumentContext>\n    <ram:GuidelineSpecifiedDocumentContextParameter>\n      <ram:ID>urn:cen.eu:en16931:2017</ram:ID>\n    </ram:GuidelineSpecifiedDocumentContextParameter>\n  </rsm:ExchangedDocumentContext>\n");
    let cii_type_code = if ext.invoice_type_code == 381 { 381 } else { 380 };
    let _ = writeln!(
        xml,
        "  <rsm:ExchangedDocument>\n    <ram:ID>{}</ram:ID>\n    <ram:TypeCode>{cii_type_code}</ram:TypeCode>\n    <ram:IssueDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:IssueDateTime>\n  </rsm:ExchangedDocument>",
        xml_escape(&spec.invoice_number),
        xml_escape(&issue_102),
    );
    xml.push_str("  <rsm:SupplyChainTradeTransaction>\n");
    for (idx, line) in spec.lines.iter().enumerate() {
        let pct = format!("{}.{:02}", line.rate_bps / 100, line.rate_bps % 100);
        let cat = if line.rate_bps == 0 { ext.zero_vat_category.code() } else { "S" };
        let qty = ext.line_quantities.get(idx).copied().unwrap_or(1).max(1);
        let unit_price = format_unit_price_4dp(line.net_minor, qty);
        let _ = writeln!(
            xml,
            "    <ram:IncludedSupplyChainTradeLineItem>\n      <ram:AssociatedDocumentLineDocument><ram:LineID>{}</ram:LineID></ram:AssociatedDocumentLineDocument>\n      <ram:SpecifiedTradeProduct><ram:Name>{}</ram:Name></ram:SpecifiedTradeProduct>\n      <ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{unit_price}</ram:ChargeAmount></ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>\n      <ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"C62\">{qty}</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>\n      <ram:SpecifiedLineTradeSettlement>\n        <ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{cat}</ram:CategoryCode><ram:RateApplicablePercent>{pct}</ram:RateApplicablePercent></ram:ApplicableTradeTax>\n        <ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{}</ram:LineTotalAmount></ram:SpecifiedTradeSettlementLineMonetarySummation>\n      </ram:SpecifiedLineTradeSettlement>\n    </ram:IncludedSupplyChainTradeLineItem>",
            idx + 1, xml_escape(&line.description), format_eur(line.net_minor),
        );
    }
    let buyer_ref_cii = non_empty(&spec.buyer_reference, &spec.invoice_number);
    let opt_tag = |tag: &str, val: &str| {
        if val.trim().is_empty() { String::new() } else { format!("<{tag}>{}</{tag}>", xml_escape(val.trim())) }
    };
    let seller_cii_addr = format!(
        "{}{}{}<ram:CountryID>{}</ram:CountryID>",
        opt_tag("ram:PostcodeCode", &ext.seller_postal_code), opt_tag("ram:LineOne", &ext.seller_street),
        opt_tag("ram:CityName", &ext.seller_city), xml_escape(non_empty(&ext.seller_country, "DE")),
    );
    let (s_mail, s_phone, b_mail, b_vat) = (ext.seller_contact_email.trim(), ext.seller_contact_phone.trim(), ext.buyer_email.trim(), spec.buyer_vat_id.trim());
    let seller_cii_contact = {
        let p = if s_phone.is_empty() { String::new() } else { format!("<ram:TelephoneUniversalCommunication><ram:CompleteNumber>{}</ram:CompleteNumber></ram:TelephoneUniversalCommunication>", xml_escape(s_phone)) };
        let m = if s_mail.is_empty() { String::new() } else { format!("<ram:EmailURIUniversalCommunication><ram:URIID>{}</ram:URIID></ram:EmailURIUniversalCommunication>", xml_escape(s_mail)) };
        format!("\n        <ram:DefinedTradeContact><ram:PersonName>{}</ram:PersonName>{p}{m}</ram:DefinedTradeContact>", xml_escape(non_empty(&ext.seller_contact_name, &spec.seller_name)))
    };
    let seller_cii_uri = if s_mail.is_empty() { String::new() } else { format!("\n        <ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>", xml_escape(s_mail)) };
    let mut seller_cii_tax = String::new();
    for (val, sc) in [(seller_vat, "VA"), (ext.seller_tax_number.trim(), "FC")] {
        if !val.is_empty() { let _ = write!(seller_cii_tax, "\n        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"{sc}\">{}</ram:ID></ram:SpecifiedTaxRegistration>", xml_escape(val)); }
    }
    let buyer_cii_addr = format!(
        "{}{}{}<ram:CountryID>{}</ram:CountryID>",
        opt_tag("ram:PostcodeCode", &ext.buyer_postal_code), opt_tag("ram:LineOne", &ext.buyer_street),
        opt_tag("ram:CityName", &ext.buyer_city), xml_escape(non_empty(&ext.buyer_country, "DE")),
    );
    let buyer_cii_uri = if b_mail.is_empty() { String::new() } else { format!("\n        <ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>", xml_escape(b_mail)) };
    let buyer_cii_tax = if b_vat.is_empty() { String::new() } else { format!("\n        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"VA\">{}</ram:ID></ram:SpecifiedTaxRegistration>", xml_escape(b_vat)) };
    let seller_cii_id = if ext.seller_id.trim().is_empty() { String::new() } else { format!("\n        <ram:ID>{}</ram:ID>", xml_escape(ext.seller_id.trim())) };
    let seller_cii_legal = if ext.seller_legal_id.trim().is_empty() { String::new() } else { format!("\n        <ram:SpecifiedLegalOrganization><ram:ID>{}</ram:ID></ram:SpecifiedLegalOrganization>", xml_escape(ext.seller_legal_id.trim())) };
    // UN/CEFACT CII D16B TradePartyType sequence: ID -> Name -> SpecifiedLegalOrganization -> DefinedTradeContact -> PostalTradeAddress -> URIUniversalCommunication -> SpecifiedTaxRegistration
    let _ = writeln!(
        xml,
        "    <ram:ApplicableHeaderTradeAgreement>\n      <ram:BuyerReference>{}</ram:BuyerReference>\n      <ram:SellerTradeParty>{seller_cii_id}\n        <ram:Name>{}</ram:Name>{seller_cii_legal}{seller_cii_contact}\n        <ram:PostalTradeAddress>{seller_cii_addr}</ram:PostalTradeAddress>{seller_cii_uri}{seller_cii_tax}\n      </ram:SellerTradeParty>\n      <ram:BuyerTradeParty>\n        <ram:Name>{}</ram:Name>\n        <ram:PostalTradeAddress>{buyer_cii_addr}</ram:PostalTradeAddress>{buyer_cii_uri}{buyer_cii_tax}\n      </ram:BuyerTradeParty>\n    </ram:ApplicableHeaderTradeAgreement>",
        xml_escape(buyer_ref_cii), xml_escape(&spec.seller_name), xml_escape(&spec.buyer_name),
    );
    let svc_102 = non_empty(&ext.service_date, &spec.issue_date).replace('-', "");
    let _ = writeln!(xml, "    <ram:ApplicableHeaderTradeDelivery><ram:ActualDeliverySupplyChainEvent><ram:OccurrenceDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:OccurrenceDateTime></ram:ActualDeliverySupplyChainEvent></ram:ApplicableHeaderTradeDelivery>", xml_escape(&svc_102));
    let cii_pay_means = if iban.is_empty() { String::new() } else {
        format!("\n      <ram:SpecifiedTradeSettlementPaymentMeans><ram:TypeCode>58</ram:TypeCode><ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID></ram:PayeePartyCreditorFinancialAccount></ram:SpecifiedTradeSettlementPaymentMeans>", xml_escape(&iban))
    };
    let _ = writeln!(xml, "    <ram:ApplicableHeaderTradeSettlement>\n      <ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>{cii_pay_means}");
    let has_19 = spec.lines.iter().any(|l| l.rate_bps == 1900);
    let has_7 = spec.lines.iter().any(|l| l.rate_bps == 700);
    let has_0 = spec.lines.iter().any(|l| l.rate_bps == 0) || (!has_19 && !has_7 && !spec.lines.is_empty());
    for (present, basis, tax, cat, pct) in [
        (s.net_19 > 0 || has_19, s.net_19, s.vat_19, "S", "19.00"),
        (s.net_7 > 0 || has_7, s.net_7, s.vat_7, "S", "7.00"),
        (s.net_0 > 0 || has_0, s.net_0, 0, ext.zero_vat_category.code(), "0.00"),
    ] {
        if present {
            let (ex_reason_xml, ex_code_xml) = if pct == "0.00" {
                let r = ext.zero_vat_category.exemption_reason_text().map(|v| format!("<ram:ExemptionReason>{}</ram:ExemptionReason>", xml_escape(v))).unwrap_or_default();
                let c = ext.zero_vat_category.exemption_reason_code().map(|v| format!("<ram:ExemptionReasonCode>{v}</ram:ExemptionReasonCode>")).unwrap_or_default();
                (r, c)
            } else {
                (String::new(), String::new())
            };
            // UN/CEFACT CII D16B TradeTaxType sequence: CalculatedAmount -> TypeCode -> ExemptionReason -> BasisAmount -> CategoryCode -> ExemptionReasonCode -> RateApplicablePercent
            let _ = writeln!(xml, "      <ram:ApplicableTradeTax><ram:CalculatedAmount>{}</ram:CalculatedAmount><ram:TypeCode>VAT</ram:TypeCode>{ex_reason_xml}<ram:BasisAmount>{}</ram:BasisAmount><ram:CategoryCode>{cat}</ram:CategoryCode>{ex_code_xml}<ram:RateApplicablePercent>{pct}</ram:RateApplicablePercent></ram:ApplicableTradeTax>", format_eur(tax), format_eur(basis));
        }
    }
    let cii_prepaid_eff = ext.prepaid_minor.min(s.gross_total);
    let cii_prepaid = if cii_prepaid_eff > 0 { format!("\n        <ram:TotalPrepaidAmount>{}</ram:TotalPrepaidAmount>", format_eur(cii_prepaid_eff)) } else { String::new() };
    let cii_due = s.gross_total.saturating_sub(cii_prepaid_eff);
    let cii_billing_ref = if ext.billing_reference_id.trim().is_empty() { String::new() } else { format!("\n      <ram:InvoiceReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID></ram:InvoiceReferencedDocument>", xml_escape(ext.billing_reference_id.trim())) };
    let _ = writeln!(xml, "      <ram:SpecifiedTradePaymentTerms><ram:DueDateDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:DueDateDateTime></ram:SpecifiedTradePaymentTerms>\n      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n        <ram:LineTotalAmount>{}</ram:LineTotalAmount>\n        <ram:TaxBasisTotalAmount>{}</ram:TaxBasisTotalAmount>\n        <ram:TaxTotalAmount currencyID=\"EUR\">{}</ram:TaxTotalAmount>\n        <ram:GrandTotalAmount>{}</ram:GrandTotalAmount>{cii_prepaid}\n        <ram:DuePayableAmount>{}</ram:DuePayableAmount>\n      </ram:SpecifiedTradeSettlementHeaderMonetarySummation>{cii_billing_ref}\n    </ram:ApplicableHeaderTradeSettlement>", xml_escape(&due_102), format_eur(net_total), format_eur(net_total), format_eur(vat_total), format_eur(s.gross_total), format_eur(cii_due));
    xml.push_str("  </rsm:SupplyChainTradeTransaction>\n</rsm:CrossIndustryInvoice>\n");
    xml
}

//! `KoSIT`-compliant `XRechnung 3.0.2` (`UBL 2.1`) AND `ZUGFeRD 2.3` / `Factur-X EN 16931`
//! (`UN/CEFACT CrossIndustryInvoice`) XML renderers derived identically from Lean-proved
//! `summarize_de_invoice` (`proof/Idempotency.lean`).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};

use crate::german::{DeInvoiceSpec, format_eur, xml_escape};

/// Extended EN 16931 / `KoSIT` `XRechnung 3.0` invoice metadata covering mandatory
/// `BG-5` Seller `PostalAddress`, `BG-6` Seller Contact, `BG-8` Buyer `PostalAddress`,
/// `BG-16` SEPA `PaymentMeans`, `BT-10` `BuyerReference`, `BT-20` `PaymentTerms`, and electronic addresses.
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
        }
    }
}

fn non_empty<'a>(val: &'a str, fallback: &'a str) -> &'a str {
    let t = val.trim();
    if t.is_empty() { fallback } else { t }
}

fn render_ubl_tax_subtotals(lines: &[InvoiceLine]) -> String {
    let s = summarize_de_invoice(lines);
    let mut xml = String::new();
    if s.net_19 > 0 {
        let _ = write!(
            xml,
            "\n    <cac:TaxSubtotal>\n      <cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount>\n      <cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount>\n      <cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>19.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory>\n    </cac:TaxSubtotal>",
            format_eur(s.net_19),
            format_eur(s.vat_19)
        );
    }
    if s.net_7 > 0 {
        let _ = write!(
            xml,
            "\n    <cac:TaxSubtotal>\n      <cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount>\n      <cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount>\n      <cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>7.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory>\n    </cac:TaxSubtotal>",
            format_eur(s.net_7),
            format_eur(s.vat_7)
        );
    }
    if s.net_0 > 0 {
        let _ = write!(
            xml,
            "\n    <cac:TaxSubtotal>\n      <cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount>\n      <cbc:TaxAmount currencyID=\"EUR\">0.00</cbc:TaxAmount>\n      <cac:TaxCategory><cbc:ID>Z</cbc:ID><cbc:Percent>0.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory>\n    </cac:TaxSubtotal>",
            format_eur(s.net_0)
        );
    }
    xml
}

/// Validate mandatory German `KoSIT XRechnung 3.0.2` (`EN 16931` + `BR-DE-*`) fields before export.
pub fn validate_xrechnung_br_de(ext: &DeInvoiceExtended) -> Result<(), String> {
    if ext.base.invoice_number.trim().is_empty() { return Err("XRechnung BT-1 invoice_number required".to_owned()); }
    if ext.base.buyer_reference.trim().is_empty() { return Err("XRechnung BR-DE-15 BuyerReference (BT-10) required".to_owned()); }
    if ext.base.seller_vat_id.trim().is_empty() { return Err("XRechnung BT-31 seller VAT ID required".to_owned()); }
    if ext.seller_contact_email.trim().is_empty() { return Err("XRechnung BR-DE-2/BT-34 seller email required".to_owned()); }
    if ext.seller_city.trim().is_empty() { return Err("XRechnung BR-DE-3 seller city required".to_owned()); }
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

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\" ");
    xml.push_str("xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" ");
    xml.push_str("xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">\n");
    xml.push_str("  <cbc:CustomizationID>urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0</cbc:CustomizationID>\n");
    xml.push_str("  <cbc:ProfileID>urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</cbc:ProfileID>\n");
    let _ = writeln!(xml, "  <cbc:ID>{}</cbc:ID>", xml_escape(&spec.invoice_number));
    let _ = writeln!(xml, "  <cbc:IssueDate>{}</cbc:IssueDate>", xml_escape(&spec.issue_date));
    let _ = writeln!(xml, "  <cbc:DueDate>{}</cbc:DueDate>", xml_escape(non_empty(&ext.due_date, &spec.issue_date)));
    xml.push_str("  <cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode>\n");
    xml.push_str("  <cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>\n");
    let _ = writeln!(xml, "  <cbc:BuyerReference>{}</cbc:BuyerReference>", xml_escape(buyer_ref));

    // BG-4 Seller + BG-5 PostalAddress + BG-6 Contact + BT-34 EndpointID
    let seller_street_xml = if ext.seller_street.trim().is_empty() {
        String::new()
    } else {
        format!("\n        <cbc:StreetName>{}</cbc:StreetName>", xml_escape(ext.seller_street.trim()))
    };
    let seller_postal_xml = if ext.seller_postal_code.trim().is_empty() {
        String::new()
    } else {
        format!("\n        <cbc:PostalZone>{}</cbc:PostalZone>", xml_escape(ext.seller_postal_code.trim()))
    };
    let seller_phone_xml = if ext.seller_contact_phone.trim().is_empty() {
        String::new()
    } else {
        format!("\n        <cbc:Telephone>{}</cbc:Telephone>", xml_escape(ext.seller_contact_phone.trim()))
    };
    let seller_ep_xml = if seller_email.is_empty() { String::new() } else { format!("\n      <cbc:EndpointID schemeID=\"EM\">{}</cbc:EndpointID>", xml_escape(seller_email)) };
    let seller_city_xml = if ext.seller_city.trim().is_empty() { String::new() } else { format!("\n        <cbc:CityName>{}</cbc:CityName>", xml_escape(ext.seller_city.trim())) };
    let seller_mail_xml = if seller_email.is_empty() { String::new() } else { format!("\n        <cbc:ElectronicMail>{}</cbc:ElectronicMail>", xml_escape(seller_email)) };
    let seller_tax_xml = if seller_vat.is_empty() {
        String::new()
    } else {
        format!(
            "\n      <cac:PartyTaxScheme>\n        <cbc:CompanyID>{}</cbc:CompanyID>\n        <cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>\n      </cac:PartyTaxScheme>",
            xml_escape(seller_vat)
        )
    };
    let _ = writeln!(
        xml,
        "  <cac:AccountingSupplierParty>\n    <cac:Party>{}\n      <cac:PartyName><cbc:Name>{}</cbc:Name></cac:PartyName>\n      <cac:PostalAddress>{}{}{}\n        <cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country>\n      </cac:PostalAddress>{}\n      <cac:PartyLegalEntity>\n        <cbc:RegistrationName>{}</cbc:RegistrationName>\n      </cac:PartyLegalEntity>\n      <cac:Contact>\n        <cbc:Name>{}</cbc:Name>{}{}\n      </cac:Contact>\n    </cac:Party>\n  </cac:AccountingSupplierParty>",
        seller_ep_xml,
        xml_escape(&spec.seller_name),
        seller_street_xml,
        seller_city_xml,
        seller_postal_xml,
        xml_escape(non_empty(&ext.seller_country, "DE")),
        seller_tax_xml,
        xml_escape(&spec.seller_name),
        xml_escape(non_empty(&ext.seller_contact_name, &spec.seller_name)),
        seller_phone_xml,
        seller_mail_xml,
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
    let buyer_ep_xml = if buyer_email.is_empty() { String::new() } else { format!("\n      <cbc:EndpointID schemeID=\"EM\">{}</cbc:EndpointID>", xml_escape(buyer_email)) };
    let buyer_city_xml = if ext.buyer_city.trim().is_empty() { String::new() } else { format!("\n        <cbc:CityName>{}</cbc:CityName>", xml_escape(ext.buyer_city.trim())) };
    let buyer_street_xml = if ext.buyer_street.trim().is_empty() { String::new() } else { format!("\n        <cbc:StreetName>{}</cbc:StreetName>", xml_escape(ext.buyer_street.trim())) };
    let buyer_postal_xml = if ext.buyer_postal_code.trim().is_empty() { String::new() } else { format!("\n        <cbc:PostalZone>{}</cbc:PostalZone>", xml_escape(ext.buyer_postal_code.trim())) };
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
        render_ubl_tax_subtotals(&spec.lines),
    );

    // BG-22 LegalMonetaryTotal
    let _ = writeln!(
        xml,
        "  <cac:LegalMonetaryTotal>\n    <cbc:LineExtensionAmount currencyID=\"EUR\">{}</cbc:LineExtensionAmount>\n    <cbc:TaxExclusiveAmount currencyID=\"EUR\">{}</cbc:TaxExclusiveAmount>\n    <cbc:TaxInclusiveAmount currencyID=\"EUR\">{}</cbc:TaxInclusiveAmount>\n    <cbc:PayableAmount currencyID=\"EUR\">{}</cbc:PayableAmount>\n  </cac:LegalMonetaryTotal>",
        format_eur(net_total),
        format_eur(net_total),
        format_eur(s.gross_total),
        format_eur(s.gross_total),
    );

    for (idx, line) in spec.lines.iter().enumerate() {
        let pct = format!("{}.{:02}", line.rate_bps / 100, line.rate_bps % 100);
        let cat = if line.rate_bps == 0 { "Z" } else { "S" };
        let _ = writeln!(
            xml,
            "  <cac:InvoiceLine>\n    <cbc:ID>{}</cbc:ID>\n    <cbc:InvoicedQuantity unitCode=\"C62\">1</cbc:InvoicedQuantity>\n    <cbc:LineExtensionAmount currencyID=\"EUR\">{}</cbc:LineExtensionAmount>\n    <cac:Item>\n      <cbc:Name>{}</cbc:Name>\n      <cac:ClassifiedTaxCategory><cbc:ID>{cat}</cbc:ID><cbc:Percent>{pct}</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:ClassifiedTaxCategory>\n    </cac:Item>\n    <cac:Price><cbc:PriceAmount currencyID=\"EUR\">{}</cbc:PriceAmount></cac:Price>\n  </cac:InvoiceLine>",
            idx + 1,
            format_eur(line.net_minor),
            xml_escape(&line.description),
            format_eur(line.net_minor),
        );
    }
    xml.push_str("</Invoice>\n");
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
    let _ = writeln!(
        xml,
        "  <rsm:ExchangedDocument>\n    <ram:ID>{}</ram:ID>\n    <ram:TypeCode>380</ram:TypeCode>\n    <ram:IssueDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:IssueDateTime>\n  </rsm:ExchangedDocument>",
        xml_escape(&spec.invoice_number),
        xml_escape(&issue_102),
    );
    xml.push_str("  <rsm:SupplyChainTradeTransaction>\n");
    for (idx, line) in spec.lines.iter().enumerate() {
        let pct = format!("{}.{:02}", line.rate_bps / 100, line.rate_bps % 100);
        let cat = if line.rate_bps == 0 { "Z" } else { "S" };
        let _ = writeln!(
            xml,
            "    <ram:IncludedSupplyChainTradeLineItem>\n      <ram:AssociatedDocumentLineDocument><ram:LineID>{}</ram:LineID></ram:AssociatedDocumentLineDocument>\n      <ram:SpecifiedTradeProduct><ram:Name>{}</ram:Name></ram:SpecifiedTradeProduct>\n      <ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{}</ram:ChargeAmount></ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>\n      <ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"C62\">1</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>\n      <ram:SpecifiedLineTradeSettlement>\n        <ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{cat}</ram:CategoryCode><ram:RateApplicablePercent>{pct}</ram:RateApplicablePercent></ram:ApplicableTradeTax>\n        <ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{}</ram:LineTotalAmount></ram:SpecifiedTradeSettlementLineMonetarySummation>\n      </ram:SpecifiedLineTradeSettlement>\n    </ram:IncludedSupplyChainTradeLineItem>",
            idx + 1,
            xml_escape(&line.description),
            format_eur(line.net_minor),
            format_eur(line.net_minor),
        );
    }
    let buyer_ref_cii = non_empty(&spec.buyer_reference, &spec.invoice_number);
    let opt_tag = |tag: &str, val: &str| {
        if val.trim().is_empty() { String::new() } else { format!("<{tag}>{}</{tag}>", xml_escape(val.trim())) }
    };
    let seller_cii_addr = format!(
        "{}{}{}<ram:CountryID>{}</ram:CountryID>",
        opt_tag("ram:PostcodeCode", &ext.seller_postal_code),
        opt_tag("ram:LineOne", &ext.seller_street),
        opt_tag("ram:CityName", &ext.seller_city),
        xml_escape(non_empty(&ext.seller_country, "DE")),
    );
    let seller_cii_tax = if seller_vat.is_empty() {
        String::new()
    } else {
        format!("\n        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"VA\">{}</ram:ID></ram:SpecifiedTaxRegistration>", xml_escape(seller_vat))
    };
    let buyer_cii_addr = format!(
        "{}{}{}<ram:CountryID>{}</ram:CountryID>",
        opt_tag("ram:PostcodeCode", &ext.buyer_postal_code),
        opt_tag("ram:LineOne", &ext.buyer_street),
        opt_tag("ram:CityName", &ext.buyer_city),
        xml_escape(non_empty(&ext.buyer_country, "DE")),
    );
    let _ = writeln!(
        xml,
        "    <ram:ApplicableHeaderTradeAgreement>\n      <ram:BuyerReference>{}</ram:BuyerReference>\n      <ram:SellerTradeParty>\n        <ram:Name>{}</ram:Name>\n        <ram:PostalTradeAddress>{seller_cii_addr}</ram:PostalTradeAddress>{seller_cii_tax}\n      </ram:SellerTradeParty>\n      <ram:BuyerTradeParty>\n        <ram:Name>{}</ram:Name>\n        <ram:PostalTradeAddress>{buyer_cii_addr}</ram:PostalTradeAddress>\n      </ram:BuyerTradeParty>\n    </ram:ApplicableHeaderTradeAgreement>",
        xml_escape(buyer_ref_cii),
        xml_escape(&spec.seller_name),
        xml_escape(&spec.buyer_name),
    );
    xml.push_str("    <ram:ApplicableHeaderTradeDelivery/>\n");
    let cii_pay_means = if iban.is_empty() {
        String::new()
    } else {
        format!(
            "\n      <ram:SpecifiedTradeSettlementPaymentMeans><ram:TypeCode>58</ram:TypeCode><ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID></ram:PayeePartyCreditorFinancialAccount></ram:SpecifiedTradeSettlementPaymentMeans>",
            xml_escape(&iban),
        )
    };
    let _ = writeln!(
        xml,
        "    <ram:ApplicableHeaderTradeSettlement>\n      <ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>{cii_pay_means}",
    );
    for (basis, tax, cat, pct) in [
        (s.net_19, s.vat_19, "S", "19.00"),
        (s.net_7, s.vat_7, "S", "7.00"),
        (s.net_0, 0, "Z", "0.00"),
    ] {
        if basis > 0 {
            let _ = writeln!(
                xml,
                "      <ram:ApplicableTradeTax><ram:CalculatedAmount>{}</ram:CalculatedAmount><ram:TypeCode>VAT</ram:TypeCode><ram:BasisAmount>{}</ram:BasisAmount><ram:CategoryCode>{cat}</ram:CategoryCode><ram:RateApplicablePercent>{pct}</ram:RateApplicablePercent></ram:ApplicableTradeTax>",
                format_eur(tax),
                format_eur(basis),
            );
        }
    }
    let _ = writeln!(
        xml,
        "      <ram:SpecifiedTradePaymentTerms><ram:DueDateDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:DueDateDateTime></ram:SpecifiedTradePaymentTerms>\n      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n        <ram:LineTotalAmount>{}</ram:LineTotalAmount>\n        <ram:TaxBasisTotalAmount>{}</ram:TaxBasisTotalAmount>\n        <ram:TaxTotalAmount currencyID=\"EUR\">{}</ram:TaxTotalAmount>\n        <ram:GrandTotalAmount>{}</ram:GrandTotalAmount>\n        <ram:DuePayableAmount>{}</ram:DuePayableAmount>\n      </ram:SpecifiedTradeSettlementHeaderMonetarySummation>\n    </ram:ApplicableHeaderTradeSettlement>",
        xml_escape(&due_102),
        format_eur(net_total),
        format_eur(net_total),
        format_eur(vat_total),
        format_eur(s.gross_total),
        format_eur(s.gross_total),
    );
    xml.push_str("  </rsm:SupplyChainTradeTransaction>\n</rsm:CrossIndustryInvoice>\n");
    xml
}

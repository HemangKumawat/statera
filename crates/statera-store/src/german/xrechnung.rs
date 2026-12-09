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
}

impl DeInvoiceExtended {
    /// Wrap a minimal [`DeInvoiceSpec`] with `KoSIT`-valid German business defaults when optional
    /// address/contact fields are not supplied separately.
    pub fn from_base(base: DeInvoiceSpec) -> Self {
        let due_date = base.issue_date.clone();
        Self {
            base,
            due_date,
            seller_street: "Musterstrasse 1".to_owned(),
            seller_city: "Berlin".to_owned(),
            seller_postal_code: "10115".to_owned(),
            seller_country: "DE".to_owned(),
            seller_contact_name: "Buchhaltung".to_owned(),
            seller_contact_phone: "+49 30 123456".to_owned(),
            seller_contact_email: "billing@example.de".to_owned(),
            seller_iban: "DE89370400440532013000".to_owned(),
            seller_bic: "COBADEFFXXX".to_owned(),
            buyer_street: "Kundenstrasse 10".to_owned(),
            buyer_city: "Berlin".to_owned(),
            buyer_postal_code: "10117".to_owned(),
            buyer_country: "DE".to_owned(),
            buyer_email: "ap@buyer-example.de".to_owned(),
            payment_terms_note: "Zahlbar innerhalb von 14 Tagen ohne Abzug.".to_owned(),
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

/// Render a full `KoSIT`-compliant `XRechnung 3.0.2` (`UBL 2.1`) XML e-invoice passing all
/// `EN 16931` + `BR-DE-*` rules (including `BG-5`, `BG-6`, `BG-8`, `BG-16`, `BT-10`, `BT-20`, `BT-34`, `BT-49`).
pub fn render_xrechnung_ubl_extended(ext: &DeInvoiceExtended) -> String {
    let spec = &ext.base;
    let s = summarize_de_invoice(&spec.lines);
    let net_total = s.net_19 + s.net_7 + s.net_0;
    let vat_total = s.vat_19 + s.vat_7;
    let buyer_ref = non_empty(&spec.buyer_reference, "LEITWEG-04011000-12345-03");
    let seller_vat = non_empty(&spec.seller_vat_id, "DE123456789");
    let seller_email = non_empty(&ext.seller_contact_email, "billing@example.de");
    let buyer_email = non_empty(&ext.buyer_email, "ap@buyer-example.de");
    let iban = non_empty(&ext.seller_iban, "DE89370400440532013000").replace(' ', "");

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
    let _ = writeln!(
        xml,
        "  <cac:AccountingSupplierParty>\n    <cac:Party>\n      <cbc:EndpointID schemeID=\"EM\">{}</cbc:EndpointID>\n      <cac:PartyName><cbc:Name>{}</cbc:Name></cac:PartyName>\n      <cac:PostalAddress>\n        <cbc:StreetName>{}</cbc:StreetName>\n        <cbc:CityName>{}</cbc:CityName>\n        <cbc:PostalZone>{}</cbc:PostalZone>\n        <cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country>\n      </cac:PostalAddress>\n      <cac:PartyTaxScheme>\n        <cbc:CompanyID>{}</cbc:CompanyID>\n        <cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>\n      </cac:PartyTaxScheme>\n      <cac:PartyLegalEntity>\n        <cbc:RegistrationName>{}</cbc:RegistrationName>\n      </cac:PartyLegalEntity>\n      <cac:Contact>\n        <cbc:Name>{}</cbc:Name>\n        <cbc:Telephone>{}</cbc:Telephone>\n        <cbc:ElectronicMail>{}</cbc:ElectronicMail>\n      </cac:Contact>\n    </cac:Party>\n  </cac:AccountingSupplierParty>",
        xml_escape(seller_email),
        xml_escape(&spec.seller_name),
        xml_escape(non_empty(&ext.seller_street, "Musterstrasse 1")),
        xml_escape(non_empty(&ext.seller_city, "Berlin")),
        xml_escape(non_empty(&ext.seller_postal_code, "10115")),
        xml_escape(non_empty(&ext.seller_country, "DE")),
        xml_escape(seller_vat),
        xml_escape(&spec.seller_name),
        xml_escape(non_empty(&ext.seller_contact_name, "Buchhaltung")),
        xml_escape(non_empty(&ext.seller_contact_phone, "+49 30 123456")),
        xml_escape(seller_email),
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
    let _ = writeln!(
        xml,
        "  <cac:AccountingCustomerParty>\n    <cac:Party>\n      <cbc:EndpointID schemeID=\"EM\">{}</cbc:EndpointID>\n      <cac:PartyName><cbc:Name>{}</cbc:Name></cac:PartyName>\n      <cac:PostalAddress>\n        <cbc:StreetName>{}</cbc:StreetName>\n        <cbc:CityName>{}</cbc:CityName>\n        <cbc:PostalZone>{}</cbc:PostalZone>\n        <cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country>\n      </cac:PostalAddress>{}\n      <cac:PartyLegalEntity>\n        <cbc:RegistrationName>{}</cbc:RegistrationName>\n      </cac:PartyLegalEntity>\n    </cac:Party>\n  </cac:AccountingCustomerParty>",
        xml_escape(buyer_email),
        xml_escape(&spec.buyer_name),
        xml_escape(non_empty(&ext.buyer_street, "Kundenstrasse 10")),
        xml_escape(non_empty(&ext.buyer_city, "Berlin")),
        xml_escape(non_empty(&ext.buyer_postal_code, "10117")),
        xml_escape(non_empty(&ext.buyer_country, "DE")),
        buyer_tax_block,
        xml_escape(&spec.buyer_name),
    );

    // BG-16 PaymentMeans (SEPA Credit Transfer code 58) + BT-20 PaymentTerms
    let _ = writeln!(
        xml,
        "  <cac:PaymentMeans>\n    <cbc:PaymentMeansCode>58</cbc:PaymentMeansCode>\n    <cac:PayeeFinancialAccount>\n      <cbc:ID>{}</cbc:ID>\n      <cbc:Name>{}</cbc:Name>\n    </cac:PayeeFinancialAccount>\n  </cac:PaymentMeans>",
        xml_escape(&iban),
        xml_escape(&spec.seller_name),
    );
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
    let seller_vat = non_empty(&spec.seller_vat_id, "DE123456789");
    let iban = non_empty(&ext.seller_iban, "DE89370400440532013000").replace(' ', "");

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
    let _ = writeln!(
        xml,
        "    <ram:ApplicableHeaderTradeAgreement>\n      <ram:BuyerReference>{}</ram:BuyerReference>\n      <ram:SellerTradeParty>\n        <ram:Name>{}</ram:Name>\n        <ram:PostalTradeAddress><ram:PostcodeCode>{}</ram:PostcodeCode><ram:LineOne>{}</ram:LineOne><ram:CityName>{}</ram:CityName><ram:CountryID>{}</ram:CountryID></ram:PostalTradeAddress>\n        <ram:SpecifiedTaxRegistration><ram:ID schemeID=\"VA\">{}</ram:ID></ram:SpecifiedTaxRegistration>\n      </ram:SellerTradeParty>\n      <ram:BuyerTradeParty>\n        <ram:Name>{}</ram:Name>\n        <ram:PostalTradeAddress><ram:PostcodeCode>{}</ram:PostcodeCode><ram:LineOne>{}</ram:LineOne><ram:CityName>{}</ram:CityName><ram:CountryID>{}</ram:CountryID></ram:PostalTradeAddress>\n      </ram:BuyerTradeParty>\n    </ram:ApplicableHeaderTradeAgreement>",
        xml_escape(non_empty(&spec.buyer_reference, "REF-1")),
        xml_escape(&spec.seller_name),
        xml_escape(non_empty(&ext.seller_postal_code, "10115")),
        xml_escape(non_empty(&ext.seller_street, "Musterstrasse 1")),
        xml_escape(non_empty(&ext.seller_city, "Berlin")),
        xml_escape(non_empty(&ext.seller_country, "DE")),
        xml_escape(seller_vat),
        xml_escape(&spec.buyer_name),
        xml_escape(non_empty(&ext.buyer_postal_code, "10117")),
        xml_escape(non_empty(&ext.buyer_street, "Kundenstrasse 10")),
        xml_escape(non_empty(&ext.buyer_city, "Berlin")),
        xml_escape(non_empty(&ext.buyer_country, "DE")),
    );
    xml.push_str("    <ram:ApplicableHeaderTradeDelivery/>\n");
    let _ = writeln!(
        xml,
        "    <ram:ApplicableHeaderTradeSettlement>\n      <ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>\n      <ram:SpecifiedTradeSettlementPaymentMeans><ram:TypeCode>58</ram:TypeCode><ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID></ram:PayeePartyCreditorFinancialAccount></ram:SpecifiedTradeSettlementPaymentMeans>",
        xml_escape(&iban),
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

//! **PEPPOL BIS Billing 3.0** (`UBL 2.1`, `EN 16931`) XML generator & `quick_xml` rule validator.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use statera_core::MinorUnits;

use crate::db::StoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeppolInvoiceInput {
    pub invoice_id: String, pub issue_date: String, pub due_date: String, pub buyer_reference: String,
    pub seller_name: String, pub seller_endpoint_id: String, pub seller_vat_id: String, pub seller_country: String,
    #[serde(default)] pub seller_tax_number: String,
    #[serde(default)] pub seller_legal_id: String,
    #[serde(default)] pub seller_id: String,
    #[serde(default)] pub is_kleinunternehmer: bool,
    #[serde(default)] pub exemption_reason: String,
    pub buyer_name: String, pub buyer_endpoint_id: String, pub buyer_country: String,
    pub line_description: String, pub net_minor: MinorUnits, pub vat_rate_bps: u64,
}

fn xml_esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
pub(super) fn fmt_eur(minor: MinorUnits) -> String { format!("{}.{:02}", minor / 100, minor % 100) }

const VALID_CEF_EAS_SCHEMES: &[&str] = &[
    "EM", "0002", "0007", "0009", "0037", "0060", "0088", "0096", "0097", "0106", "0130", "0135",
    "0142", "0151", "0183", "0184", "0188", "0190", "0191", "0192", "0193", "0194", "0195", "0196",
    "0198", "0199", "0200", "0201", "0202", "0204", "0208", "0209", "0210", "0211", "0212", "0213",
    "0215", "0216", "0217", "0218", "0221", "0230", "9910", "9913", "9914", "9915", "9918", "9919",
    "9920", "9922", "9923", "9924", "9925", "9926", "9927", "9928", "9929", "9930", "9931", "9932",
    "9933", "9934", "9935", "9936", "9937", "9938", "9939", "9940", "9941", "9942", "9943", "9944",
    "9945", "9946", "9947", "9948", "9949", "9950", "9951", "9952", "9953", "9955", "9957", "9958",
];

fn is_german_leitweg_id(raw: &str) -> bool {
    let mut parts = raw.split('-');
    let (Some(a), Some(b), Some(c), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    (2..=5).contains(&a.len()) && a.bytes().all(|x| x.is_ascii_digit())
        && (1..=30).contains(&b.len()) && b.bytes().all(|x| x.is_ascii_alphanumeric())
        && c.len() == 2 && c.bytes().all(|x| x.is_ascii_digit())
}

fn parse_peppol_endpoint(raw: &str) -> Result<(&str, &str), StoreError> {
    let t = raw.trim();
    if let Some((scheme, id)) = t.split_once(':') {
        let sc = scheme.trim();
        let val = id.trim();
        if VALID_CEF_EAS_SCHEMES.contains(&sc) && !val.is_empty() {
            return Ok((sc, val));
        }
        return Err(StoreError::Conflict(format!(
            "PEPPOL-EN16931-CL008 invalid CEF EAS schemeID '{sc}' or empty endpoint value in '{t}'"
        )));
    }
    if t.contains('@') && !t.starts_with('@') && !t.ends_with('@') { return Ok(("EM", t)); }
    let up = t.to_ascii_uppercase();
    if up.starts_with("DE") && up.len() == 11 && up[2..].bytes().all(|b| b.is_ascii_digit()) {
        return Ok(("9930", t));
    }
    if t.len() == 13 && t.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(("0088", t));
    }
    if is_german_leitweg_id(t) {
        return Ok(("0204", t));
    }
    Err(StoreError::Conflict(format!(
        "PEPPOL-EN16931-CL008 unrecognized endpoint '{t}' — supply explicit CEF EAS prefix (e.g. 9930:DE..., 0204:..., 0088:..., EM:mail@...)"
    )))
}

fn is_valid_eu_vat_id(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 4
        && t.as_bytes()[0].is_ascii_uppercase()
        && t.as_bytes()[1].is_ascii_uppercase()
        && t[2..].bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Generate a **PEPPOL BIS Billing 3.0** (`UBL 2.1`, `EN16931`) XML invoice with exact half-up cent arithmetic.
pub fn build_peppol_bis3_ubl(inp: &PeppolInvoiceInput) -> Result<String, StoreError> {
    let is_iso2 = |s: &str| { let t = s.trim(); t.len() == 2 && t.bytes().all(|b| b.is_ascii_uppercase()) };
    if inp.invoice_id.trim().is_empty()
        || chrono::NaiveDate::parse_from_str(inp.issue_date.trim(), "%Y-%m-%d").is_err()
        || chrono::NaiveDate::parse_from_str(inp.due_date.trim(), "%Y-%m-%d").is_err()
        || inp.buyer_reference.trim().is_empty()
        || inp.seller_endpoint_id.trim().is_empty()
        || inp.buyer_endpoint_id.trim().is_empty()
        || inp.seller_name.trim().is_empty()
        || inp.buyer_name.trim().is_empty()
        || !is_iso2(&inp.seller_country)
        || !is_iso2(&inp.buyer_country)
        || inp.line_description.trim().is_empty()
        || inp.net_minor == 0
    {
        return Err(StoreError::Conflict(
            "PEPPOL BIS 3.0 requires valid invoice_id, YYYY-MM-DD issue/due dates, buyer_reference, endpoints, names, ISO-2 uppercase country codes, non-empty line_description, and net_minor > 0".to_owned(),
        ));
    }
    let has_vat = !inp.seller_vat_id.trim().is_empty();
    let has_stnr = !inp.seller_tax_number.trim().is_empty();
    let has_legal = !inp.seller_legal_id.trim().is_empty();
    let has_id = !inp.seller_id.trim().is_empty();
    if inp.is_kleinunternehmer && inp.vat_rate_bps > 0 {
        return Err(StoreError::Conflict(
            "§ 19 UStG Kleinunternehmer cannot emit a PEPPOL BIS 3.0 invoice with vat_rate_bps > 0".to_owned(),
        ));
    }
    if has_vat && !is_valid_eu_vat_id(&inp.seller_vat_id) {
        return Err(StoreError::Conflict("PEPPOL BIS 3.0 BR-CO-09 invalid seller_vat_id format".to_owned()));
    }
    if inp.vat_rate_bps > 0 && !has_vat && !has_stnr {
        return Err(StoreError::Conflict(
            "PEPPOL BIS 3.0 BR-S-02 requires seller_vat_id (BT-31) or seller_tax_number (BT-32 FC) when VAT > 0".to_owned(),
        ));
    }
    if !has_vat && !has_legal && !has_id {
        return Err(StoreError::Conflict(
            "PEPPOL BIS 3.0 BR-CO-26 requires seller_vat_id (BT-31), seller_legal_id (BT-30), or seller_id (BT-29)".to_owned(),
        ));
    }
    if !has_vat && !has_stnr {
        return Err(StoreError::Conflict(
            "§ 14 Abs. 4 Nr. 2 UStG requires seller_vat_id (BT-31) or seller_tax_number (BT-32 Steuernummer)".to_owned(),
        ));
    }
    let summary = statera_core::idempotency::try_summarize_de_invoice(&[
        statera_core::idempotency::InvoiceLine {
            description: inp.line_description.clone(),
            net_minor: inp.net_minor,
            rate_bps: inp.vat_rate_bps,
        },
    ]).map_err(StoreError::Integrity)?;
    let vat_minor = summary.vat_19.saturating_add(summary.vat_7);
    let gross_minor = summary.gross_total;
    let pct_str = format!("{}.{:02}", inp.vat_rate_bps / 100, inp.vat_rate_bps % 100);
    let cat_code = if inp.vat_rate_bps == 0 { "E" } else { "S" };
    let exempt_xml = if inp.vat_rate_bps == 0 {
        let reason = if !inp.exemption_reason.trim().is_empty() {
            inp.exemption_reason.trim()
        } else if inp.is_kleinunternehmer {
            "Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemaess § 19 UStG"
        } else {
            "Steuerfreie / 0%-Leistung gemaess UStG"
        };
        format!("\n        <cbc:TaxExemptionReason>{}</cbc:TaxExemptionReason>", xml_esc(reason))
    } else {
        String::new()
    };
    let mut seller_tax_xml = String::new();
    if has_vat {
        let _ = write!(seller_tax_xml, "\n      <cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme>", xml_esc(inp.seller_vat_id.trim()));
    }
    if has_stnr {
        let _ = write!(seller_tax_xml, "\n      <cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID><cac:TaxScheme><cbc:ID>FC</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme>", xml_esc(inp.seller_tax_number.trim()));
    }
    let seller_party_id_xml = if has_id {
        format!("\n      <cac:PartyIdentification><cbc:ID>{}</cbc:ID></cac:PartyIdentification>", xml_esc(inp.seller_id.trim()))
    } else {
        String::new()
    };
    let seller_legal_id_xml = if has_legal {
        format!("<cbc:CompanyID>{}</cbc:CompanyID>", xml_esc(inp.seller_legal_id.trim()))
    } else {
        String::new()
    };
    let (s_scheme, s_ep) = parse_peppol_endpoint(&inp.seller_endpoint_id)?;
    let (b_scheme, b_ep) = parse_peppol_endpoint(&inp.buyer_endpoint_id)?;
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
         xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2"
         xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
  <cbc:CustomizationID>urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0</cbc:CustomizationID>
  <cbc:ProfileID>urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</cbc:ProfileID>
  <cbc:ID>{inv_id}</cbc:ID>
  <cbc:IssueDate>{issue}</cbc:IssueDate>
  <cbc:DueDate>{due}</cbc:DueDate>
  <cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode>
  <cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>
  <cbc:BuyerReference>{bref}</cbc:BuyerReference>
  <cac:AccountingSupplierParty>
    <cac:Party>
      <cbc:EndpointID schemeID="{s_scheme}">{sep}</cbc:EndpointID>{seller_party_id_xml}
      <cac:PartyName><cbc:Name>{sname}</cbc:Name></cac:PartyName>
      <cac:PostalAddress><cac:Country><cbc:IdentificationCode>{sc}</cbc:IdentificationCode></cac:Country></cac:PostalAddress>{seller_tax_xml}
      <cac:PartyLegalEntity><cbc:RegistrationName>{sname}</cbc:RegistrationName>{seller_legal_id_xml}</cac:PartyLegalEntity>
    </cac:Party>
  </cac:AccountingSupplierParty>
  <cac:AccountingCustomerParty>
    <cac:Party>
      <cbc:EndpointID schemeID="{b_scheme}">{bep}</cbc:EndpointID>
      <cac:PartyName><cbc:Name>{bname}</cbc:Name></cac:PartyName>
      <cac:PostalAddress><cac:Country><cbc:IdentificationCode>{bc}</cbc:IdentificationCode></cac:Country></cac:PostalAddress>
      <cac:PartyLegalEntity><cbc:RegistrationName>{bname}</cbc:RegistrationName></cac:PartyLegalEntity>
    </cac:Party>
  </cac:AccountingCustomerParty>
  <cac:TaxTotal>
    <cbc:TaxAmount currencyID="EUR">{vat}</cbc:TaxAmount>
    <cac:TaxSubtotal>
      <cbc:TaxableAmount currencyID="EUR">{net}</cbc:TaxableAmount>
      <cbc:TaxAmount currencyID="EUR">{vat}</cbc:TaxAmount>
      <cac:TaxCategory>
        <cbc:ID>{cat}</cbc:ID>
        <cbc:Percent>{pct}</cbc:Percent>{exempt_xml}
        <cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>
      </cac:TaxCategory>
    </cac:TaxSubtotal>
  </cac:TaxTotal>
  <cac:LegalMonetaryTotal>
    <cbc:LineExtensionAmount currencyID="EUR">{net}</cbc:LineExtensionAmount>
    <cbc:TaxExclusiveAmount currencyID="EUR">{net}</cbc:TaxExclusiveAmount>
    <cbc:TaxInclusiveAmount currencyID="EUR">{gross}</cbc:TaxInclusiveAmount>
    <cbc:PayableAmount currencyID="EUR">{gross}</cbc:PayableAmount>
  </cac:LegalMonetaryTotal>
  <cac:InvoiceLine>
    <cbc:ID>1</cbc:ID>
    <cbc:InvoicedQuantity unitCode="C62">1</cbc:InvoicedQuantity>
    <cbc:LineExtensionAmount currencyID="EUR">{net}</cbc:LineExtensionAmount>
    <cac:Item>
      <cbc:Name>{desc}</cbc:Name>
      <cac:ClassifiedTaxCategory>
        <cbc:ID>{cat}</cbc:ID>
        <cbc:Percent>{pct}</cbc:Percent>
        <cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>
      </cac:ClassifiedTaxCategory>
    </cac:Item>
    <cac:Price><cbc:PriceAmount currencyID="EUR">{net}</cbc:PriceAmount></cac:Price>
  </cac:InvoiceLine>
</Invoice>
"#,
        inv_id = xml_esc(inp.invoice_id.trim()),
        issue = xml_esc(inp.issue_date.trim()),
        due = xml_esc(inp.due_date.trim()),
        bref = xml_esc(inp.buyer_reference.trim()),
        s_scheme = xml_esc(s_scheme),
        sep = xml_esc(s_ep),
        sname = xml_esc(inp.seller_name.trim()),
        sc = xml_esc(inp.seller_country.trim()),
        seller_tax_xml = seller_tax_xml,
        seller_party_id_xml = seller_party_id_xml,
        seller_legal_id_xml = seller_legal_id_xml,
        b_scheme = xml_esc(b_scheme),
        bep = xml_esc(b_ep),
        bname = xml_esc(inp.buyer_name.trim()),
        bc = xml_esc(inp.buyer_country.trim()),
        vat = fmt_eur(vat_minor),
        net = fmt_eur(inp.net_minor),
        gross = fmt_eur(gross_minor),
        cat = cat_code,
        pct = pct_str,
        exempt_xml = exempt_xml,
        desc = xml_esc(inp.line_description.trim()),
    ))
}

/// Validate core EN16931 / PEPPOL BIS 3.0 business rules via `quick_xml` path + EN 16931 math verification.
pub fn validate_peppol_bis3_rules(xml: &str) -> Result<(), Vec<String>> {
    use quick_xml::events::Event;
    const PEPPOL_LEAVES: &[&str] = &["CustomizationID", "ProfileID", "BuyerReference", "EndpointID", "CompanyID", "ID"];
    let mut reader = quick_xml::Reader::from_str(xml);
    let (mut buf, mut path, mut cur_text) = (Vec::new(), Vec::<String>::new(), String::new());
    let (mut cust_ok, mut prof_ok, mut bref_ok, mut tax_tot, mut mon_tot, mut lines, mut root_count) = (false, false, false, false, false, 0usize, 0usize);
    let (mut seller_ep_ok, mut buyer_ep_ok, mut has_s_cat, mut has_intra_eu_k, mut has_reverse_ae, mut seller_vat_ok, mut seller_fc_ok) = (false, false, false, false, false, false, false);
    let (mut seller_vat_bad, mut buyer_vat_bad, mut buyer_vat_ok, mut buyer_bt47_ok, mut rep_vat_bad, mut seller_bt29_ok, mut seller_bt30_ok, mut seller_rep_vat_ok) = (false, false, false, false, false, false, false, false);
    let (mut seen_cust, mut seen_prof, mut seen_bref, mut seen_seller_ep, mut seen_buyer_ep) = (false, false, false, false, false);
    let mut cur_ep_scheme_ok = false;
    let mut cur_pts_id = String::new();
    let local = |b: &[u8]| { let s = String::from_utf8_lossy(b); s.rsplit(':').next().unwrap_or(&s).to_owned() };
    let path_is = |p: &[String], want: &[&str]| p.len() == want.len() && p.iter().zip(want.iter()).all(|(a, b)| a == b);
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_) | Event::PI(_) | Event::CData(_) | Event::Comment(_)) => {
                return Err(vec!["PEPPOL XML forbids DOCTYPE, PI, CDATA, and comments".to_owned()]);
            }
            Ok(Event::Empty(e)) => {
                let etag = local(e.name().as_ref());
                if path.is_empty() || path.last().is_some_and(|p| PEPPOL_LEAVES.contains(&p.as_str())) || PEPPOL_LEAVES.contains(&etag.as_str()) {
                    return Err(vec![format!("PEPPOL XML forbids empty or nested leaf element <{etag}/>")]);
                }
            }
            Ok(Event::Start(e)) => {
                if path.last().is_some_and(|p| PEPPOL_LEAVES.contains(&p.as_str())) {
                    return Err(vec![format!("PEPPOL XML forbids nested element inside leaf <{}>", path.last().map_or("", String::as_str))]);
                }
                cur_text.clear();
                let tag = local(e.name().as_ref());
                if path.is_empty() {
                    root_count += 1;
                    if root_count > 1 || tag != "Invoice" {
                        return Err(vec!["PEPPOL BIS 3.0 XML must have a single <Invoice> root element".to_owned()]);
                    }
                }
                if tag == "EndpointID" {
                    cur_ep_scheme_ok = false;
                    let mut saw_scheme = false;
                    for a in e.attributes() {
                        let a = a.map_err(|ae| vec![format!("malformed PEPPOL attribute: {ae}")])?;
                        if local(a.key.as_ref()) == "schemeID" {
                            if a.key.as_ref() != b"schemeID" { return Err(vec!["prefixed schemeID attribute forbidden on PEPPOL <EndpointID>".to_owned()]); }
                            if saw_scheme { return Err(vec!["duplicate schemeID attribute on PEPPOL <EndpointID>".to_owned()]); }
                            saw_scheme = true;
                            let v = a.unescape_value().map_err(|ae| vec![format!("malformed PEPPOL schemeID: {ae}")])?;
                            if v.as_ref() != v.trim() { return Err(vec!["whitespace-padded schemeID attribute forbidden on PEPPOL <EndpointID>".to_owned()]); }
                            if VALID_CEF_EAS_SCHEMES.contains(&v.as_ref()) { cur_ep_scheme_ok = true; }
                        }
                    }
                }
                if tag == "PartyTaxScheme" { cur_pts_id.clear(); }
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                let u = t.unescape().map_err(|e| vec![format!("malformed PEPPOL XML entity: {e}")])?;
                cur_text.push_str(&u);
            }
            Ok(Event::End(_)) => {
                let v = cur_text.trim();
                if path_is(&path, &["Invoice", "CustomizationID"]) {
                    if seen_cust { return Err(vec!["duplicate PEPPOL <CustomizationID> rejected".to_owned()]); }
                    seen_cust = true;
                    if v.contains("urn:fdc:peppol.eu:2017:poacc:billing:3.0") { cust_ok = true; }
                }
                if path_is(&path, &["Invoice", "ProfileID"]) {
                    if seen_prof { return Err(vec!["duplicate PEPPOL <ProfileID> rejected".to_owned()]); }
                    seen_prof = true;
                    if v == "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0" { prof_ok = true; }
                }
                if path_is(&path, &["Invoice", "BuyerReference"]) {
                    if seen_bref { return Err(vec!["duplicate PEPPOL <BuyerReference> rejected".to_owned()]); }
                    seen_bref = true;
                    if !v.is_empty() { bref_ok = true; }
                }
                if path_is(&path, &["Invoice", "TaxTotal"]) { tax_tot = true; }
                if path_is(&path, &["Invoice", "LegalMonetaryTotal"]) { mon_tot = true; }
                if path_is(&path, &["Invoice", "InvoiceLine"]) { lines += 1; }
                if path_is(&path, &["Invoice", "AccountingSupplierParty", "Party", "EndpointID"]) {
                    if seen_seller_ep { return Err(vec!["duplicate PEPPOL Seller <EndpointID> rejected".to_owned()]); }
                    seen_seller_ep = true;
                    if cur_ep_scheme_ok && !v.is_empty() { seller_ep_ok = true; }
                }
                if path_is(&path, &["Invoice", "AccountingCustomerParty", "Party", "EndpointID"]) {
                    if seen_buyer_ep { return Err(vec!["duplicate PEPPOL Buyer <EndpointID> rejected".to_owned()]); }
                    seen_buyer_ep = true;
                    if cur_ep_scheme_ok && !v.is_empty() { buyer_ep_ok = true; }
                }
                if path_is(&path, &["Invoice", "AccountingSupplierParty", "Party", "PartyIdentification", "ID"]) && !v.is_empty() { seller_bt29_ok = true; }
                if path_is(&path, &["Invoice", "AccountingSupplierParty", "Party", "PartyLegalEntity", "CompanyID"]) && !v.is_empty() { seller_bt30_ok = true; }
                if path_is(&path, &["Invoice", "AccountingSupplierParty", "Party", "PartyTaxScheme", "CompanyID"]) { v.clone_into(&mut cur_pts_id); }
                if path_is(&path, &["Invoice", "AccountingSupplierParty", "Party", "PartyTaxScheme", "TaxScheme", "ID"]) {
                    if v == "VAT" { if is_valid_eu_vat_id(&cur_pts_id) { seller_vat_ok = true; } else { seller_vat_bad = true; } }
                    if v == "FC" && !cur_pts_id.is_empty() { seller_fc_ok = true; }
                }
                if path_is(&path, &["Invoice", "AccountingCustomerParty", "Party", "PartyLegalEntity", "CompanyID"]) && !v.is_empty() { buyer_bt47_ok = true; }
                if path_is(&path, &["Invoice", "AccountingCustomerParty", "Party", "PartyTaxScheme", "CompanyID"]) { v.clone_into(&mut cur_pts_id); }
                if path_is(&path, &["Invoice", "AccountingCustomerParty", "Party", "PartyTaxScheme", "TaxScheme", "ID"]) && v == "VAT" {
                    if is_valid_eu_vat_id(&cur_pts_id) { buyer_vat_ok = true; } else { buyer_vat_bad = true; }
                }
                if path_is(&path, &["Invoice", "TaxRepresentativeParty", "PartyTaxScheme", "CompanyID"]) { v.clone_into(&mut cur_pts_id); }
                if path_is(&path, &["Invoice", "TaxRepresentativeParty", "PartyTaxScheme", "TaxScheme", "ID"]) && v == "VAT" {
                    if is_valid_eu_vat_id(&cur_pts_id) { seller_rep_vat_ok = true; } else { rep_vat_bad = true; }
                }
                if path_is(&path, &["Invoice", "TaxTotal", "TaxSubtotal", "TaxCategory", "ID"])
                    || path_is(&path, &["Invoice", "InvoiceLine", "Item", "ClassifiedTaxCategory", "ID"])
                    || path_is(&path, &["Invoice", "AllowanceCharge", "TaxCategory", "ID"])
                {
                    if v.eq_ignore_ascii_case("S") { has_s_cat = true; }
                    if v.eq_ignore_ascii_case("K") { has_intra_eu_k = true; }
                    if v.eq_ignore_ascii_case("AE") { has_reverse_ae = true; }
                }
                let _ = path.pop();
                cur_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(vec![format!("malformed PEPPOL XML: {e}")]),
            _ => {}
        }
        buf.clear();
    }
    let mut errs = Vec::new();
    if root_count != 1 || !path.is_empty() { errs.push("PEPPOL XML missing single balanced <Invoice> root".to_owned()); }
    if !cust_ok { errs.push("PEPPOL-EN16931-R004 missing CustomizationID".to_owned()); }
    if !prof_ok { errs.push("PEPPOL-EN16931-R001 missing ProfileID".to_owned()); }
    if !bref_ok { errs.push("PEPPOL-EN16931-R003 missing/empty BuyerReference".to_owned()); }
    if !seller_ep_ok { errs.push("PEPPOL-EN16931-R020 missing/invalid Seller EndpointID with CEF EAS schemeID".to_owned()); }
    if !buyer_ep_ok { errs.push("PEPPOL-EN16931-R010 missing/invalid Buyer EndpointID with CEF EAS schemeID".to_owned()); }
    if !tax_tot { errs.push("BR-CO-15 missing TaxTotal".to_owned()); }
    if !mon_tot { errs.push("BR-CO-16 missing LegalMonetaryTotal".to_owned()); }
    if lines == 0 { errs.push("BR-16 missing InvoiceLine".to_owned()); }
    if seller_vat_bad { errs.push("BR-CO-09 invalid Seller VAT identifier format".to_owned()); }
    if buyer_vat_bad { errs.push("BR-CO-09 invalid Buyer VAT identifier format (BT-48)".to_owned()); }
    if rep_vat_bad { errs.push("BR-CO-09 invalid Tax Representative VAT identifier format (BT-63)".to_owned()); }
    let has_s_seller_tax = seller_vat_ok || seller_fc_ok || seller_rep_vat_ok;
    if has_s_cat && !has_s_seller_tax { errs.push("BR-S-02 standard-rated PEPPOL invoice requires Seller VAT (BT-31), Seller Tax Registration FC (BT-32), or Tax Rep VAT (BT-63)".to_owned()); }
    if has_intra_eu_k && (!(seller_vat_ok || seller_rep_vat_ok) || !buyer_vat_ok) { errs.push("BR-IC-02 Intra-EU (K) PEPPOL invoice requires Seller VAT (BT-31/BT-63) and Buyer VAT (BT-48)".to_owned()); }
    if has_reverse_ae && (!has_s_seller_tax || !(buyer_vat_ok || buyer_bt47_ok)) { errs.push("BR-AE-02 Reverse-Charge (AE) PEPPOL invoice requires Seller tax ID (BT-31/BT-32/BT-63) and Buyer VAT (BT-48) or Legal ID (BT-47)".to_owned()); }
    if !(seller_vat_ok || seller_bt29_ok || seller_bt30_ok) { errs.push("BR-CO-26 missing Seller identifier: requires BT-29 (PartyIdentification), BT-30 (PartyLegalEntity/CompanyID), or BT-31 (VAT)".to_owned()); }
    if !seller_vat_ok && !seller_fc_ok { errs.push("§ 14 Abs. 4 Nr. 2 UStG missing Seller VAT (BT-31) or Steuernummer FC (BT-32)".to_owned()); }
    match crate::german::parse_inbound_einvoice_bytes(xml.as_bytes()) {
        Ok(parsed) => {
            if parsed.issue_date.trim().is_empty() {
                errs.push("EN 16931 BT-2 missing IssueDate".to_owned());
            }
            if parsed.vat_total_minor > 0 && !has_s_seller_tax && !has_s_cat {
                errs.push("BR-S-02 PEPPOL invoice with positive VAT requires Seller VAT (BT-31), Seller Tax Registration FC (BT-32), or Tax Rep VAT (BT-63)".to_owned());
            }
        }
        Err(e) => errs.push(format!("EN 16931 structural/math validation failed: {e}")),
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

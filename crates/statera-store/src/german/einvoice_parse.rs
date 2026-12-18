//! Inbound German B2B E-Rechnung Parser (`§ 14 UStG`, mandatory to receive since 2025-01-01).
//!
//! Supports all three real-world German e-invoice deliveries with strict **XML precedence over PDF**:
//! 1. Raw `XRechnung 3.0.x` (`UBL 2.1` `<Invoice>` and `<CreditNote>`)
//! 2. Raw `ZUGFeRD 2.x` / `Factur-X` (`UN/CEFACT CrossIndustryInvoice`)
//! 3. Hybrid `ZUGFeRD` / `Factur-X` `PDF/A-3` (extracts embedded `factur-x.xml` / `zugferd-invoice.xml` /
//!    `xrechnung.xml` stream — decompressing `FlateDecode` safely with a 4 MiB decompressed cap).

use std::io::Read;

use flate2::read::ZlibDecoder;
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use statera_core::MinorUnits;

use crate::german::sepa_camt::parse_decimal_minor;

const MAX_XML_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEinvoiceLine {
    pub line_id: String,
    pub description: String,
    pub net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub vat_category: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEinvoice {
    pub format: String, // "xrechnung_ubl" | "zugferd_cii" | "zugferd_pdf_embedded"
    pub xml_precedence_applied: bool,
    pub invoice_number: String,
    pub invoice_type_code: u16, // 380 = Invoice, 381 = CreditNote
    pub issue_date: String,
    pub due_date: String,
    pub currency: String,
    pub buyer_reference: String,
    pub seller_name: String,
    pub seller_vat_id: String,
    pub seller_iban: String,
    pub buyer_name: String,
    pub net_total_minor: MinorUnits,
    pub vat_total_minor: MinorUnits,
    pub gross_total_minor: MinorUnits,
    pub lines: Vec<ParsedEinvoiceLine>,
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_owned()
}

fn normalize_date_102(raw: &str) -> String {
    let d: String = raw.chars().filter(char::is_ascii_digit).collect();
    if d.len() == 8 {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        raw.trim().to_owned()
    }
}

fn parse_rate_bps(raw: &str) -> u64 {
    let t = raw.trim().replace(',', ".");
    if let Some((w, f)) = t.split_once('.') {
        let whole: u64 = w.parse().unwrap_or(0);
        let frac: u64 = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().unwrap_or(0) * 10,
            _ => f[..2].parse::<u64>().unwrap_or(0),
        };
        whole.saturating_mul(100).saturating_add(frac)
    } else {
        t.parse::<u64>().unwrap_or(0).saturating_mul(100)
    }
}

/// Extract embedded `factur-x.xml` / `zugferd-invoice.xml` / `xrechnung.xml` from a hybrid `ZUGFeRD` PDF.
pub fn extract_embedded_einvoice_xml_from_pdf(pdf_bytes: &[u8]) -> Option<String> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return None;
    }
    // Scan PDF stream..endstream blocks and look for UBL / CrossIndustryInvoice XML (raw or zlib FlateDecode).
    let mut pos = 0_usize;
    while pos < pdf_bytes.len() {
        let Some(rel_start) = find_subslice(&pdf_bytes[pos..], b"stream") else {
            break;
        };
        let mut s_start = pos + rel_start + 6;
        if pdf_bytes.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if pdf_bytes.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        let Some(rel_end) = find_subslice(&pdf_bytes[s_start..], b"endstream") else {
            break;
        };
        let mut s_end = s_start + rel_end;
        while s_end > s_start && matches!(pdf_bytes[s_end - 1], b'\r' | b'\n') {
            s_end -= 1;
        }
        let slice = &pdf_bytes[s_start..s_end];
        if let Some(xml) = detect_einvoice_xml(slice) {
            return Some(xml);
        }
        // Try zlib FlateDecode decompression with strict 4 MiB bound
        let limit = u64::try_from(MAX_XML_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
        let mut dec = ZlibDecoder::new(slice).take(limit);
        let mut out = Vec::new();
        if dec.read_to_end(&mut out).is_ok()
            && out.len() <= MAX_XML_BYTES
            && let Some(xml) = detect_einvoice_xml(&out)
        {
            return Some(xml);
        }
        pos = s_start + rel_end + 9;
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn detect_einvoice_xml(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.contains("CrossIndustryInvoice")
        || trimmed.contains("urn:oasis:names:specification:ubl:schema:xsd:Invoice-2")
        || trimmed.contains("urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2")
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

/// Parse an inbound German E-Rechnung from raw bytes (XML or `ZUGFeRD` PDF with embedded XML).
pub fn parse_inbound_einvoice_bytes(raw: &[u8]) -> Result<ParsedEinvoice, String> {
    if raw.len() > 16 * 1024 * 1024 {
        return Err("inbound e-invoice exceeds 16 MiB limit".to_owned());
    }
    let (xml, from_pdf) = if raw.starts_with(b"%PDF-") {
        let embedded = extract_embedded_einvoice_xml_from_pdf(raw).ok_or_else(|| {
            "PDF has no embedded ZUGFeRD/Factur-X EN 16931 XML (standard PDF is not a legal E-Rechnung under § 14 UStG)"
                .to_owned()
        })?;
        (embedded, true)
    } else {
        let txt = std::str::from_utf8(raw)
            .map_err(|_| "inbound e-invoice is neither valid UTF-8 XML nor ZUGFeRD PDF".to_owned())?;
        (txt.trim_start_matches('\u{feff}').to_owned(), false)
    };
    if xml.contains("CrossIndustryInvoice") {
        let mut parsed = parse_cii_xml(&xml)?;
        if from_pdf {
            "zugferd_pdf_embedded".clone_into(&mut parsed.format);
            parsed.xml_precedence_applied = true;
        }
        Ok(parsed)
    } else if xml.contains("Invoice-2") || xml.contains("CreditNote-2") || xml.contains("<Invoice") || xml.contains("<CreditNote") {
        let mut parsed = parse_ubl_xml(&xml)?;
        if from_pdf {
            "zugferd_pdf_embedded".clone_into(&mut parsed.format);
            parsed.xml_precedence_applied = true;
        }
        Ok(parsed)
    } else {
        Err("unrecognized XML root (expected UBL 2.1 Invoice/CreditNote or UN/CEFACT CrossIndustryInvoice)".to_owned())
    }
}

fn parse_ubl_xml(xml: &str) -> Result<ParsedEinvoice, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut out = ParsedEinvoice {
        format: "xrechnung_ubl".to_owned(),
        xml_precedence_applied: false,
        invoice_number: String::new(),
        invoice_type_code: 380,
        issue_date: String::new(),
        due_date: String::new(),
        currency: "EUR".to_owned(),
        buyer_reference: String::new(),
        seller_name: String::new(),
        seller_vat_id: String::new(),
        seller_iban: String::new(),
        buyer_name: String::new(),
        net_total_minor: 0,
        vat_total_minor: 0,
        gross_total_minor: 0,
        lines: Vec::new(),
    };
    let mut cur_line: Option<ParsedEinvoiceLine> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "CreditNote" && path.is_empty() {
                    out.invoice_type_code = 381;
                }
                if tag == "InvoiceLine" || tag == "CreditNoteLine" {
                    cur_line = Some(ParsedEinvoiceLine {
                        line_id: String::new(),
                        description: String::new(),
                        net_minor: 0,
                        vat_rate_bps: 1900,
                        vat_category: "S".to_owned(),
                    });
                }
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                let txt = t.unescape().map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
                let val = txt.trim();
                if val.is_empty() {
                    continue;
                }
                let cur = path.last().map_or("", String::as_str);
                let in_supplier = path.iter().any(|p| p == "AccountingSupplierParty");
                let in_customer = path.iter().any(|p| p == "AccountingCustomerParty");
                let in_pay_means = path.iter().any(|p| p == "PaymentMeans");
                let in_totals = path.iter().any(|p| p == "LegalMonetaryTotal");
                let in_tax_total = path.len() == 3 && path[1] == "TaxTotal";

                if let Some(ref mut ln) = cur_line {
                    let parent = path.len().checked_sub(2).and_then(|i| path.get(i)).map_or("", String::as_str);
                    match cur {
                        "ID" if parent == "InvoiceLine" || parent == "CreditNoteLine" => val.clone_into(&mut ln.line_id),
                        "Name" if parent == "Item" => val.clone_into(&mut ln.description),
                        "LineExtensionAmount" => ln.net_minor = parse_decimal_minor(val).unwrap_or(0),
                        "ID" if parent == "ClassifiedTaxCategory" => val.clone_into(&mut ln.vat_category),
                        "Percent" if parent == "ClassifiedTaxCategory" => ln.vat_rate_bps = parse_rate_bps(val),
                        _ => {}
                    }
                } else if path.len() == 2 {
                    match cur {
                        "ID" if out.invoice_number.is_empty() => val.clone_into(&mut out.invoice_number),
                        "IssueDate" => val.clone_into(&mut out.issue_date),
                        "DueDate" => val.clone_into(&mut out.due_date),
                        "InvoiceTypeCode" | "CreditNoteTypeCode" => {
                            if let Ok(code) = val.parse::<u16>() {
                                out.invoice_type_code = code;
                            }
                        }
                        "DocumentCurrencyCode" => val.clone_into(&mut out.currency),
                        "BuyerReference" => val.clone_into(&mut out.buyer_reference),
                        _ => {}
                    }
                } else if in_supplier {
                    match cur {
                        "Name" | "RegistrationName" if out.seller_name.is_empty() => val.clone_into(&mut out.seller_name),
                        "CompanyID" if out.seller_vat_id.is_empty() => val.clone_into(&mut out.seller_vat_id),
                        _ => {}
                    }
                } else if in_customer {
                    if matches!(cur, "Name" | "RegistrationName") && out.buyer_name.is_empty() {
                        val.clone_into(&mut out.buyer_name);
                    }
                } else if in_pay_means && cur == "ID" && path.iter().any(|p| p == "PayeeFinancialAccount") {
                    out.seller_iban = val.replace(' ', "").to_ascii_uppercase();
                } else if in_tax_total && cur == "TaxAmount" {
                    out.vat_total_minor = parse_decimal_minor(val).unwrap_or(0);
                } else if in_totals {
                    match cur {
                        "TaxExclusiveAmount" => out.net_total_minor = parse_decimal_minor(val).unwrap_or(0),
                        "TaxInclusiveAmount" | "PayableAmount" if out.gross_total_minor == 0 => {
                            out.gross_total_minor = parse_decimal_minor(val).unwrap_or(0);
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref());
                if (tag == "InvoiceLine" || tag == "CreditNoteLine")
                    && let Some(ln) = cur_line.take()
                {
                    out.lines.push(ln);
                }
                let _ = path.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("malformed UBL XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if out.invoice_number.is_empty() {
        return Err("UBL e-invoice missing BT-1 invoice number (<cbc:ID>)".to_owned());
    }
    Ok(out)
}

fn parse_cii_xml(xml: &str) -> Result<ParsedEinvoice, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut out = ParsedEinvoice {
        format: "zugferd_cii".to_owned(),
        xml_precedence_applied: false,
        invoice_number: String::new(),
        invoice_type_code: 380,
        issue_date: String::new(),
        due_date: String::new(),
        currency: "EUR".to_owned(),
        buyer_reference: String::new(),
        seller_name: String::new(),
        seller_vat_id: String::new(),
        seller_iban: String::new(),
        buyer_name: String::new(),
        net_total_minor: 0,
        vat_total_minor: 0,
        gross_total_minor: 0,
        lines: Vec::new(),
    };
    let mut cur_line: Option<ParsedEinvoiceLine> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "IncludedSupplyChainTradeLineItem" {
                    cur_line = Some(ParsedEinvoiceLine {
                        line_id: String::new(),
                        description: String::new(),
                        net_minor: 0,
                        vat_rate_bps: 1900,
                        vat_category: "S".to_owned(),
                    });
                }
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                let txt = t.unescape().map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
                let val = txt.trim();
                if val.is_empty() {
                    continue;
                }
                let cur = path.last().map_or("", String::as_str);
                let in_doc = path.iter().any(|p| p == "ExchangedDocument");
                let in_seller = path.iter().any(|p| p == "SellerTradeParty");
                let in_buyer = path.iter().any(|p| p == "BuyerTradeParty");
                let in_summ = path.iter().any(|p| p == "SpecifiedTradeSettlementHeaderMonetarySummation");

                if let Some(ref mut ln) = cur_line {
                    match cur {
                        "LineID" => val.clone_into(&mut ln.line_id),
                        "Name" if path.iter().any(|p| p == "SpecifiedTradeProduct") => val.clone_into(&mut ln.description),
                        "LineTotalAmount" => ln.net_minor = parse_decimal_minor(val).unwrap_or(0),
                        "CategoryCode" => val.clone_into(&mut ln.vat_category),
                        "RateApplicablePercent" => ln.vat_rate_bps = parse_rate_bps(val),
                        _ => {}
                    }
                } else if in_doc {
                    match cur {
                        "ID" if out.invoice_number.is_empty() => val.clone_into(&mut out.invoice_number),
                        "TypeCode" => {
                            if let Ok(code) = val.parse::<u16>() {
                                out.invoice_type_code = code;
                            }
                        }
                        "DateTimeString" if path.iter().any(|p| p == "IssueDateTime") => {
                            out.issue_date = normalize_date_102(val);
                        }
                        _ => {}
                    }
                } else if in_seller {
                    match cur {
                        "Name" if out.seller_name.is_empty() => val.clone_into(&mut out.seller_name),
                        "ID" if path.iter().any(|p| p == "SpecifiedTaxRegistration") && out.seller_vat_id.is_empty() => {
                            val.clone_into(&mut out.seller_vat_id);
                        }
                        _ => {}
                    }
                } else if in_buyer {
                    if cur == "Name" && out.buyer_name.is_empty() {
                        val.clone_into(&mut out.buyer_name);
                    }
                } else if cur == "BuyerReference" {
                    val.clone_into(&mut out.buyer_reference);
                } else if cur == "InvoiceCurrencyCode" {
                    val.clone_into(&mut out.currency);
                } else if cur == "IBANID" {
                    out.seller_iban = val.replace(' ', "").to_ascii_uppercase();
                } else if cur == "DateTimeString" && path.iter().any(|p| p == "DueDateDateTime") {
                    out.due_date = normalize_date_102(val);
                } else if in_summ {
                    match cur {
                        "TaxBasisTotalAmount" => out.net_total_minor = parse_decimal_minor(val).unwrap_or(0),
                        "TaxTotalAmount" => out.vat_total_minor = parse_decimal_minor(val).unwrap_or(0),
                        "GrandTotalAmount" | "DuePayableAmount" if out.gross_total_minor == 0 => {
                            out.gross_total_minor = parse_decimal_minor(val).unwrap_or(0);
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "IncludedSupplyChainTradeLineItem"
                    && let Some(ln) = cur_line.take()
                {
                    out.lines.push(ln);
                }
                let _ = path.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("malformed CII XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if out.invoice_number.is_empty() {
        return Err("CII e-invoice missing BT-1 invoice number (<ram:ID>)".to_owned());
    }
    Ok(out)
}

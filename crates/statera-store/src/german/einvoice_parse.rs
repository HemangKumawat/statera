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

const MAX_XML_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEinvoiceLine {
    pub line_id: String, pub description: String, pub net_minor: MinorUnits,
    pub vat_rate_bps: u64, pub vat_category: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEinvoice {
    pub format: String, pub xml_precedence_applied: bool, pub invoice_number: String,
    pub invoice_type_code: u16, pub issue_date: String, pub due_date: String, pub currency: String,
    pub buyer_reference: String, pub seller_name: String, pub seller_vat_id: String,
    pub seller_iban: String, pub buyer_name: String, pub net_total_minor: MinorUnits,
    pub vat_total_minor: MinorUnits, pub gross_total_minor: MinorUnits,
    pub lines: Vec<ParsedEinvoiceLine>,
    #[serde(default)]
    pub doc_allowances_charges: Vec<(bool, u64, u64)>,
}

pub(super) fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_owned()
}

pub(super) fn normalize_date_102(raw: &str) -> String {
    let d: String = raw.chars().filter(char::is_ascii_digit).collect();
    if d.len() == 8 {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        raw.trim().to_owned()
    }
}

pub(super) fn parse_einvoice_minor(raw: &str, field: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("e-invoice {field} is empty"));
    }
    if trimmed.starts_with('-') {
        return Err(format!("e-invoice {field} '{trimmed}' is negative (unsupported in unsigned minor units)"));
    }
    let clean = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if clean.is_empty() || !clean.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || clean.bytes().filter(|&b| b == b'.').count() > 1
    {
        return Err(format!("malformed e-invoice {field} amount '{trimmed}'"));
    }
    if let Some((w, f)) = clean.split_once('.') {
        if w.is_empty() || f.is_empty() || !w.bytes().all(|b| b.is_ascii_digit()) || !f.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("malformed e-invoice {field} decimal '{trimmed}'"));
        }
        let whole: u64 = w.parse().map_err(|_| format!("overflow in e-invoice {field} '{trimmed}'"))?;
        let (cents, round_up) = match f.len() {
            1 => (f.parse::<u64>().map_err(|_| format!("bad frac in {field}"))? * 10, false),
            2 => (f.parse::<u64>().map_err(|_| format!("bad frac in {field}"))?, false),
            _ => {
                let c: u64 = f[..2].parse().map_err(|_| format!("bad frac in {field}"))?;
                let third = f.as_bytes()[2] - b'0';
                (c, third >= 5)
            }
        };
        whole.checked_mul(100)
            .and_then(|v| v.checked_add(cents))
            .and_then(|v| v.checked_add(u64::from(round_up)))
            .ok_or_else(|| format!("overflow in e-invoice {field} '{trimmed}'"))
    } else {
        clean.parse::<u64>()
            .map_err(|_| format!("invalid integer e-invoice {field} '{trimmed}'"))?
            .checked_mul(100)
            .ok_or_else(|| format!("overflow in e-invoice {field} '{trimmed}'"))
    }
}

pub(super) fn parse_rate_bps(raw: &str) -> Result<u64, String> {
    let bps = parse_einvoice_minor(raw, "VAT rate")?;
    if bps > 2_700 { return Err(format!("out-of-range EU/DE e-invoice VAT rate '{}%' (> 27%)", raw.trim())); }
    Ok(bps)
}

pub(super) type DocAcItem = (bool, u64, u64);

#[derive(Default)]
pub(super) struct DocAllowanceCharge {
    pub(super) is_charge: Option<bool>,
    pub(super) amount_minor: Option<u64>,
    pub(super) vat_rate_bps: Option<u64>,
    pub(super) vat_category: Option<String>,
}

pub(super) fn parse_bool_indicator(val: &str) -> Result<bool, String> {
    if val.eq_ignore_ascii_case("true") || val == "1" { Ok(true) }
    else if val.eq_ignore_ascii_case("false") || val == "0" { Ok(false) }
    else { Err(format!("invalid e-invoice ChargeIndicator '{val}' (expected true/false/1/0)")) }
}

pub(super) fn parse_signed_minor(raw: &str, field: &str) -> Result<i64, String> {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix('-') {
        if rest.starts_with(['+', '-']) || rest.chars().next().is_some_and(char::is_whitespace) {
            return Err(format!("malformed signed e-invoice {field} '{t}'"));
        }
        let m = parse_einvoice_minor(rest, field)?;
        i64::try_from(m).map(i64::wrapping_neg).map_err(|_| format!("overflow in {field}"))
    } else {
        i64::try_from(parse_einvoice_minor(t, field)?).map_err(|_| format!("overflow in {field}"))
    }
}

fn validate_tax_cat_rate(cat_raw: &str, bps: u64, has_rate: bool, ctx: &str) -> Result<(String, u64), String> {
    let cat = if cat_raw.trim().is_empty() { "S".to_owned() } else { cat_raw.trim().to_ascii_uppercase() };
    if !matches!(cat.as_str(), "S" | "E" | "AE" | "K" | "G" | "O" | "Z" | "AA" | "L" | "M") {
        return Err(format!("e-invoice {ctx} uses unrecognized UNCL5305 VAT category '{cat}'"));
    }
    if matches!(cat.as_str(), "E" | "AE" | "K" | "G" | "O" | "Z") {
        if has_rate && bps != 0 {
            return Err(format!("e-invoice {ctx} category '{cat}' forbids non-zero VAT rate ({bps} bps)"));
        }
        return Ok((cat, 0));
    }
    if cat == "S" && (!has_rate || bps == 0) {
        return Err(format!("e-invoice {ctx} standard category 'S' requires non-zero VAT rate (BR-S-05)"));
    }
    if !has_rate { return Err(format!("e-invoice {ctx} category '{cat}' missing required VAT rate")); }
    Ok((cat, bps))
}

pub(super) fn finalize_doc_ac(ac: &DocAllowanceCharge) -> Result<DocAcItem, String> {
    let is_charge = ac.is_charge.ok_or_else(|| "e-invoice document AllowanceCharge missing required ChargeIndicator".to_owned())?;
    let amount_minor = ac.amount_minor.ok_or_else(|| "e-invoice document AllowanceCharge missing required Amount".to_owned())?;
    let (_, bps) = validate_tax_cat_rate(ac.vat_category.as_deref().unwrap_or(""), ac.vat_rate_bps.unwrap_or(0), ac.vat_rate_bps.is_some(), "document AllowanceCharge")?;
    Ok((is_charge, amount_minor, bps))
}

#[derive(Default)]
pub(super) struct MonetaryCheck {
    pub(super) allow_total: Option<u64>, pub(super) charge_total: Option<u64>, pub(super) saw_excl: bool,
    pub(super) saw_tax_total: bool, pub(super) tax_incl: Option<u64>, pub(super) payable: Option<u64>,
    pub(super) prepaid: Option<u64>, pub(super) rounding: Option<i64>,
}

pub(super) fn validate_parsed_einvoice(
    out: &ParsedEinvoice,
    doc_ac: &[(bool, u64, u64)],
    mc: &MonetaryCheck,
) -> Result<(), String> {
    if !out.currency.trim().eq_ignore_ascii_case("EUR") {
        return Err(format!("non-EUR or missing e-invoice currency '{}' rejected (EUR required for German § 14 UStG ledger)", out.currency.trim()));
    }
    if out.lines.is_empty() {
        return Err("EN 16931 BR-16: e-invoice must contain at least one invoice line".to_owned());
    }
    if !mc.saw_excl { return Err("EN 16931 BT-109: missing mandatory TaxExclusiveAmount/TaxBasisTotalAmount".to_owned()); }
    if !mc.saw_tax_total { return Err("EN 16931 BR-CO-15: missing mandatory header TaxTotal/TaxAmount".to_owned()); }
    let ti = mc.tax_incl.ok_or_else(|| "EN 16931 BT-112: missing mandatory TaxInclusiveAmount/GrandTotalAmount".to_owned())?;
    let net_plus_vat = out.net_total_minor.checked_add(out.vat_total_minor).ok_or_else(|| "e-invoice net + vat overflow".to_owned())?;
    if net_plus_vat.abs_diff(ti) > 1 {
        return Err(format!("e-invoice header totals inconsistent: net({}) + vat({}) != gross({ti})", out.net_total_minor, out.vat_total_minor));
    }
    if let Some(pay) = mc.payable {
        let (prepaid, rounding) = (mc.prepaid.unwrap_or(0), mc.rounding.unwrap_or(0));
        let exp_pay = i128::from(ti) - i128::from(prepaid) + i128::from(rounding);
        if exp_pay < 0 || exp_pay.abs_diff(i128::from(pay)) > 2 {
            return Err(format!("e-invoice PayableAmount ({pay}) does not reconcile with TaxInclusive({ti}) - Prepaid({prepaid}) + Rounding({rounding})"));
        }
    }
    let allow_sum: u64 = doc_ac.iter().filter(|&&(chg, _, _)| !chg).try_fold(0_u64, |a, &(_, amt, _)| a.checked_add(amt))
        .ok_or_else(|| "e-invoice document allowance sum overflow".to_owned())?;
    let charge_sum: u64 = doc_ac.iter().filter(|&&(chg, _, _)| chg).try_fold(0_u64, |a, &(_, amt, _)| a.checked_add(amt))
        .ok_or_else(|| "e-invoice document charge sum overflow".to_owned())?;
    let hdr_allow = mc.allow_total.unwrap_or(0);
    let hdr_charge = mc.charge_total.unwrap_or(0);
    if allow_sum.abs_diff(hdr_allow) > 2 {
        return Err(format!("EN 16931 BR-CO-11: document allowances ({allow_sum}) != AllowanceTotalAmount ({hdr_allow})"));
    }
    if charge_sum.abs_diff(hdr_charge) > 2 {
        return Err(format!("EN 16931 BR-CO-12: document charges ({charge_sum}) != ChargeTotalAmount ({hdr_charge})"));
    }
    let lines_net: u64 = out.lines.iter().try_fold(0_u64, |acc, l| acc.checked_add(l.net_minor))
        .ok_or_else(|| "e-invoice line net total overflow".to_owned())?;
    let adj_net = i128::from(lines_net) - i128::from(hdr_allow) + i128::from(hdr_charge);
    if adj_net < 0 || adj_net.unsigned_abs().abs_diff(u128::from(out.net_total_minor)) > 2 {
        return Err(format!("e-invoice lines net sum ({lines_net}, -allow {hdr_allow} +charge {hdr_charge}) != header net_total_minor ({})", out.net_total_minor));
    }
    let mut by_rate: std::collections::BTreeMap<u64, i128> = std::collections::BTreeMap::new();
    for l in &out.lines { *by_rate.entry(l.vat_rate_bps).or_insert(0) += i128::from(l.net_minor); }
    for &(chg, amt, bps) in doc_ac { *by_rate.entry(bps).or_insert(0) += if chg { i128::from(amt) } else { -i128::from(amt) }; }
    let bucket_count = by_rate.len();
    let mut expected_vat = 0_u64;
    for (bps, net) in by_rate {
        if net < 0 { return Err("e-invoice VAT bucket net basis is negative after document allowances".to_owned()); }
        let bucket_vat = u64::try_from((net.unsigned_abs() * u128::from(bps) + 5_000) / 10_000).map_err(|_| "e-invoice VAT bucket overflow".to_owned())?;
        expected_vat = expected_vat.checked_add(bucket_vat).ok_or_else(|| "e-invoice expected VAT sum overflow".to_owned())?;
    }
    // EN 16931 BR-CO-14/17: VAT rounds per tax-rate bucket, never per line count; zero-VAT invoices have 0 tolerance.
    let tol = if expected_vat == 0 { 0 } else { u64::try_from(bucket_count).unwrap_or(1).clamp(1, 2) };
    if expected_vat.abs_diff(out.vat_total_minor) > tol {
        return Err(format!("e-invoice VAT calculation ({expected_vat}) does not reconcile with header vat_total_minor ({}) (tol={tol})", out.vat_total_minor));
    }
    Ok(())
}

pub(super) fn finalize_einvoice_line(mut ln: ParsedEinvoiceLine, has_rate: bool, has_amt: bool) -> Result<ParsedEinvoiceLine, String> {
    if !has_amt { return Err(format!("e-invoice line '{}' missing mandatory net line amount", ln.line_id)); }
    let (cat, bps) = validate_tax_cat_rate(&ln.vat_category, ln.vat_rate_bps, has_rate, &format!("line '{}'", ln.line_id))?;
    ln.vat_category = cat;
    ln.vat_rate_bps = bps;
    Ok(ln)
}

pub(super) fn path_is(path: &[String], want: &[&str]) -> bool {
    path.len() == want.len() && path.iter().zip(want.iter()).all(|(a, b)| a == b)
}

/// Extract embedded `factur-x.xml` / `zugferd-invoice.xml` / `xrechnung.xml` from a hybrid `ZUGFeRD` PDF.
pub fn extract_embedded_einvoice_xml_from_pdf(pdf_bytes: &[u8]) -> Option<String> {
    const MAX_PDF_STREAMS: usize = 64;
    const MAX_TOTAL_DECOMPRESSED: usize = 16 * 1024 * 1024;
    if !pdf_bytes.starts_with(b"%PDF-") {
        return None;
    }
    // Scan PDF stream..endstream blocks with strict stream-count & cumulative decompression caps.
    let (mut pos, mut streams_scanned, mut total_decompressed) = (0_usize, 0_usize, 0_usize);
    while pos < pdf_bytes.len() && streams_scanned < MAX_PDF_STREAMS && total_decompressed < MAX_TOTAL_DECOMPRESSED {
        let Some(rel_start) = find_subslice(&pdf_bytes[pos..], b"stream") else { break; };
        let kw_pos = pos + rel_start;
        let preceded_by_ident = kw_pos > 0 && pdf_bytes[kw_pos - 1].is_ascii_alphanumeric();
        let after_kw = kw_pos + 6;
        let followed_by_eol = pdf_bytes.get(after_kw) == Some(&b'\n')
            || (pdf_bytes.get(after_kw) == Some(&b'\r') && pdf_bytes.get(after_kw + 1) == Some(&b'\n'));
        if preceded_by_ident || !followed_by_eol {
            pos = after_kw;
            continue;
        }
        let mut s_start = after_kw;
        if pdf_bytes.get(s_start) == Some(&b'\r') { s_start += 1; }
        if pdf_bytes.get(s_start) == Some(&b'\n') { s_start += 1; }
        let Some(rel_end) = find_subslice(&pdf_bytes[s_start..], b"endstream") else { break; };
        streams_scanned += 1;
        let raw_end = s_start + rel_end;
        let mut cands = Vec::with_capacity(3);
        if raw_end > s_start && matches!(pdf_bytes[raw_end - 1], b'\r' | b'\n') { cands.push(raw_end - 1); }
        if raw_end >= s_start + 2 && &pdf_bytes[raw_end - 2..raw_end] == b"\r\n" { cands.push(raw_end - 2); }
        cands.push(raw_end);
        for s_end in cands {
            let slice = &pdf_bytes[s_start..s_end];
            if let Some(xml) = detect_einvoice_xml(slice) { return Some(xml); }
            let rem = MAX_TOTAL_DECOMPRESSED.saturating_sub(total_decompressed);
            if rem == 0 { break; }
            let cap = MAX_XML_BYTES.min(rem);
            let limit = u64::try_from(cap.saturating_add(1)).unwrap_or(u64::MAX);
            let mut dec = ZlibDecoder::new(slice).take(limit);
            let mut out = Vec::new();
            let ok = dec.read_to_end(&mut out).is_ok();
            total_decompressed = total_decompressed.saturating_add(out.len());
            if ok && out.len() <= cap {
                if let Some(xml) = detect_einvoice_xml(&out) { return Some(xml); }
                break;
            }
        }
        pos = s_start + rel_end + 9;
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn peek_root_element(xml: &str) -> Result<String, String> {
    let mut r = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => return Ok(local_name(e.name().as_ref())),
            Ok(Event::Eof) => return Err("empty e-invoice XML".to_owned()),
            Err(e) => return Err(format!("malformed e-invoice XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
}

fn detect_einvoice_xml(bytes: &[u8]) -> Option<String> {
    let trimmed = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('<') && matches!(peek_root_element(trimmed).as_deref(), Ok("CrossIndustryInvoice" | "Invoice" | "CreditNote")) {
        Some(trimmed.to_owned())
    } else { None }
}

/// Parse an inbound German E-Rechnung from raw bytes (XML or `ZUGFeRD` PDF with embedded XML).
pub fn parse_inbound_einvoice_bytes(raw: &[u8]) -> Result<ParsedEinvoice, String> {
    if raw.len() > 16 * 1024 * 1024 { return Err("inbound e-invoice exceeds 16 MiB limit".to_owned()); }
    let (xml, from_pdf) = if raw.starts_with(b"%PDF-") {
        let embedded = extract_embedded_einvoice_xml_from_pdf(raw).ok_or_else(|| "PDF has no embedded ZUGFeRD/Factur-X EN 16931 XML (standard PDF is not a legal E-Rechnung under § 14 UStG)".to_owned())?;
        (embedded, true)
    } else {
        let txt = std::str::from_utf8(raw).map_err(|_| "inbound e-invoice is neither valid UTF-8 XML nor ZUGFeRD PDF".to_owned())?;
        (txt.trim_start_matches('\u{feff}').to_owned(), false)
    };
    let mut parsed = match peek_root_element(&xml)?.as_str() {
        "CrossIndustryInvoice" => super::einvoice_cii::parse_cii_xml(&xml)?,
        "Invoice" | "CreditNote" => parse_ubl_xml(&xml)?,
        _ => return Err("unrecognized XML root (expected UBL 2.1 Invoice/CreditNote or UN/CEFACT CrossIndustryInvoice)".to_owned()),
    };
    if from_pdf { "zugferd_pdf_embedded".clone_into(&mut parsed.format); parsed.xml_precedence_applied = true; }
    Ok(parsed)
}

fn parse_ubl_xml(xml: &str) -> Result<ParsedEinvoice, String> {
    let mut reader = Reader::from_str(xml);
    let (mut buf, mut path, mut cur_text) = (Vec::new(), Vec::<String>::new(), String::new());
    let mut out = ParsedEinvoice {
        format: "xrechnung_ubl".to_owned(), xml_precedence_applied: false, invoice_number: String::new(),
        invoice_type_code: 380, issue_date: String::new(), due_date: String::new(), currency: String::new(),
        buyer_reference: String::new(), seller_name: String::new(), seller_vat_id: String::new(),
        seller_iban: String::new(), buyer_name: String::new(), net_total_minor: 0, vat_total_minor: 0,
        gross_total_minor: 0, lines: Vec::new(), doc_allowances_charges: Vec::new(),
    };
    let mut cur_line: Option<(ParsedEinvoiceLine, bool, bool, bool)> = None;
    let (mut cur_doc_ac, mut doc_ac): (Option<DocAllowanceCharge>, Vec<DocAcItem>) = (None, Vec::new());
    let (mut root_count, mut saw_doc_id, mut saw_type_code) = (0_usize, false, false);
    let mut mc = MonetaryCheck::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_) | Event::PI(_) | Event::CData(_) | Event::Comment(_)) => {
                return Err("UBL e-invoice XML forbids DOCTYPE, PI, CDATA, and comments".to_owned());
            }
            Ok(Event::Empty(e)) => {
                let etag = local_name(e.name().as_ref());
                if path.is_empty() || path.last().is_some_and(|p| super::einvoice_cii::is_einvoice_leaf(p, false)) || super::einvoice_cii::is_einvoice_leaf(&etag, false) {
                    return Err(format!("UBL e-invoice XML forbids empty or nested leaf element <{etag}/>"));
                }
            }
            Ok(Event::Start(e)) => {
                if path.last().is_some_and(|p| super::einvoice_cii::is_einvoice_leaf(p, false)) {
                    return Err(format!("UBL e-invoice XML forbids nested element inside leaf <{}>", path.last().map_or("", String::as_str)));
                }
                cur_text.clear();
                let tag = local_name(e.name().as_ref());
                if path.is_empty() {
                    root_count += 1;
                    if root_count > 1 || !matches!(tag.as_str(), "Invoice" | "CreditNote") {
                        return Err("UBL e-invoice XML must contain a single Invoice/CreditNote root".to_owned());
                    }
                    if tag == "CreditNote" { out.invoice_type_code = 381; }
                }
                if matches!(
                    tag.as_str(),
                    "LineExtensionAmount" | "Amount" | "TaxableAmount" | "TaxAmount" | "AllowanceTotalAmount"
                        | "ChargeTotalAmount" | "TaxExclusiveAmount" | "TaxInclusiveAmount" | "PrepaidAmount"
                        | "PayableRoundingAmount" | "PayableAmount" | "PriceAmount"
                ) {
                    super::einvoice_cii::check_amount_currency_attr(&e, true, &tag)?;
                }
                if tag == "InvoiceLine" || tag == "CreditNoteLine" {
                    if cur_line.is_some() || path.len() != 1 {
                        return Err("nested or misplaced UBL InvoiceLine/CreditNoteLine rejected".to_owned());
                    }
                    cur_line = Some((ParsedEinvoiceLine { line_id: String::new(), description: String::new(), net_minor: 0, vat_rate_bps: 0, vat_category: String::new() }, false, false, false));
                } else if tag == "AllowanceCharge" {
                    if cur_doc_ac.is_some() { return Err("nested UBL AllowanceCharge rejected".to_owned()); }
                    if cur_line.is_none() && path.len() == 1 { cur_doc_ac = Some(DocAllowanceCharge::default()); }
                }
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                cur_text.push_str(&t.unescape().map_err(|e| format!("malformed UBL XML entity: {e}"))?);
            }
            Ok(Event::End(e)) => {
                let val = cur_text.trim();
                let cur = path.last().map_or("", String::as_str);
                let parent = path.len().checked_sub(2).and_then(|i| path.get(i)).map_or("", String::as_str);
                let in_supplier = path.len() >= 2 && path[1] == "AccountingSupplierParty";
                let in_customer = path.len() >= 2 && path[1] == "AccountingCustomerParty";
                let in_pay_means = path.len() >= 2 && path[1] == "PaymentMeans";
                let in_totals = path.len() == 3 && path[1] == "LegalMonetaryTotal";
                let in_tax_total = path.len() == 3 && path[1] == "TaxTotal";
                if let Some((ref mut ln, ref mut has_rate, ref mut has_amt, ref mut has_cat)) = cur_line {
                    match cur {
                        "ID" if !val.is_empty() && (parent == "InvoiceLine" || parent == "CreditNoteLine") => val.clone_into(&mut ln.line_id),
                        "Name" if !val.is_empty() && parent == "Item" => val.clone_into(&mut ln.description),
                        "LineExtensionAmount" if parent == "InvoiceLine" || parent == "CreditNoteLine" => {
                            if *has_amt { return Err("duplicate UBL LineExtensionAmount in line rejected".to_owned()); }
                            ln.net_minor = parse_einvoice_minor(val, "LineExtensionAmount")?; *has_amt = true;
                        }
                        "ID" if parent == "ClassifiedTaxCategory" => {
                            if *has_cat { return Err("duplicate UBL ClassifiedTaxCategory ID in line rejected".to_owned()); }
                            if val.is_empty() { return Err("empty UBL ClassifiedTaxCategory ID rejected".to_owned()); }
                            val.clone_into(&mut ln.vat_category); *has_cat = true;
                        }
                        "Percent" if parent == "ClassifiedTaxCategory" => {
                            if *has_rate { return Err("duplicate UBL ClassifiedTaxCategory Percent in line rejected".to_owned()); }
                            ln.vat_rate_bps = parse_rate_bps(val)?; *has_rate = true;
                        }
                        _ => {}
                    }
                } else if let Some(ref mut ac) = cur_doc_ac {
                    match cur {
                        "ChargeIndicator" if parent == "AllowanceCharge" => { if ac.is_charge.is_some() { return Err("duplicate UBL ChargeIndicator rejected".to_owned()); } ac.is_charge = Some(parse_bool_indicator(val)?); }
                        "Amount" if parent == "AllowanceCharge" => { if ac.amount_minor.is_some() { return Err("duplicate UBL AllowanceCharge Amount rejected".to_owned()); } ac.amount_minor = Some(parse_einvoice_minor(val, "AllowanceCharge.Amount")?); }
                        "ID" if parent == "TaxCategory" => { if ac.vat_category.is_some() { return Err("duplicate UBL AllowanceCharge TaxCategory ID rejected".to_owned()); } else if val.is_empty() { return Err("empty UBL AllowanceCharge TaxCategory ID rejected".to_owned()); } ac.vat_category = Some(val.to_owned()); }
                        "Percent" if parent == "TaxCategory" => { if ac.vat_rate_bps.is_some() { return Err("duplicate UBL AllowanceCharge Percent rejected".to_owned()); } ac.vat_rate_bps = Some(parse_rate_bps(val)?); }
                        _ => {}
                    }
                } else if path.len() == 2 {
                    match cur {
                        "ID" => {
                            if saw_doc_id { return Err("duplicate UBL document ID rejected".to_owned()); }
                            else if val.is_empty() { return Err("empty UBL document ID rejected".to_owned()); }
                            val.clone_into(&mut out.invoice_number); saw_doc_id = true;
                        }
                        "IssueDate" if !val.is_empty() => val.clone_into(&mut out.issue_date),
                        "DueDate" if !val.is_empty() => val.clone_into(&mut out.due_date),
                        "InvoiceTypeCode" | "CreditNoteTypeCode" => {
                            if saw_type_code { return Err(format!("duplicate UBL {cur} rejected")); }
                            out.invoice_type_code = val.parse::<u16>().map_err(|_| format!("invalid UBL {cur} '{val}'"))?;
                            saw_type_code = true;
                        }
                        "DocumentCurrencyCode" => { if !out.currency.is_empty() { return Err("duplicate UBL DocumentCurrencyCode rejected".to_owned()); } else if val.is_empty() { return Err("empty UBL DocumentCurrencyCode rejected".to_owned()); } val.clone_into(&mut out.currency); }
                        "BuyerReference" if !val.is_empty() => val.clone_into(&mut out.buyer_reference),
                        _ => {}
                    }
                } else if in_supplier {
                    match cur {
                        "Name" | "RegistrationName" if !val.is_empty() && out.seller_name.is_empty() => val.clone_into(&mut out.seller_name),
                        "CompanyID" if path.iter().any(|p| p == "PartyTaxScheme") && out.seller_vat_id.is_empty() && val.len() >= 4 && val.as_bytes()[0].is_ascii_alphabetic() && val.as_bytes()[1].is_ascii_alphabetic() => {
                            val.clone_into(&mut out.seller_vat_id);
                        }
                        _ => {}
                    }
                } else if in_customer {
                    if matches!(cur, "Name" | "RegistrationName") && !val.is_empty() && out.buyer_name.is_empty() { val.clone_into(&mut out.buyer_name); }
                } else if in_pay_means && cur == "ID" && parent == "PayeeFinancialAccount" {
                    let clean_iban = val.replace(' ', "").to_ascii_uppercase();
                    if !clean_iban.is_empty() {
                        if !out.seller_iban.is_empty() && out.seller_iban != clean_iban { return Err("duplicate conflicting UBL seller IBAN rejected".to_owned()); }
                        out.seller_iban = clean_iban;
                    }
                } else if in_tax_total && cur == "TaxAmount" {
                    if mc.saw_tax_total { return Err("duplicate UBL TaxTotal/TaxAmount rejected".to_owned()); }
                    out.vat_total_minor = parse_einvoice_minor(val, "TaxAmount")?;
                    mc.saw_tax_total = true;
                } else if in_totals {
                    match cur {
                        "AllowanceTotalAmount" => { if mc.allow_total.is_some() { return Err("duplicate UBL AllowanceTotalAmount rejected".to_owned()); } mc.allow_total = Some(parse_einvoice_minor(val, "AllowanceTotalAmount")?); }
                        "ChargeTotalAmount" => { if mc.charge_total.is_some() { return Err("duplicate UBL ChargeTotalAmount rejected".to_owned()); } mc.charge_total = Some(parse_einvoice_minor(val, "ChargeTotalAmount")?); }
                        "TaxExclusiveAmount" => { if mc.saw_excl { return Err("duplicate UBL TaxExclusiveAmount rejected".to_owned()); } mc.saw_excl = true; out.net_total_minor = parse_einvoice_minor(val, "TaxExclusiveAmount")?; }
                        "TaxInclusiveAmount" => { if mc.tax_incl.is_some() { return Err("duplicate UBL TaxInclusiveAmount rejected".to_owned()); } let v = parse_einvoice_minor(val, "TaxInclusiveAmount")?; mc.tax_incl = Some(v); out.gross_total_minor = v; }
                        "PrepaidAmount" => { if mc.prepaid.is_some() { return Err("duplicate UBL PrepaidAmount rejected".to_owned()); } mc.prepaid = Some(parse_einvoice_minor(val, "PrepaidAmount")?); }
                        "PayableRoundingAmount" => { if mc.rounding.is_some() { return Err("duplicate UBL PayableRoundingAmount rejected".to_owned()); } mc.rounding = Some(parse_signed_minor(val, "PayableRoundingAmount")?); }
                        "PayableAmount" => { if mc.payable.is_some() { return Err("duplicate UBL PayableAmount rejected".to_owned()); } mc.payable = Some(parse_einvoice_minor(val, "PayableAmount")?); }
                        _ => {}
                    }
                }
                let tag = local_name(e.name().as_ref());
                if (tag == "InvoiceLine" || tag == "CreditNoteLine") && path.len() == 2 && let Some((ln, hr, ha, _)) = cur_line.take() {
                    out.lines.push(finalize_einvoice_line(ln, hr, ha)?);
                } else if tag == "AllowanceCharge" && path.len() == 2 && let Some(ac) = cur_doc_ac.take() {
                    doc_ac.push(finalize_doc_ac(&ac)?);
                }
                let _ = path.pop();
                cur_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("malformed UBL XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if !path.is_empty() || cur_line.is_some() || cur_doc_ac.is_some() { return Err("truncated UBL e-invoice XML: unclosed element(s) at EOF".to_owned()); }
    if root_count != 1 { return Err("UBL e-invoice XML missing root element".to_owned()); }
    if out.invoice_number.is_empty() { return Err("UBL e-invoice missing BT-1 invoice number (<cbc:ID>)".to_owned()); }
    validate_parsed_einvoice(&out, &doc_ac, &mc)?;
    out.doc_allowances_charges = doc_ac;
    Ok(out)
}

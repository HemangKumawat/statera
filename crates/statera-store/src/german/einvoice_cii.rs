//! UN/CEFACT `CrossIndustryInvoice` (`ZUGFeRD 2.x` / `Factur-X EN 16931`) XML parser.

use quick_xml::Reader;
use quick_xml::events::Event;

use super::einvoice_parse::{
    DocAcItem, DocAllowanceCharge, MonetaryCheck, ParsedEinvoice, ParsedEinvoiceLine,
    finalize_doc_ac, finalize_einvoice_line, local_name, normalize_date_102, parse_bool_indicator,
    parse_einvoice_minor, parse_rate_bps, parse_signed_minor, path_is, validate_parsed_einvoice,
};

pub(super) fn is_einvoice_leaf(tag: &str, is_cii: bool) -> bool {
    // Note: `ChargeIndicator` is a leaf in UBL (`<cbc:ChargeIndicator>false</cbc:ChargeIndicator>`)
    // but a container in UN/CEFACT CII (`<ram:ChargeIndicator><udt:Indicator>false</udt:Indicator></ram:ChargeIndicator>`).
    if tag == "ChargeIndicator" { return !is_cii; }
    matches!(
        tag,
        "ID" | "LineID" | "LineExtensionAmount" | "Amount" | "TaxableAmount" | "TaxAmount"
            | "TaxTotalAmount" | "BasisAmount" | "CalculatedAmount" | "ChargeAmount"
            | "AllowanceTotalAmount" | "ChargeTotalAmount" | "TaxExclusiveAmount"
            | "TaxInclusiveAmount" | "PrepaidAmount" | "PayableRoundingAmount"
            | "PayableAmount" | "PriceAmount" | "Percent" | "CompanyID" | "Name" | "RegistrationName"
            | "DocumentCurrencyCode" | "InvoiceCurrencyCode" | "InvoiceTypeCode"
            | "CreditNoteTypeCode" | "TypeCode" | "LineTotalAmount" | "ActualAmount"
            | "TaxBasisTotalAmount" | "GrandTotalAmount" | "TotalPrepaidAmount"
            | "RoundingAmount" | "DuePayableAmount" | "CategoryCode"
            | "RateApplicablePercent" | "Indicator" | "IBANID" | "BuyerReference"
            | "IssueDate" | "DueDate" | "DateTimeString"
    )
}

pub(super) fn check_amount_currency_attr(
    e: &quick_xml::events::BytesStart<'_>,
    required: bool,
    ctx: &str,
) -> Result<(), String> {
    let mut found = false;
    for a in e.attributes() {
        let a = a.map_err(|err| format!("malformed XML attribute on {ctx}: {err}"))?;
        if local_name(a.key.as_ref()) == "currencyID" {
            if a.key.as_ref() != b"currencyID" { return Err(format!("prefixed currencyID attribute forbidden on {ctx}")); }
            if found { return Err(format!("duplicate currencyID attribute on {ctx}")); }
            let v = a.unescape_value().map_err(|err| format!("malformed currencyID on {ctx}: {err}"))?;
            if v.as_ref() != "EUR" {
                return Err(format!("non-EUR or whitespace-padded currencyID '{v}' on {ctx} rejected (exact EUR required)"));
            }
            found = true;
        }
    }
    if required && !found {
        return Err(format!("missing required currencyID=\"EUR\" on {ctx}"));
    }
    Ok(())
}

pub(super) fn parse_cii_xml(xml: &str) -> Result<ParsedEinvoice, String> {
    let mut reader = Reader::from_str(xml);
    let (mut buf, mut path, mut cur_text) = (Vec::new(), Vec::<String>::new(), String::new());
    let mut out = ParsedEinvoice {
        format: "zugferd_cii".to_owned(), xml_precedence_applied: false, invoice_number: String::new(),
        invoice_type_code: 380, issue_date: String::new(), due_date: String::new(), currency: String::new(),
        buyer_reference: String::new(), seller_name: String::new(), seller_vat_id: String::new(),
        seller_iban: String::new(), buyer_name: String::new(), net_total_minor: 0, vat_total_minor: 0,
        gross_total_minor: 0, lines: Vec::new(), doc_allowances_charges: Vec::new(),
    };
    let mut cur_line: Option<(ParsedEinvoiceLine, bool, bool, bool)> = None;
    let (mut cur_doc_ac, mut doc_ac): (Option<DocAllowanceCharge>, Vec<DocAcItem>) = (None, Vec::new());
    let (mut cur_scheme_id, mut root_count, mut saw_doc_id, mut saw_type_code) = (String::new(), 0_usize, false, false);
    let mut mc = MonetaryCheck::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_) | Event::PI(_) | Event::CData(_) | Event::Comment(_)) => {
                return Err("CII e-invoice XML forbids DOCTYPE, PI, CDATA, and comments".to_owned());
            }
            Ok(Event::Empty(e)) => {
                let etag = local_name(e.name().as_ref());
                if path.is_empty() || path.last().is_some_and(|p| is_einvoice_leaf(p, true)) || is_einvoice_leaf(&etag, true) {
                    return Err(format!("CII e-invoice XML forbids empty or nested leaf element <{etag}/>"));
                }
            }
            Ok(Event::Start(e)) => {
                if path.last().is_some_and(|p| is_einvoice_leaf(p, true)) {
                    return Err(format!("CII e-invoice XML forbids nested element inside leaf <{}>", path.last().map_or("", String::as_str)));
                }
                if !cur_text.trim().is_empty() && path.last().is_some_and(|p| p == "ChargeIndicator") {
                    return Err("CII e-invoice XML forbids mixed text and child elements inside <ChargeIndicator>".to_owned());
                }
                cur_text.clear();
                let tag = local_name(e.name().as_ref());
                if path.is_empty() {
                    root_count += 1;
                    if root_count > 1 || tag != "CrossIndustryInvoice" {
                        return Err("CII e-invoice XML must contain a single CrossIndustryInvoice root".to_owned());
                    }
                }
                if matches!(
                    tag.as_str(),
                    "LineTotalAmount" | "ActualAmount" | "BasisAmount" | "CalculatedAmount" | "ChargeAmount"
                        | "AllowanceTotalAmount" | "ChargeTotalAmount" | "TaxBasisTotalAmount"
                        | "TaxTotalAmount" | "GrandTotalAmount" | "TotalPrepaidAmount"
                        | "RoundingAmount" | "DuePayableAmount"
                ) {
                    check_amount_currency_attr(&e, false, &tag)?;
                }
                if tag == "IncludedSupplyChainTradeLineItem" {
                    if cur_line.is_some() || !path_is(&path, &["CrossIndustryInvoice", "SupplyChainTradeTransaction"]) {
                        return Err("nested or misplaced CII IncludedSupplyChainTradeLineItem rejected".to_owned());
                    }
                    cur_line = Some((ParsedEinvoiceLine { line_id: String::new(), description: String::new(), net_minor: 0, vat_rate_bps: 0, vat_category: String::new() }, false, false, false));
                } else if tag == "SpecifiedTradeAllowanceCharge" {
                    if cur_doc_ac.is_some() {
                        return Err("nested CII SpecifiedTradeAllowanceCharge rejected".to_owned());
                    }
                    if cur_line.is_none() && path_is(&path, &["CrossIndustryInvoice", "SupplyChainTradeTransaction", "ApplicableHeaderTradeSettlement"]) {
                        cur_doc_ac = Some(DocAllowanceCharge::default());
                    }
                }
                if tag == "ID" {
                    cur_scheme_id.clear();
                    let mut saw_scheme = false;
                    for a in e.attributes() {
                        let a = a.map_err(|err| format!("malformed CII ID attribute: {err}"))?;
                        if local_name(a.key.as_ref()) == "schemeID" {
                            if a.key.as_ref() != b"schemeID" { return Err("prefixed schemeID attribute forbidden on CII <ID>".to_owned()); }
                            if saw_scheme { return Err("duplicate schemeID attribute on CII <ID> rejected".to_owned()); }
                            saw_scheme = true;
                            let v = a.unescape_value().map_err(|err| format!("malformed CII schemeID: {err}"))?;
                            if v.is_empty() || v.as_ref() != v.trim() { return Err("CII schemeID attribute must be non-empty without whitespace".to_owned()); }
                            cur_scheme_id = v.to_ascii_uppercase();
                        }
                    }
                }
                path.push(tag);
            }
            Ok(Event::Text(t)) => cur_text.push_str(&t.unescape().map_err(|e| format!("malformed CII XML entity: {e}"))?),
            Ok(Event::End(e)) => {
                let val = cur_text.trim();
                let cur = path.last().map_or("", String::as_str);
                let parent = path.len().checked_sub(2).and_then(|i| path.get(i)).map_or("", String::as_str);
                let grand = path.len().checked_sub(3).and_then(|i| path.get(i)).map_or("", String::as_str);
                let in_doc = path.len() >= 2 && path[1] == "ExchangedDocument";
                let in_seller = path.len() >= 4 && path[2] == "ApplicableHeaderTradeAgreement" && path[3] == "SellerTradeParty";
                let in_buyer = path.len() >= 4 && path[2] == "ApplicableHeaderTradeAgreement" && path[3] == "BuyerTradeParty";
                let in_summ = path.len() == 5 && path[2] == "ApplicableHeaderTradeSettlement" && path[3] == "SpecifiedTradeSettlementHeaderMonetarySummation";
                if let Some((ref mut ln, ref mut has_rate, ref mut has_amt, ref mut has_cat)) = cur_line {
                    match cur {
                        "LineID" if parent == "AssociatedDocumentLineDocument" && !val.is_empty() => val.clone_into(&mut ln.line_id),
                        "Name" if parent == "SpecifiedTradeProduct" && !val.is_empty() => val.clone_into(&mut ln.description),
                        "LineTotalAmount" if parent == "SpecifiedTradeSettlementLineMonetarySummation" && grand == "SpecifiedLineTradeSettlement" => {
                            if *has_amt { return Err("duplicate CII LineTotalAmount in line rejected".to_owned()); }
                            ln.net_minor = parse_einvoice_minor(val, "LineTotalAmount")?; *has_amt = true;
                        }
                        "CategoryCode" if parent == "ApplicableTradeTax" && grand == "SpecifiedLineTradeSettlement" => {
                            if *has_cat { return Err("duplicate CII CategoryCode in line rejected".to_owned()); }
                            if val.is_empty() { return Err("empty CII CategoryCode in line rejected".to_owned()); }
                            val.clone_into(&mut ln.vat_category); *has_cat = true;
                        }
                        "RateApplicablePercent" if parent == "ApplicableTradeTax" && grand == "SpecifiedLineTradeSettlement" => {
                            if *has_rate { return Err("duplicate CII RateApplicablePercent in line rejected".to_owned()); }
                            ln.vat_rate_bps = parse_rate_bps(val)?; *has_rate = true;
                        }
                        _ => {}
                    }
                } else if let Some(ref mut ac) = cur_doc_ac {
                    match cur {
                        "Indicator" if parent == "ChargeIndicator" => {
                            if ac.is_charge.is_some() { return Err("duplicate CII ChargeIndicator in AllowanceCharge rejected".to_owned()); }
                            ac.is_charge = Some(parse_bool_indicator(val)?);
                        }
                        "ActualAmount" if parent == "SpecifiedTradeAllowanceCharge" => {
                            if ac.amount_minor.is_some() { return Err("duplicate CII ActualAmount in AllowanceCharge rejected".to_owned()); }
                            ac.amount_minor = Some(parse_einvoice_minor(val, "SpecifiedTradeAllowanceCharge.ActualAmount")?);
                        }
                        "CategoryCode" if parent == "CategoryTradeTax" => {
                            if ac.vat_category.is_some() { return Err("duplicate CII CategoryCode in AllowanceCharge rejected".to_owned()); }
                            if val.is_empty() { return Err("empty CII CategoryCode in AllowanceCharge rejected".to_owned()); }
                            ac.vat_category = Some(val.to_owned());
                        }
                        "RateApplicablePercent" if parent == "CategoryTradeTax" => {
                            if ac.vat_rate_bps.is_some() { return Err("duplicate CII RateApplicablePercent in AllowanceCharge rejected".to_owned()); }
                            ac.vat_rate_bps = Some(parse_rate_bps(val)?);
                        }
                        _ => {}
                    }
                } else if in_doc {
                    match cur {
                        "ID" if parent == "ExchangedDocument" => {
                            if saw_doc_id { return Err("duplicate CII ExchangedDocument/ID rejected".to_owned()); }
                            else if val.is_empty() { return Err("empty CII ExchangedDocument/ID rejected".to_owned()); }
                            val.clone_into(&mut out.invoice_number); saw_doc_id = true;
                        }
                        "TypeCode" if parent == "ExchangedDocument" => {
                            if saw_type_code { return Err("duplicate CII ExchangedDocument/TypeCode rejected".to_owned()); }
                            out.invoice_type_code = val.parse::<u16>().map_err(|_| format!("invalid CII TypeCode '{val}'"))?;
                            saw_type_code = true;
                        }
                        "DateTimeString" if !val.is_empty() && path.iter().any(|p| p == "IssueDateTime") => out.issue_date = normalize_date_102(val),
                        _ => {}
                    }
                } else if in_seller {
                    if cur == "Name" && !val.is_empty() && out.seller_name.is_empty() { val.clone_into(&mut out.seller_name); }
                    else if cur == "ID" && !val.is_empty() && path.iter().any(|p| p == "SpecifiedTaxRegistration") && cur_scheme_id == "VA" && out.seller_vat_id.is_empty() {
                        val.clone_into(&mut out.seller_vat_id);
                    }
                } else if in_buyer {
                    if cur == "Name" && !val.is_empty() && out.buyer_name.is_empty() { val.clone_into(&mut out.buyer_name); }
                } else if path_is(&path, &["CrossIndustryInvoice", "SupplyChainTradeTransaction", "ApplicableHeaderTradeAgreement", "BuyerReference"]) {
                    if !val.is_empty() { val.clone_into(&mut out.buyer_reference); }
                } else if path_is(&path, &["CrossIndustryInvoice", "SupplyChainTradeTransaction", "ApplicableHeaderTradeSettlement", "InvoiceCurrencyCode"]) {
                    if !out.currency.is_empty() { return Err("duplicate CII InvoiceCurrencyCode rejected".to_owned()); }
                    if val.is_empty() { return Err("empty CII InvoiceCurrencyCode rejected".to_owned()); }
                    val.clone_into(&mut out.currency);
                } else if cur == "IBANID" && path.iter().any(|p| p == "PayeePartyCreditorFinancialAccount") {
                    let clean_iban = val.replace(' ', "").to_ascii_uppercase();
                    if !clean_iban.is_empty() {
                        if !out.seller_iban.is_empty() && out.seller_iban != clean_iban {
                            return Err("duplicate conflicting CII seller IBAN rejected".to_owned());
                        }
                        out.seller_iban = clean_iban;
                    }
                } else if cur == "DateTimeString" && !val.is_empty() && path.iter().any(|p| p == "DueDateDateTime") {
                    out.due_date = normalize_date_102(val);
                } else if in_summ {
                    match cur {
                        "AllowanceTotalAmount" => {
                            if mc.allow_total.is_some() { return Err("duplicate CII AllowanceTotalAmount rejected".to_owned()); }
                            mc.allow_total = Some(parse_einvoice_minor(val, "AllowanceTotalAmount")?);
                        }
                        "ChargeTotalAmount" => {
                            if mc.charge_total.is_some() { return Err("duplicate CII ChargeTotalAmount rejected".to_owned()); }
                            mc.charge_total = Some(parse_einvoice_minor(val, "ChargeTotalAmount")?);
                        }
                        "TaxBasisTotalAmount" => {
                            if mc.saw_excl { return Err("duplicate CII TaxBasisTotalAmount rejected".to_owned()); }
                            mc.saw_excl = true;
                            out.net_total_minor = parse_einvoice_minor(val, "TaxBasisTotalAmount")?;
                        }
                        "TaxTotalAmount" => {
                            if mc.saw_tax_total { return Err("duplicate CII TaxTotalAmount rejected".to_owned()); }
                            out.vat_total_minor = parse_einvoice_minor(val, "TaxTotalAmount")?; mc.saw_tax_total = true;
                        }
                        "GrandTotalAmount" => {
                            if mc.tax_incl.is_some() { return Err("duplicate CII GrandTotalAmount rejected".to_owned()); }
                            let v = parse_einvoice_minor(val, "GrandTotalAmount")?;
                            mc.tax_incl = Some(v); out.gross_total_minor = v;
                        }
                        "TotalPrepaidAmount" => {
                            if mc.prepaid.is_some() { return Err("duplicate CII TotalPrepaidAmount rejected".to_owned()); }
                            mc.prepaid = Some(parse_einvoice_minor(val, "TotalPrepaidAmount")?);
                        }
                        "RoundingAmount" => {
                            if mc.rounding.is_some() { return Err("duplicate CII RoundingAmount rejected".to_owned()); }
                            mc.rounding = Some(parse_signed_minor(val, "RoundingAmount")?);
                        }
                        "DuePayableAmount" => {
                            if mc.payable.is_some() { return Err("duplicate CII DuePayableAmount rejected".to_owned()); }
                            mc.payable = Some(parse_einvoice_minor(val, "DuePayableAmount")?);
                        }
                        _ => {}
                    }
                }
                let end_tag = local_name(e.name().as_ref());
                if end_tag == "IncludedSupplyChainTradeLineItem" && path.len() == 3 && let Some((ln, hr, ha, _)) = cur_line.take() {
                    out.lines.push(finalize_einvoice_line(ln, hr, ha)?);
                } else if end_tag == "SpecifiedTradeAllowanceCharge" && cur_line.is_none() && path.len() == 4 && let Some(ac) = cur_doc_ac.take() {
                    doc_ac.push(finalize_doc_ac(&ac)?);
                }
                let _ = path.pop();
                cur_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("malformed CII XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if !path.is_empty() || cur_line.is_some() || cur_doc_ac.is_some() { return Err("truncated CII e-invoice XML: unclosed element(s) at EOF".to_owned()); }
    if root_count != 1 { return Err("CII e-invoice XML missing root element".to_owned()); }
    if out.invoice_number.is_empty() { return Err("CII e-invoice missing BT-1 invoice number (<ram:ID>)".to_owned()); }
    validate_parsed_einvoice(&out, &doc_ac, &mc)?;
    out.doc_allowances_charges = doc_ac;
    Ok(out)
}

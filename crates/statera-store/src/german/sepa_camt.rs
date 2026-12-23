//! Namespace-safe `quick-xml` `CAMT.053`/`054` parser (`BOOK` vs `PDNG` strict filtering),
//! multi-transaction ISO 20022 SEPA Credit Transfer `pain.001.001.09` & Direct Debit
//! `pain.008.001.08` generators, plus `sepa_mandates` & `standing_orders` persistence.

use std::fmt::Write as _;

use chrono::Utc;
use quick_xml::Reader;
use quick_xml::events::Event;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::{format_eur, xml_escape};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Camt053Entry {
    pub bank_tx_id: String,
    pub amount_minor: MinorUnits,
    pub is_credit: bool,
    pub booking_date: String,
    pub remittance_info: String,
}

pub fn parse_decimal_minor(s: &str) -> Option<MinorUnits> {
    let raw = s.trim();
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',') {
        return None;
    }
    if raw.bytes().filter(|&b| b == b'.' || b == b',').count() > 1 {
        return None;
    }
    let cleaned = raw.replace(',', ".");
    if let Some((whole, frac)) = cleaned.split_once('.') {
        if whole.is_empty() || frac.is_empty() || frac.len() > 2 || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let w: u64 = whole.parse().ok()?;
        let f: u64 = match frac.len() { 1 => frac.parse::<u64>().ok()? * 10, _ => frac.parse().ok()? };
        w.checked_mul(100)?.checked_add(f)
    } else {
        cleaned.parse::<u64>().ok()?.checked_mul(100)
    }
}

fn local_name_str(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_owned()
}

/// Namespace-safe `quick-xml` parser for ISO 20022 `camt.053` and `camt.054` bank statements.
///
/// - Handles arbitrary XML namespace prefixes (e.g. `camt:Ntry` or default namespace).
/// - Strictly imports only booked (`BOOK`) entries; skips `<Sts>PDNG</Sts>` / `<Sts><Cd>PDNG</Cd></Sts>` and missing/non-booked statuses.
pub fn parse_camt053_entries(xml: &str) -> Result<Vec<Camt053Entry>, String> {
    const CAMT_LEAVES: &[&str] = &["Amt", "CdtDbtInd", "Cd", "Prtry", "AcctSvcrRef", "EndToEndId", "Dt", "DtTm", "Ustrd", "Nm"];
    let mut reader = Reader::from_str(xml);
    let (mut buf, mut entries, mut path, mut cur_text) = (Vec::new(), Vec::new(), Vec::<String>::new(), String::new());
    let mut fallback_counts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut in_ntry = false;

    let (mut amt_minor, mut amt_ok, mut amt_entry_seen, mut amt_err, mut amt_ccy_eur) = (0_u64, false, false, false, false);
    let (mut is_credit, mut cdt_dbt_seen, mut ccy_non_eur) = (false, false, false);
    let (mut sts_elem_seen, mut sts_had_text, mut sts_had_child, mut sts_val_set) = (false, false, false, false);
    let (mut status, mut acct_svcr_ref, mut end_to_end_id, mut booking_date) = (String::new(), String::new(), String::new(), String::new());
    let mut remittance_parts: Vec<String> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_) | Event::PI(_) | Event::Comment(_) | Event::CData(_)) => {
                return Err("CAMT.053 XML forbids DOCTYPE, PI, comments, and CDATA".to_owned());
            }
            Ok(Event::Empty(e)) => {
                let etag = local_name_str(e.name().as_ref());
                if path.last().is_some_and(|p| CAMT_LEAVES.contains(&p.as_str()) || p == "Sts")
                    || (in_ntry && matches!(etag.as_str(), "Amt" | "CdtDbtInd" | "Sts" | "Cd" | "Prtry"))
                {
                    return Err(format!("CAMT.053 XML forbids empty or nested leaf element <{etag}/>"));
                }
            }
            Ok(Event::Start(e)) => {
                if path.last().is_some_and(|p| CAMT_LEAVES.contains(&p.as_str())) {
                    return Err(format!("CAMT.053 XML forbids nested child inside leaf <{}>", path.last().map_or("", String::as_str)));
                }
                let tag = local_name_str(e.name().as_ref());
                if in_ntry && path.last().map(String::as_str) == Some("Sts") && path.len() >= 2 && path[path.len() - 2] == "Ntry" {
                    if sts_had_text || !cur_text.trim().is_empty() { return Err("mixed text and child element inside CAMT.053 <Sts> rejected".to_owned()); }
                    if sts_had_child { return Err("multiple child elements inside CAMT.053 <Sts> rejected".to_owned()); }
                    if !matches!(tag.as_str(), "Cd" | "Prtry") { return Err(format!("unsupported child <{tag}> inside CAMT.053 <Sts> rejected")); }
                    sts_had_child = true;
                }
                cur_text.clear();
                if tag == "Ntry" {
                    if in_ntry { return Err("nested CAMT.053 <Ntry> rejected".to_owned()); }
                    in_ntry = true;
                    amt_minor = 0; amt_ok = false; amt_entry_seen = false; amt_err = false; amt_ccy_eur = false;
                    is_credit = false; cdt_dbt_seen = false; ccy_non_eur = false;
                    sts_elem_seen = false; sts_had_text = false; sts_had_child = false; sts_val_set = false;
                    status.clear(); acct_svcr_ref.clear(); end_to_end_id.clear(); booking_date.clear(); remittance_parts.clear();
                } else if in_ntry && tag == "Sts" && path.last().map(String::as_str) == Some("Ntry") {
                    if sts_elem_seen { return Err("duplicate CAMT.053 <Ntry>/<Sts> rejected".to_owned()); }
                    sts_elem_seen = true; sts_had_text = false; sts_had_child = false;
                } else if in_ntry && tag == "Amt" {
                    let is_entry_amt = path.last().map(String::as_str) == Some("Ntry");
                    let is_tx_amt = path.last().map(String::as_str) == Some("TxDtls")
                        || (path.last().map(String::as_str) == Some("TxAmt") && path.len() >= 2 && path[path.len() - 2] == "AmtDtls");
                    if is_entry_amt && amt_entry_seen { return Err("duplicate entry-level CAMT.053 <Ntry>/<Amt> rejected".to_owned()); }
                    if is_entry_amt || is_tx_amt {
                        let (mut saw_ccy, mut exact_eur) = (false, false);
                        for attr in e.attributes() {
                            let attr = attr.map_err(|ae| format!("malformed CAMT.053 <Amt> attribute: {ae}"))?;
                            if local_name_str(attr.key.as_ref()) == "Ccy" {
                                if attr.key.as_ref() != b"Ccy" { return Err("prefixed Ccy attribute forbidden on CAMT.053 <Amt>".to_owned()); }
                                if saw_ccy { return Err("duplicate Ccy attribute on CAMT.053 <Amt>".to_owned()); }
                                let val = attr.unescape_value().map_err(|ae| format!("malformed Ccy attribute: {ae}"))?;
                                saw_ccy = true;
                                if val.as_ref() == "EUR" { exact_eur = true; } else { ccy_non_eur = true; }
                            }
                        }
                        if is_entry_amt || !amt_ok { amt_ccy_eur = saw_ccy && exact_eur; }
                    }
                }
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                let u = t.unescape().map_err(|e| format!("malformed CAMT.053 XML entity: {e}"))?;
                if in_ntry {
                    if path.last().map(String::as_str) == Some("Sts") && path.len() >= 2 && path[path.len() - 2] == "Ntry" && !u.trim().is_empty() {
                        if sts_had_child { return Err("mixed text and child element inside CAMT.053 <Sts> rejected".to_owned()); }
                        sts_had_text = true;
                    }
                    cur_text.push_str(&u);
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name_str(e.name().as_ref());
                if in_ntry && tag != "Ntry" {
                    let text = cur_text.trim();
                    let cur = path.last().map_or("", String::as_str);
                    let parent = path.len().checked_sub(2).and_then(|i| path.get(i)).map_or("", String::as_str);
                    let grand = path.len().checked_sub(3).and_then(|i| path.get(i)).map_or("", String::as_str);
                    match cur {
                        "Amt" if parent == "Ntry" => {
                            amt_entry_seen = true;
                            match parse_decimal_minor(text) { Some(m) => { amt_minor = m; amt_ok = true; } None => { amt_err = true; } }
                        }
                        "Amt" if parent == "TxDtls" || (parent == "TxAmt" && grand == "AmtDtls") => {
                            if !amt_entry_seen && amt_ok {
                                return Err("CAMT.053 <Ntry> has multiple nested <TxDtls>/<Amt> elements without entry-level <Ntry>/<Amt>".to_owned());
                            }
                            if !amt_ok {
                                match parse_decimal_minor(text) { Some(m) => { amt_minor = m; amt_ok = true; } None => { amt_err = true; } }
                            }
                        }
                        "CdtDbtInd" if parent == "Ntry" => {
                            if cdt_dbt_seen { return Err("duplicate CAMT.053 <Ntry>/<CdtDbtInd> rejected".to_owned()); }
                            if text.eq_ignore_ascii_case("CRDT") { is_credit = true; cdt_dbt_seen = true; }
                            else if text.eq_ignore_ascii_case("DBIT") { is_credit = false; cdt_dbt_seen = true; }
                            else { return Err(format!("invalid CAMT.053 <CdtDbtInd> '{text}'")); }
                        }
                        "Sts" if parent == "Ntry" => {
                            if sts_had_child {
                                if !text.is_empty() || sts_had_text { return Err("mixed text and child element inside CAMT.053 <Sts> rejected".to_owned()); }
                                if !sts_val_set { return Err("empty CAMT.053 <Ntry>/<Sts> child rejected".to_owned()); }
                            } else if text.is_empty() {
                                return Err("empty CAMT.053 <Ntry>/<Sts> rejected".to_owned());
                            } else {
                                text.clone_into(&mut status); sts_val_set = true;
                            }
                        }
                        "Cd" | "Prtry" if parent == "Sts" && grand == "Ntry" => {
                            if sts_val_set { return Err("duplicate CAMT.053 <Ntry>/<Sts> code rejected".to_owned()); }
                            if text.is_empty() { return Err("empty CAMT.053 <Ntry>/<Sts> code rejected".to_owned()); }
                            text.clone_into(&mut status); sts_val_set = true;
                        }
                        "AcctSvcrRef" if acct_svcr_ref.is_empty() && !text.is_empty() => text.clone_into(&mut acct_svcr_ref),
                        "EndToEndId" if end_to_end_id.is_empty() && !text.is_empty() && !text.eq_ignore_ascii_case("NOTPROVIDED") => text.clone_into(&mut end_to_end_id),
                        "Dt" if (parent == "BookgDt" || (booking_date.is_empty() && parent == "ValDt")) && !text.is_empty() => text.clone_into(&mut booking_date),
                        "DtTm" if parent == "BookgDt" && booking_date.is_empty() && !text.is_empty() => { booking_date = crate::slice9::rfc3339_to_berlin_date(text); }
                        "Ustrd" if !text.is_empty() => remittance_parts.push(text.to_owned()),
                        "Nm" if path.iter().any(|p| p == "RltdPties") && !text.is_empty() && !remittance_parts.iter().any(|r| r == text) => {
                            remittance_parts.insert(0, text.to_owned());
                        }
                        _ => {}
                    }
                }
                if tag == "Ntry" && in_ntry {
                    // Strict BOOK allowlist matching proof/FintsEbicsIdempotency.lean (admitBankLine):
                    // rejects PDNG, INFO, CANC, FUTR, PRPD, and missing-status entries.
                    let is_booked = status.eq_ignore_ascii_case("BOOK");
                    if is_booked {
                        if ccy_non_eur || !amt_ccy_eur {
                            return Err("CAMT.053 <Ntry> requires exact Ccy=\"EUR\" on <Amt> for 1:1 EUR booking".to_owned());
                        }
                        if amt_err || !amt_ok {
                            return Err("CAMT.053 <Ntry> has missing or malformed <Amt>".to_owned());
                        }
                        if !cdt_dbt_seen {
                            return Err("CAMT.053 <Ntry> missing valid <CdtDbtInd> (CRDT or DBIT)".to_owned());
                        }
                    }
                    if is_booked && amt_minor > 0 {
                        let ref_is_usable = |r: &str| -> bool {
                            !r.is_empty()
                                && !r.eq_ignore_ascii_case("NONREF")
                                && !r.eq_ignore_ascii_case("NOTPROVIDED")
                        };
                        let rem_joined = remittance_parts.join(" ");
                        let effective_date = if booking_date.is_empty() {
                            crate::slice9::berlin_today_and_hhmm().0
                        } else {
                            booking_date.clone()
                        };
                        let bank_tx_id = if ref_is_usable(&acct_svcr_ref) {
                            acct_svcr_ref.clone()
                        } else {
                            let base_fp = format!(
                                "{effective_date}|{}|{amt_minor}|{end_to_end_id}|{rem_joined}",
                                if is_credit { "CRDT" } else { "DBIT" }
                            );
                            let occ = fallback_counts.entry(base_fp.clone()).or_insert(0);
                            *occ = occ.saturating_add(1);
                            let digest = statera_pqc::sha3_256_hex(
                                format!("{base_fp}|#{occ}").as_bytes(),
                            );
                            format!("camt-sha3-{}", &digest[..24])
                        };
                        entries.push(Camt053Entry {
                            bank_tx_id,
                            amount_minor: amt_minor,
                            is_credit,
                            booking_date: effective_date,
                            remittance_info: rem_joined,
                        });
                    }
                    in_ntry = false;
                }
                let _ = path.pop();
                cur_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("malformed CAMT.053 XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if !path.is_empty() || in_ntry {
        return Err("truncated CAMT.053 XML: unclosed element(s) at EOF".to_owned());
    }
    Ok(entries)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaCreditTransfer {
    pub msg_id: String,
    pub execution_date: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: MinorUnits,
    pub remittance_info: String,
}

/// Render an ISO 20022 XSD-compliant multi-transaction SEPA Credit Transfer `pain.001.001.09` XML.
pub fn render_sepa_pain001_batch_xml(
    msg_id: &str,
    execution_date: &str,
    debtor_name: &str,
    debtor_iban: &str,
    transfers: &[SepaCreditTransfer],
) -> String {
    let nb = transfers.len();
    let total_minor: u64 = transfers.iter().fold(0_u64, |acc, t| acc.saturating_add(t.amount_minor));
    let ctrl_sum = format_eur(total_minor);
    let clean_debtor_iban = debtor_iban.replace(' ', "").to_ascii_uppercase();

    let msg_id = msg_id.trim();
    let execution_date = execution_date.trim();
    let debtor_name = debtor_name.trim();
    let cre_dt_tm = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let pmt_inf_id = super::sepa_vop::sepa_max35(msg_id, "-PMT");
    let mut xml = String::new();
    let _ = writeln!(
        xml,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09\">\n\
  <CstmrCdtTrfInitn>\n\
    <GrpHdr>\n\
      <MsgId>{}</MsgId>\n\
      <CreDtTm>{cre_dt_tm}</CreDtTm>\n\
      <NbOfTxs>{nb}</NbOfTxs>\n\
      <CtrlSum>{ctrl_sum}</CtrlSum>\n\
      <InitgPty><Nm>{}</Nm></InitgPty>\n\
    </GrpHdr>\n\
    <PmtInf>\n\
      <PmtInfId>{}</PmtInfId>\n\
      <PmtMtd>TRF</PmtMtd>\n\
      <BtchBookg>true</BtchBookg>\n\
      <NbOfTxs>{nb}</NbOfTxs>\n\
      <CtrlSum>{ctrl_sum}</CtrlSum>\n\
      <PmtTpInf><SvcLvl><Cd>SEPA</Cd></SvcLvl></PmtTpInf>\n\
      <ReqdExctnDt><Dt>{}</Dt></ReqdExctnDt>\n\
      <Dbtr><Nm>{}</Nm></Dbtr>\n\
      <DbtrAcct><Id><IBAN>{}</IBAN></Id></DbtrAcct>\n\
      <DbtrAgt><FinInstnId><Othr><Id>NOTPROVIDED</Id></Othr></FinInstnId></DbtrAgt>\n\
      <ChrgBr>SLEV</ChrgBr>",
        xml_escape(msg_id),
        xml_escape(debtor_name),
        xml_escape(&pmt_inf_id),
        xml_escape(execution_date),
        xml_escape(debtor_name),
        xml_escape(&clean_debtor_iban),
    );
    for (idx, tx) in transfers.iter().enumerate() {
        let amt = format_eur(tx.amount_minor);
        let cred_iban = tx.creditor_iban.replace(' ', "").to_ascii_uppercase();
        let e2e = if tx.msg_id.trim().is_empty() {
            super::sepa_vop::sepa_max35(msg_id, &format!("-{}", idx + 1))
        } else {
            tx.msg_id.trim().to_owned()
        };
        let rmt = if tx.remittance_info.trim().is_empty() { String::new() } else { format!("\n        <RmtInf><Ustrd>{}</Ustrd></RmtInf>", xml_escape(tx.remittance_info.trim())) };
        let _ = writeln!(
            xml,
            "      <CdtTrfTxInf>\n        <PmtId><EndToEndId>{}</EndToEndId></PmtId>\n        <Amt><InstdAmt Ccy=\"EUR\">{amt}</InstdAmt></Amt>\n        <Cdtr><Nm>{}</Nm></Cdtr>\n        <CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct>{rmt}\n      </CdtTrfTxInf>",
            xml_escape(&e2e), xml_escape(tx.creditor_name.trim()), xml_escape(&cred_iban),
        );
    }
    xml.push_str("    </PmtInf>\n  </CstmrCdtTrfInitn>\n</Document>\n");
    xml
}

/// Backward-compatible single-transfer wrapper delegating to [`render_sepa_pain001_batch_xml`].
pub fn render_sepa_pain001_xml(tx: &SepaCreditTransfer) -> String {
    render_sepa_pain001_batch_xml(
        &tx.msg_id,
        &tx.execution_date,
        &tx.debtor_name,
        &tx.debtor_iban,
        std::slice::from_ref(tx),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaDirectDebitItem {
    pub end_to_end_id: String,
    pub mandate_ref: String,
    pub mandate_signed_date: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    pub amount_minor: MinorUnits,
    pub remittance_info: String,
}

/// Render an ISO 20022 SEPA Direct Debit (`pain.008.001.08`, `CORE`/`B2B`) batch XML.
#[expect(clippy::too_many_arguments, reason = "ISO 20022 pain.008 creditor batch header fields")]
pub fn render_sepa_pain008_batch_xml(
    msg_id: &str,
    collection_date: &str,
    creditor_name: &str,
    creditor_iban: &str,
    creditor_scheme_id: &str,
    scheme: &str,
    sequence_type: &str,
    debits: &[SepaDirectDebitItem],
) -> String {
    let nb = debits.len();
    let total_minor: u64 = debits.iter().fold(0_u64, |acc, d| acc.saturating_add(d.amount_minor));
    let ctrl_sum = format_eur(total_minor);
    let clean_iban = creditor_iban.replace(' ', "").to_ascii_uppercase();
    let lcl_instrm = if scheme.eq_ignore_ascii_case("B2B") { "B2B" } else { "CORE" };
    let seq_tp = match sequence_type.to_ascii_uppercase().as_str() {
        "FRST" => "FRST",
        "OOFF" => "OOFF",
        "FNAL" => "FNAL",
        _ => "RCUR",
    };

    let msg_id = msg_id.trim();
    let collection_date = collection_date.trim();
    let creditor_name = creditor_name.trim();
    let creditor_scheme_id = creditor_scheme_id.trim();
    let cre_dt_tm = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let dd_inf_id = super::sepa_vop::sepa_max35(msg_id, "-DD");
    let mut xml = String::new();
    let _ = writeln!(
        xml,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.008.001.08\">\n\
  <CstmrDrctDbtInitn>\n\
    <GrpHdr>\n\
      <MsgId>{}</MsgId>\n\
      <CreDtTm>{cre_dt_tm}</CreDtTm>\n\
      <NbOfTxs>{nb}</NbOfTxs>\n\
      <CtrlSum>{ctrl_sum}</CtrlSum>\n\
      <InitgPty><Nm>{}</Nm></InitgPty>\n\
    </GrpHdr>\n\
    <PmtInf>\n\
      <PmtInfId>{}</PmtInfId>\n\
      <PmtMtd>DD</PmtMtd>\n\
      <BtchBookg>true</BtchBookg>\n\
      <NbOfTxs>{nb}</NbOfTxs>\n\
      <CtrlSum>{ctrl_sum}</CtrlSum>\n\
      <PmtTpInf><SvcLvl><Cd>SEPA</Cd></SvcLvl><LclInstrm><Cd>{lcl_instrm}</Cd></LclInstrm><SeqTp>{seq_tp}</SeqTp></PmtTpInf>\n\
      <ReqdColltnDt>{}</ReqdColltnDt>\n\
      <Cdtr><Nm>{}</Nm></Cdtr>\n\
      <CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct>\n\
      <CdtrAgt><FinInstnId><Othr><Id>NOTPROVIDED</Id></Othr></FinInstnId></CdtrAgt>\n\
      <ChrgBr>SLEV</ChrgBr>\n\
      <CdtrSchmeId><Id><PrvtId><Othr><Id>{}</Id><SchmeNm><Prtry>SEPA</Prtry></SchmeNm></Othr></PrvtId></Id></CdtrSchmeId>",
        xml_escape(msg_id),
        xml_escape(creditor_name),
        xml_escape(&dd_inf_id),
        xml_escape(collection_date),
        xml_escape(creditor_name),
        xml_escape(&clean_iban),
        xml_escape(creditor_scheme_id),
    );
    for dd in debits {
        let amt = format_eur(dd.amount_minor);
        let deb_iban = dd.debtor_iban.replace(' ', "").to_ascii_uppercase();
        let rmt = if dd.remittance_info.trim().is_empty() { String::new() } else { format!("\n        <RmtInf><Ustrd>{}</Ustrd></RmtInf>", xml_escape(dd.remittance_info.trim())) };
        let _ = writeln!(
            xml,
            "      <DrctDbtTxInf>\n        <PmtId><EndToEndId>{}</EndToEndId></PmtId>\n        <InstdAmt Ccy=\"EUR\">{amt}</InstdAmt>\n        <DrctDbtTx><MndtRltdInf><MndtId>{}</MndtId><DtOfSgntr>{}</DtOfSgntr></MndtRltdInf></DrctDbtTx>\n        <DbtrAgt><FinInstnId><Othr><Id>NOTPROVIDED</Id></Othr></FinInstnId></DbtrAgt>\n        <Dbtr><Nm>{}</Nm></Dbtr>\n        <DbtrAcct><Id><IBAN>{}</IBAN></Id></DbtrAcct>{rmt}\n      </DrctDbtTxInf>",
            xml_escape(dd.end_to_end_id.trim()), xml_escape(dd.mandate_ref.trim()), xml_escape(dd.mandate_signed_date.trim()), xml_escape(dd.debtor_name.trim()), xml_escape(&deb_iban),
        );
    }
    xml.push_str("    </PmtInf>\n  </CstmrDrctDbtInitn>\n</Document>\n");
    xml
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaMandateRow {
    pub id: u64, pub company_id: CompanyId, pub mandate_ref: String, pub debtor_name: String,
    pub debtor_iban: String, pub scheme: String, pub sequence_type: String,
    pub signed_date: String, pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandingOrderRow {
    pub id: u64, pub company_id: CompanyId, pub creditor_name: String, pub creditor_iban: String,
    pub amount_minor: MinorUnits, pub remittance: String, pub day_of_month: u32,
    pub next_exec_date: String, pub active: bool,
}

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "SEPA mandate statutory fields")]
    pub fn upsert_sepa_mandate(
        &mut self,
        company_id: CompanyId,
        mandate_ref: &str,
        debtor_name: &str,
        debtor_iban: &str,
        scheme: &str,
        sequence_type: &str,
        signed_date: &str,
    ) -> Result<SepaMandateRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let clean_iban = super::sepa_vop::validate_sepa_iban(debtor_iban, "debtor_iban")?;
        let _ = super::sepa_vop::validate_sepa_text(mandate_ref, "mandate_ref", 35)?;
        let _ = super::sepa_vop::validate_sepa_text(debtor_name, "debtor_name", 70)?;
        let (sc, sq) = super::sepa_vop::validate_sepa_dd_scheme_seq(scheme, sequence_type)?;
        let clean_signed = super::sepa_vop::validate_sepa_iso_date(signed_date, "signed_date")?;
        self.conn_ref().execute(
            "INSERT INTO sepa_mandates (company_id, mandate_ref, debtor_name, debtor_iban, scheme, sequence_type, signed_date, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)
             ON CONFLICT(company_id, mandate_ref) DO UPDATE SET debtor_name = excluded.debtor_name, debtor_iban = excluded.debtor_iban, scheme = excluded.scheme, sequence_type = excluded.sequence_type, signed_date = excluded.signed_date, active = 1",
            params![to_i64(company_id)?, mandate_ref.trim(), debtor_name.trim(), clean_iban, sc, sq, clean_signed, now],
        )?;
        let id: i64 = self.conn_ref().query_row("SELECT id FROM sepa_mandates WHERE company_id = ?1 AND mandate_ref = ?2", params![to_i64(company_id)?, mandate_ref.trim()], |r| r.get(0))?;
        Ok(SepaMandateRow { id: to_u64(id)?, company_id, mandate_ref: mandate_ref.trim().to_owned(), debtor_name: debtor_name.trim().to_owned(), debtor_iban: clean_iban, scheme: sc, sequence_type: sq, signed_date: clean_signed, active: true })
    }

    #[expect(clippy::too_many_arguments, reason = "SEPA standing order statutory fields")]
    pub fn create_standing_order(&mut self, company_id: CompanyId, creditor_name: &str, creditor_iban: &str, amount_minor: MinorUnits, remittance: &str, day_of_month: u32, next_exec_date: &str) -> Result<StandingOrderRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let clean_iban = super::sepa_vop::validate_sepa_iban(creditor_iban, "creditor_iban")?;
        let _ = super::sepa_vop::validate_sepa_text(creditor_name, "creditor_name", 70)?;
        if !remittance.trim().is_empty() { let _ = super::sepa_vop::validate_sepa_text(remittance, "remittance", 140)?; }
        let clean_next = super::sepa_vop::validate_sepa_iso_date(next_exec_date, "next_exec_date")?;
        if amount_minor == 0 { return Err(StoreError::Integrity("standing order amount_minor must be > 0".to_owned())); }
        if !(1..=28).contains(&day_of_month) { return Err(StoreError::Integrity(format!("standing order day_of_month must be 1..=28 (got {day_of_month})"))); }
        self.conn_ref().execute(
            "INSERT INTO standing_orders (company_id, creditor_name, creditor_iban, amount_minor, remittance, day_of_month, next_exec_date, active, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
            params![to_i64(company_id)?, creditor_name.trim(), clean_iban, to_i64(amount_minor)?, remittance.trim(), i64::from(day_of_month), clean_next, now],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(StandingOrderRow { id, company_id, creditor_name: creditor_name.trim().to_owned(), creditor_iban: clean_iban, amount_minor, remittance: remittance.trim().to_owned(), day_of_month, next_exec_date: clean_next, active: true })
    }

    pub fn list_sepa_mandates(&self, company_id: CompanyId) -> Result<Vec<SepaMandateRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare("SELECT id, mandate_ref, debtor_name, debtor_iban, scheme, sequence_type, signed_date, active FROM sepa_mandates WHERE company_id = ?1 AND active = 1 ORDER BY id ASC")?;
        stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok(SepaMandateRow { id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0), company_id, mandate_ref: r.get(1)?, debtor_name: r.get(2)?, debtor_iban: r.get(3)?, scheme: r.get(4)?, sequence_type: r.get(5)?, signed_date: r.get(6)?, active: r.get::<_, i64>(7)? != 0 })
        })?.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }
}

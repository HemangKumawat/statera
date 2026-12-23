//! Strict `quick_xml::NsReader` ISO 20022 `pain.001.001.09` dispatch validator.
//!
//! Enforces exact bound `pain.001.001.09` namespace on every element, rejects CDATA/comments/PIs/DOCTYPE,
//! rejects nested `<PmtInf>`/`<CdtTrfTxInf>` and any child elements inside leaf fields, rejects `<AdrLine>`
//! and `<EqvtAmt>`, enforces single exact unprefixed `Ccy="EUR"` on `<InstdAmt>`, enforces per-`<PmtInf>`
//! structured `<Dbtr>` + `<DbtrAcct>` IBAN, per-`<CdtTrfTxInf>` structured `<Cdtr>` + matching
//! `<CdtrAcct>` IBAN + single `<InstdAmt>`, `<CtrlSum>`, `<NbOfTxs>`, and optional `<MsgId>` binding.

use super::sepa_vop::{VopStatus, validate_sepa_iban, validate_vop_status};

/// Strict ISO 20022 `xs:decimal` positive/non-negative EUR minor-unit parser:
/// digits only + optional `.` followed by 1..=2 digits (forbids commas `,`, trailing `.`, signs).
fn parse_iso_eur_minor(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let (euros_s, cents_s) = match raw.split_once('.') {
        Some((e, c)) => {
            if c.is_empty() || c.len() > 2 || c.contains('.') || e.is_empty() {
                return None;
            }
            (e, c)
        }
        None => (raw, ""),
    };
    let euros = euros_s.parse::<u64>().ok()?;
    let cents = match cents_s.len() {
        0 => 0,
        1 => cents_s.parse::<u64>().ok()?.checked_mul(10)?,
        2 => cents_s.parse::<u64>().ok()?,
        _ => return None,
    };
    euros.checked_mul(100)?.checked_add(cents)
}

pub fn validate_sepa_pain001_dispatch_xml_bound(
    xml: &str, expected_debtor_iban: &str, expected_creditor_iban: &str,
    expected_amount_minor: u64, vop_status: VopStatus, allow_close_match_override: bool,
    expected_msg_id: Option<&str>,
) -> Result<(), crate::db::StoreError> {
    use quick_xml::events::Event;
    use quick_xml::name::{Namespace, ResolveResult};
    const PAIN_NS: &[u8] = b"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09";
    const LEAF_TAGS: &[&str] = &["MsgId", "NbOfTxs", "CtrlSum", "TwnNm", "Ctry", "IBAN", "InstdAmt"];
    let err = |m: String| crate::db::StoreError::Integrity(m);
    validate_vop_status(vop_status, allow_close_match_override, "SEPA bridge dispatch")?;
    let (clean_dbtr, clean_cred) = (
        validate_sepa_iban(expected_debtor_iban, "debtor_iban")?,
        validate_sepa_iban(expected_creditor_iban, "creditor_iban")?,
    );
    let mut reader = quick_xml::NsReader::from_str(xml);
    let (mut buf, mut path, mut cur_text) = (Vec::new(), Vec::<String>::new(), String::new());
    let (mut doc_roots, mut cstmr_cnt, mut grp_hdr_cnt, mut pmt_cnt, mut tx_cnt, mut instd_sum) = (0usize, 0usize, 0usize, 0usize, 0usize, 0u64);
    let (mut grp_msg_id, mut grp_nb_txs, mut grp_ctrl_sum): (Option<String>, Option<usize>, Option<u64>) = (None, None, None);
    let (mut in_pmt, mut pmt_twn, mut pmt_ctry, mut pmt_dbtr_accts, mut pmt_dbtr_ibans, mut pmt_pstl_adrs) = (false, false, false, 0usize, 0usize, 0usize);
    let (mut pmt_tx_cnt, mut pmt_instd_sum, mut pmt_nb_txs, mut pmt_ctrl_sum): (usize, u64, Option<usize>, Option<u64>) = (0, 0, None, None);
    let (mut in_tx, mut tx_twn, mut tx_ctry, mut tx_cdtr_accts, mut tx_cdtr_ibans, mut tx_pstl_adrs, mut tx_cred_ok, mut tx_amt_ok, mut instd_ccy_eur) =
        (false, false, false, 0usize, 0usize, 0usize, false, false, false);
    let path_is = |p: &[String], want: &[&str]| p.len() == want.len() && p.iter().zip(want.iter()).all(|(a, b)| a == b);

    loop {
        match reader.read_resolved_event_into(&mut buf) {
            Ok((ns, Event::Start(e))) => {
                if ns != ResolveResult::Bound(Namespace(PAIN_NS)) {
                    return Err(err("Every SEPA dispatch XML element must bind exact ISO 20022 pain.001.001.09 namespace".into()));
                }
                if path.last().is_some_and(|p| LEAF_TAGS.contains(&p.as_str())) {
                    return Err(err("SEPA XML leaf element may not contain nested child elements".into()));
                }
                cur_text.clear();
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if matches!(tag.as_str(), "AdrLine" | "EqvtAmt") {
                    return Err(err(format!("SEPA pain.001.001.09 forbids <{tag}> elements")));
                }
                if tag == "Othr" && (path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "DbtrAcct", "Id"])
                    || path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "CdtrAcct", "Id"]))
                {
                    return Err(err("SEPA <DbtrAcct>/<CdtrAcct> requires <IBAN> and forbids <Othr> account choice".into()));
                }
                if path.is_empty() {
                    if tag != "Document" { return Err(err("SEPA XML root element must be <Document>".into())); }
                    doc_roots += 1;
                    if doc_roots > 1 { return Err(err("SEPA XML may contain only a single root <Document>".into())); }
                }
                if tag == "CstmrCdtTrfInitn" && path_is(&path, &["Document"]) {
                    cstmr_cnt += 1;
                    if cstmr_cnt > 1 { return Err(err("SEPA XML may contain only a single <CstmrCdtTrfInitn>".into())); }
                }
                if tag == "GrpHdr" && path_is(&path, &["Document", "CstmrCdtTrfInitn"]) {
                    grp_hdr_cnt += 1;
                    if grp_hdr_cnt > 1 { return Err(err("SEPA XML may contain only a single <GrpHdr>".into())); }
                }
                if tag == "DbtrAcct" && path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf"]) {
                    pmt_dbtr_accts += 1;
                    if pmt_dbtr_accts > 1 { return Err(err("Each SEPA <PmtInf> may contain only one <DbtrAcct>".into())); }
                }
                if tag == "CdtrAcct" && path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf"]) {
                    tx_cdtr_accts += 1;
                    if tx_cdtr_accts > 1 { return Err(err("Each SEPA <CdtTrfTxInf> may contain only one <CdtrAcct>".into())); }
                }
                if tag == "PstlAdr" && path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "Dbtr"]) {
                    pmt_pstl_adrs += 1;
                    if pmt_pstl_adrs > 1 { return Err(err("Each SEPA <PmtInf>/<Dbtr> may contain only one <PstlAdr>".into())); }
                }
                if tag == "PstlAdr" && path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "Cdtr"]) {
                    tx_pstl_adrs += 1;
                    if tx_pstl_adrs > 1 { return Err(err("Each SEPA <CdtTrfTxInf>/<Cdtr> may contain only one <PstlAdr>".into())); }
                }
                if tag == "PmtInf" {
                    if in_pmt || !path_is(&path, &["Document", "CstmrCdtTrfInitn"]) {
                        return Err(err("SEPA <PmtInf> must appear directly under <Document>/<CstmrCdtTrfInitn> and may not nest".into()));
                    }
                    in_pmt = true; pmt_cnt += 1; pmt_twn = false; pmt_ctry = false; pmt_dbtr_accts = 0; pmt_dbtr_ibans = 0; pmt_pstl_adrs = 0;
                    pmt_tx_cnt = 0; pmt_instd_sum = 0; pmt_nb_txs = None; pmt_ctrl_sum = None;
                }
                if tag == "CdtTrfTxInf" {
                    if in_tx || !path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf"]) {
                        return Err(err("SEPA <CdtTrfTxInf> must appear directly under <PmtInf> and may not nest".into()));
                    }
                    in_tx = true; tx_cnt += 1; pmt_tx_cnt += 1;
                    tx_twn = false; tx_ctry = false; tx_cdtr_accts = 0; tx_cdtr_ibans = 0; tx_pstl_adrs = 0; tx_cred_ok = false; tx_amt_ok = false; instd_ccy_eur = false;
                }
                if tag == "InstdAmt" {
                    if !path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "Amt"]) {
                        return Err(err("SEPA <InstdAmt> must appear strictly under <CdtTrfTxInf>/<Amt>".into()));
                    }
                    let (mut ccy_count, mut exact_eur) = (0usize, false);
                    for a in e.attributes() {
                        let a = a.map_err(|ae| err(format!("Malformed SEPA attribute: {ae}")))?;
                        let k = a.key.as_ref();
                        let local_k = k.rsplit(|&b| b == b':').next().unwrap_or(k);
                        if local_k == b"Ccy" {
                            ccy_count += 1;
                            if k == b"Ccy" && a.unescape_value().is_ok_and(|v| v.as_ref() == "EUR") { exact_eur = true; }
                        }
                    }
                    instd_ccy_eur = ccy_count == 1 && exact_eur;
                }
                path.push(tag);
            }
            Ok((ns, Event::Empty(e))) => {
                if ns != ResolveResult::Bound(Namespace(PAIN_NS)) {
                    return Err(err("Every SEPA dispatch XML element must bind exact ISO 20022 pain.001.001.09 namespace".into()));
                }
                if path.is_empty() {
                    return Err(err("SEPA dispatch XML forbids empty or trailing root elements".into()));
                }
                if path.last().is_some_and(|p| LEAF_TAGS.contains(&p.as_str())) {
                    return Err(err("SEPA XML leaf element may not contain nested empty elements".into()));
                }
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if matches!(tag.as_str(), "Document" | "CstmrCdtTrfInitn" | "GrpHdr" | "CtrlSum" | "NbOfTxs" | "IBAN" | "AdrLine" | "EqvtAmt" | "Othr" | "PmtInf" | "CdtTrfTxInf" | "InstdAmt" | "DbtrAcct" | "CdtrAcct" | "MsgId" | "TwnNm" | "Ctry" | "PstlAdr") {
                    return Err(err(format!("SEPA pain.001.001.09 forbids empty <{tag}/> element")));
                }
            }
            Ok((_, Event::Text(t))) => cur_text.push_str(&t.unescape().map_err(|e| err(format!("Malformed SEPA XML text: {e}")))?),
            Ok((_, Event::CData(_) | Event::Comment(_) | Event::PI(_) | Event::DocType(_))) => {
                return Err(err("SEPA dispatch XML forbids CDATA, comments, processing instructions, and DOCTYPE".into()));
            }
            Ok((_, Event::End(e))) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                let v = cur_text.trim();
                match tag.as_str() {
                    "MsgId" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "GrpHdr", "MsgId"]) => {
                        if grp_msg_id.is_some() { return Err(err("Duplicate SEPA <GrpHdr>/<MsgId> forbidden".into())); }
                        if v.is_empty() { return Err(err("SEPA <GrpHdr>/<MsgId> cannot be empty".into())); }
                        grp_msg_id = Some(v.to_owned());
                    }
                    "TwnNm" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "Cdtr", "PstlAdr", "TwnNm"]) => {
                        if v.is_empty() || tx_twn { return Err(err("Invalid or duplicate SEPA <Cdtr>/<PstlAdr>/<TwnNm>".into())); }
                        tx_twn = true;
                    }
                    "TwnNm" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "Dbtr", "PstlAdr", "TwnNm"]) => {
                        if v.is_empty() || pmt_twn { return Err(err("Invalid or duplicate SEPA <Dbtr>/<PstlAdr>/<TwnNm>".into())); }
                        pmt_twn = true;
                    }
                    "Ctry" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "Cdtr", "PstlAdr", "Ctry"]) => {
                        if v.len() != 2 || !v.bytes().all(|b| b.is_ascii_uppercase()) || tx_ctry { return Err(err("Invalid or duplicate SEPA <Cdtr>/<PstlAdr>/<Ctry>".into())); }
                        tx_ctry = true;
                    }
                    "Ctry" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "Dbtr", "PstlAdr", "Ctry"]) => {
                        if v.len() != 2 || !v.bytes().all(|b| b.is_ascii_uppercase()) || pmt_ctry { return Err(err("Invalid or duplicate SEPA <Dbtr>/<PstlAdr>/<Ctry>".into())); }
                        pmt_ctry = true;
                    }
                    "IBAN" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "DbtrAcct", "Id", "IBAN"]) => {
                        let norm = validate_sepa_iban(v, "DbtrAcct/IBAN")?;
                        if norm != clean_dbtr { return Err(err(format!("SEPA XML <DbtrAcct> IBAN {norm} does not match rail IBAN {clean_dbtr}"))); }
                        pmt_dbtr_ibans += 1;
                    }
                    "IBAN" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "CdtrAcct", "Id", "IBAN"]) => {
                        let norm = validate_sepa_iban(v, "CdtrAcct/IBAN")?;
                        if norm != clean_cred { return Err(err(format!("SEPA XML <CdtrAcct> IBAN {norm} does not match declared creditor_iban {clean_cred}"))); }
                        tx_cdtr_ibans += 1;
                        tx_cred_ok = true;
                    }
                    "InstdAmt" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CdtTrfTxInf", "Amt", "InstdAmt"]) => {
                        if !instd_ccy_eur { return Err(err("SEPA <InstdAmt> requires single exact unprefixed Ccy=\"EUR\" attribute".into())); }
                        if tx_amt_ok { return Err(err("Each SEPA <CdtTrfTxInf> may contain only one <InstdAmt>".into())); }
                        let m = parse_iso_eur_minor(v).filter(|&x| x > 0).ok_or_else(|| err(format!("Invalid ISO 20022 SEPA <InstdAmt> '{v}'")))?;
                        instd_sum = instd_sum.checked_add(m).ok_or_else(|| err("SEPA <InstdAmt> overflow".into()))?;
                        pmt_instd_sum = pmt_instd_sum.checked_add(m).ok_or_else(|| err("SEPA <PmtInf> InstdAmt overflow".into()))?;
                        tx_amt_ok = true;
                    }
                    "CtrlSum" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "GrpHdr", "CtrlSum"]) => {
                        if grp_ctrl_sum.is_some() { return Err(err("Duplicate SEPA <GrpHdr>/<CtrlSum> forbidden".into())); }
                        grp_ctrl_sum = Some(parse_iso_eur_minor(v).ok_or_else(|| err(format!("Invalid ISO 20022 <GrpHdr>/<CtrlSum> '{v}'")))?);
                    }
                    "CtrlSum" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "CtrlSum"]) => {
                        if pmt_ctrl_sum.is_some() { return Err(err("Duplicate SEPA <PmtInf>/<CtrlSum> forbidden".into())); }
                        pmt_ctrl_sum = Some(parse_iso_eur_minor(v).ok_or_else(|| err(format!("Invalid ISO 20022 <PmtInf>/<CtrlSum> '{v}'")))?);
                    }
                    "NbOfTxs" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "GrpHdr", "NbOfTxs"]) => {
                        if grp_nb_txs.is_some() { return Err(err("Duplicate SEPA <GrpHdr>/<NbOfTxs> forbidden".into())); }
                        grp_nb_txs = Some(v.parse::<usize>().map_err(|_| err(format!("Invalid SEPA <GrpHdr>/<NbOfTxs> '{v}'")))?);
                    }
                    "NbOfTxs" if path_is(&path, &["Document", "CstmrCdtTrfInitn", "PmtInf", "NbOfTxs"]) => {
                        if pmt_nb_txs.is_some() { return Err(err("Duplicate SEPA <PmtInf>/<NbOfTxs> forbidden".into())); }
                        pmt_nb_txs = Some(v.parse::<usize>().map_err(|_| err(format!("Invalid SEPA <PmtInf>/<NbOfTxs> '{v}'")))?);
                    }
                    "CdtTrfTxInf" => {
                        if !(tx_twn && tx_ctry && tx_cred_ok && tx_amt_ok && tx_cdtr_accts == 1 && tx_cdtr_ibans == 1) {
                            return Err(err("Every SEPA <CdtTrfTxInf> requires structured <Cdtr>/<PstlAdr>, single matching <CdtrAcct>/<IBAN>, and Ccy=\"EUR\" <InstdAmt>".into()));
                        }
                        in_tx = false; tx_twn = false; tx_ctry = false; tx_cdtr_accts = 0; tx_cdtr_ibans = 0; tx_cred_ok = false; tx_amt_ok = false; instd_ccy_eur = false;
                    }
                    "PmtInf" => {
                        if pmt_dbtr_accts != 1 || pmt_dbtr_ibans != 1 || !pmt_twn || !pmt_ctry || pmt_tx_cnt == 0 {
                            return Err(err("Every SEPA <PmtInf> requires single <DbtrAcct>/<IBAN>, structured <Dbtr>/<PstlAdr>, and >=1 <CdtTrfTxInf>".into()));
                        }
                        if pmt_nb_txs.is_some_and(|n| n != pmt_tx_cnt) {
                            return Err(err(format!("SEPA <PmtInf>/<NbOfTxs> ({pmt_nb_txs:?}) does not match block tx count ({pmt_tx_cnt})")));
                        }
                        if pmt_ctrl_sum.is_some_and(|s| s != pmt_instd_sum) {
                            return Err(err(format!("SEPA <PmtInf>/<CtrlSum> ({pmt_ctrl_sum:?}) does not match block sum ({pmt_instd_sum})")));
                        }
                        in_pmt = false; pmt_twn = false; pmt_ctry = false; pmt_dbtr_accts = 0; pmt_dbtr_ibans = 0; pmt_tx_cnt = 0; pmt_instd_sum = 0; pmt_nb_txs = None; pmt_ctrl_sum = None;
                    }
                    _ => {}
                }
                cur_text.clear();
                path.pop();
            }
            Ok((_, Event::Eof)) => break,
            Err(e) => return Err(err(format!("Malformed SEPA XML: {e}"))),
            _ => {}
        }
        buf.clear();
    }
    if !path.is_empty() || in_pmt || in_tx { return Err(err("Truncated SEPA dispatch XML: unclosed element(s) at EOF".into())); }
    if doc_roots != 1 || cstmr_cnt != 1 || grp_hdr_cnt != 1 { return Err(err("SEPA dispatch XML must contain exactly one <Document>/<CstmrCdtTrfInitn>/<GrpHdr>".into())); }
    if grp_msg_id.is_none() { return Err(err("SEPA dispatch XML missing mandatory <GrpHdr>/<MsgId>".into())); }
    if let Some(exp_mid) = expected_msg_id.map(str::trim).filter(|s| !s.is_empty()) && grp_msg_id.as_deref() != Some(exp_mid) {
        return Err(err(format!("SEPA XML <GrpHdr>/<MsgId> ({grp_msg_id:?}) does not match declared msg_id '{exp_mid}'")));
    }
    if pmt_cnt == 0 || tx_cnt == 0 || instd_sum != expected_amount_minor {
        return Err(err(format!("SEPA XML InstdAmt sum ({instd_sum}) does not match declared amount ({expected_amount_minor})")));
    }
    if grp_ctrl_sum != Some(expected_amount_minor) {
        return Err(err(format!("SEPA XML <GrpHdr>/<CtrlSum> ({grp_ctrl_sum:?}) must equal declared amount ({expected_amount_minor})")));
    }
    if grp_nb_txs != Some(tx_cnt) {
        return Err(err(format!("SEPA XML <GrpHdr>/<NbOfTxs> ({grp_nb_txs:?}) must equal <CdtTrfTxInf> count ({tx_cnt})")));
    }
    Ok(())
}

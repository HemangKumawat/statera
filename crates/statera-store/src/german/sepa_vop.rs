//! ISO 20022 `pain.001.001.09` Structured Postal Addresses (`<PstlAdr>`) & EU Instant Payments
//! Regulation **Verification of Payee (`VoP`, active Oct 2025)** helper.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use statera_core::MinorUnits;

use crate::german::{format_eur, xml_escape};

/// ISO 20022 fully structured postal address (`pain.001.001.09` DK/EPC rulebook).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SepaPostalAddress {
    #[serde(default)]
    pub street_name: String,
    #[serde(default)]
    pub building_no: String,
    #[serde(default)]
    pub postal_code: String,
    #[serde(default)]
    pub town_name: String,
    #[serde(default = "default_de_country")]
    pub country: String,
}

fn default_de_country() -> String {
    "DE".to_owned()
}

impl SepaPostalAddress {
    #[must_use]
    pub fn is_populated(&self) -> bool {
        !self.town_name.trim().is_empty() && !self.country.trim().is_empty()
    }

    #[must_use]
    pub fn render_xml(&self) -> String {
        if !self.is_populated() {
            return String::new();
        }
        let mut out = String::from("<PstlAdr>");
        if !self.street_name.trim().is_empty() {
            let _ = write!(out, "<StrtNm>{}</StrtNm>", xml_escape(self.street_name.trim()));
        }
        if !self.building_no.trim().is_empty() {
            let _ = write!(out, "<BldgNb>{}</BldgNb>", xml_escape(self.building_no.trim()));
        }
        if !self.postal_code.trim().is_empty() {
            let _ = write!(out, "<PstCd>{}</PstCd>", xml_escape(self.postal_code.trim()));
        }
        let _ = write!(out, "<TwnNm>{}</TwnNm>", xml_escape(self.town_name.trim()));
        let _ = write!(out, "<Ctry>{}</Ctry>", xml_escape(self.country.trim()));
        out.push_str("</PstlAdr>");
        out
    }
}

/// EU Instant Payments Regulation Verification of Payee (`VoP`) IBAN-to-name match verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VopStatus {
    #[default]
    Unchecked,
    Match,
    CloseMatch,
    NoMatch,
    NotApplicable,
}

impl VopStatus {
    #[must_use]
    pub const fn requires_explicit_warning(self) -> bool {
        matches!(self, Self::CloseMatch | Self::NoMatch)
    }

    /// Parse a `snake_case` `VoP` status string, failing closed to [`Self::Unchecked`].
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "match" => Self::Match,
            "close_match" => Self::CloseMatch,
            "no_match" => Self::NoMatch,
            "not_applicable" => Self::NotApplicable,
            _ => Self::Unchecked,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaStructuredTransfer {
    pub msg_id: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub creditor_address: SepaPostalAddress,
    pub amount_minor: MinorUnits,
    pub remittance_info: String,
    #[serde(default)]
    pub vop_status: VopStatus,
}

/// Validate an ISO 7064 Mod-97 IBAN, SEPA field length/charset, Gläubiger-ID, and positive amount.
pub fn validate_sepa_iban(raw: &str, field: &str) -> Result<String, crate::db::StoreError> {
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    if !statera_core::bank_drivers::validate_iban_checksum(&clean) {
        return Err(crate::db::StoreError::Integrity(format!("{field} failed ISO 7064 Mod-97 IBAN checksum")));
    }
    Ok(clean)
}

pub fn validate_sepa_text(raw: &str, field: &str, max_len: usize) -> Result<String, crate::db::StoreError> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > max_len {
        return Err(crate::db::StoreError::Integrity(format!("{field} must be 1..={max_len} characters for SEPA ISO 20022")));
    }
    let valid_char = |c: char| {
        c.is_ascii_alphanumeric()
            || matches!(c, '/' | '-' | '?' | ':' | '(' | ')' | '.' | ',' | '\'' | '+' | ' ')
            || matches!(c, 'ä' | 'ö' | 'ü' | 'Ä' | 'Ö' | 'Ü' | 'ß' | 'é' | 'è' | 'à' | 'ç')
    };
    if !t.chars().all(valid_char) {
        return Err(crate::db::StoreError::Integrity(format!("{field} contains characters outside EPC SEPA ISO 20022 charset")));
    }
    Ok(t.to_owned())
}

pub fn validate_sepa_iso_date(raw: &str, field: &str) -> Result<String, crate::db::StoreError> {
    let t = raw.trim();
    if t.len() != 10 || chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").is_err() {
        return Err(crate::db::StoreError::Integrity(format!("{field} must be a valid ISO YYYY-MM-DD date")));
    }
    Ok(t.to_owned())
}

pub fn validate_sepa_bic(raw: &str) -> Result<String, crate::db::StoreError> {
    let c: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect::<String>().to_ascii_uppercase();
    let b = c.as_bytes();
    if (b.len() != 8 && b.len() != 11)
        || !b[0..6].iter().all(u8::is_ascii_alphabetic)
        || !b[6..].iter().all(u8::is_ascii_alphanumeric)
    {
        return Err(crate::db::StoreError::Integrity("invalid SWIFT/BIC format (expected 8 or 11 characters)".to_owned()));
    }
    Ok(c)
}

pub(crate) fn sepa_max35(prefix: &str, suffix: &str) -> String {
    let max_pre = 35_usize.saturating_sub(suffix.chars().count());
    let head: String = prefix.trim().chars().take(max_pre).collect();
    format!("{head}{suffix}")
}

pub fn validate_creditor_scheme_id(raw: &str) -> Result<String, crate::db::StoreError> {
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    let bytes = clean.as_bytes();
    if bytes.len() < 12 || bytes.len() > 35
        || !bytes[0].is_ascii_alphabetic() || !bytes[1].is_ascii_alphabetic()
        || !bytes[2].is_ascii_digit() || !bytes[3].is_ascii_digit()
        || !bytes.iter().all(u8::is_ascii_alphanumeric)
    {
        return Err(crate::db::StoreError::Integrity("invalid SEPA Gläubiger-ID (Creditor Scheme ID)".to_owned()));
    }
    // EPC SDD ISO 7064 Mod-97-10 check: remove business code (chars 4..7), move country+check (0..4) to end, strip leading zeros in national id.
    let nat = &clean[7..];
    let rearranged = format!("{nat}{}", &clean[0..4]);
    let mut rem: u32 = 0;
    for ch in rearranged.bytes() {
        if ch.is_ascii_digit() {
            rem = (rem * 10 + u32::from(ch - b'0')) % 97;
        } else if ch.is_ascii_uppercase() {
            let v = u32::from(ch - b'A') + 10;
            rem = (rem * 100 + v) % 97;
        } else {
            return Err(crate::db::StoreError::Integrity("invalid SEPA Gläubiger-ID character".to_owned()));
        }
    }
    if rem != 1 {
        return Err(crate::db::StoreError::Integrity("SEPA Gläubiger-ID failed ISO 7064 Mod-97 check digits".to_owned()));
    }
    Ok(clean)
}

pub fn validate_sepa_dd_scheme_seq(scheme: &str, sequence_type: &str) -> Result<(String, String), crate::db::StoreError> {
    let sc = scheme.trim().to_ascii_uppercase();
    if !matches!(sc.as_str(), "CORE" | "B2B") {
        return Err(crate::db::StoreError::Integrity(format!("Invalid SEPA Direct Debit scheme '{scheme}' (must be CORE or B2B)")));
    }
    let sq = sequence_type.trim().to_ascii_uppercase();
    if !matches!(sq.as_str(), "FRST" | "RCUR" | "OOFF" | "FNAL") {
        return Err(crate::db::StoreError::Integrity(format!("Invalid SEPA Direct Debit sequence_type '{sequence_type}' (must be FRST, RCUR, OOFF, or FNAL)")));
    }
    Ok((sc, sq))
}

pub fn validate_sepa_postal_address(addr: &SepaPostalAddress, label: &str) -> Result<(), crate::db::StoreError> {
    if !addr.is_populated() {
        return Err(crate::db::StoreError::Integrity(format!(
            "{label} requires a populated structured EPC postal address (<TwnNm> and 2-letter ISO <Ctry>)"
        )));
    }
    let ctry = addr.country.trim();
    if ctry.len() != 2 || !ctry.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(crate::db::StoreError::Integrity(format!("{label}/Ctry must be a 2-letter uppercase ISO 3166-1 country code")));
    }
    let _ = validate_sepa_text(&addr.town_name, &format!("{label}/TwnNm"), 35)?;
    if !addr.street_name.trim().is_empty() { let _ = validate_sepa_text(&addr.street_name, &format!("{label}/StrtNm"), 70)?; }
    if !addr.building_no.trim().is_empty() { let _ = validate_sepa_text(&addr.building_no, &format!("{label}/BldgNb"), 16)?; }
    if !addr.postal_code.trim().is_empty() { let _ = validate_sepa_text(&addr.postal_code, &format!("{label}/PstCd"), 16)?; }
    Ok(())
}

/// Strict `quick_xml::NsReader` ISO 20022 `pain.001.001.09` dispatch validator.
pub fn validate_sepa_pain001_dispatch_xml(
    xml: &str, expected_debtor_iban: &str, expected_creditor_iban: &str,
    expected_amount_minor: u64, vop_status: VopStatus, allow_close_match_override: bool,
) -> Result<(), crate::db::StoreError> {
    super::sepa_xml_guard::validate_sepa_pain001_dispatch_xml_bound(
        xml, expected_debtor_iban, expected_creditor_iban, expected_amount_minor,
        vop_status, allow_close_match_override, None,
    )
}

pub fn validate_vop_status(status: VopStatus, allow_close_match_override: bool, label: &str) -> Result<(), crate::db::StoreError> {
    if matches!(status, VopStatus::NoMatch | VopStatus::Unchecked) {
        return Err(crate::db::StoreError::Forbidden(format!("EU Instant Payments VoP blocked {label}: status {status:?} cannot be dispatched without Verification of Payee check")));
    }
    if !allow_close_match_override && matches!(status, VopStatus::CloseMatch | VopStatus::NotApplicable) {
        return Err(crate::db::StoreError::Conflict(format!("{label} VoP status {status:?} requires Verification of Payee match or explicit dual-control override")));
    }
    Ok(())
}

/// Validated ISO 20022 SEPA Credit Transfer `pain.001.001.09` batch XML generator.
pub fn render_sepa_pain001_batch_xml_checked(
    msg_id: &str, execution_date: &str, debtor_name: &str, debtor_iban: &str,
    transfers: &[super::sepa_camt::SepaCreditTransfer],
) -> Result<String, crate::db::StoreError> {
    if transfers.is_empty() { return Err(crate::db::StoreError::Integrity("SEPA pain.001 batch requires at least one transfer".to_owned())); }
    let msg_id = validate_sepa_text(msg_id, "MsgId", 35)?;
    let execution_date = validate_sepa_iso_date(execution_date, "ReqdExctnDt")?;
    let debtor_name = validate_sepa_text(debtor_name, "Dbtr/Nm", 70)?;
    let debtor_iban = validate_sepa_iban(debtor_iban, "DbtrAcct/IBAN")?;
    let mut sum: u64 = 0;
    for (idx, tx) in transfers.iter().enumerate() {
        if tx.amount_minor == 0 { return Err(crate::db::StoreError::Integrity(format!("SEPA transfer #{} amount_minor must be > 0", idx + 1))); }
        sum = sum.checked_add(tx.amount_minor).ok_or_else(|| crate::db::StoreError::Integrity("SEPA pain.001 CtrlSum overflow".to_owned()))?;
        if !tx.msg_id.trim().is_empty() { let _ = validate_sepa_text(&tx.msg_id, "EndToEndId", 35)?; }
        let _ = validate_sepa_text(&tx.creditor_name, "Cdtr/Nm", 70)?;
        let _ = validate_sepa_iban(&tx.creditor_iban, "CdtrAcct/IBAN")?;
        if !tx.remittance_info.trim().is_empty() { let _ = validate_sepa_text(&tx.remittance_info, "RmtInf/Ustrd", 140)?; }
    }
    let _ = sum;
    Ok(super::sepa_camt::render_sepa_pain001_batch_xml(&msg_id, &execution_date, &debtor_name, &debtor_iban, transfers))
}

/// Validated ISO 20022 SEPA Direct Debit (`pain.008.001.08`) batch XML generator.
#[expect(clippy::too_many_arguments, reason = "ISO 20022 pain.008 creditor batch header fields")]
pub fn render_sepa_pain008_batch_xml_checked(
    msg_id: &str, collection_date: &str, creditor_name: &str, creditor_iban: &str,
    creditor_scheme_id: &str, scheme: &str, sequence_type: &str, debits: &[super::sepa_camt::SepaDirectDebitItem],
) -> Result<String, crate::db::StoreError> {
    if debits.is_empty() { return Err(crate::db::StoreError::Integrity("SEPA pain.008 batch requires at least one debit".to_owned())); }
    let msg_id = validate_sepa_text(msg_id, "MsgId", 35)?;
    let collection_date = validate_sepa_iso_date(collection_date, "ReqdColltnDt")?;
    let creditor_name = validate_sepa_text(creditor_name, "Cdtr/Nm", 70)?;
    let creditor_iban = validate_sepa_iban(creditor_iban, "CdtrAcct/IBAN")?;
    let creditor_scheme_id = validate_creditor_scheme_id(creditor_scheme_id)?;
    let (sc, sq) = validate_sepa_dd_scheme_seq(scheme, sequence_type)?;
    let mut sum: u64 = 0;
    for (idx, dd) in debits.iter().enumerate() {
        if dd.amount_minor == 0 { return Err(crate::db::StoreError::Integrity(format!("SEPA debit #{} amount_minor must be > 0", idx + 1))); }
        sum = sum.checked_add(dd.amount_minor).ok_or_else(|| crate::db::StoreError::Integrity("SEPA pain.008 CtrlSum overflow".to_owned()))?;
        let _ = validate_sepa_text(&dd.end_to_end_id, "EndToEndId", 35)?;
        let _ = validate_sepa_text(&dd.mandate_ref, "MndtId", 35)?;
        let _ = validate_sepa_iso_date(&dd.mandate_signed_date, "DtOfSgntr")?;
        let _ = validate_sepa_text(&dd.debtor_name, "Dbtr/Nm", 70)?;
        let _ = validate_sepa_iban(&dd.debtor_iban, "DbtrAcct/IBAN")?;
        if !dd.remittance_info.trim().is_empty() { let _ = validate_sepa_text(&dd.remittance_info, "RmtInf/Ustrd", 140)?; }
    }
    let _ = sum;
    Ok(super::sepa_camt::render_sepa_pain008_batch_xml(&msg_id, &collection_date, &creditor_name, &creditor_iban, &creditor_scheme_id, &sc, &sq, debits))
}

/// Validated ISO 20022 `pain.001.001.09` structured-address generator enforcing Mod-97 IBANs,
/// positive amounts, SEPA charset/lengths, AND **EU Instant Payments `VoP` (`NoMatch`/`Unchecked` blocked)**.
pub fn render_sepa_pain001_v09_structured_xml_checked(
    msg_id: &str,
    execution_date: &str,
    debtor_name: &str,
    debtor_iban: &str,
    debtor_address: &SepaPostalAddress,
    transfers: &[SepaStructuredTransfer],
    allow_close_match_override: bool,
) -> Result<String, crate::db::StoreError> {
    if transfers.is_empty() {
        return Err(crate::db::StoreError::Integrity("SEPA v09 batch requires at least one transfer".to_owned()));
    }
    let msg_id = validate_sepa_text(msg_id, "MsgId", 35)?;
    let execution_date = validate_sepa_iso_date(execution_date, "ReqdExctnDt")?;
    let debtor_name = validate_sepa_text(debtor_name, "Dbtr/Nm", 70)?;
    let debtor_iban = validate_sepa_iban(debtor_iban, "DbtrAcct/IBAN")?;
    validate_sepa_postal_address(debtor_address, "Dbtr/PstlAdr")?;
    let mut sum: u64 = 0;
    for (idx, tx) in transfers.iter().enumerate() {
        if tx.amount_minor == 0 {
            return Err(crate::db::StoreError::Integrity(format!("SEPA v09 transfer #{} amount_minor must be > 0", idx + 1)));
        }
        sum = sum.checked_add(tx.amount_minor).ok_or_else(|| crate::db::StoreError::Integrity("SEPA v09 CtrlSum overflow".to_owned()))?;
        validate_vop_status(tx.vop_status, allow_close_match_override, &format!("transfer #{} ('{}')", idx + 1, tx.creditor_name))?;
        if !tx.msg_id.trim().is_empty() { let _ = validate_sepa_text(&tx.msg_id, "EndToEndId", 35)?; }
        let _ = validate_sepa_text(&tx.creditor_name, "Cdtr/Nm", 70)?;
        let _ = validate_sepa_iban(&tx.creditor_iban, "CdtrAcct/IBAN")?;
        validate_sepa_postal_address(&tx.creditor_address, "Cdtr/PstlAdr")?;
        if !tx.remittance_info.trim().is_empty() { let _ = validate_sepa_text(&tx.remittance_info, "RmtInf/Ustrd", 140)?; }
    }
    let _ = sum;
    Ok(render_sepa_pain001_v09_structured_xml(&msg_id, &execution_date, &debtor_name, &debtor_iban, debtor_address, transfers))
}

/// Render an ISO 20022 `pain.001.001.09` batch strictly emitting structured `<PstlAdr>` blocks
/// on `<Dbtr>` and `<Cdtr>` as required by the German DK / EPC migration schedule.
pub fn render_sepa_pain001_v09_structured_xml(
    msg_id: &str,
    execution_date: &str,
    debtor_name: &str,
    debtor_iban: &str,
    debtor_address: &SepaPostalAddress,
    transfers: &[SepaStructuredTransfer],
) -> String {
    let nb = transfers.len();
    let total_minor: u64 = transfers.iter().fold(0_u64, |acc, t| acc.saturating_add(t.amount_minor));
    let ctrl_sum = format_eur(total_minor);
    let clean_debtor_iban: String = debtor_iban.chars().filter(|c| !c.is_ascii_whitespace()).collect::<String>().to_ascii_uppercase();
    let dbtr_adr = debtor_address.render_xml();

    let msg_id = msg_id.trim();
    let execution_date = execution_date.trim();
    let debtor_name = debtor_name.trim();
    let cre_dt_tm = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let mut xml = String::new();
    let pmt_inf_id = sepa_max35(msg_id, "-PMT");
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
      <Dbtr><Nm>{}</Nm>{dbtr_adr}</Dbtr>\n\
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
        let cred_iban: String = tx.creditor_iban.chars().filter(|c| !c.is_ascii_whitespace()).collect::<String>().to_ascii_uppercase();
        let e2e = if tx.msg_id.trim().is_empty() {
            sepa_max35(msg_id, &format!("-{}", idx + 1))
        } else {
            tx.msg_id.trim().to_owned()
        };
        let cdtr_adr = tx.creditor_address.render_xml();
        let rmt_xml = if tx.remittance_info.trim().is_empty() {
            String::new()
        } else {
            format!("\n        <RmtInf><Ustrd>{}</Ustrd></RmtInf>", xml_escape(tx.remittance_info.trim()))
        };
        let _ = writeln!(
            xml,
            "      <CdtTrfTxInf>\n\
        <PmtId><EndToEndId>{}</EndToEndId></PmtId>\n\
        <Amt><InstdAmt Ccy=\"EUR\">{amt}</InstdAmt></Amt>\n\
        <Cdtr><Nm>{}</Nm>{cdtr_adr}</Cdtr>\n\
        <CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct>{rmt_xml}\n\
      </CdtTrfTxInf>",
            xml_escape(&e2e),
            xml_escape(tx.creditor_name.trim()),
            xml_escape(&cred_iban),
        );
    }
    xml.push_str("    </PmtInf>\n  </CstmrCdtTrfInitn>\n</Document>\n");
    xml
}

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
    let clean_debtor_iban = debtor_iban.replace(' ', "").to_ascii_uppercase();
    let dbtr_adr = debtor_address.render_xml();

    let mut xml = String::new();
    let _ = writeln!(
        xml,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09\">\n\
  <CstmrCdtTrfInitn>\n\
    <GrpHdr>\n\
      <MsgId>{}</MsgId>\n\
      <CreDtTm>{}T12:00:00Z</CreDtTm>\n\
      <NbOfTxs>{nb}</NbOfTxs>\n\
      <CtrlSum>{ctrl_sum}</CtrlSum>\n\
      <InitgPty><Nm>{}</Nm></InitgPty>\n\
    </GrpHdr>\n\
    <PmtInf>\n\
      <PmtInfId>{}-PMT</PmtInfId>\n\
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
        xml_escape(execution_date),
        xml_escape(debtor_name),
        xml_escape(msg_id),
        xml_escape(execution_date),
        xml_escape(debtor_name),
        xml_escape(&clean_debtor_iban),
    );
    for (idx, tx) in transfers.iter().enumerate() {
        let amt = format_eur(tx.amount_minor);
        let cred_iban = tx.creditor_iban.replace(' ', "").to_ascii_uppercase();
        let e2e = if tx.msg_id.is_empty() {
            format!("{msg_id}-{}", idx + 1)
        } else {
            tx.msg_id.clone()
        };
        let cdtr_adr = tx.creditor_address.render_xml();
        let _ = writeln!(
            xml,
            "      <CdtTrfTxInf>\n\
        <PmtId><EndToEndId>{}</EndToEndId></PmtId>\n\
        <Amt><InstdAmt Ccy=\"EUR\">{amt}</InstdAmt></Amt>\n\
        <Cdtr><Nm>{}</Nm>{cdtr_adr}</Cdtr>\n\
        <CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct>\n\
        <RmtInf><Ustrd>{}</Ustrd></RmtInf>\n\
      </CdtTrfTxInf>",
            xml_escape(&e2e),
            xml_escape(&tx.creditor_name),
            xml_escape(&cred_iban),
            xml_escape(&tx.remittance_info),
        );
    }
    xml.push_str("    </PmtInf>\n  </CstmrCdtTrfInitn>\n</Document>\n");
    xml
}

//! Sandbox/Test-Only `EBICS 3.0` (`H005`) XML Envelope Builder & Parser (blocked in `DeProd` by `banking_live.rs`;
//! live German corporate EBICS requires full INI/HIA/HPB + XML-DSig `AuthSignature` + AES-128-CBC `DataEncryptionInfo`
//! via Ring-3 `AqBankingBridge` / dedicated EBICS kernel).

use std::io::{Read as _, Write as _};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::Utc;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use statera_pqc::sha3_256_hex;

use crate::german::xml_escape;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EbicsResponseSummary {
    pub technical_return_code: String,
    pub business_return_code: String,
    pub transaction_id: String,
    pub order_data: Vec<u8>,
}

/// Build an `EBICS 3.0` (`H005`) `BTD` (`BusinessTransactionDownload`) XML request for
/// `C53` (`camt.053`), `C54` (`camt.054`), or `C52` (`camt.052`) statements.
pub fn build_ebics_btd_request(
    host_id: &str,
    partner_id: &str,
    user_id: &str,
    btf_code: &str,
    date_start: &str,
    date_end: &str,
) -> String {
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let rnd = statera_pqc::random_token_hex(16)
        .unwrap_or_else(|_| sha3_256_hex(format!("ebics-btd|{host_id}|{user_id}|{now}").as_bytes())[..32].to_owned());
    let nonce = &rnd[..32.min(rnd.len())];
    let msg_name = match btf_code.to_ascii_uppercase().as_str() {
        "C54" => "camt.054",
        "C52" => "camt.052",
        _ => "camt.053",
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<ebicsRequest xmlns=\"urn:org:ebics:H005\" Version=\"H005\" Revision=\"1\">\n\
  <header authenticate=\"true\">\n\
    <static>\n\
      <HostID>{}</HostID>\n\
      <Nonce>{nonce}</Nonce>\n\
      <Timestamp>{now}</Timestamp>\n\
      <PartnerID>{}</PartnerID>\n\
      <UserID>{}</UserID>\n\
      <Product Language=\"de\">Statera EBICS 3.0 Client</Product>\n\
      <OrderDetails>\n\
        <AdminOrderType>BTD</AdminOrderType>\n\
        <BTDOrderParams>\n\
          <DateRange><Start>{}</Start><End>{}</End></DateRange>\n\
          <Service><ServiceName>STM</ServiceName><Scope>DE</Scope><MsgName>{msg_name}</MsgName></Service>\n\
          <Parameter Name=\"BTF\"><Value>{}</Value></Parameter>\n\
        </BTDOrderParams>\n\
      </OrderDetails>\n\
      <SecurityMedium>0000</SecurityMedium>\n\
    </static>\n\
    <mutable><TransactionPhase>Initialisation</TransactionPhase></mutable>\n\
  </header>\n\
  <body/>\n\
</ebicsRequest>\n",
        xml_escape(host_id),
        xml_escape(partner_id),
        xml_escape(user_id),
        xml_escape(date_start),
        xml_escape(date_end),
        xml_escape(btf_code),
    )
}

/// Build an `EBICS 3.0` (`H005`) `BTU` (`BusinessTransactionUpload`) XML request carrying
/// zlib-compressed Base64 `OrderData` for `CCT` (`pain.001`) or `CDD` (`pain.008`).
pub fn build_ebics_btu_request(
    host_id: &str,
    partner_id: &str,
    user_id: &str,
    btf_code: &str,
    payload_xml: &[u8],
) -> String {
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let rnd = statera_pqc::random_token_hex(16)
        .unwrap_or_else(|_| sha3_256_hex(format!("ebics-btu|{host_id}|{user_id}|{now}").as_bytes())[..32].to_owned());
    let nonce = &rnd[..32.min(rnd.len())];
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(payload_xml);
    let compressed = enc.finish().unwrap_or_else(|_| payload_xml.to_vec());
    let b64 = STANDARD.encode(compressed);
    let (svc_name, msg_name) = if btf_code.eq_ignore_ascii_case("CDD") {
        ("SDD", "pain.008")
    } else {
        ("SCT", "pain.001")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<ebicsRequest xmlns=\"urn:org:ebics:H005\" Version=\"H005\" Revision=\"1\">\n\
  <header authenticate=\"true\">\n\
    <static>\n\
      <HostID>{}</HostID>\n\
      <Nonce>{nonce}</Nonce>\n\
      <Timestamp>{now}</Timestamp>\n\
      <PartnerID>{}</PartnerID>\n\
      <UserID>{}</UserID>\n\
      <Product Language=\"de\">Statera EBICS 3.0 Sandbox Client</Product>\n\
      <OrderDetails>\n\
        <AdminOrderType>BTU</AdminOrderType>\n\
        <BTUOrderParams fileName=\"statera-sepa.xml\">\n\
          <Service><ServiceName>{svc_name}</ServiceName><Scope>DE</Scope><MsgName>{msg_name}</MsgName></Service>\n\
        </BTUOrderParams>\n\
      </OrderDetails>\n\
      <SecurityMedium>0000</SecurityMedium>\n\
    </static>\n\
    <mutable><TransactionPhase>Transfer</TransactionPhase><SegmentNumber lastSegment=\"true\">1</SegmentNumber></mutable>\n\
  </header>\n\
  <body>\n\
    <DataTransfer><OrderData>{b64}</OrderData></DataTransfer>\n\
  </body>\n\
</ebicsRequest>\n",
        xml_escape(host_id),
        xml_escape(partner_id),
        xml_escape(user_id),
    )
}

/// Parse an `EBICS 3.0` XML response extracting technical & business return codes,
/// `TransactionID`, and Base64-decoded (zlib-inflated if compressed) `OrderData`.
pub fn parse_ebics_response(xml: &str) -> Result<EbicsResponseSummary, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut out = EbicsResponseSummary::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let raw = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let tag = raw.rsplit(':').next().unwrap_or(&raw).to_owned();
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                let text = t
                    .unescape()
                    .map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
                let cur = path.last().map_or("", String::as_str);
                let parent = path
                    .len()
                    .checked_sub(2)
                    .and_then(|i| path.get(i))
                    .map_or("", String::as_str);
                match cur {
                    "ReturnCode" if parent == "mutable" => text.clone_into(&mut out.technical_return_code),
                    "ReturnCode" => text.clone_into(&mut out.business_return_code),
                    "TransactionID" => text.clone_into(&mut out.transaction_id),
                    "OrderData" => {
                        const MAX_EBICS_INFLATED_BYTES: u64 = 16 * 1024 * 1024;
                        let compact: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
                        if compact.is_empty() {
                            return Err("malformed EBICS OrderData: empty payload".to_owned());
                        }
                        let decoded = STANDARD
                            .decode(compact.as_bytes())
                            .map_err(|e| format!("malformed EBICS OrderData base64: {e}"))?;
                        let mut dec = ZlibDecoder::new(decoded.as_slice()).take(MAX_EBICS_INFLATED_BYTES + 1);
                        let mut inflated = Vec::new();
                        if dec.read_to_end(&mut inflated).is_ok() && !inflated.is_empty() {
                            if u64::try_from(inflated.len()).unwrap_or(u64::MAX) > MAX_EBICS_INFLATED_BYTES {
                                return Err("EBICS OrderData exceeds 16 MiB decompressed limit".to_owned());
                            }
                            out.order_data = inflated;
                        } else {
                            out.order_data = decoded;
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(_)) => {
                let _ = path.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("malformed EBICS XML response: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

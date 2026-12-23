//! Sandbox/Test-Only `FinTS 3.0` / `HBCI` Segment Builder & Parser (blocked in `DeProd` by `banking_live.rs`;
//! live German production bank wire protocols MUST use `AqBankingBridge`, `Psd2OpenBanking`, or CAMT.053/MT940).
//! Note: Does not implement full DK `HNVSK`/`HNVSD` PIN/TAN encryption envelope; use only for loopback sandbox mocks.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::Utc;
use serde::{Deserialize, Serialize};

fn fints_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '+' | ':' | '\'' | '?' | '@') {
            out.push('?');
        }
        if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinTsAuthSpec {
    pub bank_code: String,
    pub user_id: String,
    pub pin: String,
    pub product_id: String,
    pub dialog_id: String,
    pub system_id: String,
    pub tan_process: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FinTsResponse {
    pub dialog_id: String,
    pub return_codes: Vec<String>,
    pub sca_required: bool,
    pub binary_payloads: Vec<Vec<u8>>,
}

fn wrap_fints_envelope(dialog_id: &str, msg_num: u32, body_segments: &[String]) -> String {
    let mut inner = String::new();
    for seg in body_segments {
        inner.push_str(seg);
        inner.push('\'');
    }
    let tail_seg_no = body_segments.len() + 2;
    let hnhbs = format!("HNHBS:{tail_seg_no}:1+{msg_num}'");
    let esc_dlg = fints_escape(dialog_id);
    let header_placeholder = format!("HNHBK:1:3+000000000000+300+{esc_dlg}+{msg_num}'");
    let total_len = header_placeholder.len() + inner.len() + hnhbs.len();
    let full = format!(
        "HNHBK:1:3+{total_len:012}+300+{esc_dlg}+{msg_num}'{inner}{hnhbs}"
    );
    STANDARD.encode(full.as_bytes())
}

fn hnshk_and_hnsha(
    auth: &FinTsAuthSpec,
    payload_segs: &[String],
) -> Vec<String> {
    let ts_date = Utc::now().format("%Y%m%d").to_string();
    let ts_time = Utc::now().format("%H%M%S").to_string();
    let sec_ref = "999999";
    let mut segs = Vec::with_capacity(payload_segs.len() + 2);
    segs.push(format!(
        "HNSHK:2:4+PIN:2+999+{sec_ref}+1+1+1::0+1+{ts_date}:{ts_time}+1:999:1+6:10:16+280:{}:{}:S:0:0",
        fints_escape(&auth.bank_code), fints_escape(&auth.user_id)
    ));
    segs.extend(payload_segs.iter().cloned());
    let sha_no = payload_segs.len() + 3;
    segs.push(format!("HNSHA:{sha_no}:2+{sec_ref}++{}", fints_escape(&auth.pin)));
    segs
}

/// Build a sandbox/mock Base64-encoded `FinTS 3.0` synchronization dialog (`HKIDN`/`HKVVB`/`HKSYN`).
pub fn build_fints_sync_dialog(auth: &FinTsAuthSpec) -> String {
    let sys_id = if auth.system_id.trim().is_empty() { "0" } else { auth.system_id.trim() };
    let core = vec![
        format!("HKIDN:3:2+280:{}+{}+{}+1", fints_escape(&auth.bank_code), fints_escape(&auth.user_id), fints_escape(sys_id)),
        format!("HKVVB:4:3+0+0+0+{}+0.3", fints_escape(&auth.product_id)),
        format!("HKTAN:5:6+{}", fints_escape(&auth.tan_process)),
        "HKSYN:6:3+0".to_owned(),
    ];
    let wrapped = hnshk_and_hnsha(auth, &core);
    wrap_fints_envelope("0", 1, &wrapped)
}

/// Build a Base64-encoded `FinTS 3.0` `HKCAZ` (`CAMT.053`) statement fetch message.
pub fn build_fints_hkcaz_request(
    auth: &FinTsAuthSpec,
    iban: &str,
    bic: &str,
    from_yyyymmdd: &str,
    to_yyyymmdd: &str,
) -> String {
    let clean_iban = fints_escape(&iban.replace(' ', "").to_ascii_uppercase());
    let core = vec![
        format!(
            "HKCAZ:3:1+{clean_iban}:{}::280:{}+urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.053.001.08+N+{}+{}",
            fints_escape(bic), fints_escape(&auth.bank_code), fints_escape(from_yyyymmdd), fints_escape(to_yyyymmdd),
        ),
        format!("HKTAN:4:6+{}", fints_escape(&auth.tan_process)),
    ];
    let wrapped = hnshk_and_hnsha(auth, &core);
    wrap_fints_envelope(&auth.dialog_id, 2, &wrapped)
}

/// Build a Base64-encoded `FinTS 3.0` `HKKAZ` (`MT940`) statement fetch message.
pub fn build_fints_hkkaz_request(
    auth: &FinTsAuthSpec,
    iban: &str,
    bic: &str,
    from_yyyymmdd: &str,
    to_yyyymmdd: &str,
) -> String {
    let clean_iban = fints_escape(&iban.replace(' ', "").to_ascii_uppercase());
    let core = vec![
        format!(
            "HKKAZ:3:7+{clean_iban}:{}::280:{}+N+{}+{}",
            fints_escape(bic), fints_escape(&auth.bank_code), fints_escape(from_yyyymmdd), fints_escape(to_yyyymmdd),
        ),
        format!("HKTAN:4:6+{}", fints_escape(&auth.tan_process)),
    ];
    let wrapped = hnshk_and_hnsha(auth, &core);
    wrap_fints_envelope(&auth.dialog_id, 2, &wrapped)
}

/// Build a Base64-encoded `FinTS 3.0` `HKCCS` SEPA credit transfer initiation message.
pub fn build_fints_hkccs_sepa_request(
    auth: &FinTsAuthSpec,
    iban: &str,
    bic: &str,
    pain001_xml: &str,
) -> String {
    let clean_iban = fints_escape(&iban.replace(' ', "").to_ascii_uppercase());
    let len = pain001_xml.len();
    let core = vec![
        format!(
            "HKCCS:3:1+{clean_iban}:{}::280:{}+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09+@{len}@{pain001_xml}",
            fints_escape(bic), fints_escape(&auth.bank_code)
        ),
        format!("HKTAN:4:6+{}", fints_escape(&auth.tan_process)),
    ];
    let wrapped = hnshk_and_hnsha(auth, &core);
    wrap_fints_envelope(&auth.dialog_id, 2, &wrapped)
}

/// Parse a raw (or Base64-decoded) `FinTS 3.0` response extracting dialog ID, `HIRMG`/`HIRMS`
/// status codes, PSD2 SCA indicator (`3076`/`3920`/`0030`), and `@len@` binary statement payloads.
pub fn parse_fints_response(raw_or_b64: &str) -> FinTsResponse {
    const MAX_FINTS_CHUNK_BYTES: usize = 16 * 1024 * 1024;
    let trimmed = raw_or_b64.trim();
    let decoded_bytes = if trimmed.starts_with("HNHBK:") {
        trimmed.as_bytes().to_vec()
    } else {
        STANDARD
            .decode(trimmed)
            .unwrap_or_else(|_| trimmed.as_bytes().to_vec())
    };
    let mut out = FinTsResponse::default();

    // Extract @len@ binary chunks AND build a stripped control-segment buffer so `'` inside binary
    // remittance/XML payloads can never spoof outer FinTS control segments.
    let bytes = decoded_bytes.as_slice();
    let mut control_bytes: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut pos = 0usize;
    while pos < bytes.len() {
        if bytes[pos] == b'@'
            && pos > 0
            && matches!(bytes[pos - 1], b'+' | b':')
            && let Some(rel_end) = bytes[pos + 1..].iter().position(|&b| b == b'@')
            && rel_end > 0
            && rel_end <= 10
            && bytes[pos + 1..pos + 1 + rel_end].iter().all(u8::is_ascii_digit)
            && let Ok(len_str) = std::str::from_utf8(&bytes[pos + 1..pos + 1 + rel_end])
            && let Ok(blen) = len_str.parse::<usize>()
            && blen > 0
            && blen <= MAX_FINTS_CHUNK_BYTES
            && let Some(end) = (pos + 1 + rel_end + 1).checked_add(blen)
            && end <= bytes.len()
        {
            let start = pos + 1 + rel_end + 1;
            out.binary_payloads.push(bytes[start..end].to_vec());
            pos = end;
            continue;
        }
        control_bytes.push(bytes[pos]);
        pos += 1;
    }

    let text = String::from_utf8_lossy(&control_bytes);
    // Split on unescaped FinTS segment terminator `'` (skipping `?'`, honoring `??`).
    let mut segs: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '?' {
            escaped = true;
            cur.push(ch);
        } else if ch == '\'' {
            segs.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() { segs.push(cur); }

    for seg in &segs {
        if seg.starts_with("HNHBK:") {
            let fields: Vec<&str> = seg.split('+').collect();
            if let Some(dlg) = fields.get(3) {
                (*dlg).clone_into(&mut out.dialog_id);
            }
        } else if seg.starts_with("HIRMG:") || seg.starts_with("HIRMS:") {
            for field in seg.split('+').skip(1) {
                if let Some(code) = field.split(':').next()
                    && code.len() == 4
                    && code.chars().all(|c| c.is_ascii_digit())
                {
                    if matches!(code, "0030" | "3076" | "3920") {
                        out.sca_required = true;
                    }
                    out.return_codes.push(code.to_owned());
                }
            }
        }
    }
    out
}

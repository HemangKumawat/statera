//! Pure-Rust Signed Audit-Trail Certificate PDF (`D18`) with visual signature block,
//! detached `ML-DSA-65` FIPS 204 seal embedded in PDF `/Info`, and optional RFC 3161 TSA metadata
//! (note: audit-trail certificate PDF, not embedded CMS `/Sig`/`/ByteRange` `PAdES`).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::german::pdf_zugferd::{PdfBuilder, deflate_bytes, pdf_escape};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PadesSignSpec {
    pub title: String,
    pub company_name: String,
    pub body_markdown: String,
    pub signer_name: String,
    pub signer_email: String,
    pub signed_at_utc: String,
    pub signature_text: String,
    pub countersigner_name: Option<String>,
    pub document_sha3_hex: String,
    pub ml_dsa_65_sig_hex: String,
    pub tsa_timestamp_utc: Option<String>,
}

/// Render a multi-page Signed Audit-Trail Certificate PDF with full detached `ML-DSA-65`
/// FIPS 204 signature stored in PDF `/Info` (`/StateraMLDSA65Sig`) for offline verification.
pub fn render_pades_signed_pdf(spec: &PadesSignSpec) -> Vec<u8> {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("VERTRAG / SIGNED AGREEMENT: {}", spec.title));
    lines.push(format!("Mandant: {}", spec.company_name));
    lines.push(String::new());
    for raw in spec.body_markdown.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = trimmed;
        while cur.len() > 82 {
            let split = cur
                .char_indices()
                .take_while(|(i, _)| *i <= 82)
                .last()
                .map_or(82, |(i, _)| i);
            lines.push(cur[..split].to_owned());
            cur = cur[split..].trim_start();
        }
        if !cur.is_empty() {
            lines.push(cur.to_owned());
        }
    }
    lines.push(String::new());
    lines.push("======================================================================".to_owned());
    lines.push("ELECTRONIC SIGNATURE & AUDIT CERTIFICATE (Detached FIPS 204 Seal)".to_owned());
    lines.push(format!("Signer: {} <{}>", spec.signer_name, spec.signer_email));
    lines.push(format!("Signed At (UTC): {}", spec.signed_at_utc));
    lines.push(format!("Signature Mark: {}", spec.signature_text));
    if let Some(cs) = &spec.countersigner_name {
        lines.push(format!("Countersigner: {cs}"));
    }
    lines.push(format!("Document SHA3-256: {}", spec.document_sha3_hex));
    let sig_prefix: String = spec.ml_dsa_65_sig_hex.chars().take(64).collect();
    lines.push(format!("FIPS 204 Audit Seal: {sig_prefix}..."));
    if let Some(tsa) = &spec.tsa_timestamp_utc {
        lines.push(format!("External TSA Timestamp Token: {tsa}"));
    } else {
        lines.push(format!("Local UTC Record Timestamp (non-TSA): {}", spec.signed_at_utc));
    }

    let chunks: Vec<&[String]> = lines.chunks(48).collect();
    let page_count = chunks.len().max(1);
    let mut pdf = PdfBuilder::new();
    let font_mono = pdf.add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_vec());
    let mut content_ids = Vec::with_capacity(page_count);
    for (pidx, ch) in chunks.iter().enumerate() {
        let mut s = String::new();
        let _ = writeln!(
            s,
            "BT /F1 8.5 Tf 48 806 Td (Statera Signed Audit Certificate | Seite {} / {}) Tj ET",
            pidx + 1,
            page_count
        );
        let mut y = 782_i32;
        for l in *ch {
            if !l.is_empty() {
                let _ = writeln!(s, "BT /F1 9 Tf 48 {y} Td ({}) Tj ET", pdf_escape(l));
            }
            y -= 14;
        }
        let comp = deflate_bytes(s.as_bytes());
        let mut obj = format!("<< /Filter /FlateDecode /Length {} >>\nstream\n", comp.len()).into_bytes();
        obj.extend_from_slice(&comp);
        obj.extend_from_slice(b"\nendstream");
        content_ids.push(pdf.add_obj(obj));
    }

    let first_page_id = pdf.objects_len() + 1;
    let pages_obj_id = first_page_id + page_count;
    let mut kids = String::new();
    for (i, cid) in content_ids.iter().enumerate() {
        let pid = first_page_id + i;
        let _ = write!(kids, "{pid} 0 R ");
        let _ = pdf.add_obj(
            format!(
                "<< /Type /Page /Parent {pages_obj_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_mono} 0 R >> >> /Contents {cid} 0 R >>"
            )
            .into_bytes(),
        );
    }
    let pages_id = pdf.add_obj(
        format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes(),
    );
    let catalog_id = pdf.add_obj(format!("<< /Type /Catalog /Pages {pages_id} 0 R >>").into_bytes());
    let info_id = pdf.add_obj(
        format!(
            "<< /Title ({}) /Author ({}) /Subject (Signed Audit Certificate {}) /Keywords (Detached FIPS 204 Audit Seal) /StateraSHA3 ({}) /StateraMLDSA65Sig ({}) /Producer (Statera Audit-Trail Certificate Engine) >>",
            pdf_escape(&spec.title),
            pdf_escape(&spec.signer_name),
            pdf_escape(&spec.document_sha3_hex),
            pdf_escape(&spec.document_sha3_hex),
            pdf_escape(&spec.ml_dsa_65_sig_hex),
        )
        .into_bytes(),
    );
    pdf.finish(catalog_id, info_id)
}

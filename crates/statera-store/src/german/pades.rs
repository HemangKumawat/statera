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

fn wrap_words(text: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > max_chars {
            out.push(cur);
            cur = String::new();
        }
        if word.chars().count() > max_chars {
            if !cur.is_empty() {
                out.push(cur);
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                if chunk.chars().count() >= max_chars {
                    out.push(chunk);
                    chunk = String::new();
                }
                chunk.push(ch);
            }
            cur = chunk;
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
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
        for wrapped in wrap_words(trimmed, 88) {
            lines.push(wrapped);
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

    let chunks: Vec<&[String]> = lines.chunks(45).collect();
    let page_count = chunks.len().max(1);
    let mut pdf = PdfBuilder::new();
    let font_sans = pdf.add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    let font_bold = pdf.add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let font_mono = pdf.add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec());
    let mut content_ids = Vec::with_capacity(page_count);
    for (pidx, ch) in chunks.iter().enumerate() {
        let mut s = String::from(
            "0.68 0.70 0.74 RG 0.5 w 8 544 m 18 544 l 8 421 m 22 421 l 8 247 m 18 247 l S\n\
             0.10 0.14 0.21 rg 0 786 595 56 re f\n\
             0.06 0.46 0.43 rg 0 783 595 3 re f\n",
        );
        let _ = writeln!(
            s,
            "1 1 1 rg BT /F2 12 Tf 46 811 Td ({}) Tj /F1 8.5 Tf 0 -15 Td ({} \\267 Signed Audit Certificate \\267 Seite {} / {}) Tj ET",
            pdf_escape(&spec.title),
            pdf_escape(&spec.company_name),
            pidx + 1,
            page_count
        );
        let mut y = 760_i32;
        for l in *ch {
            if l.starts_with("====") {
                let _ = writeln!(s, "0.06 0.46 0.43 RG 1.0 w 46 {} m 549 {} l S", y + 4, y + 4);
            } else if l.starts_with("ELECTRONIC SIGNATURE") || l.starts_with("VERTRAG /") {
                let _ = writeln!(s, "0.06 0.38 0.35 rg BT /F2 10 Tf 46 {y} Td ({}) Tj ET", pdf_escape(l));
            } else if l.starts_with("Document SHA3") || l.starts_with("FIPS 204") {
                let _ = writeln!(s, "0.26 0.30 0.35 rg BT /F3 8.2 Tf 46 {y} Td ({}) Tj ET", pdf_escape(l));
            } else if !l.is_empty() {
                let _ = writeln!(s, "0.14 0.17 0.21 rg BT /F1 9.5 Tf 46 {y} Td ({}) Tj ET", pdf_escape(l));
            }
            y -= 14;
        }
        let _ = writeln!(
            s,
            "0.84 0.86 0.88 RG 0.5 w 46 46 m 549 46 l S\n\
             0.42 0.46 0.50 rg BT /F1 7.8 Tf 46 33 Td (DIN 5008 \\267 Detached FIPS 204 Seal \\267 Seite {} / {}) Tj ET",
            pidx + 1,
            page_count
        );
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
                "<< /Type /Page /Parent {pages_obj_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_sans} 0 R /F2 {font_bold} 0 R /F3 {font_mono} 0 R >> >> /Contents {cid} 0 R >>"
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

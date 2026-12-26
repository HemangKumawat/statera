//! Pure-Rust, zero-dependency Branded Printable PDF Gutschein with scannable vector QR code.
//!
//! Renders an A4 gift certificate with calm editorial typography, framed header band,
//! recipient & personal greeting, EUR value or Experience title, German `§ 195/199 BGB`
//! 3-year calendar-end validity (`31.12.YYYY`), mandatory `/widerruf` consumer note,
//! and a crisp vector QR matrix linking directly to balance verification / POS scan.

use std::fmt::Write as _;
use std::io::Write as _;

use statera_core::banking::encode_qr_matrix;

use crate::german::format_eur;

#[derive(Debug, Clone)]
pub struct BrandedGutscheinPdfSpec<'a> {
    pub company_name: &'a str,
    pub venue_name: &'a str,
    pub code: &'a str,
    pub title: &'a str,
    pub amount_minor: u64,
    pub remaining_minor: u64,
    pub recipient_name: &'a str,
    pub buyer_name: &'a str,
    pub greeting_message: &'a str,
    pub issued_date: &'a str,
    pub expires_on: &'a str,
    pub verify_url: &'a str,
    pub is_single_purpose: bool,
}

fn pdf_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'ä' => out.push_str("\\344"),
            'ö' => out.push_str("\\366"),
            'ü' => out.push_str("\\374"),
            'Ä' => out.push_str("\\304"),
            'Ö' => out.push_str("\\326"),
            'Ü' => out.push_str("\\334"),
            'ß' => out.push_str("\\337"),
            '€' => out.push_str("\\200"),
            '§' => out.push_str("\\247"),
            '–' => out.push_str("\\226"),
            '—' => out.push_str("\\227"),
            '·' => out.push_str("\\267"),
            '„' => out.push_str("\\204"),
            '“' => out.push_str("\\223"),
            '’' => out.push_str("\\222"),
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

fn wrap_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if !cur.is_empty() && cur.len() + 1 + word.len() > max_chars {
            lines.push(cur);
            cur = String::new();
            if lines.len() >= max_lines {
                break;
            }
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

fn qr_vector_ops(payload: &str, x_pt: f64, y_pt: f64, size_pt: f64) -> String {
    let Some(mat) = encode_qr_matrix(payload) else {
        return String::new();
    };
    let n = mat.len();
    if n == 0 {
        return String::new();
    }
    let cell = size_pt / f64::from(u32::try_from(n).unwrap_or(21));
    let mut ops = String::from("q\n0.08 0.14 0.13 rg\n");
    for (r, row) in mat.iter().enumerate() {
        for (c, &dark) in row.iter().enumerate() {
            if dark {
                let rx = x_pt + f64::from(u32::try_from(c).unwrap_or(0)) * cell;
                let ry = y_pt + f64::from(u32::try_from(n - 1 - r).unwrap_or(0)) * cell;
                let _ = writeln!(ops, "{rx:.2} {ry:.2} {cell:.2} {cell:.2} re f");
            }
        }
    }
    ops.push_str("Q\n");
    ops
}

/// Render a standalone, print-ready A4 Branded Gutschein PDF with scannable vector QR code.
#[must_use]
pub fn render_branded_gutschein_pdf(spec: &BrandedGutscheinPdfSpec<'_>) -> Vec<u8> {
    let mut s = String::new();
    // Warm paper background frame & calm botanical header band
    s.push_str("0.97 0.96 0.94 rg 36 180 523 620 re f\n");
    s.push_str("0.06 0.46 0.43 rg 36 690 523 110 re f\n");
    s.push_str("0.82 0.80 0.76 RG 1.2 w 36 180 523 620 re S\n");
    s.push_str("0.88 0.86 0.82 RG 0.6 w 48 192 499 486 re S\n");

    // Header brand & label
    let venue_line = if spec.venue_name.trim().is_empty() {
        spec.company_name.to_owned()
    } else {
        format!("{} - {}", spec.company_name, spec.venue_name)
    };
    let _ = writeln!(
        s,
        "BT 1 1 1 rg /F2 22 Tf 62 752 Td ({}) Tj /F1 11 Tf 0 -24 Td (GUTSCHEIN / GIFT VOUCHER) Tj ET",
        pdf_esc(&venue_line)
    );

    // Voucher title & EUR value
    let amount_str = format!("{} €", format_eur(spec.amount_minor));
    let _ = writeln!(
        s,
        "BT 0.08 0.11 0.13 rg /F2 20 Tf 62 632 Td ({}) Tj /F2 28 Tf 0 -42 Td ({}) Tj ET",
        pdf_esc(spec.title),
        pdf_esc(&amount_str)
    );
    if spec.remaining_minor != spec.amount_minor {
        let rem_str = format!("Aktuelles Restguthaben: {} €", format_eur(spec.remaining_minor));
        let _ = writeln!(
            s,
            "BT 0.06 0.46 0.43 rg /F2 11 Tf 62 566 Td ({}) Tj ET",
            pdf_esc(&rem_str)
        );
    }

    // Recipient, sender & greeting block
    let _ = writeln!(
        s,
        "BT 0.35 0.39 0.44 rg /F1 10 Tf 62 532 Td ({}) Tj 0.08 0.11 0.13 rg /F2 15 Tf 0 -19 Td ({}) Tj ET",
        pdf_esc("FÜR / FOR"),
        pdf_esc(spec.recipient_name)
    );
    if !spec.buyer_name.trim().is_empty() {
        let from_line = format!("Geschenkt von: {}", spec.buyer_name.trim());
        let _ = writeln!(
            s,
            "BT 0.35 0.39 0.44 rg /F1 10.5 Tf 62 490 Td ({}) Tj ET",
            pdf_esc(&from_line)
        );
    }
    let greeting = if spec.greeting_message.trim().is_empty() {
        "Wir freuen uns auf Ihren Besuch!"
    } else {
        spec.greeting_message.trim()
    };
    let mut y = 456.0_f64;
    for line in wrap_lines(greeting, 58, 5) {
        let _ = writeln!(
            s,
            "BT 0.14 0.18 0.22 rg /F1 12 Tf 62 {y:.1} Td ({}) Tj ET",
            pdf_esc(&line)
        );
        y -= 18.0;
    }

    // Code & validity box + vector QR code on bottom-right
    s.push_str("1 1 1 rg 62 224 316 122 re f\n");
    s.push_str("0.82 0.80 0.76 RG 0.8 w 62 224 316 122 re S\n");
    let ust_note = if spec.is_single_purpose {
        "Einzweckgutschein (§ 3 Abs. 14 UStG) · USt bei Ausstellung"
    } else {
        "Mehrzweckgutschein (§ 3 Abs. 15 UStG) · Teileinlösung möglich"
    };
    let _ = writeln!(
        s,
        "BT 0.35 0.39 0.44 rg /F1 9.5 Tf 76 322 Td (GUTSCHEIN-CODE) Tj \
         0.08 0.11 0.13 rg /F2 18 Tf 0 -24 Td ({}) Tj \
         0.35 0.39 0.44 rg /F1 10 Tf 0 -26 Td (Ausgestellt am: {}) Tj \
         0 -16 Td ({}) Tj \
         0 -16 Td ({}) Tj ET",
        pdf_esc(spec.code),
        pdf_esc(spec.issued_date),
        pdf_esc(&format!("Gültig bis: {} (3 Jahre gem. §§ 195/199 BGB)", spec.expires_on)),
        pdf_esc(ust_note),
    );

    s.push_str("1 1 1 rg 402 224 128 122 re f\n");
    s.push_str("0.82 0.80 0.76 RG 0.8 w 402 224 128 122 re S\n");
    s.push_str(&qr_vector_ops(spec.verify_url, 417.0, 238.0, 98.0));
    let _ = writeln!(
        s,
        "BT 0.35 0.39 0.44 rg /F1 8 Tf 418 228 Td ({}) Tj ET",
        pdf_esc("QR für POS / Guthaben")
    );

    // Footer compliance note
    let _ = writeln!(
        s,
        "BT 0.42 0.46 0.50 rg /F1 8.5 Tf 62 198 Td ({}) Tj ET",
        pdf_esc("Widerruf gemäß § 356a BGB online unter /widerruf · Statera Verified Document")
    );

    build_single_page_pdf(&s, &format!("Gutschein {}", spec.code))
}

fn build_single_page_pdf(content_stream: &str, title: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(content_stream.len() + 1024);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let stream_bytes = content_stream.as_bytes();
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes(),
            stream_bytes.to_vec(),
            b"\nendstream".to_vec(),
        ]
        .concat(),
        format!("<< /Title ({}) /Producer (Statera Gutschein PDF Engine) >>", pdf_esc(title)).into_bytes(),
    ];
    let mut offsets = vec![0usize];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = writeln!(out, "{} 0 obj", i + 1);
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = out.len();
    let _ = writeln!(out, "xref\n0 {}", objects.len() + 1);
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        let _ = writeln!(out, "{off:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
        objects.len() + 1
    );
    out
}

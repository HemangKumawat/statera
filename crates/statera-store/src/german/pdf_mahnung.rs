//! Pure-Rust DIN 5008 German `Mahnung` PDF 1.7 Renderer (embedded Liberation Sans/Mono TTFs,
//! `WinAnsiEncoding`, custom brand accent color, and vector `EPC069-12` SEPA `GiroCode` QR).

use std::fmt::Write as _;

use statera_core::banking::render_epc_girocode_payload;

use crate::german::format_eur;
use crate::german::pdf_zugferd::{PdfBuilder, deflate_bytes, pdf_escape, render_qr_pdf_ops};

fn parse_brand_rgb(hex: &str) -> (f64, f64, f64) {
    let clean = hex.trim().strip_prefix('#').unwrap_or("");
    if clean.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        return (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
    }
    (0.06, 0.46, 0.43)
}

pub fn stage_labels(stage: u8) -> (&'static str, &'static str) {
    match stage {
        1 => ("Zahlungserinnerung", "Freundliche Erinnerung an Ihre offene Rechnung"),
        2 => ("1. Mahnung", "Erste Mahnung gemäß § 286 BGB (Zahlungsverzug)"),
        _ => ("2. Mahnung (Letzte Zahlungsaufforderung)", "Letzte außergerichtliche Zahlungsaufforderung gemäß §§ 286, 288 BGB"),
    }
}

#[derive(Debug, Clone)]
pub struct MahnungPdfSpec {
    pub seller_name: String, pub seller_street: String, pub seller_postal_code: String, pub seller_city: String,
    pub seller_vat_id: String, pub seller_iban: String, pub seller_legal_footer: String, pub brand_color: String,
    pub buyer_name: String, pub invoice_ref: String, pub issue_date: String, pub due_date: String,
    pub stage: u8, pub principal_minor: u64, pub fee_minor: u64, pub interest_minor: u64, pub total_due_minor: u64,
    pub note: String,
}

/// Render a crisp DIN 5008 German `Mahnung` PDF 1.7 with embedded Liberation Sans/Mono TTFs,
/// `WinAnsiEncoding` (`€`, `äöüß`, `§`), optional custom brand accent color, and `EPC069-12` SEPA `GiroCode` QR.
pub fn render_din5008_mahnung_pdf(spec: &MahnungPdfSpec) -> Vec<u8> {
    let (title_de, subtitle_de) = stage_labels(spec.stage);
    let (br, bg, bb) = parse_brand_rgb(&spec.brand_color);
    let ref_label = format!("MAHNUNG-S{}-{}", spec.stage, spec.invoice_ref);
    let epc_payload = if !spec.seller_iban.trim().is_empty() && spec.total_due_minor > 0 {
        render_epc_girocode_payload("", &spec.seller_name, &spec.seller_iban, spec.total_due_minor, &ref_label)
    } else {
        None
    };

    let mut pdf = PdfBuilder::new();
    let add_comp = |p: &mut PdfBuilder, extra: &str, raw: &[u8]| -> usize {
        let z = deflate_bytes(raw);
        let mut b = format!("<< {extra}/Filter /FlateDecode /Length {} >>\nstream\n", z.len()).into_bytes();
        b.extend_from_slice(&z);
        b.extend_from_slice(b"\nendstream");
        p.add_obj(b)
    };
    let sans_file = add_comp(&mut pdf, &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_SANS_TTF.len()), super::pdf_a3_assets::LIBERATION_SANS_TTF);
    let sans_desc = pdf.add_obj(format!(
        "<< /Type /FontDescriptor /FontName /AAAAAA+LiberationSans /Flags 32 /FontBBox [-544 -303 1302 980] /ItalicAngle 0 /Ascent 905 /Descent -212 /CapHeight 688 /StemV 80 /FontFile2 {sans_file} 0 R >>"
    ).into_bytes());
    let font_reg = pdf.add_obj(format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAA+LiberationSans /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {sans_desc} 0 R /Encoding /WinAnsiEncoding >>",
        super::pdf_a3_assets::SANS_WIDTHS
    ).into_bytes());
    let mono_file = add_comp(&mut pdf, &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_MONO_TTF.len()), super::pdf_a3_assets::LIBERATION_MONO_TTF);
    let mono_desc = pdf.add_obj(format!(
        "<< /Type /FontDescriptor /FontName /AAAAAB+LiberationMono /Flags 33 /FontBBox [-482 -300 743 981] /ItalicAngle 0 /Ascent 833 /Descent -300 /CapHeight 659 /StemV 80 /FontFile2 {mono_file} 0 R >>"
    ).into_bytes());
    let font_mono = pdf.add_obj(format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAB+LiberationMono /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {mono_desc} 0 R /Encoding /WinAnsiEncoding >>",
        super::pdf_a3_assets::mono_widths()
    ).into_bytes());

    let mut s = String::new();
    let _ = writeln!(s, "{br:.3} {bg:.3} {bb:.3} rg 0 834 595 8 re f");
    s.push_str("0.68 0.70 0.74 RG 0.5 w 10 544 m 22 544 l 10 421 m 26 421 l 10 246 m 22 246 l S\n");
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 14 Tf 56 798 Td ({}) Tj ET", pdf_escape(&spec.seller_name));
    let seller_meta = [
        spec.seller_street.trim(),
        &format!("{} {}", spec.seller_postal_code.trim(), spec.seller_city.trim()),
        &if spec.seller_vat_id.trim().is_empty() { String::new() } else { format!("USt-IdNr: {}", spec.seller_vat_id.trim()) },
    ].into_iter().map(str::trim).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" | ");
    let _ = writeln!(s, "0.32 0.36 0.40 rg BT /F1 8.5 Tf 56 783 Td ({}) Tj ET", pdf_escape(&seller_meta));
    s.push_str("0.96 0.97 0.96 rg 370 752 178 56 re f 0.84 0.86 0.85 RG 0.6 w 370 752 178 56 re S\n");
    let _ = writeln!(
        s,
        "0.08 0.11 0.14 rg BT /F1 9 Tf 380 794 Td ({}) Tj 0 -12 Td (Rechnung: {}) Tj 0 -12 Td (Datum: {}) Tj 0 -12 Td (Zahlungsziel: {}) Tj ET",
        pdf_escape(title_de), pdf_escape(&spec.invoice_ref), pdf_escape(&spec.issue_date), pdf_escape(&spec.due_date)
    );
    let sender_mini = format!("{} · {} · {} {}", spec.seller_name, spec.seller_street, spec.seller_postal_code, spec.seller_city);
    let _ = writeln!(s, "0.42 0.46 0.50 rg BT /F1 6.8 Tf 56 728 Td ({}) Tj ET 0.78 0.80 0.82 RG 0.4 w 56 725 m 290 725 l S", pdf_escape(&sender_mini));
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 10.5 Tf 56 708 Td ({}) Tj ET", pdf_escape(&spec.buyer_name));
    let _ = writeln!(s, "{br:.3} {bg:.3} {bb:.3} rg BT /F1 15 Tf 56 636 Td ({}) Tj ET", pdf_escape(title_de));
    let _ = writeln!(s, "0.28 0.32 0.36 rg BT /F1 9.5 Tf 56 618 Td ({}) Tj ET", pdf_escape(subtitle_de));

    let body_p1 = match spec.stage {
        1 => format!("trotz Fälligkeit konnten wir für die Rechnung {} noch keinen Zahlungseingang feststellen.", spec.invoice_ref),
        2 => format!("leider ist trotz Zahlungserinnerung noch kein Ausgleich der Rechnung {} bei uns eingegangen.", spec.invoice_ref),
        _ => format!("trotz vorheriger Mahnungen ist der offene Betrag zur Rechnung {} weiterhin unbeglichen.", spec.invoice_ref),
    };
    let body_p2 = match spec.stage {
        1 => format!("Sollte sich Ihre Überweisung mit diesem Schreiben gekreuzt haben, betrachten Sie diese Nachricht bitte als gegenstandslos. Andernfalls bitten wir um Ausgleich bis zum {}.", spec.due_date),
        2 => format!("Wir bitten Sie, den unten aufgeführten Gesamtbetrag bis spätestens {} auf das genannte Konto zu überweisen.", spec.due_date),
        _ => format!("Wir setzen Ihnen eine letzte Frist bis zum {}. Nach fruchtlosem Ablauf behalten wir uns die Einleitung des gerichtlichen Mahnverfahrens vor.", spec.due_date),
    };
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 9.6 Tf 56 592 Td (Sehr geehrte Damen und Herren,) Tj 0 -16 Td ({}) Tj 0 -16 Td ({}) Tj ET",
        pdf_escape(&body_p1), pdf_escape(&body_p2.chars().take(102).collect::<String>()));
    if body_p2.chars().count() > 102 {
        let rest: String = body_p2.chars().skip(102).collect();
        let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 9.6 Tf 56 546 Td ({}) Tj ET", pdf_escape(&rest));
    }

    let _ = writeln!(s, "0.93 0.95 0.94 rg 52 504 496 18 re f {br:.3} {bg:.3} {bb:.3} RG 0.8 w 52 504 m 548 504 l S");
    let _ = writeln!(s, "0.08 0.14 0.13 rg BT /F2 8.8 Tf 56 509 Td (Position                                                Betrag) Tj ET");
    let rows = [
        (format!("Offener Rechnungsbetrag ({})", spec.invoice_ref), spec.principal_minor),
        (format!("Mahngebühr (Stufe {})", spec.stage), spec.fee_minor),
        ("Verzugszinsen (§ 288 BGB)".to_owned(), spec.interest_minor),
    ];
    let mut y = 486_i32;
    for (label, amt) in rows {
        let line = format!("{:<52} EUR {:>9}", label.chars().take(52).collect::<String>(), format_eur(amt));
        let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F2 8.8 Tf 56 {y} Td ({}) Tj ET", pdf_escape(&line));
        y -= 18;
    }
    let _ = writeln!(s, "0.93 0.96 0.95 rg 52 414 378 22 re f {br:.3} {bg:.3} {bb:.3} RG 0.8 w 52 414 378 22 re S");
    let _ = writeln!(
        s,
        "0.06 0.18 0.16 rg BT /F1 10.5 Tf 60 421 Td ({}) Tj ET",
        pdf_escape(&format!("Gesamtbetrag fällig bis {}: {} €", spec.due_date, format_eur(spec.total_due_minor)))
    );
    if !spec.note.trim().is_empty() {
        let _ = writeln!(s, "0.28 0.32 0.36 rg BT /F1 8.6 Tf 56 390 Td ({}) Tj ET", pdf_escape(&format!("Hinweis: {}", spec.note.trim())));
    }
    let pay_line1 = format!("Bitte überweisen Sie unter Angabe des Verwendungszwecks: {ref_label}");
    let pay_line2 = format!("Empfänger: {} | IBAN: {}", spec.seller_name, spec.seller_iban);
    let _ = writeln!(
        s,
        "0.28 0.32 0.36 rg BT /F1 8.5 Tf 56 364 Td ({}) Tj 0 -14 Td ({}) Tj ET",
        pdf_escape(&pay_line1), pdf_escape(&pay_line2)
    );
    if let Some(ref payload) = epc_payload {
        s.push_str(&render_qr_pdf_ops(payload, 445.0, 290.0, 92.0));
        s.push_str("0.28 0.32 0.36 rg BT /F1 7.5 Tf 445 278 Td (SEPA GiroCode QR) Tj ET\n");
    }
    if !spec.seller_legal_footer.trim().is_empty() {
        let _ = writeln!(s, "0.84 0.86 0.88 RG 0.4 w 52 44 m 548 44 l S 0.42 0.46 0.50 rg BT /F1 7.2 Tf 56 32 Td ({}) Tj ET", pdf_escape(&spec.seller_legal_footer));
    }

    let content_id = add_comp(&mut pdf, "", s.as_bytes());
    let single_page_id = pdf.objects_len() + 1;
    let page_tree_id = single_page_id + 1;
    let _ = pdf.add_obj(format!(
        "<< /Type /Page /Parent {page_tree_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_reg} 0 R /F2 {font_mono} 0 R >> >> /Contents {content_id} 0 R >>"
    ).into_bytes());
    let pages_obj = pdf.add_obj(format!("<< /Type /Pages /Kids [{single_page_id} 0 R] /Count 1 >>").into_bytes());
    let catalog_id = pdf.add_obj(format!("<< /Type /Catalog /Pages {pages_obj} 0 R >>").into_bytes());
    let info_id = pdf.add_obj(format!(
        "<< /Title ({} {}) /Author ({}) /Producer (Statera DIN 5008 Mahnung Engine) >>",
        pdf_escape(title_de), pdf_escape(&spec.invoice_ref), pdf_escape(&spec.seller_name)
    ).into_bytes());
    pdf.finish(catalog_id, info_id)
}

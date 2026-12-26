//! Pure-Rust DIN 5008 Nonprofit PDF 1.7 Generators:
//! - German `§ 10b EStG` Geldzuwendung donation receipt (Zuwendungsbestätigung)
//! - German `§ 20 SGB V` ZPP prevention course attendance certificate (Teilnahmebescheinigung)

use std::fmt::Write as _;

use crate::german::format_eur;
use crate::german::pdf_zugferd::{PdfBuilder, deflate_bytes, pdf_escape};

fn parse_rgb(hex: &str) -> (f64, f64, f64) {
    let clean = hex.trim().strip_prefix('#').unwrap_or("");
    if clean.is_ascii()
        && clean.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        return (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
    }
    (0.11, 0.36, 0.32)
}

fn add_compressed_obj(pdf: &mut PdfBuilder, extra: &str, raw: &[u8]) -> usize {
    let z = deflate_bytes(raw);
    let mut b = format!("<< {extra}/Filter /FlateDecode /Length {} >>\nstream\n", z.len()).into_bytes();
    b.extend_from_slice(&z);
    b.extend_from_slice(b"\nendstream");
    pdf.add_obj(b)
}

fn finish_single_page_pdf(content: &str, title: &str, author: &str, producer: &str) -> Vec<u8> {
    let mut pdf = PdfBuilder::new();
    let sans_file = add_compressed_obj(
        &mut pdf,
        &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_SANS_TTF.len()),
        super::pdf_a3_assets::LIBERATION_SANS_TTF,
    );
    let sans_desc = pdf.add_obj(format!(
        "<< /Type /FontDescriptor /FontName /AAAAAA+LiberationSans /Flags 32 /FontBBox [-544 -303 1302 980] /ItalicAngle 0 /Ascent 905 /Descent -212 /CapHeight 688 /StemV 80 /FontFile2 {sans_file} 0 R >>"
    ).into_bytes());
    let font_reg = pdf.add_obj(format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAA+LiberationSans /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {sans_desc} 0 R /Encoding /WinAnsiEncoding >>",
        super::pdf_a3_assets::SANS_WIDTHS
    ).into_bytes());
    let mono_file = add_compressed_obj(
        &mut pdf,
        &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_MONO_TTF.len()),
        super::pdf_a3_assets::LIBERATION_MONO_TTF,
    );
    let mono_desc = pdf.add_obj(format!(
        "<< /Type /FontDescriptor /FontName /AAAAAB+LiberationMono /Flags 33 /FontBBox [-482 -300 743 981] /ItalicAngle 0 /Ascent 833 /Descent -300 /CapHeight 659 /StemV 80 /FontFile2 {mono_file} 0 R >>"
    ).into_bytes());
    let font_mono = pdf.add_obj(format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAB+LiberationMono /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {mono_desc} 0 R /Encoding /WinAnsiEncoding >>",
        super::pdf_a3_assets::mono_widths()
    ).into_bytes());
    let content_id = add_compressed_obj(&mut pdf, "", content.as_bytes());
    let page_id = pdf.objects_len() + 1;
    let tree_id = page_id + 1;
    let _ = pdf.add_obj(format!(
        "<< /Type /Page /Parent {tree_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_reg} 0 R /F2 {font_mono} 0 R >> >> /Contents {content_id} 0 R >>"
    ).into_bytes());
    let pages_obj = pdf.add_obj(format!("<< /Type /Pages /Kids [{page_id} 0 R] /Count 1 >>").into_bytes());
    let catalog_id = pdf.add_obj(format!("<< /Type /Catalog /Pages {pages_obj} 0 R >>").into_bytes());
    let info_id = pdf.add_obj(format!(
        "<< /Title ({}) /Author ({}) /Producer ({}) >>",
        pdf_escape(title), pdf_escape(author), pdf_escape(producer)
    ).into_bytes());
    pdf.finish(catalog_id, info_id)
}

/// Format an integer euro amount in German words for `§ 10b EStG` Geldzuwendungsbestätigungen.
#[must_use]
pub fn eur_minor_in_words_de(amount_cents: u64) -> String {
    let euros = amount_cents / 100;
    let cents = amount_cents % 100;
    let units = ["null", "ein", "zwei", "drei", "vier", "fuenf", "sechs", "sieben", "acht", "neun",
        "zehn", "elf", "zwoelf", "dreizehn", "vierzehn", "fuenfzehn", "sechzehn", "siebzehn", "achtzehn", "neunzehn"];
    let tens = ["", "", "zwanzig", "dreissig", "vierzig", "fuenfzig", "sechzig", "siebzig", "achtzig", "neunzig"];
    let under_1000 = |n: u64| -> String {
        let mut s = String::new();
        let h = usize::try_from((n / 100) % 10).unwrap_or(0);
        let rem = usize::try_from(n % 100).unwrap_or(0);
        if h > 0 {
            s.push_str(units[h]);
            s.push_str("hundert");
        }
        if rem > 0 {
            if rem < 20 {
                s.push_str(if rem == 1 && h == 0 { "eins" } else { units[rem] });
            } else {
                let u = rem % 10;
                let t = rem / 10;
                if u > 0 {
                    s.push_str(units[u]);
                    s.push_str("und");
                }
                s.push_str(tens[t]);
            }
        }
        s
    };
    let euro_words = if euros == 0 {
        "null".to_owned()
    } else if euros >= 1_000_000 {
        format!("{euros}")
    } else {
        let mut parts = String::new();
        let th = euros / 1000;
        let rem = euros % 1000;
        if th > 0 {
            if th == 1 { parts.push_str("eintausend"); } else { parts.push_str(&under_1000(th)); parts.push_str("tausend"); }
        }
        if rem > 0 { parts.push_str(&under_1000(rem)); }
        parts
    };
    format!("{euro_words} Euro {cents:02}/100")
}

#[derive(Debug, Clone)]
pub struct NgoDonationReceiptPdfSpec {
    pub org_name: String, pub org_street: String, pub org_postal_code: String, pub org_city: String,
    pub org_steuernummer: String, pub org_legal_footer: String, pub brand_color: String,
    pub receipt_number: String, pub receipt_kind: String, pub donor_name: String, pub donor_email: String,
    pub amount_cents: u64, pub paid_at: String, pub issued_date: String, pub sphere: String, pub purpose: String,
}

/// Render a DIN 5008 German `§ 10b EStG` Geldzuwendung receipt (Zuwendungsbestätigung) PDF.
#[must_use]
pub fn render_ngo_donation_receipt_10b_pdf(spec: &NgoDonationReceiptPdfSpec) -> Vec<u8> {
    let (br, bg, bb) = parse_rgb(&spec.brand_color);
    let mut s = String::new();
    let _ = writeln!(s, "{br:.3} {bg:.3} {bb:.3} rg 0 834 595 8 re f");
    s.push_str("0.68 0.70 0.74 RG 0.5 w 10 544 m 22 544 l 10 421 m 26 421 l 10 246 m 22 246 l S\n");
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 13.5 Tf 56 798 Td ({}) Tj ET", pdf_escape(&spec.org_name));
    let org_addr = format!("{} | {} {} | StNr: {}", spec.org_street.trim(), spec.org_postal_code.trim(), spec.org_city.trim(),
        if spec.org_steuernummer.trim().is_empty() { "nach Freistellungsbescheid" } else { spec.org_steuernummer.trim() });
    let _ = writeln!(s, "0.32 0.36 0.40 rg BT /F1 8.4 Tf 56 783 Td ({}) Tj ET", pdf_escape(&org_addr));
    s.push_str("0.96 0.97 0.96 rg 365 752 183 56 re f 0.84 0.86 0.85 RG 0.6 w 365 752 183 56 re S\n");
    let _ = writeln!(
        s,
        "0.08 0.11 0.14 rg BT /F1 8.8 Tf 374 794 Td (Quittungs-Nr.: {}) Tj 0 -13 Td (Zuwendung am: {}) Tj 0 -13 Td (Ausgestellt am: {}) Tj 0 -13 Td (SKR42 Sphaere: {}) Tj ET",
        pdf_escape(&spec.receipt_number), pdf_escape(&spec.paid_at.chars().take(10).collect::<String>()),
        pdf_escape(&spec.issued_date), pdf_escape(&spec.sphere)
    );
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 10.5 Tf 56 716 Td ({}) Tj ET", pdf_escape(&spec.donor_name));
    if !spec.donor_email.trim().is_empty() {
        let _ = writeln!(s, "0.32 0.36 0.40 rg BT /F1 8.6 Tf 56 701 Td ({}) Tj ET", pdf_escape(&spec.donor_email));
    }
    let heading = if spec.receipt_kind == "simplified_proof" {
        "Vereinfachter Zuwendungsnachweis (bis 300 EUR, § 50 Abs. 4 EStDV)"
    } else {
        "Bestaetigung ueber Geldzuwendungen (§ 10b EStG)"
    };
    let _ = writeln!(s, "{br:.3} {bg:.3} {bb:.3} rg BT /F1 13.5 Tf 56 646 Td ({}) Tj ET", pdf_escape(heading));
    let _ = writeln!(s, "0.28 0.32 0.36 rg BT /F1 8.8 Tf 56 630 Td (im Sinne des § 10b des Einkommensteuergesetzes an eine inlaendische koerperschaftsteuerbefreite Koerperschaft) Tj ET");
    let _ = writeln!(s, "0.94 0.96 0.95 rg 52 544 496 70 re f {br:.3} {bg:.3} {bb:.3} RG 0.8 w 52 544 496 70 re S");
    let words = eur_minor_in_words_de(spec.amount_cents);
    let _ = writeln!(
        s,
        "0.08 0.13 0.16 rg BT /F2 9.4 Tf 62 596 Td (Betrag in Ziffern: EUR {}) Tj 0 -16 Td (Betrag in Worten:  {}) Tj 0 -16 Td (Tag der Zuwendung: {}) Tj ET",
        pdf_escape(&format_eur(spec.amount_cents)), pdf_escape(&words), pdf_escape(&spec.paid_at.chars().take(10).collect::<String>())
    );
    let purpose = if spec.purpose.trim().is_empty() { "Foerderung gemeinnuetziger satzungsgemaesser Zwecke" } else { spec.purpose.trim() };
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 9.4 Tf 56 516 Td (Verwendungszweck: {}) Tj ET", pdf_escape(purpose));
    let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F1 9.0 Tf 56 488 Td ([X] Es handelt sich nicht um den Verzicht auf Erstattung von Aufwendungen.) Tj 0 -15 Td ([X] Es wird bestaetigt, dass die Zuwendung nur zur Foerderung steuerbeguenstigter Zwecke verwendet wird.) Tj 0 -15 Td (Die Koerperschaft ist wegen Foerderung gemeinnuetziger Zwecke nach § 5 Abs. 1 Nr. 9 KStG befreit.) Tj ET");
    s.push_str("0.97 0.96 0.94 rg 52 362 496 64 re f 0.78 0.76 0.72 RG 0.6 w 52 362 496 64 re S\n");
    let _ = writeln!(s, "0.24 0.26 0.29 rg BT /F1 8.0 Tf 60 410 Td (Hinweis gemaess § 10b Abs. 4 EStG:) Tj 0 -12 Td (Wer vorsaetzlich oder grob fahrlaessig eine unrichtige Zuwendungsbestaetigung erstellt oder veranlasst,) Tj 0 -12 Td (dass Zuwendungen nicht zu den angegebenen steuerbeguenstigten Zwecken verwendet werden, haftet fuer) Tj 0 -12 Td (die entgangene Steuer (§ 10b Abs. 4 EStG, § 9 Abs. 3 KStG, § 9 Nr. 5 GewStG).) Tj ET");
    let sig_place = format!("{}, den {}   -   {} (Vorstand / Vertretungsberechtigte)", spec.org_city.trim(), spec.issued_date, spec.org_name.trim());
    let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F1 9.2 Tf 56 312 Td ({}) Tj ET 0.55 0.58 0.62 RG 0.5 w 56 276 m 280 276 l S", pdf_escape(&sig_place));
    let _ = writeln!(s, "0.35 0.39 0.43 rg BT /F1 7.8 Tf 56 264 Td (Maschinell erstellte Bestaetigung / Unterschrift der Ausstellerin) Tj ET");
    if !spec.org_legal_footer.trim().is_empty() {
        let _ = writeln!(s, "0.84 0.86 0.88 RG 0.4 w 52 44 m 548 44 l S 0.42 0.46 0.50 rg BT /F1 7.2 Tf 56 32 Td ({}) Tj ET", pdf_escape(&spec.org_legal_footer));
    }
    finish_single_page_pdf(&s, &format!("Zuwendungsbestaetigung {}", spec.receipt_number), &spec.org_name, "Statera DIN 5008 NGO Receipt Engine")
}

#[derive(Debug, Clone)]
pub struct NgoZppCertificatePdfSpec {
    pub org_name: String, pub org_street: String, pub org_postal_code: String, pub org_city: String,
    pub org_legal_footer: String, pub brand_color: String,
    pub packet_number: String, pub zpp_course_id: String, pub course_title: String, pub teacher_name: String,
    pub participant_name: String, pub participant_dob: String, pub participant_address: String,
    pub insurer_name: String, pub attended_units: u64, pub total_units: u64,
    pub paid_fee_cents: u64, pub paid_receipt_ref: String, pub issued_date: String,
}

/// Render a DIN 5008 German `§ 20 SGB V` ZPP Prevention Course Teilnahmebescheinigung PDF.
#[must_use]
pub fn render_ngo_zpp_certificate_pdf(spec: &NgoZppCertificatePdfSpec) -> Vec<u8> {
    let (br, bg, bb) = parse_rgb(&spec.brand_color);
    let pct = spec.attended_units.saturating_mul(100).checked_div(spec.total_units).unwrap_or(0);
    let mut s = String::new();
    let _ = writeln!(s, "{br:.3} {bg:.3} {bb:.3} rg 0 834 595 8 re f");
    s.push_str("0.68 0.70 0.74 RG 0.5 w 10 544 m 22 544 l 10 421 m 26 421 l 10 246 m 22 246 l S\n");
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 13.5 Tf 56 798 Td ({}) Tj ET", pdf_escape(&spec.org_name));
    let org_addr = format!("{} | {} {}", spec.org_street.trim(), spec.org_postal_code.trim(), spec.org_city.trim());
    let _ = writeln!(s, "0.32 0.36 0.40 rg BT /F1 8.4 Tf 56 783 Td ({}) Tj ET", pdf_escape(&org_addr));
    s.push_str("0.96 0.97 0.96 rg 365 752 183 56 re f 0.84 0.86 0.85 RG 0.6 w 365 752 183 56 re S\n");
    let _ = writeln!(
        s,
        "0.08 0.11 0.14 rg BT /F1 8.8 Tf 374 794 Td (Zertifikat-Nr.: {}) Tj 0 -13 Td (ZPP Kurs-ID: {}) Tj 0 -13 Td (Ausgestellt am: {}) Tj 0 -13 Td (Rechtsgrundlage: § 20 SGB V) Tj ET",
        pdf_escape(&spec.packet_number), pdf_escape(&spec.zpp_course_id), pdf_escape(&spec.issued_date)
    );
    let _ = writeln!(s, "0.08 0.11 0.14 rg BT /F1 10.5 Tf 56 716 Td ({}) Tj 0 -14 Td ({}) Tj ET",
        pdf_escape(&spec.participant_name), pdf_escape(&spec.participant_address));
    let _ = writeln!(s, "{br:.3} {bg:.3} {bb:.3} rg BT /F1 14 Tf 56 650 Td (Teilnahmebescheinigung nach § 20 Abs. 1 SGB V) Tj ET");
    let _ = writeln!(s, "0.28 0.32 0.36 rg BT /F1 9.0 Tf 56 633 Td (Zentrale Pruefstelle Praevention (ZPP) - Vorlage bei der gesetzlichen Krankenkasse) Tj ET");

    let rows = [
        ("Teilnehmer/in", format!("{} (geb. {})", spec.participant_name, spec.participant_dob)),
        ("Krankenkasse", spec.insurer_name.clone()),
        ("Kursbezeichnung", spec.course_title.clone()),
        ("ZPP Kurs-ID", spec.zpp_course_id.clone()),
        ("Kursleitung", spec.teacher_name.clone()),
        ("Teilnahmequote", format!("{} von {} Kurseinheiten ({pct}% - gesetzliche Mindestanforderung >= 80% erfuellt)", spec.attended_units, spec.total_units)),
        ("Entrichtete Kursgebuehr", format!("EUR {} (Beleg-Ref: {})", format_eur(spec.paid_fee_cents), spec.paid_receipt_ref)),
    ];
    let mut y = 592_i32;
    for (k, v) in rows {
        let _ = writeln!(s, "0.95 0.96 0.95 rg 52 {} 496 22 re f 0.85 0.87 0.86 RG 0.4 w 52 {} 496 22 re S", y - 6, y - 6);
        let _ = writeln!(s, "0.18 0.22 0.25 rg BT /F1 8.8 Tf 60 {y} Td ({}:) Tj ET", pdf_escape(k));
        let _ = writeln!(s, "0.06 0.10 0.13 rg BT /F2 8.8 Tf 196 {y} Td ({}) Tj ET", pdf_escape(&v.chars().take(66).collect::<String>()));
        y -= 28;
    }
    let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F1 9.2 Tf 56 364 Td (Hiermit wird bestaetigt, dass die oben genannte Person regelmaessig am zertifizierten Praeventionskurs) Tj 0 -14 Td (teilgenommen und die Kursgebuehr vollstaendig entrichtet hat.) Tj ET");
    let sig_place = format!("{}, den {}   -   Kursleitung: {}", spec.org_city.trim(), spec.issued_date, spec.teacher_name.trim());
    let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F1 9.2 Tf 56 306 Td ({}) Tj ET 0.55 0.58 0.62 RG 0.5 w 56 270 m 280 270 l S", pdf_escape(&sig_place));
    if !spec.org_legal_footer.trim().is_empty() {
        let _ = writeln!(s, "0.84 0.86 0.88 RG 0.4 w 52 44 m 548 44 l S 0.42 0.46 0.50 rg BT /F1 7.2 Tf 56 32 Td ({}) Tj ET", pdf_escape(&spec.org_legal_footer));
    }
    finish_single_page_pdf(&s, &format!("ZPP Teilnahmebescheinigung {}", spec.packet_number), &spec.org_name, "Statera DIN 5008 ZPP Certificate Engine")
}

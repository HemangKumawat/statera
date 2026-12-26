//! Pure-Rust DIN 5008 Multi-Page Vector PDF 1.7 + Embedded `ZUGFeRD 2.3` / `EN 16931`
//! (`factur-x.xml`, Factur-X `fx:` XMP schema, and vector `EPC069-12` SEPA `GiroCode` QR)
//! AND `PAdES` eIDAS SES/AES Signed Contract PDF (`D18`).

use std::fmt::Write as _;
use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde::{Deserialize, Serialize};
use statera_core::banking::{encode_qr_matrix, render_epc_girocode_payload};
use statera_core::idempotency::summarize_de_invoice;

use crate::german::xrechnung::{DeInvoiceExtended, render_facturx_cii_xml};
use crate::german::format_eur;

/// 3 German Quote / Invoice display modes (`O3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteDisplayMode {
    Itemized,
    Grouped,
    LumpSum,
}

pub(super) fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let winansi = match ch {
            'ä' => "\\344",
            'ö' => "\\366",
            'ü' => "\\374",
            'Ä' => "\\304",
            'Ö' => "\\326",
            'Ü' => "\\334",
            'ß' => "\\337",
            '€' => "\\200",
            '–' => "\\226",
            '—' => "\\227",
            '·' => "\\267",
            '§' => "\\247",
            '„' => "\\204",
            '“' => "\\223",
            '’' => "\\222",
            'é' => "\\351",
            'è' => "\\350",
            '°' => "\\260",
            '×' => "\\327",
            '²' => "\\262",
            '³' => "\\263",
            _ => "",
        };
        if !winansi.is_empty() {
            out.push_str(winansi);
            continue;
        }
        match ch {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

pub(super) fn deflate_bytes(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(raw);
    enc.finish().unwrap_or_else(|_| raw.to_vec())
}

pub(super) fn render_qr_pdf_ops(payload: &str, x_pt: f64, y_pt: f64, size_pt: f64) -> String {
    let Some(mat) = encode_qr_matrix(payload) else {
        return String::new();
    };
    let n = mat.len();
    if n == 0 {
        return String::new();
    }
    let cell = size_pt / f64::from(u32::try_from(n).unwrap_or(25));
    let mut ops = String::new();
    let _ = writeln!(ops, "q 0 0 0 rg");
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

pub(super) struct PdfBuilder {
    objects: Vec<Vec<u8>>,
}

impl PdfBuilder {
    pub(super) const fn new() -> Self {
        Self { objects: Vec::new() }
    }

    pub(super) const fn objects_len(&self) -> usize {
        self.objects.len()
    }

    pub(super) fn add_obj(&mut self, body: Vec<u8>) -> usize {
        self.objects.push(body);
        self.objects.len()
    }

    pub(super) fn finish(self, catalog_id: usize, info_id: usize) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets = vec![0usize; self.objects.len() + 1];
        for (idx, body) in self.objects.iter().enumerate() {
            let obj_num = idx + 1;
            offsets[obj_num] = out.len();
            let _ = writeln!(out, "{obj_num} 0 obj");
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let doc_id = &statera_pqc::sha3_256_hex(&out)[..32];
        let xref_pos = out.len();
        let _ = writeln!(out, "xref\n0 {}", self.objects.len() + 1);
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in offsets.iter().skip(1) {
            let _ = writeln!(out, "{off:010} 00000 n ");
        }
        let _ = write!(
            out,
            "trailer\n<< /Size {} /Root {catalog_id} 0 R /Info {info_id} 0 R /ID [<{doc_id}> <{doc_id}>] >>\nstartxref\n{xref_pos}\n%%EOF\n",
            self.objects.len() + 1
        );
        out
    }
}

/// Render a multi-page DIN 5008 German Invoice / Quote as an ISO 19005-3 (`PDF/A-3b`) document
/// with embedded Liberation TrueType fonts, sRGB ICC `/OutputIntents`, `ZUGFeRD 2.3` / `EN 16931`
/// `factur-x.xml` (`/AF` `/EmbeddedFiles`, suppressed on `ANG-*` quotes), and EPC069-12 `GiroCode` QR.
pub fn render_din5008_zugferd_pdfa3(
    ext: &DeInvoiceExtended,
    mode: QuoteDisplayMode,
) -> Vec<u8> {
    let spec = &ext.base;
    let summary = summarize_de_invoice(&spec.lines);
    let facturx_xml = render_facturx_cii_xml(ext);

    let mut row_lines: Vec<String> = Vec::new();
    match mode {
        QuoteDisplayMode::Itemized => {
            for (i, l) in spec.lines.iter().enumerate() {
                let qty = ext.line_quantities.get(i).copied().filter(|&q| q > 0).unwrap_or(1);
                let vat_pct = l.rate_bps / 100;
                row_lines.push(format!(
                    "{:>2}. {:>3}x {:<40} {:>2}%  EUR {:>9}",
                    i + 1, qty, l.description.chars().take(40).collect::<String>(), vat_pct, format_eur(l.net_minor)
                ));
            }
        }
        QuoteDisplayMode::Grouped => {
            if summary.net_19 > 0 {
                row_lines.push(format!("01. Leistungen 19% MwSt (Netto)                     19%   EUR {:>9}", format_eur(summary.net_19)));
            }
            if summary.net_7 > 0 {
                row_lines.push(format!("02. Speisen / Leistungen 7% MwSt (Netto)             7%   EUR {:>9}", format_eur(summary.net_7)));
            }
            if summary.net_0 > 0 {
                row_lines.push(format!("03. Steuerfreie Leistungen 0% MwSt (Netto)           0%   EUR {:>9}", format_eur(summary.net_0)));
            }
        }
        QuoteDisplayMode::LumpSum => {
            let net_total = summary.net_19 + summary.net_7 + summary.net_0;
            row_lines.push(format!(
                "01. Pauschalangebot gemäß Leistungsbeschreibung          EUR {:>10}",
                format_eur(net_total)
            ));
        }
    }

    // Paginate rows across A4 pages (34 rows on page 1 after DIN 5008 address window, 46 on continuation pages)
    let mut pages_rows: Vec<Vec<String>> = Vec::new();
    let first_cap = 26usize;
    let next_cap = 44usize;
    if row_lines.is_empty() {
        pages_rows.push(Vec::new());
    } else {
        let first_end = row_lines.len().min(first_cap);
        pages_rows.push(row_lines[0..first_end].to_vec());
        let mut idx = first_end;
        while idx < row_lines.len() {
            let end = (idx + next_cap).min(row_lines.len());
            pages_rows.push(row_lines[idx..end].to_vec());
            idx = end;
        }
    }
    // Ensure final page always has clearance above the totals summary card + SEPA GiroCode QR (y >= 245pt).
    let last_rows = pages_rows.last().map_or(0, Vec::len);
    let last_max = if pages_rows.len() == 1 { 20usize } else { 31usize };
    if last_rows > last_max {
        pages_rows.push(Vec::new());
    }
    let page_count = pages_rows.len();

    let is_quote = spec.invoice_number.starts_with("ANG-");
    let is_credit_note = ext.invoice_type_code == 381;
    // § 14c UStG & credit-note protection: NEVER attach a payable SEPA GiroCode QR to quotes or credit notes (381)!
    let epc_payload = if is_quote || is_credit_note {
        None
    } else {
        render_epc_girocode_payload(
            &ext.seller_bic, &spec.seller_name, &ext.seller_iban,
            summary.gross_total.saturating_sub(ext.prepaid_minor), &spec.invoice_number,
        )
    };

    let mut pdf = PdfBuilder::new();
    let add_compressed_stream = |p: &mut PdfBuilder, dict_extra: &str, raw: &[u8]| -> usize {
        let z = deflate_bytes(raw);
        let mut b = format!("<< {dict_extra}/Filter /FlateDecode /Length {} >>\nstream\n", z.len()).into_bytes();
        b.extend_from_slice(&z);
        b.extend_from_slice(b"\nendstream");
        p.add_obj(b)
    };
    let sans_file = add_compressed_stream(&mut pdf, &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_SANS_TTF.len()), super::pdf_a3_assets::LIBERATION_SANS_TTF);
    let sans_desc = pdf.add_obj(format!(
        "<< /Type /FontDescriptor /FontName /AAAAAA+LiberationSans /Flags 32 /FontBBox [-544 -303 1302 980] /ItalicAngle 0 /Ascent 905 /Descent -212 /CapHeight 688 /StemV 80 /FontFile2 {sans_file} 0 R >>"
    ).into_bytes());
    let font_reg = pdf.add_obj(format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAA+LiberationSans /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {sans_desc} 0 R /Encoding /WinAnsiEncoding >>",
        super::pdf_a3_assets::SANS_WIDTHS
    ).into_bytes());
    let mono_file = add_compressed_stream(&mut pdf, &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_MONO_TTF.len()), super::pdf_a3_assets::LIBERATION_MONO_TTF);
    let mono_desc = pdf.add_obj(format!(
        "<< /Type /FontDescriptor /FontName /AAAAAB+LiberationMono /Flags 33 /FontBBox [-482 -300 743 981] /ItalicAngle 0 /Ascent 833 /Descent -300 /CapHeight 659 /StemV 80 /FontFile2 {mono_file} 0 R >>"
    ).into_bytes());
    let font_mono = pdf.add_obj(format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAB+LiberationMono /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {mono_desc} 0 R /Encoding /WinAnsiEncoding >>",
        super::pdf_a3_assets::mono_widths()
    ).into_bytes());
    let icc_id = add_compressed_stream(&mut pdf, "/N 3 ", super::pdf_a3_assets::SRGB_ICC_PROFILE);
    let output_intent_id = pdf.add_obj(format!(
        "<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB IEC61966-2.1) /RegistryName (http://www.color.org) /Info (sRGB IEC61966-2.1) /DestOutputProfile {icc_id} 0 R >>"
    ).into_bytes());

    // Attach embedded `factur-x.xml` (ZUGFeRD 2.3 / EN 16931) ONLY on real invoices/credit notes (never on quotes!).
    let mod_date_pdf = format!("D:{}000000Z", spec.issue_date.replace('-', ""));
    let fx_attachment_ids = if is_quote {
        None
    } else {
        let fx_compressed = deflate_bytes(facturx_xml.as_bytes());
        let mut fx_stream = format!(
            "<< /Type /EmbeddedFile /Subtype /text#2Fxml /Filter /FlateDecode /Length {} /Params << /Size {} /ModDate ({}) >> >>\nstream\n",
            fx_compressed.len(), facturx_xml.len(), pdf_escape(&mod_date_pdf)
        ).into_bytes();
        fx_stream.extend_from_slice(&fx_compressed);
        fx_stream.extend_from_slice(b"\nendstream");
        let fx_stream_id = pdf.add_obj(fx_stream);
        let fx_filespec_id = pdf.add_obj(format!(
            "<< /Type /Filespec /F (factur-x.xml) /UF (factur-x.xml) /Desc (ZUGFeRD 2.3 / EN 16931 Invoice XML) /AFRelationship /Alternative /EF << /F {fx_stream_id} 0 R /UF {fx_stream_id} 0 R >> >>"
        ).into_bytes());
        let names_id = pdf.add_obj(format!("<< /EmbeddedFiles << /Names [(factur-x.xml) {fx_filespec_id} 0 R] >> >>").into_bytes());
        Some((names_id, fx_filespec_id))
    };

    let doc_label = if is_quote { "Angebot" } else if is_credit_note { "Gutschrift/Storno" } else { "Rechnung" };
    let doc_title = format!("{doc_label} {}", spec.invoice_number);
    let producer = if is_quote { "Statera DIN 5008 Quote PDF/A-3b Engine" } else { "Statera PDF/A-3b + ZUGFeRD 2.3 EN 16931 Engine" };
    let xmp = super::pdf_a3_assets::build_xmp_pdfa3b(&doc_title, &spec.seller_name, &spec.invoice_number, producer, is_quote, is_credit_note);
    let mut xmp_obj = format!(
        "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n",
        xmp.len()
    )
    .into_bytes();
    xmp_obj.extend_from_slice(xmp.as_bytes());
    xmp_obj.extend_from_slice(b"\nendstream");
    let metadata_id = pdf.add_obj(xmp_obj);

    let mut page_content_ids = Vec::with_capacity(page_count);
    for (pidx, rows) in pages_rows.iter().enumerate() {
        let mut s = String::new();
        // Brand accent strip + DIN 5008 fold & punch marks (105mm, 148.5mm, 210mm -> y=544pt, 421pt, 246pt)
        s.push_str("0.06 0.46 0.43 rg 0 834 595 8 re f\n");
        s.push_str("0.68 0.70 0.74 RG 0.5 w 10 544 m 22 544 l 10 421 m 26 421 l 10 246 m 22 246 l S\n");
        s.push_str("0.08 0.11 0.14 rg\n");
        let _ = writeln!(
            s,
            "BT /F1 14 Tf 56 798 Td ({}) Tj ET",
            pdf_escape(&spec.seller_name)
        );
        let tax_id_display = if !spec.seller_vat_id.trim().is_empty() {
            format!("USt-IdNr: {}", spec.seller_vat_id.trim())
        } else if !ext.seller_tax_number.trim().is_empty() {
            format!("St.-Nr.: {}", ext.seller_tax_number.trim())
        } else {
            "Steuer-ID n.a.".to_owned()
        };
        let _ = writeln!(
            s,
            "0.32 0.36 0.40 rg BT /F1 8.5 Tf 56 783 Td ({} | {} {} | {}) Tj ET",
            pdf_escape(&ext.seller_street),
            pdf_escape(&ext.seller_postal_code),
            pdf_escape(&ext.seller_city),
            pdf_escape(&tax_id_display),
        );
        if !ext.seller_contact_phone.trim().is_empty() || !ext.seller_contact_email.trim().is_empty() {
            let contact_line = [ext.seller_contact_phone.trim(), ext.seller_contact_email.trim()]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let _ = writeln!(
                s,
                "BT /F1 8 Tf 56 771 Td ({}) Tj ET",
                pdf_escape(&contact_line),
            );
        }
        let svc_date = if ext.service_date.trim().is_empty() { spec.issue_date.as_str() } else { ext.service_date.trim() };
        s.push_str("0.96 0.97 0.96 rg 386 752 162 56 re f 0.84 0.86 0.85 RG 0.6 w 386 752 162 56 re S\n");
        let _ = writeln!(
            s,
            "0.08 0.11 0.14 rg BT /F1 9 Tf 396 794 Td ({}: {}) Tj 0 -12 Td (Datum: {}) Tj 0 -12 Td (Leistungsdatum: {}) Tj 0 -12 Td (Seite {} / {}) Tj ET",
            doc_label, pdf_escape(&spec.invoice_number), pdf_escape(&spec.issue_date), pdf_escape(svc_date), pidx + 1, page_count,
        );

        let mut y = 732_i32;
        if pidx == 0 {
            let sender_mini = format!("{} · {} · {} {}", spec.seller_name, ext.seller_street, ext.seller_postal_code, ext.seller_city);
            let _ = writeln!(
                s,
                "0.42 0.46 0.50 rg BT /F1 6.8 Tf 56 728 Td ({}) Tj ET 0.78 0.80 0.82 RG 0.4 w 56 725 m 290 725 l S",
                pdf_escape(&sender_mini)
            );
            let _ = writeln!(
                s,
                "0.08 0.11 0.14 rg BT /F1 10.5 Tf 56 710 Td ({}) Tj 0 -14 Td ({}) Tj 0 -14 Td ({} {}) Tj ET",
                pdf_escape(&spec.buyer_name), pdf_escape(&ext.buyer_street), pdf_escape(&ext.buyer_postal_code), pdf_escape(&ext.buyer_city),
            );
            y = 632;
        }
        // Shaded table header bar with crisp bottom rule
        let _ = writeln!(
            s,
            "0.93 0.95 0.94 rg 52 {} 496 18 re f 0.06 0.46 0.43 RG 0.8 w 52 {} m 548 {} l S",
            y - 4, y - 4, y - 4
        );
        let _ = writeln!(s, "0.08 0.14 0.13 rg BT /F2 8.8 Tf 56 {y} Td (Pos Mng Beschreibung                             MwSt     Netto) Tj ET");
        y -= 16;
        for (ridx, row) in rows.iter().enumerate() {
            if ridx % 2 == 1 {
                let _ = writeln!(s, "0.98 0.98 0.97 rg 52 {} 496 13 re f", y - 3);
            }
            let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F2 8.6 Tf 56 {y} Td ({}) Tj ET", pdf_escape(row));
            y -= 14;
        }

        if pidx + 1 == page_count {
            let net_total = summary.net_19 + summary.net_7 + summary.net_0;
            let vat_total = summary.vat_19 + summary.vat_7;
            let mut ty = (y - 16).max(182);
            let _ = writeln!(s, "0.84 0.86 0.88 RG 0.6 w 52 {} m 548 {} l S", ty + 12, ty + 12);
            // § 14 Abs. 4 Nr. 8 UStG per-VAT-rate breakdown + exemption notice
            let mut rate_parts = Vec::new();
            if summary.net_19 > 0 { rate_parts.push(format!("19%: Netto {} € + USt {} €", format_eur(summary.net_19), format_eur(summary.vat_19))); }
            if summary.net_7 > 0 { rate_parts.push(format!("7%: Netto {} € + USt {} €", format_eur(summary.net_7), format_eur(summary.vat_7))); }
            if summary.net_0 > 0 { rate_parts.push(format!("0%: Netto {} €", format_eur(summary.net_0))); }
            if !rate_parts.is_empty() {
                let _ = writeln!(s, "0.28 0.32 0.36 rg BT /F1 8 Tf 56 {ty} Td ({}) Tj ET", pdf_escape(&format!("USt-Aufschlüsselung: {}", rate_parts.join(" | "))));
                ty -= 14;
            }
            if let Some(ex_txt) = ext.zero_vat_category.exemption_reason_text() && summary.net_0 > 0 {
                let _ = writeln!(s, "0.28 0.32 0.36 rg BT /F1 8 Tf 56 {ty} Td ({}) Tj ET", pdf_escape(ex_txt));
                ty -= 14;
            }
            let _ = writeln!(
                s,
                "0.93 0.96 0.95 rg 52 {} 378 20 re f 0.06 0.46 0.43 RG 0.8 w 52 {} 378 20 re S",
                ty - 5, ty - 5
            );
            let _ = writeln!(
                s,
                "0.06 0.24 0.22 rg BT /F1 9.8 Tf 60 {ty} Td ({}) Tj ET",
                pdf_escape(&format!("Netto: {} €   |   MwSt: {} €   |   Brutto: {} €", format_eur(net_total), format_eur(vat_total), format_eur(summary.gross_total))),
            );
            let prepaid_eff = ext.prepaid_minor.min(summary.gross_total);
            if prepaid_eff > 0 {
                ty -= 16;
                let _ = writeln!(s, "0.10 0.13 0.16 rg BT /F1 8.5 Tf 56 {ty} Td ({}) Tj ET",
                    pdf_escape(&format!("Abzügl. erhaltene Anzahlungen: -{} €   |   Restbetrag: {} €", format_eur(prepaid_eff), format_eur(summary.gross_total.saturating_sub(prepaid_eff)))));
            }
            let _ = writeln!(
                s,
                "0.28 0.32 0.36 rg BT /F1 8.4 Tf 56 {} Td (IBAN: {} | BIC: {} | {}) Tj ET",
                ty - 18,
                pdf_escape(&ext.seller_iban),
                pdf_escape(&ext.seller_bic),
                pdf_escape(&ext.payment_terms_note),
            );
            if let Some(ref payload) = epc_payload {
                s.push_str(&render_qr_pdf_ops(payload, 445.0, 62.0, 92.0));
                s.push_str("0.28 0.32 0.36 rg BT /F1 7.5 Tf 445 50 Td (0%-Fee SEPA GiroCode) Tj ET\n");
            }
        }
        if !ext.seller_legal_footer.trim().is_empty() {
            let _ = writeln!(
                s,
                "0.84 0.86 0.88 RG 0.4 w 52 44 m 548 44 l S 0.42 0.46 0.50 rg BT /F1 7.2 Tf 56 32 Td ({}) Tj ET",
                pdf_escape(&ext.seller_legal_footer),
            );
        }

        let comp = deflate_bytes(s.as_bytes());
        let mut obj = format!("<< /Filter /FlateDecode /Length {} >>\nstream\n", comp.len()).into_bytes();
        obj.extend_from_slice(&comp);
        obj.extend_from_slice(b"\nendstream");
        page_content_ids.push(pdf.add_obj(obj));
    }

    // Reserve Pages object id right after page objects
    let first_page_id = pdf.objects.len() + 1;
    let pages_obj_id = first_page_id + page_count;
    let mut kids_refs = String::new();
    for (i, cid) in page_content_ids.iter().enumerate() {
        let pid = first_page_id + i;
        let _ = write!(kids_refs, "{pid} 0 R ");
        let _ = pdf.add_obj(
            format!(
                "<< /Type /Page /Parent {pages_obj_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_reg} 0 R /F2 {font_mono} 0 R >> >> /Contents {cid} 0 R >>"
            )
            .into_bytes(),
        );
    }
    let pages_id = pdf.add_obj(
        format!("<< /Type /Pages /Kids [{kids_refs}] /Count {page_count} >>").into_bytes(),
    );
    let af_frag = fx_attachment_ids.map_or_else(String::new, |(nid, fid)| format!(" /Names {nid} 0 R /AF [{fid} 0 R]"));
    let catalog_id = pdf.add_obj(
        format!("<< /Type /Catalog /Pages {pages_id} 0 R /Metadata {metadata_id} 0 R /OutputIntents [{output_intent_id} 0 R]{af_frag} >>").into_bytes(),
    );
    let info_id = pdf.add_obj(
        format!("<< /Title ({}) /Author ({}) /Producer ({producer}) >>", pdf_escape(&doc_title), pdf_escape(&spec.seller_name)).into_bytes(),
    );
    pdf.finish(catalog_id, info_id)
}

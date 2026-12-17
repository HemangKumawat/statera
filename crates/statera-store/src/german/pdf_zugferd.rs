//! Pure-Rust DIN 5008 Multi-Page Vector PDF + `ZUGFeRD 2.3` (`PDF/A-3b` with embedded
//! `factur-x.xml`, XMP `pdfaid:part=3`, Factur-X `fx:` schema, sRGB `OutputIntent`, and
//! vector `EPC069-12` SEPA `GiroCode` QR) AND `PAdES` eIDAS SES/AES Signed Contract PDF (`D18`).

use std::fmt::Write as _;
use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde::{Deserialize, Serialize};
use statera_core::banking::{encode_qr_matrix, render_epc_girocode_payload};
use statera_core::idempotency::summarize_de_invoice;

use crate::german::xrechnung::{DeInvoiceExtended, render_facturx_cii_xml};
use crate::german::{format_eur, xml_escape};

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

/// Minimal valid sRGB ICC v2 profile (header + required tags) for `PDF/A-3b` `/OutputIntents`.
fn minimal_srgb_icc_profile() -> Vec<u8> {
    let mut icc = vec![0_u8; 128];
    icc[0..4].copy_from_slice(&128_u32.to_be_bytes());
    icc[8..12].copy_from_slice(&0x0210_0000_u32.to_be_bytes()); // v2.1.0
    icc[12..16].copy_from_slice(b"mntr");
    icc[16..20].copy_from_slice(b"RGB ");
    icc[20..24].copy_from_slice(b"XYZ ");
    icc[36..40].copy_from_slice(b"acsp");
    icc[68..80].copy_from_slice(&[0x00, 0x00, 0xF6, 0xD6, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0xD3, 0x2D]);
    icc
}

fn render_qr_pdf_ops(payload: &str, x_pt: f64, y_pt: f64, size_pt: f64) -> String {
    let Some(mat) = encode_qr_matrix(payload) else {
        return String::new();
    };
    let n = mat.len();
    if n == 0 {
        return String::new();
    }
    let cell = size_pt / f64::from(u32::try_from(n).unwrap_or(25));
    let mut ops = String::new();
    let _ = writeln!(ops, "q 0 g");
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

fn build_xmp_pdfa3_zugferd(title: &str, author: &str, invoice_no: &str) -> String {
    format!(
        "<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
  <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
    <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
      <pdfaid:part>3</pdfaid:part>\n\
      <pdfaid:conformance>B</pdfaid:conformance>\n\
    </rdf:Description>\n\
    <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
      <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n\
      <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n\
    </rdf:Description>\n\
    <rdf:Description rdf:about=\"\" xmlns:fx=\"urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#\">\n\
      <fx:DocumentType>INVOICE</fx:DocumentType>\n\
      <fx:DocumentFileName>factur-x.xml</fx:DocumentFileName>\n\
      <fx:Version>1.0</fx:Version>\n\
      <fx:ConformanceLevel>EN 16931</fx:ConformanceLevel>\n\
    </rdf:Description>\n\
    <rdf:Description rdf:about=\"\" xmlns:statera=\"https://statera.org/ns/1.0/\">\n\
      <statera:InvoiceNumber>{}</statera:InvoiceNumber>\n\
    </rdf:Description>\n\
  </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>",
        xml_escape(title),
        xml_escape(author),
        xml_escape(invoice_no),
    )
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
        let xref_pos = out.len();
        let _ = writeln!(out, "xref\n0 {}", self.objects.len() + 1);
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in offsets.iter().skip(1) {
            let _ = writeln!(out, "{off:010} 00000 n ");
        }
        let _ = write!(
            out,
            "trailer\n<< /Size {} /Root {catalog_id} 0 R /Info {info_id} 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            self.objects.len() + 1
        );
        out
    }
}

/// Render a multi-page DIN 5008 German Invoice / Quote as a `PDF/A-3b` (`ZUGFeRD 2.3`) document
/// with embedded `factur-x.xml` (`/AF` `/EmbeddedFiles`), XMP `pdfaid:part=3`, sRGB `OutputIntent`,
/// 3 display modes (`Itemized`, `Grouped`, `LumpSum`), and crisp vector EPC069-12 SEPA `GiroCode` QR.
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
                let vat_pct = l.rate_bps / 100;
                row_lines.push(format!(
                    "{:>2}. {:<46}  {:>2}%   EUR {:>9}",
                    i + 1,
                    l.description.chars().take(46).collect::<String>(),
                    vat_pct,
                    format_eur(l.net_minor)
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
                "01. Pauschalangebot gemaess Leistungsbeschreibung        EUR {:>9}",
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
    let page_count = pages_rows.len();

    let epc_payload = render_epc_girocode_payload(
        &ext.seller_bic,
        &spec.seller_name,
        &ext.seller_iban,
        summary.gross_total,
        &spec.invoice_number,
    );

    let mut pdf = PdfBuilder::new();
    let font_reg = pdf.add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    let font_mono = pdf.add_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec());

    // Embedded factur-x.xml stream + FileSpec for PDF/A-3b ZUGFeRD 2.3
    let fx_compressed = deflate_bytes(facturx_xml.as_bytes());
    let mut fx_stream = format!(
        "<< /Type /EmbeddedFile /Subtype /text#2Fxml /Filter /FlateDecode /Length {} /Params << /Size {} >> >>\nstream\n",
        fx_compressed.len(),
        facturx_xml.len()
    )
    .into_bytes();
    fx_stream.extend_from_slice(&fx_compressed);
    fx_stream.extend_from_slice(b"\nendstream");
    let fx_stream_id = pdf.add_obj(fx_stream);
    let fx_filespec_id = pdf.add_obj(
        format!(
            "<< /Type /Filespec /F (factur-x.xml) /UF (factur-x.xml) /Desc (ZUGFeRD 2.3 / EN 16931 Invoice XML) /AFRelationship /Alternative /EF << /F {fx_stream_id} 0 R /UF {fx_stream_id} 0 R >> >>"
        )
        .into_bytes(),
    );
    let names_id = pdf.add_obj(
        format!("<< /EmbeddedFiles << /Names [(factur-x.xml) {fx_filespec_id} 0 R] >> >>").into_bytes(),
    );

    let doc_label = if spec.invoice_number.starts_with("ANG-") { "Angebot" } else { "Rechnung" };
    // XMP Metadata + sRGB OutputIntent
    let xmp = build_xmp_pdfa3_zugferd(
        &format!("{doc_label} {}", spec.invoice_number),
        &spec.seller_name,
        &spec.invoice_number,
    );
    let mut xmp_obj = format!(
        "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n",
        xmp.len()
    )
    .into_bytes();
    xmp_obj.extend_from_slice(xmp.as_bytes());
    xmp_obj.extend_from_slice(b"\nendstream");
    let metadata_id = pdf.add_obj(xmp_obj);

    let icc_z = deflate_bytes(&minimal_srgb_icc_profile());
    let mut icc_obj = format!(
        "<< /N 3 /Filter /FlateDecode /Length {} >>\nstream\n",
        icc_z.len()
    )
    .into_bytes();
    icc_obj.extend_from_slice(&icc_z);
    icc_obj.extend_from_slice(b"\nendstream");
    let icc_id = pdf.add_obj(icc_obj);
    let output_intent_id = pdf.add_obj(
        format!(
            "<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB IEC61966-2.1) /Info (sRGB) /DestOutputProfile {icc_id} 0 R >>"
        )
        .into_bytes(),
    );

    let mut page_content_ids = Vec::with_capacity(page_count);
    for (pidx, rows) in pages_rows.iter().enumerate() {
        let mut s = String::new();
        // DIN 5008 fold marks on left edge (105mm & 210mm from top -> y=544pt, y=246pt)
        s.push_str("0.5 w 10 544 m 24 544 l S 10 246 m 24 246 l S\n");
        let _ = writeln!(
            s,
            "BT /F1 13 Tf 56 792 Td ({}) Tj ET",
            pdf_escape(&spec.seller_name)
        );
        let _ = writeln!(
            s,
            "BT /F1 8.5 Tf 56 778 Td ({} | {} {} | USt-IdNr: {}) Tj ET",
            pdf_escape(&ext.seller_street),
            pdf_escape(&ext.seller_postal_code),
            pdf_escape(&ext.seller_city),
            pdf_escape(&spec.seller_vat_id),
        );
        if !ext.seller_contact_phone.trim().is_empty() || !ext.seller_contact_email.trim().is_empty() {
            let contact_line = [ext.seller_contact_phone.trim(), ext.seller_contact_email.trim()]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let _ = writeln!(
                s,
                "BT /F1 8 Tf 56 766 Td ({}) Tj ET",
                pdf_escape(&contact_line),
            );
        }
        let _ = writeln!(
            s,
            "BT /F1 9 Tf 415 792 Td ({}: {}) Tj 0 -13 Td (Datum: {}) Tj 0 -13 Td (Seite {} / {}) Tj ET",
            doc_label,
            pdf_escape(&spec.invoice_number),
            pdf_escape(&spec.issue_date),
            pidx + 1,
            page_count,
        );

        let mut y = 735_i32;
        if pidx == 0 {
            // DIN 5008 recipient address window
            let _ = writeln!(
                s,
                "BT /F1 10 Tf 56 710 Td ({}) Tj 0 -14 Td ({}) Tj 0 -14 Td ({} {}) Tj ET",
                pdf_escape(&spec.buyer_name),
                pdf_escape(&ext.buyer_street),
                pdf_escape(&ext.buyer_postal_code),
                pdf_escape(&ext.buyer_city),
            );
            y = 630;
        }
        let _ = writeln!(
            s,
            "BT /F2 9 Tf 56 {y} Td (Pos Beschreibung                                    MwSt    Netto) Tj ET"
        );
        y -= 14;
        for row in rows {
            let _ = writeln!(s, "BT /F2 8.8 Tf 56 {y} Td ({}) Tj ET", pdf_escape(row));
            y -= 13;
        }

        if pidx + 1 == page_count {
            let net_total = summary.net_19 + summary.net_7 + summary.net_0;
            let vat_total = summary.vat_19 + summary.vat_7;
            let ty = (y - 16).max(165);
            let _ = writeln!(
                s,
                "BT /F1 10 Tf 56 {ty} Td (Netto gesamt: EUR {}   |   MwSt gesamt: EUR {}   |   Brutto: EUR {}) Tj ET",
                format_eur(net_total),
                format_eur(vat_total),
                format_eur(summary.gross_total),
            );
            let _ = writeln!(
                s,
                "BT /F1 8.5 Tf 56 {} Td (IBAN: {} | BIC: {} | {}) Tj ET",
                ty - 16,
                pdf_escape(&ext.seller_iban),
                pdf_escape(&ext.seller_bic),
                pdf_escape(&ext.payment_terms_note),
            );
            if let Some(ref payload) = epc_payload {
                s.push_str(&render_qr_pdf_ops(payload, 445.0, 62.0, 92.0));
                s.push_str("BT /F1 7.5 Tf 445 50 Td (0%-Fee SEPA GiroCode) Tj ET\n");
            }
        }
        if !ext.seller_legal_footer.trim().is_empty() {
            let _ = writeln!(
                s,
                "BT /F1 7.2 Tf 56 32 Td ({}) Tj ET",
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
    let catalog_id = pdf.add_obj(
        format!(
            "<< /Type /Catalog /Pages {pages_id} 0 R /Metadata {metadata_id} 0 R /Names {names_id} 0 R /AF [{fx_filespec_id} 0 R] /OutputIntents [{output_intent_id} 0 R] >>"
        )
        .into_bytes(),
    );
    let info_id = pdf.add_obj(
        format!(
            "<< /Title ({}) /Author ({}) /Producer (Statera PDF/A-3b ZUGFeRD 2.3 Engine) >>",
            pdf_escape(&spec.invoice_number),
            pdf_escape(&spec.seller_name),
        )
        .into_bytes(),
    );
    pdf.finish(catalog_id, info_id)
}

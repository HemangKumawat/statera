//! Shared multi-page DIN 5008 PDF 1.7 layout canvas and text-formatting primitives for BEO,
//! kitchen prep sheet, and printable bilingual venue menu renderers.

use std::fmt::Write as _;

use crate::german::pdf_zugferd::{PdfBuilder, deflate_bytes, pdf_escape};

pub(super) struct PagedCanvas {
    pages: Vec<String>,
    pub(super) cur: String,
    pub(super) y: i32,
    company: String,
    subtitle: String,
    heading: String,
    pill_label: String,
    pill_rgb: (f64, f64, f64),
    footer_left: String,
}

impl PagedCanvas {
    pub(super) fn new(
        company: &str,
        subtitle: &str,
        heading: &str,
        pill_label: &str,
        pill_rgb: (f64, f64, f64),
        footer_left: &str,
    ) -> Self {
        let mut c = Self {
            pages: Vec::new(),
            cur: String::new(),
            y: 744,
            company: company.trim().to_owned(),
            subtitle: subtitle.trim().to_owned(),
            heading: heading.trim().to_owned(),
            pill_label: pill_label.trim().to_owned(),
            pill_rgb,
            footer_left: footer_left.trim().to_owned(),
        };
        c.begin_page(true);
        c
    }

    fn begin_page(&mut self, first: bool) {
        self.cur.clear();
        let (pr, pg, pb) = self.pill_rgb;
        self.cur.push_str("0.09 0.16 0.26 rg 0 832 595 10 re f\n");
        let _ = writeln!(self.cur, "{pr:.3} {pg:.3} {pb:.3} rg 0 829 595 3 re f");
        self.cur.push_str("0.72 0.75 0.79 RG 0.5 w 10 544 m 22 544 l 10 421 m 26 421 l 10 246 m 22 246 l S\n");
        if first {
            let _ = writeln!(self.cur, "0.09 0.16 0.26 rg BT /F1 13.5 Tf 44 806 Td ({}) Tj ET", pdf_escape(&self.company));
            if !self.subtitle.is_empty() {
                let _ = writeln!(self.cur, "0.38 0.43 0.48 rg BT /F1 8 Tf 44 793 Td ({}) Tj ET", pdf_escape(&trunc(&self.subtitle, 64)));
            }
            let _ = writeln!(self.cur, "{pr:.3} {pg:.3} {pb:.3} rg BT /F1 12 Tf 44 774 Td ({}) Tj ET", pdf_escape(&self.heading));
            let _ = writeln!(self.cur, "0.95 0.96 0.98 rg 360 784 191 26 re f {pr:.3} {pg:.3} {pb:.3} RG 0.9 w 360 784 191 26 re S");
            let _ = writeln!(self.cur, "{pr:.3} {pg:.3} {pb:.3} rg BT /F1 8.5 Tf 370 794 Td ({}) Tj ET", pdf_escape(&trunc(&self.pill_label, 30)));
            self.cur.push_str("0.84 0.87 0.90 RG 0.6 w 44 764 m 551 764 l S\n");
            self.y = 748;
        } else {
            let _ = writeln!(
                self.cur,
                "0.09 0.16 0.26 rg BT /F1 10 Tf 44 808 Td ({}  ·  {}) Tj ET",
                pdf_escape(&trunc(&self.company, 32)),
                pdf_escape(&trunc(&self.heading, 34))
            );
            let _ = writeln!(self.cur, "{pr:.3} {pg:.3} {pb:.3} rg BT /F1 8 Tf 380 808 Td ({}) Tj ET", pdf_escape(&trunc(&self.pill_label, 28)));
            self.cur.push_str("0.84 0.87 0.90 RG 0.5 w 44 798 m 551 798 l S\n");
            self.y = 782;
        }
    }

    pub(super) fn ensure_space(&mut self, needed: i32) {
        if self.y - needed < 58 {
            let done = std::mem::take(&mut self.cur);
            self.pages.push(done);
            self.begin_page(false);
        }
    }

    pub(super) fn section(&mut self, title: &str) {
        self.ensure_space(34);
        let (pr, pg, pb) = self.pill_rgb;
        let _ = writeln!(self.cur, "0.94 0.96 0.97 rg 44 {} 507 17 re f {pr:.3} {pg:.3} {pb:.3} RG 0.8 w 44 {} m 551 {} l S", self.y - 4, self.y - 4, self.y - 4);
        let _ = writeln!(self.cur, "0.09 0.16 0.26 rg BT /F1 9.5 Tf 50 {} Td ({}) Tj ET", self.y + 1, pdf_escape(title));
        self.y -= 20;
    }

    pub(super) fn table_header(&mut self, cols: &str) {
        self.ensure_space(18);
        let _ = writeln!(self.cur, "0.91 0.93 0.95 rg 44 {} 507 14 re f", self.y - 3);
        let _ = writeln!(self.cur, "0.14 0.20 0.28 rg BT /F2 7.8 Tf 48 {} Td ({}) Tj ET", self.y, pdf_escape(cols));
        self.y -= 15;
    }

    pub(super) fn table_row(&mut self, line: &str, zebra: bool, highlight: bool) {
        self.ensure_space(14);
        if highlight {
            let _ = writeln!(self.cur, "0.99 0.95 0.88 rg 44 {} 507 13 re f", self.y - 3);
        } else if zebra {
            let _ = writeln!(self.cur, "0.97 0.98 0.99 rg 44 {} 507 13 re f", self.y - 3);
        }
        let _ = writeln!(self.cur, "0.11 0.14 0.18 rg BT /F2 7.8 Tf 48 {} Td ({}) Tj ET", self.y, pdf_escape(line));
        self.y -= 13;
    }

    pub(super) fn text_wrapped(&mut self, text: &str, max_chars: usize, indent: i32, muted: bool) {
        let rgb = if muted { "0.35 0.40 0.45" } else { "0.12 0.15 0.19" };
        for ln in wrap_text(text, max_chars) {
            self.ensure_space(13);
            let _ = writeln!(self.cur, "{rgb} rg BT /F1 8.5 Tf {} {} Td ({}) Tj ET", 48 + indent, self.y, pdf_escape(&ln));
            self.y -= 12;
        }
    }

    pub(super) fn finish(mut self, title: &str, author: &str, producer: &str) -> Vec<u8> {
        self.pages.push(self.cur);
        let total = self.pages.len();
        let mut pdf = PdfBuilder::new();
        let add_comp = |p: &mut PdfBuilder, extra: &str, raw: &[u8]| -> usize {
            let z = deflate_bytes(raw);
            let mut b = format!("<< {extra}/Filter /FlateDecode /Length {} >>\nstream\n", z.len()).into_bytes();
            b.extend_from_slice(&z);
            b.extend_from_slice(b"\nendstream");
            p.add_obj(b)
        };
        let sans_file = add_comp(&mut pdf, &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_SANS_TTF.len()), super::pdf_a3_assets::LIBERATION_SANS_TTF);
        let sans_desc = pdf.add_obj(format!("<< /Type /FontDescriptor /FontName /AAAAAA+LiberationSans /Flags 32 /FontBBox [-544 -303 1302 980] /ItalicAngle 0 /Ascent 905 /Descent -212 /CapHeight 688 /StemV 80 /FontFile2 {sans_file} 0 R >>").into_bytes());
        let font_reg = pdf.add_obj(format!("<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAA+LiberationSans /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {sans_desc} 0 R /Encoding /WinAnsiEncoding >>", super::pdf_a3_assets::SANS_WIDTHS).into_bytes());
        let mono_file = add_comp(&mut pdf, &format!("/Length1 {} ", super::pdf_a3_assets::LIBERATION_MONO_TTF.len()), super::pdf_a3_assets::LIBERATION_MONO_TTF);
        let mono_desc = pdf.add_obj(format!("<< /Type /FontDescriptor /FontName /AAAAAB+LiberationMono /Flags 33 /FontBBox [-482 -300 743 981] /ItalicAngle 0 /Ascent 833 /Descent -300 /CapHeight 659 /StemV 80 /FontFile2 {mono_file} 0 R >>").into_bytes());
        let font_mono = pdf.add_obj(format!("<< /Type /Font /Subtype /TrueType /BaseFont /AAAAAB+LiberationMono /FirstChar 32 /LastChar 255 /Widths [{}] /FontDescriptor {mono_desc} 0 R /Encoding /WinAnsiEncoding >>", super::pdf_a3_assets::mono_widths()).into_bytes());

        let mut content_ids = Vec::with_capacity(total);
        for (idx, page_body) in self.pages.iter_mut().enumerate() {
            let _ = writeln!(page_body, "0.84 0.87 0.90 RG 0.45 w 44 44 m 551 44 l S");
            let _ = writeln!(page_body, "0.42 0.47 0.52 rg BT /F1 7.4 Tf 44 33 Td ({}) Tj ET", pdf_escape(&trunc(&self.footer_left, 78)));
            let _ = writeln!(page_body, "0.42 0.47 0.52 rg BT /F1 7.4 Tf 492 33 Td (Seite {} / {total}) Tj ET", idx + 1);
            content_ids.push(add_comp(&mut pdf, "", page_body.as_bytes()));
        }
        let first_page_id = pdf.objects_len() + 1;
        let pages_obj_id = first_page_id + total;
        let mut kids = String::new();
        for (i, cid) in content_ids.iter().enumerate() {
            let pid = first_page_id + i;
            let _ = write!(kids, "{pid} 0 R ");
            let _ = pdf.add_obj(format!("<< /Type /Page /Parent {pages_obj_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_reg} 0 R /F2 {font_mono} 0 R >> >> /Contents {cid} 0 R >>").into_bytes());
        }
        let pages_id = pdf.add_obj(format!("<< /Type /Pages /Kids [{kids}] /Count {total} >>").into_bytes());
        let catalog_id = pdf.add_obj(format!("<< /Type /Catalog /Pages {pages_id} 0 R >>").into_bytes());
        let info_id = pdf.add_obj(format!("<< /Title ({}) /Author ({}) /Producer ({}) >>", pdf_escape(title), pdf_escape(author), pdf_escape(producer)).into_bytes());
        pdf.finish(catalog_id, info_id)
    }
}

pub(super) fn trunc(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max_chars {
        t.to_owned()
    } else {
        format!("{}...", t.chars().take(max_chars.saturating_sub(3)).collect::<String>())
    }
}

pub(super) fn wrap_text(raw: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in raw.lines() {
        let trimmed = para.trim();
        if trimmed.is_empty() { continue; }
        let mut line = String::new();
        for word in trimmed.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max_chars {
                out.push(line);
                line = String::new();
            }
            if word.chars().count() > max_chars {
                if !line.is_empty() { out.push(line); line = String::new(); }
                let chars: Vec<char> = word.chars().collect();
                for chunk in chars.chunks(max_chars) {
                    out.push(chunk.iter().collect());
                }
            } else {
                if !line.is_empty() { line.push(' '); }
                line.push_str(word);
            }
        }
        if !line.is_empty() { out.push(line); }
    }
    out
}

pub(super) fn short_ts(ts: &str) -> String {
    let t = ts.trim();
    if t.is_ascii() && t.len() >= 16 { format!("{} {}", &t[..10], &t[11..16]) } else { t.to_owned() }
}

pub(super) fn short_hhmm(ts: &str) -> String {
    let t = ts.trim();
    if t.is_ascii() && t.len() >= 16 { t[11..16].to_owned() } else { t.to_owned() }
}

pub(super) fn is_financial_key(k: &str) -> bool {
    let l = k.to_ascii_lowercase();
    ["price", "preis", "cost", "kosten", "margin", "marge", "eur", "betrag", "deposit", "anzahlung", "total", "summe", "fee", "provision"]
        .iter()
        .any(|p| l.contains(p))
}

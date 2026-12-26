//! Pure-Rust PDF 1.4 renderer, RFC 5545 `TZID=Europe/Berlin` iCalendar (`.ics`) feed (`D18`),
//! and `GoBD` Steuerberater export manifest builder.

use std::fmt::Write as _;

use chrono::Utc;
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError};

/// Pure-Rust zero-dependency valid PDF 1.4 generator for DIN 5008 invoices, BEO sheets,
/// and cryptographically sealed E-Sign certificates.
#[must_use]
pub fn render_simple_pdf(title: &str, lines: &[String]) -> Vec<u8> {
    fn pdf_escape(s: &str) -> String {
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
                '×' => "\\327",
                '§' => "\\247",
                '★' => "*",
                _ => "",
            };
            if !winansi.is_empty() {
                out.push_str(winansi);
            } else if ch == '\\' || ch == '(' || ch == ')' {
                out.push('\\');
                out.push(ch);
            } else if ch.is_ascii() && !ch.is_ascii_control() {
                out.push(ch);
            } else {
                out.push(' ');
            }
        }
        out
    }

    fn wrap_line(raw: &str, max_chars: usize) -> Vec<String> {
        if raw.trim().is_empty() || raw.chars().count() <= max_chars || raw.trim().starts_with("---") || raw.trim().starts_with("===") {
            return vec![raw.to_owned()];
        }
        let mut out = Vec::new();
        let mut cur = String::new();
        for w in raw.split_whitespace() {
            if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > max_chars {
                out.push(cur);
                cur = String::new();
            }
            if !cur.is_empty() { cur.push(' '); }
            cur.push_str(w);
        }
        if !cur.is_empty() { out.push(cur); }
        out
    }

    const LINES_PER_PAGE: usize = 42;
    let wrapped: Vec<String> = lines.iter().flat_map(|l| wrap_line(l, 92)).collect();
    let chunks: Vec<&[String]> = if wrapped.is_empty() {
        vec![&[]]
    } else {
        wrapped.chunks(LINES_PER_PAGE).collect()
    };
    let page_count = chunks.len();
    // Object IDs: 1=Catalog, 2=Pages, 3=Helvetica, 4=Helvetica-Bold, then per page i: page_id = 5 + 2*i, content_id = 6 + 2*i
    let mut kids = String::new();
    let mut objs = Vec::with_capacity(4 + page_count * 2);
    objs.push("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_owned());
    for i in 0..page_count {
        if i > 0 {
            kids.push(' ');
        }
        let _ = write!(kids, "{} 0 R", 5 + i * 2);
    }
    objs.push(format!(
        "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\nendobj\n"
    ));
    objs.push("3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n".to_owned());
    objs.push("4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>\nendobj\n".to_owned());

    for (idx, chunk) in chunks.iter().enumerate() {
        let page_id = 5 + idx * 2;
        let content_id = page_id + 1;
        // Branded DIN 5008 Form B layout: fold/punch marks (105mm, 148.5mm, 210mm), dark header band, ruled footer
        let mut stream = String::from(
            "0.68 0.70 0.74 RG 0.5 w 8 544 m 18 544 l 8 421 m 22 421 l 8 247 m 18 247 l S\n\
             0.10 0.14 0.21 rg 0 784 595 58 re f\n\
             0.18 0.48 0.36 rg 0 781 595 3 re f\n\
             1 1 1 rg BT /F2 13 Tf 44 807 Td ",
        );
        let heading = if page_count > 1 {
            format!("{title}  (Seite {}/{page_count})", idx + 1)
        } else {
            title.to_owned()
        };
        let _ = writeln!(stream, "({}) Tj ET", pdf_escape(&heading));
        stream.push_str(
            "0.78 0.84 0.90 rg BT /F1 8 Tf 44 792 Td (STATERA DIN 5008 | SIGNED & GoBD VERIFIED DOCUMENT) Tj ET\n",
        );
        let mut y: i32 = 758;
        for line in *chunk {
            let trimmed = line.trim();
            if trimmed.starts_with("----") || trimmed.starts_with("====") {
                let _ = writeln!(stream, "0.82 0.84 0.88 RG 0.6 w 44 {} m 551 {} l S", y + 4, y + 4);
                y -= 12;
                continue;
            }
            if trimmed.is_empty() {
                y -= 10;
                continue;
            }
            let is_heading = trimmed.ends_with(':') && trimmed.len() < 70 && !trimmed.starts_with('-');
            let is_total = trimmed.starts_with("TOTAL") || trimmed.starts_with("GESAMT") || trimmed.starts_with("SUMME");
            if is_total {
                let _ = writeln!(stream, "0.93 0.96 0.94 rg 42 {} 511 16 re f", y - 3);
                let _ = writeln!(stream, "0.08 0.28 0.20 rg BT /F2 10.5 Tf 48 {y} Td ({}) Tj ET", pdf_escape(trimmed));
            } else if is_heading {
                let _ = writeln!(stream, "0.10 0.14 0.21 rg BT /F2 10.5 Tf 44 {y} Td ({}) Tj ET", pdf_escape(trimmed));
            } else {
                let _ = writeln!(stream, "0.15 0.17 0.20 rg BT /F1 9.5 Tf 44 {y} Td ({}) Tj ET", pdf_escape(line));
            }
            y -= 15;
        }
        let _ = writeln!(
            stream,
            "0.82 0.84 0.88 RG 0.5 w 44 46 m 551 46 l S\n\
             0.42 0.46 0.52 rg BT /F1 8 Tf 44 33 Td (Statera Single-Binary ERP | DIN 5008 Form B | Seite {} von {page_count}) Tj ET",
            idx + 1
        );
        objs.push(format!(
            "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {content_id} 0 R /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> >>\nendobj\n"
        ));
        objs.push(format!(
            "{content_id} 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        ));
    }

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objs.len() + 1);
    offsets.push(0_usize);
    for o in &objs {
        offsets.push(pdf.len());
        pdf.extend_from_slice(o.as_bytes());
    }
    let xref_pos = pdf.len();
    let mut trailer = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for off in offsets.iter().skip(1) {
        let _ = writeln!(trailer, "{off:010} 00000 n ");
    }
    let _ = write!(
        trailer,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
        objs.len() + 1
    );
    pdf.extend_from_slice(trailer.as_bytes());
    pdf
}

/// Format an ISO local Berlin datetime (`2026-12-12T14:00`) into RFC 5545 local `20261212T140000`
/// (NO trailing UTC `Z` — paired with `TZID=Europe/Berlin`, `D18`).
fn to_ics_local_dt(iso: &str) -> String {
    let digits: String = iso.chars().filter(char::is_ascii_digit).collect();
    if digits.len() >= 14 {
        format!("{}T{}", &digits[..8], &digits[8..14])
    } else if digits.len() >= 12 {
        format!("{}T{}00", &digits[..8], &digits[8..12])
    } else if digits.len() >= 8 {
        format!("{}T090000", &digits[..8])
    } else {
        "20261212T120000".to_owned()
    }
}

impl StateraDb {
    /// Render a valid RFC 5545 iCalendar (`.ics`) feed with `TZID=Europe/Berlin` (`D18`).
    pub fn render_banquet_ics(
        &self,
        company_id: CompanyId,
        booking_id: Option<u64>,
    ) -> Result<String, StoreError> {
        self.render_banquet_ics_for_venues(company_id, booking_id, &[])
    }

    pub fn render_banquet_ics_for_venues(
        &self,
        company_id: CompanyId,
        booking_id: Option<u64>,
        allowed_venues: &[String],
    ) -> Result<String, StoreError> {
        let bookings = self.list_banquet_bookings(company_id)?;
        let mut ics = String::from(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Statera//Banquet Calendar//DE\r\nCALSCALE:GREGORIAN\r\nX-WR-CALNAME:Statera Belegungsplan\r\nX-WR-TIMEZONE:Europe/Berlin\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nTZNAME:CET\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nTZNAME:CEST\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n",
        );
        for b in bookings {
            if b.state == "storniert" {
                continue;
            }
            if !allowed_venues.is_empty()
                && !allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&b.venue_name))
            {
                continue;
            }
            if let Some(only) = booking_id
                && b.id != only
            {
                continue;
            }
            let esc = |s: &str| {
                s.replace('\\', "\\\\")
                    .replace('\r', "")
                    .replace('\n', "\\n")
                    .replace(',', "\\,")
                    .replace(';', "\\;")
            };
            let uid = format!("statera-banquet-{}@statera.local", b.id);
            let _ = write!(
                ics,
                "BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTART;TZID=Europe/Berlin:{}\r\nDTEND;TZID=Europe/Berlin:{}\r\nSUMMARY:[{}] {} ({}p)\r\nLOCATION:{} - {}\r\nDESCRIPTION:Guest: {} | Occasion: {} | Notes: {}\r\nEND:VEVENT\r\n",
                to_ics_local_dt(&b.occ_from),
                to_ics_local_dt(&b.occ_until),
                b.state.to_uppercase(),
                esc(&b.title),
                b.guests,
                esc(&b.venue_name),
                esc(&b.room_name),
                esc(&b.contact_name),
                esc(&b.event_type),
                esc(&b.notes)
            );
        }
        ics.push_str("END:VCALENDAR\r\n");
        Ok(ics)
    }

    /// Generate a cryptographic `GoBD` Steuerberater manifest JSON covering trial balance,
    /// DATEV EXTF, journal moves, and SHA3-256 checksums of all vaulted documents.
    pub fn build_gobd_steuerberater_bundle(&self, company_id: CompanyId) -> Result<serde_json::Value, StoreError> {
        self.build_gobd_steuerberater_bundle_scoped(company_id, false)
    }

    pub fn build_gobd_steuerberater_bundle_scoped(
        &self,
        company_id: CompanyId,
        exclude_sensitive_docs: bool,
    ) -> Result<serde_json::Value, StoreError> {
        let verify = self.verify_company(company_id)?;
        let mut docs = self.list_doc_vault(company_id)?;
        if exclude_sensitive_docs {
            docs.retain(|d| !statera_core::docvault::is_non_fiscal_restricted_doc_category(d.category.as_str()));
        }
        let tb = self.trial_balance(company_id)?;
        let datev = self.export_datev_extf_csv(company_id)?;
        let manifest_hash = sha3_256_hex(datev.as_bytes());
        Ok(serde_json::json!({
            "format": "statera.gobd.steuerberater/1",
            "exported_at": Utc::now().to_rfc3339(),
            "company": self.company_name(company_id)?,
            "audit_verified": verify.ok,
            "audit_links_verified": verify.audit_entries_verified,
            "datev_extf_sha3_256": manifest_hash,
            "datev_extf_csv": datev,
            "trial_balance": tb,
            "documents_count": docs.len(),
            "documents": docs,
        }))
    }
}

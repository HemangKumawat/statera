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
            let mapped = match ch {
                'ä' => "ae",
                'ö' => "oe",
                'ü' => "ue",
                'Ä' => "Ae",
                'Ö' => "Oe",
                'Ü' => "Ue",
                'ß' => "ss",
                '€' => "EUR",
                '–' | '—' => "-",
                '·' => "|",
                '×' => "x",
                '★' => "*",
                _ => "",
            };
            if !mapped.is_empty() {
                out.push_str(mapped);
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

    const LINES_PER_PAGE: usize = 46;
    let chunks: Vec<&[String]> = if lines.is_empty() {
        vec![&[]]
    } else {
        lines.chunks(LINES_PER_PAGE).collect()
    };
    let page_count = chunks.len();
    // Object IDs: 1=Catalog, 2=Pages, 3=Font, then per page i: page_id = 4 + 2*i, content_id = 5 + 2*i
    let mut kids = String::new();
    let mut objs = Vec::with_capacity(3 + page_count * 2);
    objs.push("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_owned());
    for i in 0..page_count {
        if i > 0 {
            kids.push(' ');
        }
        let _ = write!(kids, "{} 0 R", 4 + i * 2);
    }
    objs.push(format!(
        "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\nendobj\n"
    ));
    objs.push("3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_owned());

    for (idx, chunk) in chunks.iter().enumerate() {
        let page_id = 4 + idx * 2;
        let content_id = page_id + 1;
        let mut stream = String::from("BT\n/F1 14 Tf\n48 792 Td\n");
        let heading = if page_count > 1 {
            format!("{title} (Seite {}/{page_count})", idx + 1)
        } else {
            title.to_owned()
        };
        let _ = writeln!(stream, "({}) Tj", pdf_escape(&heading));
        stream.push_str("/F1 10 Tf\n0 -22 Td\n14 TL\n");
        for line in *chunk {
            let _ = writeln!(stream, "({}) Tj T*", pdf_escape(line));
        }
        stream.push_str("ET\n");
        objs.push(format!(
            "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {content_id} 0 R /Resources << /Font << /F1 3 0 R >> >> >>\nendobj\n"
        ));
        objs.push(format!(
            "{content_id} 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        ));
    }

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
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
    pub fn build_gobd_steuerberater_bundle(
        &self,
        company_id: CompanyId,
    ) -> Result<serde_json::Value, StoreError> {
        let verify = self.verify_all()?;
        let docs = self.list_doc_vault(company_id)?;
        let tb = self.trial_balance(company_id)?;
        let datev = self.export_datev_extf_csv(company_id)?;
        let manifest_hash = sha3_256_hex(datev.as_bytes());
        Ok(serde_json::json!({
            "format": "statera.gobd.steuerberater/1",
            "exported_at": Utc::now().to_rfc3339(),
            "company": self.company_name(company_id)?,
            "verified_ml_dsa_65": verify.ok,
            "audit_links_verified": verify.audit_entries_verified,
            "datev_extf_sha3_256": manifest_hash,
            "datev_extf_csv": datev,
            "trial_balance": tb,
            "documents_count": docs.len(),
            "documents": docs,
        }))
    }
}

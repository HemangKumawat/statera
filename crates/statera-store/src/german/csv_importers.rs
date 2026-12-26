//! Pure-Rust German Bank Statement CSV (Sparkasse, Volksbank/VR, N26, Commerzbank, generic)
//! and External Booking Portal CSV Importers (zero external CSV crate drift, integer minor units).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use statera_pqc::sha3_256_hex;

use crate::german::Camt053Entry;

const MAX_CSV_BYTES: usize = 8 * 1024 * 1024;
const MAX_CSV_ROWS: usize = 5_000;

fn parse_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' && cur.is_empty() {
            in_quotes = true;
        } else if c == delim {
            fields.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    fields.push(cur.trim().to_owned());
    fields
}

fn detect_delimiter(line: &str) -> char {
    let semis = line.matches(';').count();
    let commas = line.matches(',').count();
    let tabs = line.matches('\t').count();
    if semis >= commas && semis >= tabs && semis > 0 {
        ';'
    } else if tabs > commas && tabs > 0 {
        '\t'
    } else {
        ','
    }
}

fn norm_header(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
}

/// Normalize `DD.MM.YYYY`, `DD.MM.YY`, or `YYYY-MM-DD` dates to strict `YYYY-MM-DD`.
pub fn normalize_de_or_iso_date(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches('"');
    let first = s.split(['T', ' ']).next().unwrap_or(s);
    if let Ok(d) = chrono::NaiveDate::parse_from_str(first, "%Y-%m-%d") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(first, "%d.%m.%Y") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(first, "%d.%m.%y") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(first, "%d/%m/%Y") {
        return Some(d.format("%Y-%m-%d").to_string());
    }
    None
}

/// Parse German (`1.234,56`, `-45,90`) or international (`1,234.56`, `-45.90`) currency amounts
/// into exact signed integer euro cents without floating-point rounding drift.
pub fn parse_signed_amount_minor(raw: &str) -> Option<i64> {
    let cleaned = raw
        .trim()
        .trim_matches('"')
        .replace(['€', ' ', '\u{00a0}'], "");
    let mut slice = cleaned.as_str();
    for suffix in ["EUR", "eur"] {
        if let Some(stripped) = slice.strip_suffix(suffix) {
            slice = stripped;
        }
    }
    if slice.is_empty() {
        return None;
    }
    let mut neg = false;
    if let Some(rest) = slice.strip_prefix('-') {
        neg = true;
        slice = rest;
    } else if let Some(rest) = slice.strip_suffix('-') {
        neg = true;
        slice = rest;
    } else if let Some(rest) = slice.strip_prefix('+') {
        slice = rest;
    }
    let normalized = match (slice.rfind(','), slice.rfind('.')) {
        (Some(ci), Some(di)) if ci > di => slice.replace('.', "").replace(',', "."),
        (Some(ci), Some(di)) if di > ci => slice.replace(',', ""),
        (Some(_), None) => slice.replace(',', "."),
        _ => slice.to_owned(),
    };
    let (whole_s, frac_s) = normalized.split_once('.').unwrap_or((normalized.as_str(), ""));
    if whole_s.is_empty() || !whole_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac_s.bytes().all(|b| b.is_ascii_digit()) || frac_s.len() > 4 {
        return None;
    }
    let whole: i64 = whole_s.parse().ok()?;
    let frac: i64 = match frac_s.len() {
        0 => 0,
        1 => frac_s.parse::<i64>().ok()? * 10,
        2 => frac_s.parse::<i64>().ok()?,
        _ => frac_s[..2].parse::<i64>().ok()?,
    };
    let minor = whole.checked_mul(100)?.checked_add(frac)?;
    Some(if neg { -minor } else { minor })
}

/// Auto-detect and parse German Sparkasse, Volksbank/VR, N26, Commerzbank, or generic bank CSVs
/// into canonical `Camt053Entry` records ready for idempotent `import_bank_entries`.
pub fn parse_bank_csv_entries(raw_csv: &str) -> Result<Vec<Camt053Entry>, String> {
    let trimmed = raw_csv.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("bank CSV payload is empty".to_owned());
    }
    if trimmed.len() > MAX_CSV_BYTES {
        return Err("bank CSV exceeds 8 MiB limit".to_owned());
    }
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 2 {
        return Err("bank CSV must include a header row and at least one transaction row".to_owned());
    }

    let mut header_idx = None;
    let mut delim = ';';
    let mut cols = (None, None, None, None, None, None);
    for (idx, line) in lines.iter().enumerate().take(25) {
        let d = detect_delimiter(line);
        let hdrs: Vec<String> = parse_csv_line(line, d).iter().map(|h| norm_header(h)).collect();
        let find_col = |pats: &[&str]| -> Option<usize> {
            hdrs.iter().position(|h| pats.iter().any(|p| h == p || h.contains(p)))
        };
        let date_col = find_col(&["buchungstag", "buchungsdatum", "valutadatum", "wertstellung", "booking date", "date", "datum"]);
        let amt_col = find_col(&["betrag", "umsatz", "amount", "summe", "value"]);
        if date_col.is_some() && amt_col.is_some() {
            let payee_col = find_col(&["beguenstigter", "zahlungspflichtiger", "zahlungsbeteiligter", "empfaenger", "auftraggeber", "payee", "counterparty", "name"]);
            let remit_col = find_col(&["verwendungszweck", "buchungstext", "payment reference", "reference", "remittance", "purpose", "description", "beschreibung"]);
            let dir_col = find_col(&["soll/haben", "soll_haben", "sh", "direction", "credit/debit", "type"]);
            let id_col = find_col(&["transaktions-id", "transaction id", "tx_id", "end-to-end", "kundenreferenz", "referenz"]);
            header_idx = Some(idx);
            delim = d;
            cols = (date_col, amt_col, payee_col, remit_col, dir_col, id_col);
            break;
        }
    }
    let (Some(h_idx), Some(date_i), Some(amt_i)) = (header_idx, cols.0, cols.1) else {
        return Err("could not detect bank CSV date & amount columns (expected Buchungstag/Date and Betrag/Amount)".to_owned());
    };
    let (payee_i, remit_i, dir_i, id_i) = (cols.2, cols.3, cols.4, cols.5);

    let mut out = Vec::new();
    let mut dup_counter: HashMap<String, u32> = HashMap::new();
    for line in lines.iter().skip(h_idx + 1).take(MAX_CSV_ROWS) {
        let fields = parse_csv_line(line, delim);
        let Some(raw_date) = fields.get(date_i) else { continue };
        let Some(booking_date) = normalize_de_or_iso_date(raw_date) else { continue };
        let Some(raw_amt) = fields.get(amt_i) else { continue };
        let Some(mut signed_minor) = parse_signed_amount_minor(raw_amt) else { continue };
        if signed_minor == 0 {
            continue;
        }
        if let Some(di) = dir_i
            && let Some(dir_val) = fields.get(di).map(|s| s.trim().to_ascii_uppercase())
        {
            let flip_to_debit = matches!(dir_val.as_str(), "S" | "SOLL" | "D" | "DBIT" | "DEBIT") && signed_minor > 0;
            let flip_to_credit = matches!(dir_val.as_str(), "H" | "HABEN" | "C" | "CRDT" | "CREDIT") && signed_minor < 0;
            if flip_to_debit || flip_to_credit {
                signed_minor = -signed_minor;
            }
        }
        let is_credit = signed_minor > 0;
        let amount_minor = signed_minor.unsigned_abs();
        let payee = payee_i.and_then(|i| fields.get(i)).map_or("", String::as_str).trim();
        let remit = remit_i.and_then(|i| fields.get(i)).map_or("", String::as_str).trim();
        let remittance_info = match (payee.is_empty(), remit.is_empty()) {
            (false, false) if !remit.to_ascii_lowercase().contains(&payee.to_ascii_lowercase()) => {
                format!("{payee} · {remit}")
            }
            (false, true) => payee.to_owned(),
            _ => remit.to_owned(),
        };
        let explicit_id = id_i.and_then(|i| fields.get(i)).map_or("", String::as_str).trim();
        let bank_tx_id = if !explicit_id.is_empty() && explicit_id.len() <= 64 {
            explicit_id.to_owned()
        } else {
            let base_sig = format!("{booking_date}|{signed_minor}|{remittance_info}");
            let occ = dup_counter.entry(base_sig.clone()).or_insert(0);
            *occ = occ.saturating_add(1);
            let h = sha3_256_hex(format!("{base_sig}|{occ}").as_bytes());
            format!("CSV-{booking_date}-{}", &h[..12])
        };
        out.push(Camt053Entry {
            bank_tx_id,
            amount_minor,
            is_credit,
            booking_date,
            remittance_info,
        });
    }
    if out.is_empty() {
        return Err("no valid bank transactions parsed from CSV".to_owned());
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedBookingCsvRow {
    pub guest_name: String,
    pub res_date: String,
    pub start_time: String,
    pub party_size: u64,
    pub guest_email: String,
    pub guest_phone: String,
    pub notes: String,
    pub venue_name: String,
}

fn normalize_hhmm(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches('"');
    let time_part = s.split(['T', ' ']).next_back().unwrap_or(s);
    let mut parts = time_part.split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().get(..2)?.parse().ok()?;
    if h < 24 && m < 60 {
        Some(format!("{h:02}:{m:02}"))
    } else {
        None
    }
}

/// Parse external booking portal CSV exports (Reserve-with-Google, Quandoo, `TheFork`, `OpenTable`, generic)
/// into normalized dining reservation inputs.
pub fn parse_bookings_csv_rows(raw_csv: &str, default_venue: &str) -> Result<Vec<ParsedBookingCsvRow>, String> {
    let trimmed = raw_csv.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("bookings CSV payload is empty".to_owned());
    }
    if trimmed.len() > MAX_CSV_BYTES {
        return Err("bookings CSV exceeds 8 MiB limit".to_owned());
    }
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 2 {
        return Err("bookings CSV must include a header row and at least one reservation row".to_owned());
    }
    let delim = detect_delimiter(lines[0]);
    let hdrs: Vec<String> = parse_csv_line(lines[0], delim).iter().map(|h| norm_header(h)).collect();
    let find_col = |pats: &[&str]| -> Option<usize> {
        hdrs.iter().position(|h| pats.iter().any(|p| h == p || h.contains(p)))
    };
    let Some(name_i) = find_col(&["guest_name", "guest", "gast", "name", "kunde", "customer"]) else {
        return Err("bookings CSV missing guest name column (expected guest_name/name/gast)".to_owned());
    };
    let Some(date_i) = find_col(&["res_date", "date", "datum", "booking_date"]) else {
        return Err("bookings CSV missing date column (expected date/res_date/datum)".to_owned());
    };
    let time_i = find_col(&["start_time", "time", "uhrzeit", "zeit"]);
    let party_i = find_col(&["party_size", "party", "guests", "personen", "covers", "pax", "gaeste"]);
    let email_i = find_col(&["guest_email", "email", "e-mail", "mail"]);
    let phone_i = find_col(&["guest_phone", "phone", "telefon", "tel", "mobil"]);
    let notes_i = find_col(&["notes", "note", "notizen", "bemerkung", "kommentar", "special_requests"]);
    let venue_i = find_col(&["venue_name", "venue", "standort", "location", "restaurant"]);

    let mut out = Vec::new();
    for line in lines.iter().skip(1).take(MAX_CSV_ROWS) {
        let f = parse_csv_line(line, delim);
        let guest_name = f.get(name_i).map_or("", String::as_str).trim().to_owned();
        if guest_name.is_empty() {
            continue;
        }
        let raw_date = f.get(date_i).map_or("", String::as_str);
        let Some(res_date) = normalize_de_or_iso_date(raw_date) else { continue };
        let start_time = time_i
            .and_then(|i| f.get(i))
            .and_then(|v| normalize_hhmm(v))
            .or_else(|| normalize_hhmm(raw_date))
            .unwrap_or_else(|| "19:00".to_owned());
        let party_size = party_i
            .and_then(|i| f.get(i))
            .and_then(|v| v.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u64>().ok())
            .unwrap_or(2)
            .clamp(1, 50);
        let venue_raw = venue_i.and_then(|i| f.get(i)).map_or("", String::as_str).trim();
        let venue_name = if venue_raw.is_empty() { default_venue.to_owned() } else { venue_raw.to_owned() };
        out.push(ParsedBookingCsvRow {
            guest_name,
            res_date,
            start_time,
            party_size,
            guest_email: email_i.and_then(|i| f.get(i)).map_or_else(String::new, |s| s.trim().to_owned()),
            guest_phone: phone_i.and_then(|i| f.get(i)).map_or_else(String::new, |s| s.trim().to_owned()),
            notes: notes_i.and_then(|i| f.get(i)).map_or_else(String::new, |s| s.trim().to_owned()),
            venue_name,
        });
    }
    if out.is_empty() {
        return Err("no valid reservations parsed from bookings CSV".to_owned());
    }
    Ok(out)
}

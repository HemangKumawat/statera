//! Shared bounded ZIP decompression, CSV/Excel cell normalization, and header-matching helpers
//! for hospitality POS, `DSFinV-K`, portal payout, and banquet migration parsers.

use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};

use calamine::Data;

use crate::german::csv_importers::parse_signed_amount_minor;

const MAX_ARCHIVE_COMPRESSED_BYTES: usize = 25 * 1024 * 1024;
const MAX_ZIP_DECOMPRESSED_BYTES: u64 = 50 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 500;
pub(crate) const MAX_TEXT_BYTES: usize = 10 * 1024 * 1024;
pub(crate) const MAX_IMPORT_ROWS: usize = 10_000;

/// Validate ZIP archive entry count (`<= 500`) and real decompressed byte total (`<= 50 MiB`),
/// streaming actual deflated bytes so forged central-directory sizes cannot bypass the guard.
pub(crate) fn validate_zip_bounds(raw: &[u8]) -> Result<(), String> {
    if raw.is_empty() || raw.len() > MAX_ARCHIVE_COMPRESSED_BYTES {
        return Err("ZIP archive must be between 1 byte and 25 MiB".to_owned());
    }
    let mut arc = zip::ZipArchive::new(Cursor::new(raw)).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    if arc.is_empty() || arc.len() > MAX_ZIP_ENTRIES {
        return Err(format!("ZIP archive entry count ({}) exceeds safety limit ({MAX_ZIP_ENTRIES})", arc.len()));
    }
    let mut total: u64 = 0;
    let mut buf = [0_u8; 8192];
    for i in 0..arc.len() {
        let entry = arc.by_index(i).map_err(|e| format!("Corrupt ZIP entry #{i}: {e}"))?;
        if entry.size() > MAX_ZIP_DECOMPRESSED_BYTES {
            return Err("ZIP entry exceeds 50 MiB decompressed safety limit".to_owned());
        }
        let cap = MAX_ZIP_DECOMPRESSED_BYTES.saturating_sub(total).saturating_add(1);
        let mut limited = entry.take(cap);
        loop {
            let n = limited.read(&mut buf).map_err(|e| format!("Corrupt ZIP stream in entry #{i}: {e}"))?;
            if n == 0 { break; }
            total = total.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
            if total > MAX_ZIP_DECOMPRESSED_BYTES {
                return Err("ZIP archive exceeds 50 MiB total decompressed safety limit".to_owned());
            }
        }
    }
    Ok(())
}

pub(crate) fn read_zip_csv_files(raw: &[u8]) -> Result<BTreeMap<String, String>, String> {
    validate_zip_bounds(raw)?;
    let mut arc = zip::ZipArchive::new(Cursor::new(raw)).map_err(|e| format!("Invalid ZIP: {e}"))?;
    let mut files = BTreeMap::new();
    for i in 0..arc.len() {
        let entry = arc.by_index(i).map_err(|e| format!("Corrupt ZIP entry #{i}: {e}"))?;
        let raw_name = entry.name().map_err(|e| format!("Corrupt ZIP entry name #{i}: {e}"))?;
        let base = raw_name.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
        if !std::path::Path::new(&base).extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) { continue; }
        let mut buf = Vec::new();
        entry.take(MAX_ZIP_DECOMPRESSED_BYTES).read_to_end(&mut buf).map_err(|e| format!("Read {base}: {e}"))?;
        files.insert(base, String::from_utf8_lossy(&buf).into_owned());
    }
    Ok(files)
}

pub(crate) fn detect_delim(line: &str) -> char {
    let (semis, commas, tabs) = (line.matches(';').count(), line.matches(',').count(), line.matches('\t').count());
    if semis >= commas && semis >= tabs && semis > 0 {
        ';'
    } else if tabs > commas && tabs > 0 {
        '\t'
    } else {
        ','
    }
}

pub(crate) fn parse_csv_line(line: &str, delim: char) -> Vec<String> {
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

pub(crate) fn parse_csv_table(raw: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let clean = raw.trim_start_matches('\u{feff}').trim();
    let mut lines = clean.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(first) = lines.next() else { return (Vec::new(), Vec::new()); };
    let delim = detect_delim(first);
    let hdrs = parse_csv_line(first, delim).into_iter().map(|h| norm_hdr(&h)).collect();
    let rows = lines.take(MAX_IMPORT_ROWS).map(|l| parse_csv_line(l, delim)).collect();
    (hdrs, rows)
}

pub(crate) fn norm_hdr(raw: &str) -> String {
    raw.trim().trim_matches('"').to_lowercase()
        .replace('ä', "ae").replace('ö', "oe").replace('ü', "ue").replace('ß', "ss")
}

pub(crate) fn find_col(hdrs: &[String], pats: &[&str]) -> Option<usize> {
    for pat in pats {
        if let Some(pos) = hdrs.iter().position(|h| h == pat || h.contains(pat)) {
            return Some(pos);
        }
    }
    None
}

pub(crate) fn excel_serial_to_iso(serial: f64) -> String {
    if !serial.is_finite() || !(1.0..=100_000.0).contains(&serial) {
        return String::new();
    }
    let Ok(days) = format!("{:.0}", serial.floor()).parse::<i64>() else { return String::new(); };
    let Some(base) = chrono::NaiveDate::from_ymd_opt(1899, 12, 30) else { return String::new(); };
    let date = base + chrono::Duration::days(days);
    let frac = serial.fract();
    if frac > 1e-6 && let Ok(mins) = format!("{:.0}", (frac * 1440.0).round()).parse::<u32>() {
        return format!("{}T{:02}:{:02}", date.format("%Y-%m-%d"), (mins / 60).min(23), mins % 60);
    }
    date.format("%Y-%m-%d").to_string()
}

pub(crate) fn cell_to_text(cell: &Data) -> String {
    match cell {
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.trim().to_owned(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => if f.fract().abs() < 1e-9 { format!("{f:.0}") } else { format!("{f:.2}") },
        Data::DateTime(dt) => excel_serial_to_iso(dt.as_f64()),
        Data::Bool(b) => if *b { "true".to_owned() } else { "false".to_owned() },
        _ => String::new(),
    }
}

pub(crate) fn gross_to_net_minor(gross: u64, vat_bps: u64) -> u64 {
    if vat_bps == 0 { return gross; }
    let div = 10_000_u128 + u128::from(vat_bps);
    u64::try_from((u128::from(gross) * 10_000 + div / 2) / div).unwrap_or(gross)
}

pub(crate) fn parse_nonneg_minor(raw: &str) -> u64 {
    parse_signed_amount_minor(raw).map_or(0, |v| if v < 0 { 0 } else { v.unsigned_abs() })
}

pub(crate) fn is_summary_label(s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    l.starts_with("summe") || l.starts_with("gesamt") || l == "total" || l.starts_with("total ")
}

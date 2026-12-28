//! Phase 33 (`v0.17.0`) Banquet Events Migration Parsers (`JSON`, `CSV`, `Veranstaltungsbelegungsliste` `.xlsx`).

use std::io::Cursor;

use calamine::{Reader, Xlsx};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bridges::archive_util::{
    MAX_IMPORT_ROWS, cell_to_text, detect_delim, find_col, norm_hdr, parse_csv_line,
    validate_zip_bounds,
};
use crate::db::StoreError;
use crate::german::csv_importers::{normalize_de_or_iso_date, parse_signed_amount_minor};

/// Normalized banquet event record for lossless migration from PMS JSON, CSV, or Excel schedules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BanquetMigrationRecord {
    #[serde(default)] pub va_number: String,
    #[serde(default)] pub parent_va_number: String,
    #[serde(default)] pub venue_name: String,
    #[serde(default)] pub room_name: String,
    #[serde(default)] pub title: String,
    #[serde(default)] pub contact_name: String,
    #[serde(default)] pub contact_email: String,
    #[serde(default)] pub contact_phone: String,
    #[serde(default)] pub event_type: String,
    #[serde(default)] pub guests: u64,
    #[serde(default)] pub occ_from: String,
    #[serde(default)] pub occ_until: String,
    #[serde(default)] pub event_start: String,
    #[serde(default)] pub event_end: String,
    #[serde(default)] pub state: String,
    #[serde(default)] pub seating_style: String,
    #[serde(default)] pub run_of_show_json: String,
    #[serde(default)] pub menu_spec_json: String,
    #[serde(default)] pub av_equipment_json: String,
    #[serde(default)] pub deposit_minor: u64,
    #[serde(default)] pub deposit_due_date: String,
    #[serde(default)] pub deposit_paid_at: String,
    #[serde(default)] pub deposit_payment_method: String,
    #[serde(default)] pub cancel_free_until: String,
    #[serde(default)] pub headcount_deadline: String,
    #[serde(default)] pub notes: String,
    #[serde(default)] pub lead_portal_source: String,
}

pub(super) fn normalize_migration_state(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "abgeschlossen" | "completed" | "done" | "archived" | "historisch" | "past" | "beendet" => "abgeschlossen",
        "storniert" | "cancelled" | "canceled" | "abgesagt" => "storniert",
        "option" | "reserviert" | "tentative" => "option",
        "anfrage" | "enquiry" | "inquiry" | "lead" => "anfrage",
        _ => "bestaetigt",
    }
}

fn extract_hhmm(raw: &str) -> Option<String> {
    let t = raw.trim();
    let cand = t.split(['T', ' ']).next_back().unwrap_or(t);
    let mut parts = cand.split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().get(..2)?.parse().ok()?;
    if h < 24 && m < 60 { Some(format!("{h:02}:{m:02}")) } else { None }
}

fn normalize_ts_flexible(raw: &str, fallback_date: &str, default_hhmm: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return (!fallback_date.is_empty()).then(|| format!("{fallback_date}T{default_hhmm}"));
    }
    if chrono::DateTime::parse_from_rfc3339(s).is_ok() {
        return Some(s.to_owned());
    }
    if let Some(d) = normalize_de_or_iso_date(s) {
        let hhmm = extract_hhmm(s).unwrap_or_else(|| default_hhmm.to_owned());
        return Some(format!("{d}T{hhmm}"));
    }
    if !fallback_date.is_empty() && let Some(hhmm) = extract_hhmm(s) {
        return Some(format!("{fallback_date}T{hhmm}"));
    }
    None
}

pub(super) fn normalize_window(rec: &BanquetMigrationRecord) -> Result<(String, String, String, String), StoreError> {
    let base_date = normalize_de_or_iso_date(&rec.occ_from)
        .or_else(|| normalize_de_or_iso_date(&rec.event_start))
        .unwrap_or_default();
    let mut occ_from = normalize_ts_flexible(&rec.occ_from, &base_date, "08:00")
        .or_else(|| normalize_ts_flexible(&rec.event_start, &base_date, "08:00"))
        .ok_or_else(|| StoreError::Integrity(format!("Record '{}' missing valid start date/time", rec.title)))?;
    let end_date = normalize_de_or_iso_date(&rec.occ_until)
        .or_else(|| normalize_de_or_iso_date(&rec.event_end))
        .unwrap_or_else(|| occ_from.get(..10).unwrap_or(&base_date).to_owned());
    let mut occ_until = normalize_ts_flexible(&rec.occ_until, &end_date, "22:00")
        .or_else(|| normalize_ts_flexible(&rec.event_end, &end_date, "22:00"))
        .unwrap_or_else(|| format!("{end_date}T22:00"));
    occ_from = crate::slice9::chatter_banquet::canonicalize_banquet_ts(&occ_from)?;
    occ_until = crate::slice9::chatter_banquet::canonicalize_banquet_ts(&occ_until)?;
    if occ_until <= occ_from {
        let d = occ_from.get(..10).unwrap_or("2026-01-01");
        occ_until = format!("{d}T23:59");
        if occ_until <= occ_from {
            return Err(StoreError::Integrity(format!("Record '{}' has occ_until <= occ_from", rec.title)));
        }
    }
    let mut evt_start = if rec.event_start.trim().is_empty() {
        occ_from.clone()
    } else {
        let raw_s = normalize_ts_flexible(&rec.event_start, occ_from.get(..10).unwrap_or(""), "10:00").unwrap_or_else(|| occ_from.clone());
        crate::slice9::chatter_banquet::canonicalize_banquet_ts(&raw_s)?
    };
    let mut evt_end = if rec.event_end.trim().is_empty() {
        occ_until.clone()
    } else {
        let raw_e = normalize_ts_flexible(&rec.event_end, occ_until.get(..10).unwrap_or(""), "22:00").unwrap_or_else(|| occ_until.clone());
        crate::slice9::chatter_banquet::canonicalize_banquet_ts(&raw_e)?
    };
    if evt_start < occ_from { occ_from.clone_from(&evt_start); }
    if evt_end > occ_until { occ_until.clone_from(&evt_end); }
    if evt_end <= evt_start {
        evt_start.clone_from(&occ_from);
        evt_end.clone_from(&occ_until);
    }
    Ok((occ_from, occ_until, evt_start, evt_end))
}

fn json_str_any(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(s) = v.as_str() && !s.trim().is_empty() { return s.trim().to_owned(); }
            if let Some(i) = v.as_i64() { return i.to_string(); }
        }
    }
    String::new()
}

fn json_nested_or_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(s) = v.as_str() && !s.trim().is_empty() { return s.trim().to_owned(); }
            if (v.is_array() || v.is_object()) && let Ok(s) = serde_json::to_string(v) { return s; }
        }
    }
    String::new()
}

/// Parse legacy PMS banquet JSON (array, `{bookings|events|records: [...]}`, or single object)
/// into normalized `BanquetMigrationRecord` rows.
pub fn parse_pms_banquet_json(raw: &str) -> Result<Vec<BanquetMigrationRecord>, String> {
    let val: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}').trim())
        .map_err(|e| format!("Invalid banquet migration JSON: {e}"))?;
    let items: Vec<&Value> = if let Some(arr) = val.as_array() {
        arr.iter().collect()
    } else if let Some(obj) = val.as_object() {
        if let Some(arr) = obj.get("bookings").or_else(|| obj.get("events")).or_else(|| obj.get("records")).and_then(Value::as_array) {
            arr.iter().collect()
        } else {
            vec![&val]
        }
    } else {
        return Err("Banquet migration JSON must be an array or object".to_owned());
    };
    let mut out = Vec::with_capacity(items.len().min(MAX_IMPORT_ROWS));
    for item in items.into_iter().take(MAX_IMPORT_ROWS) {
        let Some(obj) = item.as_object() else { continue };
        let deposit_minor = obj.get("deposit_minor").and_then(Value::as_u64)
            .or_else(|| obj.get("deposit_eur").and_then(Value::as_str).and_then(parse_signed_amount_minor).map(i64::unsigned_abs))
            .unwrap_or(0);
        let guests = obj.get("guests").or_else(|| obj.get("personen")).or_else(|| obj.get("pax"))
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
            .unwrap_or(0);
        out.push(BanquetMigrationRecord {
            va_number: json_str_any(obj, &["va_number", "va_nr", "legacy_id", "source_id"]),
            parent_va_number: json_str_any(obj, &["parent_va_number", "parent_va", "haupt_va"]),
            venue_name: json_str_any(obj, &["venue_name", "venue", "standort"]),
            room_name: json_str_any(obj, &["room_name", "room", "raum"]),
            title: json_str_any(obj, &["title", "titel", "name", "event_name"]),
            contact_name: json_str_any(obj, &["contact_name", "contact", "kunde", "gast"]),
            contact_email: json_str_any(obj, &["contact_email", "email"]),
            contact_phone: json_str_any(obj, &["contact_phone", "phone", "telefon"]),
            event_type: json_str_any(obj, &["event_type", "anlass", "type"]),
            guests,
            occ_from: json_str_any(obj, &["occ_from", "from", "start", "beginn"]),
            occ_until: json_str_any(obj, &["occ_until", "until", "end", "ende"]),
            event_start: json_str_any(obj, &["event_start"]),
            event_end: json_str_any(obj, &["event_end"]),
            state: json_str_any(obj, &["state", "status"]),
            seating_style: json_str_any(obj, &["seating_style", "bestuhlung"]),
            run_of_show_json: json_nested_or_str(obj, &["run_of_show_json", "run_of_show", "ablaufplan"]),
            menu_spec_json: json_nested_or_str(obj, &["menu_spec_json", "menu_spec", "menue"]),
            av_equipment_json: json_nested_or_str(obj, &["av_equipment_json", "av_equipment", "technik"]),
            deposit_minor,
            deposit_due_date: json_str_any(obj, &["deposit_due_date", "anzahlung_faellig"]),
            deposit_paid_at: json_str_any(obj, &["deposit_paid_at", "anzahlung_bezahlt"]),
            deposit_payment_method: json_str_any(obj, &["deposit_payment_method", "zahlungsart"]),
            cancel_free_until: json_str_any(obj, &["cancel_free_until", "stornofrist"]),
            headcount_deadline: json_str_any(obj, &["headcount_deadline", "meldefrist"]),
            notes: json_str_any(obj, &["notes", "notizen", "bemerkung"]),
            lead_portal_source: json_str_any(obj, &["lead_portal_source", "portal", "quelle"]),
        });
    }
    if out.is_empty() {
        return Err("No banquet migration records found in JSON".to_owned());
    }
    Ok(out)
}

fn rows_to_migration_records(rows: &[Vec<String>], default_venue: &str) -> Result<Vec<BanquetMigrationRecord>, String> {
    let mut hit = None;
    for (idx, r) in rows.iter().enumerate().take(15) {
        let hdrs: Vec<String> = r.iter().map(|c| norm_hdr(c)).collect();
        let c_title = find_col(&hdrs, &["veranstaltung", "title", "titel", "event", "name"]);
        let c_date_opt = find_col(&hdrs, &["datum", "date"]);
        let c_start = find_col(&hdrs, &["occ_from", "belegung von", "beginn", "start", "von"]).or(c_date_opt);
        if c_title.is_some() && c_start.is_some() {
            hit = Some((idx, hdrs, c_title, c_start));
            break;
        }
    }
    let Some((h_idx, hdrs, Some(c_title), Some(c_start))) = hit else {
        return Err("Banquet schedule missing title (Veranstaltung/Title) and start date/time columns".to_owned());
    };
    let c_va = find_col(&hdrs, &["va-nr", "va_number", "va_nr", "legacy_id", "buchungs-nr"]);
    let c_parent = find_col(&hdrs, &["haupt-va", "parent_va_number", "parent_va", "uebergeordnet"]);
    let c_venue = find_col(&hdrs, &["standort", "venue_name", "venue", "objekt", "haus"]);
    let c_room = find_col(&hdrs, &["raum", "room_name", "room", "saal"]);
    let c_contact = find_col(&hdrs, &["kontakt", "contact_name", "kunde", "gast", "ansprechpartner"]);
    let c_email = find_col(&hdrs, &["contact_email", "e-mail", "email", "mail"]);
    let c_phone = find_col(&hdrs, &["contact_phone", "telefon", "phone", "tel", "mobil"]);
    let c_type = find_col(&hdrs, &["anlass", "event_type", "typ", "kategorie"]);
    let c_guests = find_col(&hdrs, &["gaeste", "personen", "guests", "pax"]);
    let c_date = find_col(&hdrs, &["datum", "date"]);
    let c_end = find_col(&hdrs, &["occ_until", "belegung bis", "ende", "until", "bis"]);
    let c_ev_s = find_col(&hdrs, &["event_start", "event start"]);
    let c_ev_e = find_col(&hdrs, &["event_end", "event ende", "event end"]);
    let c_state = find_col(&hdrs, &["status", "state"]);
    let c_seat = find_col(&hdrs, &["bestuhlung", "seating_style", "seating"]);
    let c_dep = find_col(&hdrs, &["anzahlung", "deposit_minor", "deposit"]);
    let c_dep_due = find_col(&hdrs, &["deposit_due", "anzahlung faellig"]);
    let c_dep_paid = find_col(&hdrs, &["deposit_paid", "anzahlung bezahlt"]);
    let c_dep_meth = find_col(&hdrs, &["deposit_payment_method", "zahlungsart"]);
    let c_cancel = find_col(&hdrs, &["stornofrist", "cancel_free_until"]);
    let c_hc_dl = find_col(&hdrs, &["meldefrist", "headcount_deadline"]);
    let c_notes = find_col(&hdrs, &["notizen", "notes", "bemerkung", "kommentar"]);
    let c_portal = find_col(&hdrs, &["lead_portal_source", "portal", "quelle"]);

    let mut out = Vec::new();
    for r in rows.iter().skip(h_idx + 1).take(MAX_IMPORT_ROWS) {
        let get = |col: Option<usize>| col.and_then(|i| r.get(i)).map_or("", String::as_str).trim().to_owned();
        let get_date = |col: Option<usize>| { let s = get(col); normalize_de_or_iso_date(&s).unwrap_or(s) };
        let title = get(Some(c_title));
        if title.is_empty() { continue; }
        let base_d = c_date.and_then(|i| r.get(i)).and_then(|s| normalize_de_or_iso_date(s)).unwrap_or_default();
        let raw_s = get(Some(c_start));
        let occ_from = normalize_ts_flexible(&raw_s, &base_d, "08:00").unwrap_or(raw_s);
        let raw_e = get(c_end);
        let eff_d = normalize_de_or_iso_date(&occ_from).unwrap_or(base_d);
        let occ_until = normalize_ts_flexible(&raw_e, &eff_d, "22:00").unwrap_or(raw_e);
        if occ_from.is_empty() { continue; }
        let venue_raw = get(c_venue);
        let room_raw = get(c_room);
        let dep_s = get(c_dep);
        let deposit_minor = if c_dep.is_some_and(|i| hdrs[i].contains("minor")) {
            dep_s.parse().unwrap_or(0)
        } else {
            parse_signed_amount_minor(&dep_s).map_or(0, i64::unsigned_abs)
        };
        out.push(BanquetMigrationRecord {
            va_number: get(c_va),
            parent_va_number: get(c_parent),
            venue_name: if venue_raw.is_empty() { default_venue.trim().to_owned() } else { venue_raw },
            room_name: if room_raw.is_empty() { "Main Hall".to_owned() } else { room_raw },
            title,
            contact_name: get(c_contact),
            contact_email: get(c_email),
            contact_phone: get(c_phone),
            event_type: get(c_type),
            guests: get(c_guests).chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0),
            occ_from,
            occ_until,
            event_start: get(c_ev_s),
            event_end: get(c_ev_e),
            state: get(c_state),
            seating_style: get(c_seat),
            deposit_minor,
            deposit_due_date: get_date(c_dep_due),
            deposit_paid_at: get_date(c_dep_paid),
            deposit_payment_method: get(c_dep_meth),
            cancel_free_until: get_date(c_cancel),
            headcount_deadline: get_date(c_hc_dl),
            notes: get(c_notes),
            lead_portal_source: get(c_portal),
            ..BanquetMigrationRecord::default()
        });
    }
    if out.is_empty() {
        return Err("No valid banquet event rows parsed".to_owned());
    }
    Ok(out)
}

/// Parse legacy PMS or `Veranstaltungsbelegungsliste` CSV text into `BanquetMigrationRecord` rows.
pub fn parse_pms_banquet_csv(raw: &str, default_venue: &str) -> Result<Vec<BanquetMigrationRecord>, String> {
    let clean = raw.trim_start_matches('\u{feff}').trim();
    if clean.is_empty() { return Err("Banquet CSV payload is empty".to_owned()); }
    let lines: Vec<&str> = clean.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.len() < 2 { return Err("Banquet CSV requires header and data rows".to_owned()); }
    let delim = detect_delim(lines[0]);
    let rows: Vec<Vec<String>> = lines.into_iter().take(MAX_IMPORT_ROWS + 20).map(|l| parse_csv_line(l, delim)).collect();
    rows_to_migration_records(&rows, default_venue)
}

/// Parse a `Veranstaltungsbelegungsliste` `.xlsx` Excel workbook using bounded ZIP validation & `calamine`.
pub fn parse_banquet_schedule_xlsx(raw: &[u8], default_venue: &str) -> Result<Vec<BanquetMigrationRecord>, String> {
    validate_zip_bounds(raw)?;
    let mut wb = Xlsx::new(Cursor::new(raw)).map_err(|e| format!("Invalid banquet .xlsx workbook: {e}"))?;
    let sheets = wb.sheet_names();
    if sheets.is_empty() { return Err("Banquet Excel workbook contains no worksheets".to_owned()); }
    let mut last_err = "No valid banquet schedule worksheet found".to_owned();
    for sheet in sheets {
        let Ok(range) = wb.worksheet_range(&sheet) else { continue };
        let rows: Vec<Vec<String>> = range.rows().take(MAX_IMPORT_ROWS + 20).map(|r| r.iter().map(cell_to_text).collect()).collect();
        match rows_to_migration_records(&rows, default_venue) {
            Ok(recs) => return Ok(recs),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

//! Phase 33 (`v0.17.0`) Native Till / POS / Portal File Parsers (pure Rust, bounded ZIP decompression):
//! - `Bluepos` / `Schultes` `Kasse-YYYY.xlsx` parser (`calamine` + 50 MiB / 500-entry ZIP guard)
//! - `DSFinV-K 2.3/2.4` ZIP (`cashpointclosing.csv`, `businesscases.csv`, `vat.csv`, `location.csv`) or raw CSV parser
//! - `Lightspeed K-Series` daily CSV parser
//! - Re-exports portal payout CSV & reservation/lead-portal email parsers from `portal_parsers`.

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{Reader, Xlsx};

use crate::bridges::archive_util::{
    MAX_IMPORT_ROWS, MAX_TEXT_BYTES, cell_to_text, detect_delim, find_col, gross_to_net_minor,
    is_summary_label, norm_hdr, parse_csv_line, parse_csv_table, parse_nonneg_minor,
    read_zip_csv_files, validate_zip_bounds,
};
use crate::bridges::{BlueposZReport, LightspeedDailySummary};
use crate::german::csv_importers::{normalize_de_or_iso_date, parse_signed_amount_minor};

pub use crate::bridges::portal_parsers::{
    ParsedPortalReservation, parse_portal_payout_csv, parse_reservation_portal_email,
};

/// Parse `Bluepos` / `Schultes` `Kasse-YYYY.xlsx` workbook bytes into normalized `BlueposZReport` rows.
pub fn parse_bluepos_xlsx_bytes(raw: &[u8], default_venue: &str) -> Result<Vec<BlueposZReport>, String> {
    validate_zip_bounds(raw)?;
    let mut wb = Xlsx::new(Cursor::new(raw)).map_err(|e| format!("Invalid .xlsx workbook: {e}"))?;
    let sheets = wb.sheet_names();
    if sheets.is_empty() {
        return Err("Excel workbook contains no worksheets".to_owned());
    }
    let mut out = Vec::new();
    for sheet in sheets {
        let Ok(range) = wb.worksheet_range(&sheet) else { continue };
        let rows: Vec<Vec<String>> = range
            .rows()
            .take(MAX_IMPORT_ROWS + 20)
            .map(|r| r.iter().map(cell_to_text).collect())
            .collect();
        let mut hdr_hit = None;
        for (idx, row) in rows.iter().enumerate().take(15) {
            let hdrs: Vec<String> = row.iter().map(|c| norm_hdr(c)).collect();
            let c_date = find_col(&hdrs, &["datum", "date", "buchungstag", "tag"]);
            let c_19 = find_col(&hdrs, &["netto 19", "umsatz 19", "net 19", "net_19", "19%", "19 %"]);
            let c_7 = find_col(&hdrs, &["netto 7", "umsatz 7", "net 7", "net_7", "7%", "7 %"]);
            if c_date.is_some() && (c_19.is_some() || c_7.is_some()) {
                hdr_hit = Some((idx, hdrs, c_date, c_19, c_7));
                break;
            }
        }
        let Some((h_idx, hdrs, Some(c_date), c_19, c_7)) = hdr_hit else { continue };
        let c_zbon = find_col(&hdrs, &["z-bon", "z_bon", "bon-nr", "bon_nr", "beleg", "z-nr", "z_nr"]);
        let c_tip = find_col(&hdrs, &["trinkgeld", "tip"]);
        let c_float = find_col(&hdrs, &["wechselgeld", "float", "einlage"]);
        let c_venue = find_col(&hdrs, &["standort", "venue", "location", "filiale", "kasse"]);
        let is_19_gross = c_19.is_some_and(|i| hdrs[i].contains("brutto") && !hdrs[i].contains("netto"));
        let is_7_gross = c_7.is_some_and(|i| hdrs[i].contains("brutto") && !hdrs[i].contains("netto"));

        for (r_offset, r) in rows.iter().skip(h_idx + 1).take(MAX_IMPORT_ROWS).enumerate() {
            let raw_d = r.get(c_date).map_or("", String::as_str);
            if is_summary_label(raw_d) { continue; }
            let Some(business_date) = normalize_de_or_iso_date(raw_d) else { continue };
            let v19 = c_19.and_then(|i| r.get(i)).map_or(0, |s| parse_nonneg_minor(s));
            let v7 = c_7.and_then(|i| r.get(i)).map_or(0, |s| parse_nonneg_minor(s));
            let net_19_minor = if is_19_gross { gross_to_net_minor(v19, 1900) } else { v19 };
            let net_7_minor = if is_7_gross { gross_to_net_minor(v7, 700) } else { v7 };
            let tax_free_tip_minor = c_tip.and_then(|i| r.get(i)).map_or(0, |s| parse_nonneg_minor(s));
            let cash_float_change_minor = c_float.and_then(|i| r.get(i)).map_or(0, |s| parse_nonneg_minor(s));
            if net_19_minor == 0 && net_7_minor == 0 && tax_free_tip_minor == 0 && cash_float_change_minor == 0 {
                continue;
            }
            let z_raw = c_zbon.and_then(|i| r.get(i)).map_or("", String::as_str).trim();
            let z_bon_number = if z_raw.is_empty() { format!("Z-{business_date}-{}", r_offset + 1) } else { z_raw.to_owned() };
            let v_raw = c_venue.and_then(|i| r.get(i)).map_or("", String::as_str).trim();
            let venue_name = if v_raw.is_empty() { default_venue.trim().to_owned() } else { v_raw.to_owned() };
            out.push(BlueposZReport {
                z_bon_number, business_date, venue_name,
                net_19_minor, net_7_minor, tax_free_tip_minor, cash_float_change_minor,
            });
        }
        if !out.is_empty() { break; }
    }
    if out.is_empty() {
        return Err("No valid Bluepos Z-report rows found in Excel workbook".to_owned());
    }
    Ok(out)
}

fn default_vat_bps_for_key(key: &str) -> u64 {
    match key.trim() {
        "1" | "19" | "19.00" => 1900,
        "2" | "7" | "7.00" => 700,
        _ => 0,
    }
}

/// Parse a `DSFinV-K` ZIP archive (`cashpointclosing.csv`, `businesscases.csv`, `vat.csv`, `location.csv`)
/// OR raw CSV text into exact per-closing `BlueposZReport` records.
pub fn parse_dsfinvk_bytes(raw: &[u8], default_venue: &str) -> Result<Vec<BlueposZReport>, String> {
    if raw.is_empty() {
        return Err("DSFinV-K payload is empty".to_owned());
    }
    let mut dates: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut venues: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut vat_rates: BTreeMap<(String, String, String), u64> = BTreeMap::new();
    let mut bc_csv = String::new();

    if raw.starts_with(b"PK\x03\x04") {
        let files = read_zip_csv_files(raw)?;
        if let Some(cc) = files.get("cashpointclosing.csv") {
            let (h, rows) = parse_csv_table(cc);
            let (ck, cz) = (find_col(&h, &["z_kasse_id"]), find_col(&h, &["z_nr"]));
            let cd = find_col(&h, &["z_buchungstag", "z_erstellung", "datum", "date"]);
            for r in rows {
                let k = ck.and_then(|i| r.get(i)).map_or("KASSE-1", String::as_str).trim().to_owned();
                let z = cz.and_then(|i| r.get(i)).map_or("1", String::as_str).trim().to_owned();
                if let Some(d) = cd.and_then(|i| r.get(i)).and_then(|v| normalize_de_or_iso_date(v)) {
                    dates.insert((k, z), d);
                }
            }
        }
        if let Some(loc) = files.get("location.csv") {
            let (h, rows) = parse_csv_table(loc);
            let (ck, cz, cn) = (find_col(&h, &["z_kasse_id"]), find_col(&h, &["z_nr"]), find_col(&h, &["loc_name", "standort"]));
            for r in rows {
                let k = ck.and_then(|i| r.get(i)).map_or("KASSE-1", String::as_str).trim().to_owned();
                let z = cz.and_then(|i| r.get(i)).map_or("1", String::as_str).trim().to_owned();
                let n = cn.and_then(|i| r.get(i)).map_or("", String::as_str).trim();
                if !n.is_empty() { venues.insert((k, z), n.to_owned()); }
            }
        }
        if let Some(vc) = files.get("vat.csv") {
            let (h, rows) = parse_csv_table(vc);
            let (ck, cz) = (find_col(&h, &["z_kasse_id"]), find_col(&h, &["z_nr"]));
            let (cu, cs) = (find_col(&h, &["ust_schluessel"]), find_col(&h, &["ust_satz"]));
            for r in rows {
                let k = ck.and_then(|i| r.get(i)).map_or("KASSE-1", String::as_str).trim().to_owned();
                let z = cz.and_then(|i| r.get(i)).map_or("1", String::as_str).trim().to_owned();
                let uk = cu.and_then(|i| r.get(i)).map_or("", String::as_str).trim().to_owned();
                let satz = cs.and_then(|i| r.get(i)).and_then(|v| parse_signed_amount_minor(v)).map_or(0, i64::unsigned_abs);
                if !uk.is_empty() { vat_rates.insert((k, z, uk), satz); }
            }
        }
        if let Some(b) = files.get("businesscases.csv").filter(|s| s.lines().count() >= 2) {
            bc_csv.clone_from(b);
        } else if let Some(tv) = files.get("transactions_vat.csv") {
            bc_csv.clone_from(tv);
        }
    } else {
        if raw.len() > MAX_TEXT_BYTES {
            return Err("DSFinV-K CSV exceeds 10 MiB limit".to_owned());
        }
        bc_csv = String::from_utf8_lossy(raw).into_owned();
    }

    if bc_csv.trim().is_empty() {
        return Err("DSFinV-K payload missing businesscases.csv / VAT turnover data".to_owned());
    }
    let (h, rows) = parse_csv_table(&bc_csv);
    let (ck, cz, cd) = (find_col(&h, &["z_kasse_id", "kasse"]), find_col(&h, &["z_nr", "z-nr", "z_bon", "z-bon"]), find_col(&h, &["z_buchungstag", "datum", "date"]));
    let (cg, cu) = (find_col(&h, &["gv_typ", "typ"]), find_col(&h, &["ust_schluessel", "ust_satz"]));
    let (cn, cb) = (find_col(&h, &["ums_netto", "netto"]), find_col(&h, &["ums_brutto", "brutto"]));
    let (c19, c7) = (find_col(&h, &["netto 19", "umsatz 19", "net_19"]), find_col(&h, &["netto 7", "umsatz 7", "net_7"]));

    let mut agg: BTreeMap<(String, String), (i128, i128, i128, i128)> = BTreeMap::new();
    for (idx, r) in rows.iter().enumerate() {
        let k = ck.and_then(|i| r.get(i)).map_or("KASSE-1", String::as_str).trim().to_owned();
        let z = cz.and_then(|i| r.get(i)).map_or_else(|| (idx + 1).to_string(), |s| s.trim().to_owned());
        if let Some(d) = cd.and_then(|i| r.get(i)).and_then(|v| normalize_de_or_iso_date(v)) {
            dates.entry((k.clone(), z.clone())).or_insert(d);
        }
        let acc = agg.entry((k.clone(), z.clone())).or_default();
        if c19.is_some() || c7.is_some() {
            if let Some(v) = c19.and_then(|i| r.get(i)).and_then(|s| parse_signed_amount_minor(s)) { acc.0 += i128::from(v); }
            if let Some(v) = c7.and_then(|i| r.get(i)).and_then(|s| parse_signed_amount_minor(s)) { acc.1 += i128::from(v); }
            continue;
        }
        let gv = cg.and_then(|i| r.get(i)).map_or("umsatz", String::as_str).trim().to_ascii_lowercase();
        let uk = cu.and_then(|i| r.get(i)).map_or("", String::as_str).trim().to_owned();
        let rate_bps = vat_rates.get(&(k, z, uk.clone())).copied().unwrap_or_else(|| default_vat_bps_for_key(&uk));
        let net_signed = cn
            .and_then(|i| r.get(i))
            .and_then(|s| parse_signed_amount_minor(s))
            .or_else(|| {
                cb.and_then(|i| r.get(i)).and_then(|s| parse_signed_amount_minor(s)).map(|br| {
                    let net_i = i64::try_from(gross_to_net_minor(br.unsigned_abs(), rate_bps)).unwrap_or(0);
                    if br < 0 { -net_i } else { net_i }
                })
            })
            .unwrap_or(0);
        if gv.contains("trinkgeld") || gv.contains("tip") {
            acc.2 += i128::from(net_signed);
        } else if gv.contains("geldtransit") || gv.contains("wechselgeld") || gv.contains("anfangsbestand") {
            acc.3 += i128::from(net_signed);
        } else if rate_bps == 1900 {
            acc.0 += i128::from(net_signed);
        } else if rate_bps == 700 {
            acc.1 += i128::from(net_signed);
        }
    }

    let today = crate::slice9::berlin_today_and_hhmm().0;
    let mut out = Vec::new();
    for (key, (n19, n7, tip, flt)) in agg {
        let net_19_minor = u64::try_from(n19.max(0)).unwrap_or(0);
        let net_7_minor = u64::try_from(n7.max(0)).unwrap_or(0);
        let tax_free_tip_minor = u64::try_from(tip.max(0)).unwrap_or(0);
        let cash_float_change_minor = u64::try_from(flt.max(0)).unwrap_or(0);
        if net_19_minor == 0 && net_7_minor == 0 && tax_free_tip_minor == 0 && cash_float_change_minor == 0 {
            continue;
        }
        let business_date = dates.get(&key).cloned().unwrap_or_else(|| today.clone());
        let venue_name = venues.get(&key).cloned().unwrap_or_else(|| default_venue.trim().to_owned());
        out.push(BlueposZReport {
            z_bon_number: format!("{}-Z{}", key.0, key.1),
            business_date,
            venue_name,
            net_19_minor,
            net_7_minor,
            tax_free_tip_minor,
            cash_float_change_minor,
        });
    }
    if out.is_empty() {
        return Err("No non-zero DSFinV-K Z-closings parsed".to_owned());
    }
    Ok(out)
}

/// Parse `Lightspeed K-Series` daily summary CSV (`;` or `,`) into `LightspeedDailySummary` rows.
pub fn parse_lightspeed_daily_csv(raw_csv: &str, default_venue: &str) -> Result<Vec<LightspeedDailySummary>, String> {
    let clean = raw_csv.trim_start_matches('\u{feff}').trim();
    if clean.is_empty() || clean.len() > MAX_TEXT_BYTES {
        return Err("Lightspeed CSV must be non-empty and <= 10 MiB".to_owned());
    }
    let lines: Vec<&str> = clean.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.len() < 2 {
        return Err("Lightspeed CSV requires a header row and at least one data row".to_owned());
    }
    let mut hit = None;
    for (idx, line) in lines.iter().enumerate().take(15) {
        let d = detect_delim(line);
        let hdrs: Vec<String> = parse_csv_line(line, d).into_iter().map(|h| norm_hdr(&h)).collect();
        let cd = find_col(&hdrs, &["business_date", "business date", "date", "datum", "buchungstag", "tag"]);
        let c19 = find_col(&hdrs, &["net 19", "netto 19", "net_19", "umsatz 19", "sales 19", "19%"]);
        let c7 = find_col(&hdrs, &["net 7", "netto 7", "net_7", "umsatz 7", "sales 7", "7%"]);
        if cd.is_some() && (c19.is_some() || c7.is_some()) {
            hit = Some((idx, d, hdrs, cd, c19, c7));
            break;
        }
    }
    let Some((h_idx, delim, hdrs, Some(c_date), c_19, c_7)) = hit else {
        return Err("Lightspeed CSV missing Date/Datum and Net 19% / Net 7% columns".to_owned());
    };
    let c_venue = find_col(&hdrs, &["location", "venue", "standort", "restaurant", "filiale"]);
    let c_cash = find_col(&hdrs, &["cash", "bar", "bargeld"]);
    let c_card = find_col(&hdrs, &["card", "ec", "karte", "unbar", "kartenzahlung", "electronic"]);
    let mut out = Vec::new();
    for line in lines.iter().skip(h_idx + 1).take(MAX_IMPORT_ROWS) {
        let f = parse_csv_line(line, delim);
        let raw_d = f.get(c_date).map_or("", String::as_str);
        if is_summary_label(raw_d) { continue; }
        let Some(business_date) = normalize_de_or_iso_date(raw_d) else { continue };
        let net_19_minor = c_19.and_then(|i| f.get(i)).map_or(0, |s| parse_nonneg_minor(s));
        let net_7_minor = c_7.and_then(|i| f.get(i)).map_or(0, |s| parse_nonneg_minor(s));
        if net_19_minor == 0 && net_7_minor == 0 { continue; }
        let v_raw = c_venue.and_then(|i| f.get(i)).map_or("", String::as_str).trim();
        let venue_name = if v_raw.is_empty() { default_venue.trim().to_owned() } else { v_raw.to_owned() };
        out.push(LightspeedDailySummary {
            business_date,
            venue_name,
            net_19_minor,
            net_7_minor,
            cash_minor: c_cash.and_then(|i| f.get(i)).map_or(0, |s| parse_nonneg_minor(s)),
            card_minor: c_card.and_then(|i| f.get(i)).map_or(0, |s| parse_nonneg_minor(s)),
        });
    }
    if out.is_empty() {
        return Err("No valid daily summary rows parsed from Lightspeed CSV".to_owned());
    }
    Ok(out)
}

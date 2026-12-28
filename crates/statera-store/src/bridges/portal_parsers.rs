//! Phase 33 (`v0.17.0`) Delivery & Table-Booking Portal Payout CSV + Reservation/Lead Email Parsers.

use serde::{Deserialize, Serialize};
use statera_core::MinorUnits;

use crate::bridges::PortalPayoutSpec;
use crate::bridges::archive_util::{
    MAX_IMPORT_ROWS, MAX_TEXT_BYTES, detect_delim, find_col, norm_hdr, parse_csv_line,
};
use crate::german::csv_importers::{normalize_de_or_iso_date, parse_signed_amount_minor};
use crate::slice9::evaluate_portal_clawback_warning;

/// Parse delivery/table-booking portal payout CSV reports (`Lieferando`, `Wolt`, `Uber Eats`, `FoodMato`, etc.),
/// deriving any single missing field from the other two and verifying `net + commission == gross`.
pub fn parse_portal_payout_csv(raw_csv: &str, portal_name: &str) -> Result<Vec<PortalPayoutSpec>, String> {
    let clean = raw_csv.trim_start_matches('\u{feff}').trim();
    if clean.is_empty() || clean.len() > MAX_TEXT_BYTES {
        return Err("Portal payout CSV must be non-empty and <= 10 MiB".to_owned());
    }
    let lines: Vec<&str> = clean.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.len() < 2 {
        return Err("Portal payout CSV requires header and data rows".to_owned());
    }
    let mut hit = None;
    for (idx, line) in lines.iter().enumerate().take(15) {
        let d = detect_delim(line);
        let hdrs: Vec<String> = parse_csv_line(line, d).into_iter().map(|h| norm_hdr(&h)).collect();
        let cg = find_col(&hdrs, &["gross", "brutto", "umsatz", "order total", "gesamt"]);
        let cc = find_col(&hdrs, &["commission", "provision", "fee", "gebuehr", "servicegebuehr"]);
        let cn = find_col(&hdrs, &["net", "auszahlung", "payout", "netto", "transfer", "ueberweisung"]);
        if u8::from(cg.is_some()) + u8::from(cc.is_some()) + u8::from(cn.is_some()) >= 2 {
            hit = Some((idx, d, hdrs, cg, cc, cn));
            break;
        }
    }
    let Some((h_idx, delim, hdrs, c_gross, c_comm, c_net)) = hit else {
        return Err("Portal payout CSV requires at least 2 of Gross/Brutto, Commission/Provision, Net/Auszahlung".to_owned());
    };
    let c_ref = find_col(&hdrs, &["payout id", "payout_id", "payout_ref", "auszahlungs-id", "ref", "beleg", "rechnung", "invoice", "statement"]);
    let c_portal = find_col(&hdrs, &["portal", "plattform", "provider"]);
    let c_regime = find_col(&hdrs, &["commission_vat_regime", "vat_regime", "steuer"]);
    let default_portal = portal_name.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    for (r_idx, line) in lines.iter().skip(h_idx + 1).take(MAX_IMPORT_ROWS).enumerate() {
        let f = parse_csv_line(line, delim);
        let g_opt = c_gross.and_then(|i| f.get(i)).and_then(|s| parse_signed_amount_minor(s)).map(i64::unsigned_abs);
        let c_opt = c_comm.and_then(|i| f.get(i)).and_then(|s| parse_signed_amount_minor(s)).map(i64::unsigned_abs);
        let n_opt = c_net.and_then(|i| f.get(i)).and_then(|s| parse_signed_amount_minor(s)).map(i64::unsigned_abs);
        let (gross_minor, commission_minor, net_payout_minor): (MinorUnits, MinorUnits, MinorUnits) = match (g_opt, c_opt, n_opt) {
            (Some(g), Some(c), Some(n)) => (g, c, n),
            (Some(g), Some(c), None) => (g, c, g.checked_sub(c).ok_or_else(|| format!("Row {}: commission {c} exceeds gross {g}", r_idx + 1))?),
            (Some(g), None, Some(n)) => (g, g.checked_sub(n).ok_or_else(|| format!("Row {}: net {n} exceeds gross {g}", r_idx + 1))?, n),
            (None, Some(c), Some(n)) => (c.checked_add(n).ok_or_else(|| format!("Row {}: amount overflow", r_idx + 1))?, c, n),
            _ => continue,
        };
        if gross_minor == 0 { continue; }
        if net_payout_minor.saturating_add(commission_minor) != gross_minor {
            return Err(format!("Row {}: payout mismatch (net {net_payout_minor} + commission {commission_minor} != gross {gross_minor})", r_idx + 1));
        }
        let p_raw = c_portal.and_then(|i| f.get(i)).map_or("", String::as_str).trim();
        let eff_portal = if p_raw.is_empty() { default_portal.clone() } else { p_raw.to_ascii_lowercase() };
        let r_raw = c_ref.and_then(|i| f.get(i)).map_or("", String::as_str).trim();
        let payout_ref = if r_raw.is_empty() { format!("{}-{}", eff_portal.to_ascii_uppercase(), r_idx + 1) } else { r_raw.to_owned() };
        out.push(PortalPayoutSpec {
            portal_name: if eff_portal.is_empty() { "portal".to_owned() } else { eff_portal },
            payout_ref,
            gross_minor,
            commission_minor,
            net_payout_minor,
            commission_vat_regime: c_regime.and_then(|i| f.get(i)).map_or_else(String::new, |s| s.trim().to_owned()),
        });
    }
    if out.is_empty() {
        return Err("No valid portal payout rows parsed from CSV".to_owned());
    }
    Ok(out)
}

/// Structured dining reservation or banquet enquiry extracted from a booking-portal email.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedPortalReservation {
    pub portal_source: String,
    pub guest_name: String,
    pub guest_email: String,
    pub guest_phone: String,
    pub res_date: String,
    pub start_time: String,
    pub party_size: u64,
    pub venue_name: String,
    pub notes: String,
    pub is_banquet_enquiry: bool,
    pub clawback_warning: String,
}

fn find_email_in_text(s: &str) -> Option<String> {
    for tok in s.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';' | '"' | '(' | ')')) {
        if let Some((local, dom)) = tok.split_once('@') && !local.is_empty() && dom.contains('.') && !dom.starts_with('.') && !dom.ends_with('.') {
            return Some(tok.trim_matches('.').to_ascii_lowercase());
        }
    }
    None
}

fn find_time_in_text(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    for i in 0..bytes.len().saturating_sub(4) {
        if bytes[i].is_ascii_digit() && bytes[i + 1].is_ascii_digit() && bytes[i + 2] == b':' && bytes[i + 3].is_ascii_digit() && bytes[i + 4].is_ascii_digit() {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_digit();
            let next_ok = i + 5 == bytes.len() || !bytes[i + 5].is_ascii_digit();
            if prev_ok && next_ok
                && let (Some(hs), Some(ms)) = (s.get(i..i + 2), s.get(i + 3..i + 5))
                && let (Ok(h), Ok(m)) = (hs.parse::<u32>(), ms.parse::<u32>())
                && h < 24 && m < 60
            {
                return Some(format!("{h:02}:{m:02}"));
            }
        }
    }
    None
}

fn find_date_in_text(s: &str) -> Option<String> {
    for tok in s.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']')) {
        if let Some(d) = normalize_de_or_iso_date(tok.trim_end_matches('.')) {
            return Some(d);
        }
    }
    None
}

/// Parse a `Quandoo`, `TheFork`, `DISH`, `Event-Inc`, `Spacebase`, or generic booking-enquiry email
/// into a normalized `ParsedPortalReservation` with banquet classification & portal clawback guard.
pub fn parse_reservation_portal_email(raw_email: &str, default_venue: &str) -> Result<ParsedPortalReservation, String> {
    let text = raw_email.trim();
    if text.is_empty() {
        return Err("Email text is empty".to_owned());
    }
    let low = text.to_ascii_lowercase();
    let portal_source = if low.contains("quandoo") { "quandoo" }
        else if low.contains("thefork") || low.contains("the fork") { "thefork" }
        else if low.contains("dish.co") || low.contains("dish reservation") || low.contains("metro dish") { "dish" }
        else if low.contains("event-inc") || low.contains("event_inc") || low.contains("eventinc") { "event_inc" }
        else if low.contains("spacebase") { "spacebase" }
        else if low.contains("opentable") { "opentable" }
        else if low.contains("reserve with google") { "google_reserve" }
        else { "direct_email" }.to_owned();

    let (mut guest_name, mut guest_email, mut guest_phone, mut res_date, mut start_time, mut venue_name) =
        (String::new(), String::new(), String::new(), String::new(), String::new(), String::new());
    let mut party_size = 0_u64;
    let mut notes_parts = Vec::new();

    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some((k_raw, v_raw)) = line.split_once(':') else { continue };
        let k = norm_hdr(k_raw);
        let v = v_raw.trim();
        if v.is_empty() { continue; }
        if matches!(k.as_str(), "gast" | "guest" | "name" | "guest name" | "kunde" | "ansprechpartner" | "kontakt") && guest_name.is_empty() {
            v.clone_into(&mut guest_name);
        } else if matches!(k.as_str(), "e-mail" | "email" | "mail" | "reply-to") && guest_email.is_empty() {
            if let Some(em) = find_email_in_text(v) { guest_email = em; }
        } else if k == "from" {
            if guest_email.is_empty() && let Some(em) = find_email_in_text(v) { guest_email = em; }
            if guest_name.is_empty() && let Some((nm, _)) = v.split_once('<') && !nm.trim().is_empty() {
                nm.trim().trim_matches('"').clone_into(&mut guest_name);
            }
        } else if matches!(k.as_str(), "telefon" | "phone" | "tel" | "mobil" | "mobile") && guest_phone.is_empty() {
            v.clone_into(&mut guest_phone);
        } else if matches!(k.as_str(), "datum" | "date" | "termin" | "wunschdatum") && res_date.is_empty() {
            if let Some(d) = find_date_in_text(v) { res_date = d; }
            if start_time.is_empty() && let Some(t) = find_time_in_text(v) { start_time = t; }
        } else if matches!(k.as_str(), "uhrzeit" | "time" | "beginn") && start_time.is_empty() {
            if let Some(t) = find_time_in_text(v) { start_time = t; }
        } else if matches!(k.as_str(), "personen" | "gaeste" | "guests" | "pax" | "party size" | "teilnehmer" | "personenanzahl") && party_size == 0 {
            party_size = v.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
        } else if matches!(k.as_str(), "standort" | "venue" | "location" | "restaurant" | "objekt") && venue_name.is_empty() {
            v.clone_into(&mut venue_name);
        } else if matches!(k.as_str(), "notizen" | "notes" | "bemerkung" | "kommentar" | "anlass" | "wuensche" | "nachricht" | "subject" | "betreff") {
            notes_parts.push(v.to_owned());
        }
    }
    if guest_email.is_empty() && let Some(em) = find_email_in_text(text) { guest_email = em; }
    if res_date.is_empty() && let Some(d) = find_date_in_text(text) { res_date = d; }
    if start_time.is_empty() && let Some(t) = find_time_in_text(text) { start_time = t; }
    if party_size == 0 {
        let words: Vec<&str> = low.split_whitespace().collect();
        for win in words.windows(2) {
            let is_pax_word = ["person", "gäst", "gaest", "guest", "pax"].iter().any(|p| win[1].starts_with(p));
            if is_pax_word
                && let Ok(n) = win[0].trim_matches(|c: char| !c.is_ascii_digit()).parse::<u64>()
                && n > 0
            {
                party_size = n;
                break;
            }
        }
    }
    if guest_name.is_empty() { guest_name.clone_from(&guest_email); }
    if venue_name.is_empty() { default_venue.trim().clone_into(&mut venue_name); }
    if start_time.is_empty() { "19:00".clone_into(&mut start_time); }
    if party_size == 0 { party_size = 2; }
    let is_banquet_enquiry = matches!(portal_source.as_str(), "event_inc" | "spacebase")
        || party_size >= 15
        || ["hochzeit", "bankett", "firmenfeier", "tagung", "konferenz", "catering", "eventanfrage", "veranstaltung", "raummiete", "banquet", "wedding", "corporate event"]
            .iter()
            .any(|kw| low.contains(kw));
    if res_date.is_empty() && guest_name.is_empty() {
        return Err("Could not extract guest name or reservation date from email".to_owned());
    }
    let clawback_warning = evaluate_portal_clawback_warning(&portal_source, text);
    Ok(ParsedPortalReservation {
        portal_source, guest_name, guest_email, guest_phone, res_date, start_time,
        party_size, venue_name, notes: notes_parts.join(" · "), is_banquet_enquiry, clawback_warning,
    })
}

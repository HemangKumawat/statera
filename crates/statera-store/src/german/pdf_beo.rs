//! Magazine-Grade Pure-Rust DIN 5008 Hospitality PDF 1.7 Renderers:
//! - Audience-segmented Banquet Event Order (`BEO`: `Customer`, `Kitchen`, `Service`, `Av`)
//!   with strict price/margin redaction on all internal staff sheets
//! - Daily/Weekly Kitchen Prep Aggregation (`Küchen-Sammelliste`)
//! - Printable Bilingual Menu (`DE`/`EN`) with EU 1169/2011 allergens (`A`–`N`) & German LMZDV additives (`1`–`15`).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};

use crate::german::format_eur;
use crate::german::pdf_beo_canvas::{PagedCanvas, is_financial_key, short_hhmm, short_ts, trunc};
use crate::german::pdf_zugferd::pdf_escape;
use crate::slice8::{DE_ADDITIVES_LEGEND, EU_ALLERGENS_LEGEND, MenuItemRow, VenueSpaceRow};
use crate::slice9::{BanquetBookingRow, KitchenPrepReport, evaluate_seating_capacity_warning};

/// Target recipient role controlling layout emphasis and price/deposit redaction on BEO PDFs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeoAudience {
    Customer,
    Kitchen,
    Service,
    Av,
}

impl BeoAudience {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "kitchen" | "kueche" | "küche" | "chef" | "kds" => Self::Kitchen,
            "service" | "floor" | "banquet" | "bankett" | "waiter" => Self::Service,
            "av" | "tech" | "technik" | "technik_av" | "equipment" => Self::Av,
            _ => Self::Customer,
        }
    }

    #[must_use]
    pub const fn show_prices(self) -> bool {
        matches!(self, Self::Customer)
    }

    #[must_use]
    pub const fn pill_label(self) -> &'static str {
        match self {
            Self::Customer => "KUNDE",
            Self::Kitchen => "KÜCHE — OHNE PREISE",
            Self::Service => "SERVICE — OHNE PREISE",
            Self::Av => "TECHNIK / AV — OHNE PREISE",
        }
    }

    const fn pill_rgb(self) -> (f64, f64, f64) {
        match self {
            Self::Customer => (0.06, 0.46, 0.43),
            Self::Kitchen => (0.72, 0.36, 0.08),
            Self::Service => (0.16, 0.36, 0.58),
            Self::Av => (0.34, 0.24, 0.56),
        }
    }

    fn matches_department(self, dept: &str) -> bool {
        let d = dept.trim().to_ascii_lowercase();
        match self {
            Self::Customer => false,
            Self::Kitchen => d.contains("küch") || d.contains("kuech") || d.contains("kitchen") || d.contains("chef") || d.contains("food"),
            Self::Service => d.contains("service") || d.contains("bar") || d.contains("bankett") || d.contains("floor") || d.contains("empfang"),
            Self::Av => d.contains("av") || d.contains("tech") || d.contains("licht") || d.contains("ton") || d.contains("audio") || d.contains("stage"),
        }
    }
}

/// Complete rendering context for a DIN 5008 Banquet Event Order (`BEO`) PDF.
#[derive(Debug, Clone)]
pub struct BeoPdfContext<'a> {
    pub company_name: &'a str,
    pub company_subtitle: &'a str,
    pub booking: &'a BanquetBookingRow,
    pub sub_functions: &'a [BanquetBookingRow],
    pub room_info: Option<&'a VenueSpaceRow>,
    pub tasks: &'a [(String, String, String, bool)],
    pub order_lines: &'a [(String, u64, u64, u64)],
    pub linked_docs: &'a [String],
    pub audience: BeoAudience,
}

fn render_beo_menu_section(c: &mut PagedCanvas, b: &BanquetBookingRow) {
    let mv: Value = serde_json::from_str(&b.ext.menu_spec_json).unwrap_or_default();
    let courses = mv.get("courses").and_then(Value::as_array);
    let diet = mv.get("dietary");
    let bev = mv.get("beverage_package").or_else(|| mv.get("drinks"));
    if courses.is_none_or(Vec::is_empty) && diet.is_none() && bev.is_none() { return; }
    c.section("Menü, Portionen & Allergene");
    if let Some(d) = diet {
        let vgn = d.get("vegan").and_then(Value::as_u64).unwrap_or(0);
        let veg = d.get("vegetarian").and_then(Value::as_u64).unwrap_or(0);
        let hal = d.get("halal").and_then(Value::as_u64).unwrap_or(0);
        let gf = d.get("gluten_free").and_then(Value::as_u64).unwrap_or(0);
        let anote = d.get("allergens_note").and_then(Value::as_str).unwrap_or("").trim();
        c.text_wrapped(&format!("Sonderkost: Vegan {vgn}  ·  Vegetarisch {veg}  ·  Halal {hal}  ·  Glutenfrei {gf}"), 96, 0, false);
        if !anote.is_empty() {
            c.text_wrapped(&format!("Allergene / Küchenhinweis: {anote}"), 96, 0, true);
        }
    }
    if let Some(arr) = courses && !arr.is_empty() {
        c.table_header("Gang / Gericht                                              Portionen   Hinweis");
        for (i, item) in arr.iter().enumerate() {
            let name = item.as_str().map(str::to_owned).or_else(|| item.get("name").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
            if name.trim().is_empty() { continue; }
            let portions = item.get("portions").and_then(Value::as_u64).unwrap_or(b.guests.max(1));
            let note = item.get("notes").or_else(|| item.get("course")).and_then(Value::as_str).unwrap_or("");
            c.table_row(&format!("{:<58} {:>6}x    {}", trunc(&name, 58), portions, trunc(note, 24)), i % 2 == 1, false);
        }
    }
    if let Some(bv) = bev {
        let btxt = bv.as_str().map(str::to_owned).or_else(|| bv.as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))).unwrap_or_default();
        if !btxt.trim().is_empty() {
            c.text_wrapped(&format!("Getränkepauschale / Getränke: {btxt}"), 96, 0, false);
        }
    }
    c.y -= 4;
}

fn render_beo_av_section(c: &mut PagedCanvas, b: &BanquetBookingRow) {
    let av: Value = serde_json::from_str(&b.ext.av_equipment_json).unwrap_or_default();
    let Some(arr) = av.as_array().filter(|a| !a.is_empty()) else { return; };
    c.section("Technik & AV-Ausstattung");
    c.table_header("Gerät / Position                                            Menge   Details / Raum");
    for (i, item) in arr.iter().enumerate() {
        let name = item.as_str().map(str::to_owned)
            .or_else(|| item.get("item").or_else(|| item.get("name")).and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_default();
        if name.trim().is_empty() { continue; }
        let qty = item.get("qty").or_else(|| item.get("quantity")).and_then(Value::as_u64).unwrap_or(1);
        let detail = item.get("notes").or_else(|| item.get("room")).and_then(Value::as_str).unwrap_or("");
        c.table_row(&format!("{:<58} {:>4}x    {}", trunc(&name, 58), qty, trunc(detail, 26)), i % 2 == 1, false);
    }
    c.y -= 4;
}

fn render_beo_logistics_section(c: &mut PagedCanvas, ctx: &BeoPdfContext<'_>) {
    let lv: Value = serde_json::from_str(&ctx.booking.ext.logistics_json).unwrap_or_default();
    let log_obj = lv.as_object().filter(|m| !m.is_empty());
    if log_obj.is_none() && ctx.tasks.is_empty() && ctx.linked_docs.is_empty() && ctx.booking.notes.trim().is_empty() {
        return;
    }
    c.section("Logistik, Aufgaben & Unterlagen");
    if let Some(map) = log_obj {
        for (k, v) in map {
            if !ctx.audience.show_prices() && is_financial_key(k) { continue; }
            let val_s = v.as_str().map(str::to_owned)
                .or_else(|| v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")))
                .unwrap_or_else(|| v.to_string());
            if !val_s.trim().is_empty() {
                c.text_wrapped(&format!("{}: {}", k.replace('_', " "), val_s.trim()), 94, 0, false);
            }
        }
    }
    if !ctx.booking.notes.trim().is_empty() {
        c.text_wrapped(&format!("Hinweise: {}", ctx.booking.notes.trim()), 94, 0, true);
    }
    if !ctx.tasks.is_empty() {
        c.table_header("Status  Aufgabe                                            Zuständig           Fällig");
        for (i, (title, assignee, due, done)) in ctx.tasks.iter().enumerate() {
            let mark = if *done { "[X]" } else { "[ ]" };
            c.table_row(&format!("{mark}     {:<50} {:<19} {}", trunc(title, 50), trunc(assignee, 19), trunc(due, 12)), i % 2 == 1, false);
        }
    }
    if !ctx.linked_docs.is_empty() {
        c.text_wrapped(&format!("Verknüpfte Dokumente: {}", ctx.linked_docs.join(" · ")), 94, 0, true);
    }
    c.y -= 4;
}

/// Render a magazine-grade DIN 5008 Banquet Event Order (`BEO`) PDF segmented by `BeoAudience`.
/// Internal staff sheets (`Kitchen`, `Service`, `Av`) strictly omit all prices, totals, deposits, and margins.
#[must_use]
pub fn render_din5008_beo_pdf(ctx: &BeoPdfContext<'_>) -> Vec<u8> {
    let b = ctx.booking;
    let va = if b.ext.va_number.trim().is_empty() { format!("VA-{}", b.id) } else { b.ext.va_number.trim().to_owned() };
    let footer = format!("{} · BEO {va} · {}", ctx.company_name.trim(), ctx.audience.pill_label());
    let mut c = PagedCanvas::new(ctx.company_name, ctx.company_subtitle, "BANKETT EVENT ORDER (BEO)", ctx.audience.pill_label(), ctx.audience.pill_rgb(), &footer);

    c.ensure_space(64);
    let box_y = c.y - 54;
    let _ = writeln!(c.cur, "0.96 0.97 0.98 rg 44 {box_y} 507 58 re f 0.82 0.86 0.90 RG 0.6 w 44 {box_y} 507 58 re S");
    let _ = writeln!(c.cur, "0.09 0.16 0.26 rg BT /F1 10.5 Tf 52 {} Td ({}) Tj ET", c.y - 10, pdf_escape(&trunc(&b.title, 62)));
    let _ = writeln!(
        c.cur,
        "0.24 0.30 0.36 rg BT /F2 8 Tf 52 {} Td (VA-Nr: {:<16} Status: {:<14} Personen: {:<6} Anlass: {}) Tj ET",
        c.y - 25, pdf_escape(&trunc(&va, 16)), pdf_escape(&trunc(&b.state, 14)), b.guests, pdf_escape(&trunc(&b.event_type, 22))
    );
    let seat_lbl = if b.ext.seating_style.is_empty() { "-" } else { &b.ext.seating_style };
    let _ = writeln!(
        c.cur,
        "0.24 0.30 0.36 rg BT /F2 8 Tf 52 {} Td (Datum: {} - {}   Kontakt: {}   Bestuhlung: {}) Tj ET",
        c.y - 39, pdf_escape(&short_ts(&b.occ_from)), pdf_escape(&short_hhmm(&b.occ_until)),
        pdf_escape(&trunc(&b.contact_name, 22)), pdf_escape(&trunc(seat_lbl, 16))
    );
    c.y = box_y - 14;

    c.section("Raumbelegung & Unterveranstaltungen");
    c.table_header("Standort / Raum               Auf-/Abbau           Eventzeit     Bestuhlung     Pers. Fläche");
    let mut slots: Vec<&BanquetBookingRow> = Vec::with_capacity(1 + ctx.sub_functions.len());
    slots.push(b);
    for sf in ctx.sub_functions {
        if sf.id != b.id { slots.push(sf); }
    }
    for (i, slot) in slots.iter().enumerate() {
        let loc = format!("{}/{}", slot.venue_name.trim(), slot.room_name.trim());
        let occ = format!("{}–{}", short_hhmm(&slot.occ_from), short_hhmm(&slot.occ_until));
        let evt = format!("{}–{}", short_hhmm(&slot.event_start), short_hhmm(&slot.event_end));
        let seat = if slot.ext.seating_style.trim().is_empty() { "-" } else { slot.ext.seating_style.trim() };
        let sqm = if i == 0 && let Some(rm) = ctx.room_info && rm.area_sqm > 0.0 { format!("{:.0} m²", rm.area_sqm) } else { "-".to_owned() };
        c.table_row(&format!("{:<29} {:<20} {:<13} {:<14} {:>4}  {}", trunc(&loc, 29), trunc(&occ, 20), trunc(&evt, 13), trunc(seat, 14), slot.guests, sqm), i % 2 == 1, false);
    }
    if let Some(rm) = ctx.room_info && let Some(warn) = evaluate_seating_capacity_warning(rm, &b.ext.seating_style, b.guests) {
        c.ensure_space(18);
        let _ = writeln!(c.cur, "0.99 0.93 0.89 rg 44 {} 507 15 re f 0.82 0.24 0.16 RG 0.6 w 44 {} 507 15 re S", c.y - 3, c.y - 3);
        let _ = writeln!(c.cur, "0.68 0.14 0.10 rg BT /F1 8 Tf 50 {} Td (! {}) Tj ET", c.y + 1, pdf_escape(&trunc(&warn, 96)));
        c.y -= 18;
    }
    c.y -= 4;

    let ros_v: Value = serde_json::from_str(&b.ext.run_of_show_json).unwrap_or_default();
    if let Some(arr) = ros_v.as_array().filter(|a| !a.is_empty()) {
        c.section("Zeitlicher Ablaufplan (Run of Show)");
        c.table_header("Zeit    Abteilung      Raum               Aktivität");
        for (i, step) in arr.iter().enumerate() {
            let tm = step.get("time").or_else(|| step.get("uhrzeit")).or_else(|| step.get("start")).and_then(Value::as_str).unwrap_or("-");
            let dept = step.get("department").or_else(|| step.get("abteilung")).or_else(|| step.get("dept")).and_then(Value::as_str).unwrap_or("Alle");
            let room = step.get("room").or_else(|| step.get("raum")).and_then(Value::as_str).unwrap_or(&b.room_name);
            let act = step.get("activity").or_else(|| step.get("beschreibung")).or_else(|| step.get("title")).and_then(Value::as_str).unwrap_or("");
            let hl = ctx.audience.matches_department(dept);
            let marker = if hl { "*" } else { " " };
            c.table_row(&format!("{:<7} {marker}{:<13} {:<18} {}", trunc(tm, 7), trunc(dept, 13), trunc(room, 18), trunc(act, 48)), i % 2 == 1, hl);
        }
        c.y -= 4;
    }

    if ctx.audience == BeoAudience::Av {
        render_beo_av_section(&mut c, b);
        render_beo_menu_section(&mut c, b);
    } else {
        render_beo_menu_section(&mut c, b);
        render_beo_av_section(&mut c, b);
    }
    render_beo_logistics_section(&mut c, ctx);

    // STRICT PRIVACY GATE: Pricing, totals, deposits & commercial terms ONLY for BeoAudience::Customer!
    if ctx.audience.show_prices() {
        c.section("Konditionen, Fristen & Kalkulation");
        let cancel = if b.ext.cancel_free_until.is_empty() { "-" } else { &b.ext.cancel_free_until };
        let hc_dl = if b.ext.headcount_deadline.is_empty() { "-" } else { &b.ext.headcount_deadline };
        c.text_wrapped(&format!("Stornofrist (kostenfrei bis): {cancel}   ·   Meldefrist Personenanzahl: {hc_dl}"), 94, 0, false);
        let pct = b.ext.deposit_pct_bps / 100;
        let dep_status = if b.ext.deposit_paid_at.is_empty() { "Offen".to_owned() } else { format!("Bezahlt am {}", b.ext.deposit_paid_at) };
        let dep_method = if b.ext.deposit_payment_method.is_empty() { "-" } else { &b.ext.deposit_payment_method };
        let dep_due = if b.ext.deposit_due_date.is_empty() { "-" } else { &b.ext.deposit_due_date };
        c.text_wrapped(&format!("Anzahlung ({pct}%): {} €   ·   Fällig: {dep_due}   ·   Status: {dep_status}   ·   Zahlungsart: {dep_method}", format_eur(b.ext.deposit_minor)), 94, 0, false);
        if !ctx.order_lines.is_empty() {
            c.y -= 4;
            c.table_header("Pos  Menge  Beschreibung                                      MwSt        Netto");
            let mut inv_lines = Vec::with_capacity(ctx.order_lines.len());
            for (idx, (desc, qty, net_minor, vat_bps)) in ctx.order_lines.iter().enumerate() {
                inv_lines.push(InvoiceLine { description: desc.clone(), net_minor: *net_minor, rate_bps: *vat_bps });
                c.table_row(&format!("{:>2}.  {:>4}x  {:<49} {:>3}%   {:>10} €", idx + 1, qty, trunc(desc, 49), vat_bps / 100, format_eur(*net_minor)), idx % 2 == 1, false);
            }
            let sum = summarize_de_invoice(&inv_lines);
            let net_tot = sum.net_19.saturating_add(sum.net_7).saturating_add(sum.net_0);
            let vat_tot = sum.vat_19.saturating_add(sum.vat_7);
            c.ensure_space(26);
            let _ = writeln!(c.cur, "0.93 0.96 0.95 rg 44 {} 507 20 re f 0.06 0.46 0.43 RG 0.8 w 44 {} 507 20 re S", c.y - 6, c.y - 6);
            let _ = writeln!(c.cur, "0.06 0.24 0.22 rg BT /F1 9.4 Tf 52 {} Td ({}) Tj ET", c.y, pdf_escape(&format!("Netto: {} €   |   MwSt: {} €   |   Brutto gesamt: {} €", format_eur(net_tot), format_eur(vat_tot), format_eur(sum.gross_total))));
            c.y -= 24;
        }
    }

    c.finish(&format!("BEO {va} {}", b.title), ctx.company_name, "Statera DIN 5008 BEO Engine")
}

/// Render a magazine-grade `KÜCHEN-SAMMELLISTE` PDF summarizing aggregated dish portions,
/// dietary counts, and chronological plating schedule (strictly without prices).
#[must_use]
pub fn render_din5008_kitchen_prep_pdf(company_name: &str, report: &KitchenPrepReport) -> Vec<u8> {
    let range_pill = format!("{} – {}", report.from, report.to);
    let footer = format!("{} · KÜCHEN-SAMMELLISTE · {range_pill}", company_name.trim());
    let mut c = PagedCanvas::new(company_name, "Produktions- & Anrichteplan (Ohne Preise)", "KÜCHEN-SAMMELLISTE", &range_pill, (0.72, 0.36, 0.08), &footer);

    c.ensure_space(48);
    let kpis = [
        ("Einträge", report.total_events.to_string()),
        ("Gäste ges.", report.total_guests.to_string()),
        ("Vegan", report.total_vegan.to_string()),
        ("Vegetar.", report.total_vegetarian.to_string()),
        ("Halal", report.total_halal.to_string()),
        ("Glutenfr.", report.total_gluten_free.to_string()),
    ];
    let ky = c.y - 36;
    for (idx, (lbl, val)) in kpis.iter().enumerate() {
        let x = 44 + i32::try_from(idx).unwrap_or(0) * 85;
        let _ = writeln!(c.cur, "0.96 0.97 0.98 rg {x} {ky} 81 38 re f 0.84 0.87 0.90 RG 0.5 w {x} {ky} 81 38 re S");
        let _ = writeln!(c.cur, "0.38 0.43 0.48 rg BT /F1 7.5 Tf {} {} Td ({}) Tj ET", x + 6, ky + 25, pdf_escape(lbl));
        let _ = writeln!(c.cur, "0.09 0.16 0.26 rg BT /F1 12.5 Tf {} {} Td ({}) Tj ET", x + 6, ky + 8, pdf_escape(val));
    }
    c.y = ky - 14;

    c.section("Aggregierte Portionen nach Gericht / Gang");
    if report.dish_totals.is_empty() {
        c.text_wrapped("Keine vorbestellten Gänge im ausgewählten Zeitraum.", 92, 0, true);
    } else {
        c.table_header("Gericht / Gang                                                              Portionen");
        for (i, (dish, qty)) in report.dish_totals.iter().enumerate() {
            c.table_row(&format!("{:<74} {:>7}x", trunc(dish, 74), qty), i % 2 == 1, false);
        }
    }
    c.y -= 6;

    c.section("Chronologischer Veranstaltungs- & Reservierungsplan");
    if report.entries.is_empty() {
        c.text_wrapped("Keine aktiven Veranstaltungen oder Tischreservierungen im Zeitraum.", 92, 0, true);
    } else {
        c.table_header("Datum      Zeit        Typ     Standort / Raum         Veranstaltung / Gast        Pers.");
        for (i, e) in report.entries.iter().enumerate() {
            let kind = if e.source_kind == "banquet" { "Bankett" } else { "Tisch" };
            let loc = format!("{}/{}", e.venue_name.trim(), e.room_or_table.trim());
            c.table_row(&format!("{:<10} {:<11} {:<7} {:<23} {:<27} {:>4}", trunc(&e.date, 10), trunc(&e.time_window, 11), kind, trunc(&loc, 23), trunc(&e.title, 27), e.guests), i % 2 == 1, false);
            if e.vegan + e.vegetarian + e.halal + e.gluten_free > 0 || !e.allergens_note.trim().is_empty() {
                c.text_wrapped(&format!("Sonderkost: Vgn {} · Veg {} · Hal {} · GF {}   {}", e.vegan, e.vegetarian, e.halal, e.gluten_free, e.allergens_note.trim()), 90, 10, true);
            }
            if !e.courses.is_empty() {
                c.text_wrapped(&format!("Gänge: {}", e.courses.join(", ")), 90, 10, false);
            }
        }
    }
    c.finish(&format!("Küchen-Sammelliste {range_pill}"), company_name, "Statera DIN 5008 Kitchen Prep Engine")
}

fn render_two_col_legend(c: &mut PagedCanvas, title: &str, legend: &[(&str, &str, &str)], is_en: bool) {
    c.section(title);
    for pair in legend.chunks(2) {
        c.ensure_space(13);
        let left = format!("{}: {}", pair[0].0, if is_en { pair[0].2 } else { pair[0].1 });
        let right = pair.get(1).map_or_else(String::new, |p| format!("{}: {}", p.0, if is_en { p.2 } else { p.1 }));
        let _ = writeln!(c.cur, "0.32 0.37 0.42 rg BT /F1 7.6 Tf 48 {} Td ({}) Tj ET", c.y, pdf_escape(&left));
        if !right.is_empty() {
            let _ = writeln!(c.cur, "0.32 0.37 0.42 rg BT /F1 7.6 Tf 304 {} Td ({}) Tj ET", c.y, pdf_escape(&right));
        }
        c.y -= 11;
    }
}

/// Render a printable DIN A4 bilingual (`de` / `en`) venue menu PDF grouped by category with
/// EUR prices, dietary badges, allergen (`A`–`N`) & German `Zusatzstoffe` (`1`–`15`) markers, and full footer legends.
#[must_use]
pub fn render_public_menu_pdf(company_name: &str, venue_name: &str, lang: &str, items: &[MenuItemRow]) -> Vec<u8> {
    let is_en = lang.trim().eq_ignore_ascii_case("en");
    let heading = if is_en { "MENU" } else { "SPEISEKARTE" };
    let pill = if is_en { "ENGLISH · EUR" } else { "DEUTSCH · EUR" };
    let footer = format!("{} · {} · {heading}", company_name.trim(), venue_name.trim());
    let mut c = PagedCanvas::new(company_name, venue_name, heading, pill, (0.06, 0.46, 0.43), &footer);

    let mut groups: Vec<(String, Vec<&MenuItemRow>)> = Vec::new();
    for item in items {
        let cat = if item.category.trim().is_empty() { if is_en { "Specials" } else { "Speisen" } } else { item.category.trim() };
        if let Some((_, list)) = groups.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(cat)) {
            list.push(item);
        } else {
            groups.push((cat.to_owned(), vec![item]));
        }
    }
    for (cat, list) in groups {
        c.section(&cat);
        for item in list {
            c.ensure_space(28);
            let raw_name = if is_en && !item.name_en.trim().is_empty() { &item.name_en } else if !is_en && !item.name_de.trim().is_empty() { &item.name_de } else { &item.name };
            let raw_desc = if is_en && !item.desc_en.trim().is_empty() { &item.desc_en } else if !item.desc_de.trim().is_empty() { &item.desc_de } else { &item.desc_en };
            let al = if item.allergen_codes.is_empty() { item.allergens.trim().to_owned() } else { item.allergen_codes.join(",") };
            let ad = item.additive_codes.join(",");
            let markers = match (al.is_empty(), ad.is_empty()) {
                (false, false) => format!(" [{al} | {ad}]"),
                (false, true) => format!(" [{al}]"),
                (true, false) => format!(" [{ad}]"),
                (true, true) => String::new(),
            };
            let sold = if item.sold_out { if is_en { " [Sold out]" } else { " [Ausverkauft]" } } else { "" };
            let title_line = format!("{}{markers}{sold}", trunc(raw_name, 58));
            let price_s = format!("{} EUR", format_eur(item.price_minor));
            let _ = writeln!(c.cur, "0.09 0.16 0.26 rg BT /F1 9.6 Tf 48 {} Td ({}) Tj ET", c.y, pdf_escape(&title_line));
            let _ = writeln!(c.cur, "0.06 0.36 0.33 rg BT /F2 9.2 Tf 478 {} Td ({:>10}) Tj ET", c.y, pdf_escape(&price_s));
            c.y -= 13;
            let mut sub_parts = Vec::new();
            if !raw_desc.trim().is_empty() { sub_parts.push(raw_desc.trim().to_owned()); }
            if !item.dietary_tags.is_empty() { sub_parts.push(format!("({})", item.dietary_tags.join(", "))); }
            if !sub_parts.is_empty() {
                c.text_wrapped(&sub_parts.join(" · "), 92, 6, true);
            }
            c.y -= 2;
        }
        c.y -= 4;
    }

    render_two_col_legend(&mut c, if is_en { "Allergens (EU Regulation No 1169/2011)" } else { "Allergene (EU-Verordnung Nr. 1169/2011)" }, &EU_ALLERGENS_LEGEND, is_en);
    c.y -= 4;
    render_two_col_legend(&mut c, if is_en { "Food Additives (German LMZDV)" } else { "Zusatzstoffe (LMZDV)" }, &DE_ADDITIVES_LEGEND, is_en);
    c.finish(&format!("{heading} {venue_name}"), company_name, "Statera DIN A4 Bilingual Menu Engine")
}

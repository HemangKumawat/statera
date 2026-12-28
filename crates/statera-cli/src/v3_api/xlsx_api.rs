//! Native Pure-Rust Excel (`.xlsx`) Export & Import API (`rust_xlsxwriter` Apache-2.0 + `calamine` MIT).
//!
//! Zero C dependencies, zero external tools, strict RBAC + venue + module gating,
//! and spreadsheet formula-injection neutralization (`=`, `+`, `-`, `@`, `\t`).

use std::fmt::Write as _;
use std::io::Cursor;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::Json;
use calamine::{Data, Reader, Xlsx};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};
use serde_json::json;
use statera_core::banking::{Action, Role};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

const MAX_XLSX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
const MAX_XLSX_UNCOMPRESSED_TOTAL: u64 = 32 * 1024 * 1024;
const MAX_XLSX_UNCOMPRESSED_ENTRY: u64 = 16 * 1024 * 1024;
const MAX_XLSX_ZIP_ENTRIES: usize = 256;
const MAX_XLSX_IMPORT_ROWS: usize = 5_000;
const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// Validate `.xlsx` ZIP archive bounds by streaming actual decompressed bytes (immune to header size spoofing).
pub fn validate_xlsx_zip_bounds(raw: &[u8]) -> Result<(), String> {
    use std::io::Read as _;
    let mut arc = zip::ZipArchive::new(Cursor::new(raw)).map_err(|e| format!("Invalid .xlsx archive: {e}"))?;
    if arc.is_empty() || arc.len() > MAX_XLSX_ZIP_ENTRIES {
        return Err(format!("Unsupported .xlsx archive entry count ({})", arc.len()));
    }
    let mut total: u64 = 0;
    let mut buf = [0_u8; 8192];
    for i in 0..arc.len() {
        let entry = arc.by_index(i).map_err(|e| format!("Corrupt .xlsx zip entry: {e}"))?;
        if entry.size() > MAX_XLSX_UNCOMPRESSED_ENTRY {
            return Err("Excel worksheet entry exceeds uncompressed safety limit (16 MiB)".to_owned());
        }
        let remaining_total = MAX_XLSX_UNCOMPRESSED_TOTAL.saturating_sub(total);
        let cap = MAX_XLSX_UNCOMPRESSED_ENTRY.min(remaining_total).saturating_add(1);
        let mut limited = entry.take(cap);
        let mut entry_bytes: u64 = 0;
        loop {
            let n = limited.read(&mut buf).map_err(|e| format!("Corrupt .xlsx zip stream: {e}"))?;
            if n == 0 {
                break;
            }
            let n64 = u64::try_from(n).unwrap_or(u64::MAX);
            entry_bytes = entry_bytes.saturating_add(n64);
            if entry_bytes > MAX_XLSX_UNCOMPRESSED_ENTRY {
                return Err("Excel worksheet entry exceeds uncompressed safety limit (16 MiB)".to_owned());
            }
            total = total.saturating_add(n64);
            if total > MAX_XLSX_UNCOMPRESSED_TOTAL {
                return Err("Excel workbook exceeds total uncompressed safety limit (32 MiB)".to_owned());
            }
        }
    }
    Ok(())
}

fn safe_cell_text(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| !c.is_control() || *c == ' ').collect();
    let trimmed = cleaned.trim();
    if trimmed.starts_with(['=', '+', '-', '@', '\t']) {
        format!("'{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

fn minor_to_eur_f64(minor: u64) -> f64 {
    format!("{}.{:02}", minor / 100, minor % 100).parse::<f64>().unwrap_or(0.0)
}

fn signed_minor_to_eur_f64(minor: i64) -> f64 {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100).parse::<f64>().unwrap_or(0.0)
}

fn header_format() -> Format {
    Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x0F_76_6E))
        .set_align(FormatAlign::Left)
}

fn eur_format() -> Format {
    Format::new().set_num_format("#,##0.00 €")
}

fn xlsx_response(bytes: Vec<u8>, filename: &str) -> axum::response::Response {
    let mut hdrs = HeaderMap::new();
    if let Ok(v) = XLSX_MIME.parse() { hdrs.insert(header::CONTENT_TYPE, v); }
    if let Ok(v) = format!("attachment; filename=\"{filename}\"").parse() { hdrs.insert(header::CONTENT_DISPOSITION, v); }
    if let Ok(v) = "nosniff".parse() { hdrs.insert(header::X_CONTENT_TYPE_OPTIONS, v); }
    (StatusCode::OK, hdrs, bytes).into_response()
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.trim().to_owned(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract().abs() < 1e-9 { format!("{f:.0}") } else { format!("{f}") }
        }
        Data::Bool(b) => if *b { "true".to_owned() } else { "false".to_owned() },
        _ => String::new(),
    }
}

/// `GET /api/v3/export/contacts.xlsx` — styled CRM contacts workbook (unscoped Owner/Manager).
pub async fn api_v3_export_contacts_xlsx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ExportPii, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Contacts Excel export requires unscoped Owner or Manager role");
    }
    let cid = session.active_company_id;
    let contacts = match st.pool.read(|db| {
        if !db.is_module_enabled(cid, "inbox-crm")? {
            return Err(statera_store::db::StoreError::Conflict("Module 'inbox-crm' is disabled".to_owned()));
        }
        db.list_crm_contacts(cid)
    }) {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    let res: Result<Vec<u8>, rust_xlsxwriter::XlsxError> = (|| {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("Kontakte")?;
        ws.set_freeze_panes(1, 0)?;
        let hf = header_format();
        for (col, title) in ["ID", "Name", "E-Mail", "Telefon", "Quelle", "Tags", "DND"].iter().enumerate() {
            let c = u16::try_from(col).unwrap_or(0);
            ws.write_string_with_format(0, c, *title, &hf)?;
        }
        for (idx, ct) in contacts.iter().enumerate() {
            let r = u32::try_from(idx + 1).unwrap_or(1);
            ws.write_number(r, 0, f64::from(u32::try_from(ct.id).unwrap_or(0)))?;
            ws.write_string(r, 1, safe_cell_text(&ct.name))?;
            ws.write_string(r, 2, safe_cell_text(&ct.email_lower))?;
            ws.write_string(r, 3, safe_cell_text(&ct.phone_e164))?;
            ws.write_string(r, 4, safe_cell_text(&ct.source_utm))?;
            ws.write_string(r, 5, safe_cell_text(&ct.tags.join(", ")))?;
            ws.write_string(r, 6, if ct.global_dnd { "DND" } else { "Aktiv" })?;
        }
        ws.autofit();
        wb.save_to_buffer()
    })();
    match res {
        Ok(bytes) => xlsx_response(bytes, "statera-contacts.xlsx"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("Excel export failed: {e}")),
    }
}

/// `POST /api/v3/import/contacts.xlsx` — native Excel contact import (raw `.xlsx` bytes, <= 10 MiB).
pub async fn api_v3_import_contacts_xlsx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Contacts Excel import requires unscoped Owner or Manager role");
    }
    if body.is_empty() || body.len() > MAX_XLSX_UPLOAD_BYTES {
        return json_err(StatusCode::BAD_REQUEST, "Excel file must be between 1 byte and 10 MiB");
    }
    if let Err(msg) = validate_xlsx_zip_bounds(body.as_ref()) {
        return json_err(StatusCode::BAD_REQUEST, msg);
    }
    let cid = session.active_company_id;
    let parsed_rows: Vec<(String, String, String, String)> = match Xlsx::new(Cursor::new(body.as_ref())) {
        Ok(mut wb) => {
            let Some(first_sheet) = wb.sheet_names().first().cloned() else {
                return json_err(StatusCode::BAD_REQUEST, "Excel workbook contains no worksheets");
            };
            let Ok(range) = wb.worksheet_range(&first_sheet) else {
                return json_err(StatusCode::BAD_REQUEST, "Unable to read first Excel worksheet");
            };
            let mut rows_iter = range.rows();
            let Some(hdr_row) = rows_iter.next() else {
                return json_err(StatusCode::BAD_REQUEST, "Worksheet is empty");
            };
            let hdrs: Vec<String> = hdr_row.iter().map(|c| cell_to_string(c).to_ascii_lowercase()).collect();
            let find_col = |keys: &[&str]| hdrs.iter().position(|h| keys.iter().any(|k| h.contains(k)));
            let c_name = find_col(&["name", "kontakt", "kunde", "guest"]).unwrap_or(0);
            let c_email = find_col(&["mail", "e-mail", "email"]);
            let c_phone = find_col(&["phone", "telefon", "tel", "mobil", "whatsapp"]);
            let c_src = find_col(&["source", "quelle", "utm"]);
            let mut out = Vec::new();
            for r in rows_iter.take(MAX_XLSX_IMPORT_ROWS) {
                let get = |idx: Option<usize>| idx.and_then(|i| r.get(i)).map(cell_to_string).unwrap_or_default();
                let name = get(Some(c_name));
                let email = get(c_email);
                let phone = get(c_phone);
                let src = {
                    let s = get(c_src);
                    if s.is_empty() { "xlsx_import".to_owned() } else { s }
                };
                if name.is_empty() && email.is_empty() && phone.is_empty() { continue; }
                out.push((name, email, phone, src));
            }
            out
        }
        Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid .xlsx workbook: {e}")),
    };

    match st.pool.write(|db| {
        if !db.is_module_enabled(cid, "inbox-crm")? {
            return Err(statera_store::db::StoreError::Conflict("Module 'inbox-crm' is disabled".to_owned()));
        }
        let mut imported = 0usize;
        let mut skipped = 0usize;
        for (name, email, phone, src) in &parsed_rows {
            if email.is_empty() && phone.is_empty() {
                skipped += 1;
                continue;
            }
            let eff_name = if name.is_empty() { email.as_str() } else { name.as_str() };
            if db.upsert_crm_contact(cid, eff_name, email, phone, src, None).is_ok() {
                imported += 1;
            } else {
                skipped += 1;
            }
        }
        Ok((imported, skipped))
    }) {
        Ok((imported, skipped)) => {
            st.emit_for(cid, "contacts", &format!("Imported {imported} contacts from Excel (.xlsx)"));
            (StatusCode::OK, Json(json!({ "ok": true, "imported": imported, "skipped": skipped, "rows_read": parsed_rows.len() }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// `GET /api/v3/export/accounting.xlsx` — 3-sheet Steuerberater & Owner workbook (`Journal`, `SuSa`, `Offene Posten`).
pub async fn api_v3_export_accounting_xlsx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor | Role::Betriebspruefer)
        || !session.allowed_venues.is_empty()
    {
        return json_err(StatusCode::FORBIDDEN, "Accounting Excel export requires Owner, Manager, Tax Advisor, or Auditor role");
    }
    let cid = session.active_company_id;
    let (moves, tb, bills, orders) = match st.pool.read(|db| {
        Ok((db.list_standalone_journal_moves(cid)?, db.trial_balance(cid)?, db.list_vendor_bills(cid)?, db.list_sales_orders(cid)?))
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let res: Result<Vec<u8>, rust_xlsxwriter::XlsxError> = (|| {
        let mut wb = Workbook::new();
        let hf = header_format();
        let ef = eur_format();

        // Sheet 1: Journal
        let ws1 = wb.add_worksheet();
        ws1.set_name("Journal")?;
        ws1.set_freeze_panes(1, 0)?;
        for (c, h) in ["Beleg-ID", "Periode", "Referenz", "Status", "Konto", "Buchungstext", "Soll €", "Haben €"].iter().enumerate() {
            ws1.write_string_with_format(0, u16::try_from(c).unwrap_or(0), *h, &hf)?;
        }
        let mut r = 1_u32;
        for mv in &moves {
            for ln in &mv.lines {
                ws1.write_number(r, 0, f64::from(u32::try_from(mv.id).unwrap_or(0)))?;
                ws1.write_number(r, 1, f64::from(u32::try_from(mv.period_id).unwrap_or(0)))?;
                ws1.write_string(r, 2, safe_cell_text(&mv.reference))?;
                ws1.write_string(r, 3, format!("{:?}", mv.state))?;
                ws1.write_number(r, 4, f64::from(u32::try_from(ln.account_id).unwrap_or(0)))?;
                ws1.write_string(r, 5, safe_cell_text(&ln.label))?;
                ws1.write_number_with_format(r, 6, minor_to_eur_f64(ln.debit), &ef)?;
                ws1.write_number_with_format(r, 7, minor_to_eur_f64(ln.credit), &ef)?;
                r = r.saturating_add(1);
            }
        }
        ws1.autofit();

        // Sheet 2: SuSa (Trial Balance)
        let ws2 = wb.add_worksheet();
        ws2.set_name("SuSa")?;
        ws2.set_freeze_panes(1, 0)?;
        for (c, h) in ["Konto", "Bezeichnung", "Soll €", "Haben €", "Saldo €"].iter().enumerate() {
            ws2.write_string_with_format(0, u16::try_from(c).unwrap_or(0), *h, &hf)?;
        }
        for (idx, row) in tb.iter().enumerate() {
            let rr = u32::try_from(idx + 1).unwrap_or(1);
            let bal = i64::try_from(row.debit_minor).unwrap_or(0).saturating_sub(i64::try_from(row.credit_minor).unwrap_or(0));
            ws2.write_number(rr, 0, f64::from(u32::try_from(row.code).unwrap_or(0)))?;
            ws2.write_string(rr, 1, safe_cell_text(&row.name))?;
            ws2.write_number_with_format(rr, 2, minor_to_eur_f64(row.debit_minor), &ef)?;
            ws2.write_number_with_format(rr, 3, minor_to_eur_f64(row.credit_minor), &ef)?;
            ws2.write_number_with_format(rr, 4, signed_minor_to_eur_f64(bal), &ef)?;
        }
        ws2.autofit();

        // Sheet 3: Rechnungen & Belege
        let ws3 = wb.add_worksheet();
        ws3.set_name("Rechnungen & Belege")?;
        ws3.set_freeze_panes(1, 0)?;
        for (c, h) in ["Typ", "Referenz", "Partner", "Standort", "Datum", "Brutto €", "Status"].iter().enumerate() {
            ws3.write_string_with_format(0, u16::try_from(c).unwrap_or(0), *h, &hf)?;
        }
        let mut r3 = 1_u32;
        for o in &orders {
            ws3.write_string(r3, 0, "Ausgangsrechnung")?;
            ws3.write_string(r3, 1, safe_cell_text(&o.reference))?;
            ws3.write_string(r3, 2, safe_cell_text(&o.buyer_name))?;
            ws3.write_string(r3, 3, "")?;
            ws3.write_string(r3, 4, "")?;
            ws3.write_number_with_format(r3, 5, minor_to_eur_f64(o.gross_total_minor), &ef)?;
            ws3.write_string(r3, 6, if o.invoiced { "Fakturiert" } else { "Offen" })?;
            r3 = r3.saturating_add(1);
        }
        for b in &bills {
            ws3.write_string(r3, 0, "Eingangsrechnung")?;
            ws3.write_string(r3, 1, safe_cell_text(&b.reference))?;
            ws3.write_string(r3, 2, safe_cell_text(&b.supplier_name))?;
            ws3.write_string(r3, 3, safe_cell_text(&b.venue_name))?;
            ws3.write_string(r3, 4, safe_cell_text(&b.bill_date))?;
            ws3.write_number_with_format(r3, 5, minor_to_eur_f64(b.gross_minor), &ef)?;
            ws3.write_string(r3, 6, safe_cell_text(&b.state))?;
            r3 = r3.saturating_add(1);
        }
        ws3.autofit();
        wb.save_to_buffer()
    })();
    match res {
        Ok(bytes) => xlsx_response(bytes, "statera-accounting.xlsx"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("Accounting Excel export failed: {e}")),
    }
}

fn csv_semi_cell(raw: &str) -> String {
    format!("\"{}\"", safe_cell_text(raw).replace('"', "\"\""))
}

fn load_banquet_export_rows(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
    f: &statera_store::slice9::BanquetSearchFilter,
) -> Result<Vec<statera_store::slice9::BanquetBookingRow>, axum::response::Response> {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::HostDesk | Role::KitchenKds) {
        return Err(json_err(StatusCode::FORBIDDEN, "Banquet export is not available for this role"));
    }
    if matches!(session.role, Role::Owner | Role::Manager) {
        enforce_cedar(session, Action::ExportPii, false)?;
    }
    let cid = session.active_company_id;
    let allowed = &session.allowed_venues;
    let has_filter = !f.from.trim().is_empty() || !f.to.trim().is_empty() || f.include_inactive
        || !f.state.trim().is_empty() || !f.venue.trim().is_empty() || !f.room.trim().is_empty() || !f.q.trim().is_empty();
    st.pool.read(|db| {
        if !db.is_module_enabled(cid, "banquet-events")? {
            return Err(statera_store::db::StoreError::Conflict("Module 'banquet-events' is disabled".to_owned()));
        }
        if has_filter { return db.search_banquet_bookings(cid, f, allowed); }
        let mut rows = db.list_banquet_bookings(cid)?;
        if !allowed.is_empty() {
            rows.retain(|b| allowed.iter().any(|v| v.trim().eq_ignore_ascii_case(b.venue_name.trim())));
        }
        Ok(rows)
    }).map_err(|e| store_err_response(&e))
}

/// `GET /api/v3/export/banquet.xlsx` — filtered, venue-scoped banquet bookings Excel sheet.
pub async fn api_v3_export_banquet_xlsx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(f): Query<statera_store::slice9::BanquetSearchFilter>,
) -> impl IntoResponse {
    let bookings = match load_banquet_export_rows(&st, &session, &f) { Ok(b) => b, Err(r) => return r };
    let res: Result<Vec<u8>, rust_xlsxwriter::XlsxError> = (|| {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("Veranstaltungen")?;
        ws.set_freeze_panes(1, 0)?;
        let (hf, ef) = (header_format(), eur_format());
        let cols = ["ID", "VA-Nr", "Veranstaltung", "Standort", "Raum", "Bestuhlung", "Beginn", "Ende", "Gäste", "Kontakt", "Status", "Anzahlung €", "Stornofrist", "Meldefrist", "Portal", "Notizen"];
        for (c, h) in cols.iter().enumerate() { ws.write_string_with_format(0, u16::try_from(c).unwrap_or(0), *h, &hf)?; }
        for (idx, b) in bookings.iter().enumerate() {
            let r = u32::try_from(idx + 1).unwrap_or(1);
            ws.write_number(r, 0, f64::from(u32::try_from(b.id).unwrap_or(0)))?;
            ws.write_string(r, 1, safe_cell_text(&b.ext.va_number))?;
            ws.write_string(r, 2, safe_cell_text(&b.title))?;
            ws.write_string(r, 3, safe_cell_text(&b.venue_name))?;
            ws.write_string(r, 4, safe_cell_text(&b.room_name))?;
            ws.write_string(r, 5, safe_cell_text(&b.ext.seating_style))?;
            ws.write_string(r, 6, safe_cell_text(&b.event_start))?;
            ws.write_string(r, 7, safe_cell_text(&b.event_end))?;
            ws.write_number(r, 8, f64::from(u32::try_from(b.guests).unwrap_or(0)))?;
            ws.write_string(r, 9, safe_cell_text(&b.contact_name))?;
            ws.write_string(r, 10, safe_cell_text(&b.state))?;
            ws.write_number_with_format(r, 11, minor_to_eur_f64(b.ext.deposit_minor), &ef)?;
            ws.write_string(r, 12, safe_cell_text(&b.ext.cancel_free_until))?;
            ws.write_string(r, 13, safe_cell_text(&b.ext.headcount_deadline))?;
            ws.write_string(r, 14, safe_cell_text(&b.ext.lead_portal_source))?;
            ws.write_string(r, 15, safe_cell_text(&b.notes))?;
        }
        ws.autofit();
        wb.save_to_buffer()
    })();
    match res {
        Ok(bytes) => xlsx_response(bytes, "statera-banquet-bookings.xlsx"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("Banquet Excel export failed: {e}")),
    }
}

/// `GET /api/v3/export/banquet.csv` — German Excel `;`-delimited UTF-8 BOM filtered banquet CSV export.
pub async fn api_v3_export_banquet_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(f): Query<statera_store::slice9::BanquetSearchFilter>,
) -> impl IntoResponse {
    let bookings = match load_banquet_export_rows(&st, &session, &f) { Ok(b) => b, Err(r) => return r };
    let mut csv = String::from("\u{FEFF}ID;VA-Nr;Veranstaltung;Standort;Raum;Bestuhlung;Beginn;Ende;Gäste;Kontakt;Status;Anzahlung €;Stornofrist;Meldefrist;Portal;Notizen\n");
    for b in &bookings {
        let dep = format!("{},{:02}", b.ext.deposit_minor / 100, b.ext.deposit_minor % 100);
        let _ = writeln!(
            csv, "{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}",
            b.id, csv_semi_cell(&b.ext.va_number), csv_semi_cell(&b.title), csv_semi_cell(&b.venue_name),
            csv_semi_cell(&b.room_name), csv_semi_cell(&b.ext.seating_style), csv_semi_cell(&b.event_start),
            csv_semi_cell(&b.event_end), b.guests, csv_semi_cell(&b.contact_name), csv_semi_cell(&b.state),
            dep, csv_semi_cell(&b.ext.cancel_free_until), csv_semi_cell(&b.ext.headcount_deadline),
            csv_semi_cell(&b.ext.lead_portal_source), csv_semi_cell(&b.notes),
        );
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/csv; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"statera-banquet-bookings.csv\""), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
        csv,
    ).into_response()
}

/// `GET /api/v3/export/inventory.xlsx` — stock levels & FIFO valuation workbook.
pub async fn api_v3_export_inventory_xlsx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Inventory Excel export requires unscoped Owner or Manager role");
    }
    let cid = session.active_company_id;
    let items = match st.pool.read(|db| {
        if !db.is_module_enabled(cid, "inventory-mrp")? {
            return Err(statera_store::db::StoreError::Conflict("Module 'inventory-mrp' is disabled".to_owned()));
        }
        db.list_stock_levels(cid)
    }) {
        Ok(i) => i,
        Err(e) => return store_err_response(&e),
    };
    let res: Result<Vec<u8>, rust_xlsxwriter::XlsxError> = (|| {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("Lagerbestand")?;
        ws.set_freeze_panes(1, 0)?;
        let hf = header_format();
        let ef = eur_format();
        for (c, h) in ["SKU", "GS1 Barcode", "Artikel", "Bestand", "VK-Preis €", "EK-Kosten €", "FIFO-Wert €"].iter().enumerate() {
            ws.write_string_with_format(0, u16::try_from(c).unwrap_or(0), *h, &hf)?;
        }
        for (idx, it) in items.iter().enumerate() {
            let r = u32::try_from(idx + 1).unwrap_or(1);
            ws.write_string(r, 0, safe_cell_text(&it.sku))?;
            ws.write_string(r, 1, safe_cell_text(&it.barcode_gs1))?;
            ws.write_string(r, 2, safe_cell_text(&it.name))?;
            ws.write_number(r, 3, f64::from(i32::try_from(it.qty_on_hand).unwrap_or(0)))?;
            ws.write_number_with_format(r, 4, minor_to_eur_f64(it.unit_price_minor), &ef)?;
            ws.write_number_with_format(r, 5, minor_to_eur_f64(it.standard_cost_minor), &ef)?;
            ws.write_number_with_format(r, 6, minor_to_eur_f64(it.fifo_value_minor), &ef)?;
        }
        ws.autofit();
        wb.save_to_buffer()
    })();
    match res {
        Ok(bytes) => xlsx_response(bytes, "statera-inventory.xlsx"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("Inventory Excel export failed: {e}")),
    }
}

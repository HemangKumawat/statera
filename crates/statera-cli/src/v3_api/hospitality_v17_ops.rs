//! Phase 33 (`v0.17.0`) Hospitality Group Operations HTTP Endpoints:
//! - `GET /api/v3/banquet/kitchen-prep.pdf` (DIN 5008 `Küchen-Sammelliste` PDF)
//! - `POST /api/v3/banquet/import` (Lossless idempotent JSON/CSV/XLSX banquet schedule migrator)
//! - `GET/POST /api/v3/catering/series`, `/deliveries`, `/sammelrechnung` (monthly collective E-Invoice)
//! - `POST /api/v3/bridges/import/{bluepos,lightspeed,portal-payout,reservation-email}`

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_store::bridges::{
    parse_banquet_schedule_xlsx, parse_bluepos_xlsx_bytes, parse_dsfinvk_bytes,
    parse_lightspeed_daily_csv, parse_pms_banquet_csv, parse_pms_banquet_json,
    parse_portal_payout_csv, parse_reservation_portal_email,
};
use statera_store::german::render_din5008_kitchen_prep_pdf;
use statera_store::slice9::{NewBanquetBooking, NewTableReservation, UpdateBanquetExtended};
use statera_store::slice10::{NewCateringDelivery, NewCateringSeries};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, enforce_module_enabled, enforce_venue_access,
    json_err, store_err_response,
};

const MAX_IMPORT_BYTES: usize = 10 * 1024 * 1024;

pub(super) fn router() -> Router<AppState> {
    let lim = DefaultBodyLimit::max(MAX_IMPORT_BYTES);
    Router::new()
        .route("/api/v3/banquet/kitchen-prep.pdf", get(api_v3_kitchen_prep_pdf))
        .route("/api/v3/banquet/import", post(api_v3_import_banquet_events).layer(lim))
        .route("/api/v3/catering/series", get(api_v3_list_catering_series).post(api_v3_create_catering_series))
        .route("/api/v3/catering/series/{id}/deliveries", get(api_v3_list_catering_deliveries).post(api_v3_record_catering_delivery))
        .route("/api/v3/catering/deliveries/{id}/status", post(api_v3_update_catering_delivery_status))
        .route("/api/v3/catering/series/{id}/sammelrechnung", post(api_v3_issue_sammelrechnung))
        .route("/api/v3/bridges/import/bluepos", post(api_v3_import_bluepos_file).layer(lim))
        .route("/api/v3/bridges/import/lightspeed", post(api_v3_import_lightspeed_csv).layer(lim))
        .route("/api/v3/bridges/import/portal-payout", post(api_v3_import_portal_payout_csv).layer(lim))
        .route("/api/v3/bridges/import/reservation-email", post(api_v3_import_reservation_email))
}

#[derive(Debug, Default, Deserialize)]
pub struct KitchenPrepPdfQuery {
    #[serde(default)] pub from: String,
    #[serde(default)] pub to: String,
    #[serde(default)] pub venue: Option<String>,
}

pub async fn api_v3_kitchen_prep_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<KitchenPrepPdfQuery>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from kitchen prep sheets");
    }
    if eval_role_policy(session.role, Action::ExportPii, false) != PolicyDecision::Allow
        && eval_role_policy(session.role, Action::BookTable, false) != PolicyDecision::Allow
        && eval_role_policy(session.role, Action::ViewKds, false) != PolicyDecision::Allow
    {
        return json_err(StatusCode::FORBIDDEN, "Kitchen prep sheet requires Banquet, Host, or KDS role");
    }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    let allowed = session.allowed_venues;
    let res = st.pool.read(|db| {
        let comp = db.get_company(cid)?.name;
        let rep = db.build_kitchen_prep_report(cid, &q.from, &q.to, q.venue.as_deref(), &allowed)?;
        Ok((comp, rep))
    });
    match res {
        Ok((comp, rep)) => {
            let pdf = render_din5008_kitchen_prep_pdf(&comp, &rep);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/pdf"),
                    (header::CONTENT_DISPOSITION, "inline; filename=\"kuechen-sammelliste.pdf\""),
                ],
                pdf,
            ).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct BanquetImportQuery {
    #[serde(default = "def_auto")] pub format: String,
    #[serde(default)] pub venue: String,
    #[serde(default = "def_pms")] pub source_model: String,
}
fn def_auto() -> String { "auto".to_owned() }
fn def_pms() -> String { "pms_banquet".to_owned() }

pub async fn api_v3_import_banquet_events(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BanquetImportQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Banquet migration import requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::BookTable, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    if body.is_empty() { return json_err(StatusCode::BAD_REQUEST, "empty import payload"); }
    let fmt = q.format.trim().to_ascii_lowercase();
    let is_zip = body.len() >= 2 && body[0] == b'P' && body[1] == b'K';
    let parsed = if fmt == "xlsx" || (fmt == "auto" && is_zip) {
        parse_banquet_schedule_xlsx(&body, &q.venue)
    } else {
        let Ok(txt) = std::str::from_utf8(&body) else {
            return json_err(StatusCode::BAD_REQUEST, "import payload must be valid UTF-8 JSON/CSV or .xlsx");
        };
        let trimmed = txt.trim_start();
        if fmt == "json" || (fmt == "auto" && (trimmed.starts_with('[') || trimmed.starts_with('{'))) {
            parse_pms_banquet_json(trimmed)
        } else {
            parse_pms_banquet_csv(txt, &q.venue)
        }
    };
    let records = match parsed {
        Ok(r) => r,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    for rec in &records {
        if let Err(r) = enforce_venue_access(&session, &rec.venue_name) { return r; }
    }
    match st.pool.write(|db| db.migrate_banquet_events_batch(cid, &q.source_model, &records)) {
        Ok(report) => {
            st.emit_for(cid, "banquet", &format!("Migrated {} banquet events ({} updated)", report.created, report.updated));
            (StatusCode::OK, Json(json!({ "ok": true, "report": report }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_catering_series(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    let allowed = session.allowed_venues;
    match st.pool.read(|db| {
        let mut rows = db.list_catering_series(cid)?;
        if !allowed.is_empty() {
            rows.retain(|s| !s.venue_name.is_empty() && allowed.iter().any(|v| v.eq_ignore_ascii_case(&s.venue_name)));
        }
        Ok(rows)
    }) {
        Ok(series) => (StatusCode::OK, Json(json!({ "ok": true, "series": series }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_create_catering_series(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(spec): Json<NewCateringSeries>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = enforce_venue_access(&session, &spec.venue_name) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.write(|db| db.create_catering_series(cid, &spec)) {
        Ok(series) => {
            st.emit_for(cid, "banquet", &format!("Created catering series '{}'", series.title));
            (StatusCode::OK, Json(json!({ "ok": true, "series": series }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_catering_deliveries(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(series_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.read(|db| {
        if !session.allowed_venues.is_empty() {
            let s = db.list_catering_series(cid)?.into_iter().find(|x| x.id == series_id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("catering series #{series_id}")))?;
            crate::web::auth::check_venue_store(&session, &s.venue_name)?;
        }
        db.list_catering_deliveries(cid, series_id)
    }) {
        Ok(deliveries) => (StatusCode::OK, Json(json!({ "ok": true, "deliveries": deliveries }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_record_catering_delivery(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(series_id): AxumPath<u64>,
    Json(spec): Json<NewCateringDelivery>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::BookTable, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let s = db.list_catering_series(cid)?.into_iter().find(|x| x.id == series_id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("catering series #{series_id}")))?;
            crate::web::auth::check_venue_store(&session, &s.venue_name)?;
        }
        db.record_catering_delivery(cid, series_id, &spec)
    }) {
        Ok(delivery) => (StatusCode::OK, Json(json!({ "ok": true, "delivery": delivery }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateDeliveryStatusBody {
    pub status: String,
    #[serde(default)] pub headcount: Option<u64>,
}

pub async fn api_v3_update_catering_delivery_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(delivery_id): AxumPath<u64>,
    Json(b): Json<UpdateDeliveryStatusBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::BookTable, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "catering delivery status update") { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.write(|db| db.update_catering_delivery_status(cid, delivery_id, &b.status, b.headcount)) {
        Ok(delivery) => (StatusCode::OK, Json(json!({ "ok": true, "delivery": delivery }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SammelrechnungBody {
    pub period_from: String,
    pub period_to: String,
    #[serde(default)] pub reference: Option<String>,
}

pub async fn api_v3_issue_sammelrechnung(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(series_id): AxumPath<u64>,
    Json(b): Json<SammelrechnungBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let s = db.list_catering_series(cid)?.into_iter().find(|x| x.id == series_id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("catering series #{series_id}")))?;
            crate::web::auth::check_venue_store(&session, &s.venue_name)?;
        }
        db.issue_catering_sammelrechnung(cid, series_id, &b.period_from, &b.period_to, b.reference.as_deref())
    }) {
        Ok(res) => {
            st.emit_for(cid, "accounting", &format!("Issued Sammelrechnung {} ({} deliveries)", res.order.reference, res.deliveries_invoiced));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct BridgeImportQuery {
    #[serde(default)] pub venue: String,
    #[serde(default)] pub format: String,
    #[serde(default)] pub portal: String,
}

pub async fn api_v3_import_bluepos_file(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BridgeImportQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "POS Z-report ledger import") { return r; }
    let cid = session.active_company_id;
    let reports = if q.format.eq_ignore_ascii_case("dsfinvk") || q.format.eq_ignore_ascii_case("csv") {
        parse_dsfinvk_bytes(&body, &q.venue)
    } else if body.len() >= 2 && body[0] == b'P' && body[1] == b'K' {
        parse_bluepos_xlsx_bytes(&body, &q.venue).or_else(|_| parse_dsfinvk_bytes(&body, &q.venue))
    } else {
        parse_dsfinvk_bytes(&body, &q.venue)
    };
    let reports = match reports { Ok(v) => v, Err(m) => return json_err(StatusCode::BAD_REQUEST, m) };
    match st.pool.write(|db| {
        let mut posted = 0_usize;
        for z in &reports {
            let _ = db.import_bluepos_z_report(cid, z)?;
            posted += 1;
        }
        Ok(posted)
    }) {
        Ok(posted) => (StatusCode::OK, Json(json!({ "ok": true, "imported": posted }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_import_lightspeed_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BridgeImportQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "cloud POS daily GL import") { return r; }
    let Ok(raw) = std::str::from_utf8(&body) else { return json_err(StatusCode::BAD_REQUEST, "CSV must be UTF-8"); };
    let summaries = match parse_lightspeed_daily_csv(raw, &q.venue) {
        Ok(v) => v,
        Err(m) => return json_err(StatusCode::BAD_REQUEST, m),
    };
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let mut posted = 0_usize;
        for s in &summaries {
            let _ = db.import_lightspeed_daily_gl(cid, s)?;
            posted += 1;
        }
        Ok(posted)
    }) {
        Ok(posted) => (StatusCode::OK, Json(json!({ "ok": true, "imported": posted }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_import_portal_payout_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BridgeImportQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "delivery portal payout import") { return r; }
    let Ok(raw) = std::str::from_utf8(&body) else { return json_err(StatusCode::BAD_REQUEST, "CSV must be UTF-8"); };
    let portal = if q.portal.trim().is_empty() { "lieferando" } else { q.portal.trim() };
    let payouts = match parse_portal_payout_csv(raw, portal) {
        Ok(v) => v,
        Err(m) => return json_err(StatusCode::BAD_REQUEST, m),
    };
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let mut posted = 0_usize;
        for p in &payouts {
            let _ = db.reconcile_portal_payout(cid, p)?;
            posted += 1;
        }
        Ok(posted)
    }) {
        Ok(posted) => (StatusCode::OK, Json(json!({ "ok": true, "reconciled": posted }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ReservationEmailBody {
    pub raw_email: String,
    #[serde(default)] pub default_venue: String,
    #[serde(default)] pub default_room: String,
    #[serde(default)] pub table_id: Option<u64>,
}

pub async fn api_v3_import_reservation_email(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ReservationEmailBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::BookTable, false) { return r; }
    let parsed = match parse_reservation_portal_email(&b.raw_email, &b.default_venue) {
        Ok(p) => p,
        Err(m) => return json_err(StatusCode::BAD_REQUEST, m),
    };
    if let Err(r) = enforce_venue_access(&session, &parsed.venue_name) { return r; }
    let end_time = {
        let mut it = parsed.start_time.split(':');
        let hh = it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(18);
        let mm = it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let end_h = (hh + if parsed.is_banquet_enquiry { 4 } else { 2 }).min(23);
        let end_m = if end_h == 23 && hh >= 21 { 59 } else { mm.min(59) };
        format!("{end_h:02}:{end_m:02}")
    };
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if parsed.is_banquet_enquiry {
            let room = if b.default_room.trim().is_empty() { "Main Hall" } else { b.default_room.trim() };
            let contact = if !parsed.guest_email.is_empty() || !parsed.guest_phone.is_empty() {
                Some(db.upsert_crm_contact(cid, &parsed.guest_name, &parsed.guest_email, &parsed.guest_phone, &parsed.portal_source, None)?.id)
            } else { None };
            let bk = db.create_banquet_booking(cid, &NewBanquetBooking {
                venue_name: parsed.venue_name.clone(), room_name: room.to_owned(),
                title: format!("[{}] {}", parsed.portal_source.to_uppercase(), parsed.guest_name),
                contact_id: contact, opportunity_id: None, contact_name: parsed.guest_name.clone(),
                event_type: "Portal Enquiry".to_owned(), guests: parsed.party_size,
                occ_from: format!("{}T{}", parsed.res_date, parsed.start_time),
                occ_until: format!("{}T{end_time}", parsed.res_date),
                event_start: format!("{}T{}", parsed.res_date, parsed.start_time),
                event_end: format!("{}T{end_time}", parsed.res_date),
                state: "anfrage".to_owned(), option_expires_at: String::new(), notes: parsed.notes.clone(),
            })?;
            let bk_ext = db.update_banquet_extended(cid, bk.id, &UpdateBanquetExtended {
                lead_portal_source: Some(parsed.portal_source.clone()),
                portal_clawback_warning: Some(parsed.clawback_warning.clone()),
                ..UpdateBanquetExtended::default()
            })?;
            Ok(json!({ "ok": true, "kind": "banquet_enquiry", "parsed": parsed, "booking": bk_ext }))
        } else {
            let tid = if let Some(t) = b.table_id { t } else {
                let tables = db.list_pos_tables(cid)?;
                if let Some(found) = tables.iter().find(|t| t.venue_name.eq_ignore_ascii_case(&parsed.venue_name)).or_else(|| tables.first()) {
                    found.id
                } else {
                    db.upsert_pos_table(cid, &parsed.venue_name, "Main", 1, "Table 1", parsed.party_size.max(4), 20, 20, "rect")?
                }
            };
            let res = db.book_pos_table(cid, &NewTableReservation {
                table_id: tid, guest_name: parsed.guest_name.clone(),
                guest_email: parsed.guest_email.clone(), guest_phone: parsed.guest_phone.clone(),
                party_size: parsed.party_size, res_date: parsed.res_date.clone(),
                start_time: parsed.start_time.clone(), end_time: end_time.clone(),
                notes: format!("[{}] {}", parsed.portal_source, parsed.notes),
            })?;
            Ok(json!({ "ok": true, "kind": "table_reservation", "parsed": parsed, "reservation": res }))
        }
    }) {
        Ok(val) => (StatusCode::OK, Json(val)).into_response(),
        Err(e) => store_err_response(&e),
    }
}

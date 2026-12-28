//! Banquet & Event v17 APIs: Structured Function-Sheet (BEO) Extended Metadata,
//! Multi-Room Sub-Functions, 1-Click Clone, Filtered Archive Search, Kitchen Prep
//! Aggregation, and Direct Document-to-Booking / Contact Attachment Linking.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};
use statera_store::db::{StateraDb, StoreError};
use statera_store::slice9::{
    BanquetBookingRow, BanquetSearchFilter, NewBanquetBooking, UpdateBanquetExtended,
    evaluate_seating_capacity_warning,
};

use crate::v3_api::banquet_docs::enforce_banquet_read;
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, check_venue_store, deny_external_fiscal, deny_venue_scoped, enforce_cedar,
    enforce_module_enabled, enforce_venue_access, json_err, store_err_response,
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v3/docs/{id}/link", post(api_v3_link_doc))
        .route("/api/v3/banquet/bookings/{id}/documents", get(api_v3_banquet_documents))
        .route("/api/v3/crm/contacts/{id}/documents", get(api_v3_contact_documents))
        .route("/api/v3/banquet/bookings/{id}/extended", post(api_v3_banquet_extended))
        .route("/api/v3/banquet/bookings/{id}/sub-functions", post(api_v3_banquet_sub_function))
        .route("/api/v3/banquet/bookings/{id}/group", get(api_v3_banquet_group))
        .route("/api/v3/banquet/bookings/{id}/clone", post(api_v3_banquet_clone))
        .route("/api/v3/banquet/search", get(api_v3_banquet_search))
        .route("/api/v3/banquet/kitchen-prep", get(api_v3_banquet_kitchen_prep))
}

/// Evaluate non-blocking seating capacity warning for a booking against the configured room matrix.
pub(crate) fn compute_capacity_warning(
    db: &StateraDb,
    cid: u64,
    booking: &BanquetBookingRow,
) -> Option<String> {
    let spaces = db.list_venue_spaces(cid).ok()?;
    let room = spaces.iter().find(|s| {
        s.venue_name.trim().eq_ignore_ascii_case(booking.venue_name.trim())
            && s.room_name.trim().eq_ignore_ascii_case(booking.room_name.trim())
    })?;
    evaluate_seating_capacity_warning(room, &booking.ext.seating_style, booking.guests)
}

fn enforce_banquet_write(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
) -> Result<u64, axum::response::Response> {
    if session.role == Role::AiAgent {
        return Err(json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from banquet guest bookings"));
    }
    enforce_cedar(session, Action::BookTable, false)?;
    let cid = session.active_company_id;
    enforce_module_enabled(st, cid, "banquet-events")?;
    Ok(cid)
}

fn validate_optional_json(label: &str, raw: Option<&String>) -> Result<(), String> {
    if let Some(s) = raw {
        let t = s.trim();
        if !t.is_empty() && serde_json::from_str::<Value>(t).is_err() {
            return Err(format!("{label} must be valid JSON"));
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct DocLinkBody {
    #[serde(default)] pub linked_booking_id: Option<u64>,
    #[serde(default)] pub linked_contact_id: Option<u64>,
}

/// `POST /api/v3/docs/{id}/link` — link a vaulted document to a banquet booking and/or CRM contact.
pub async fn api_v3_link_doc(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<DocLinkBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Document linking requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if b.linked_booking_id.is_none() && b.linked_contact_id.is_none() {
        return json_err(StatusCode::BAD_REQUEST, "Provide linked_booking_id and/or linked_contact_id");
    }
    if !session.allowed_venues.is_empty() {
        if b.linked_contact_id.is_some() {
            return json_err(StatusCode::FORBIDDEN, "Venue-scoped managers cannot link documents to company-wide CRM contacts");
        }
        if b.linked_booking_id.is_none() {
            return json_err(StatusCode::FORBIDDEN, "Venue-scoped managers must link documents to a booking in their allowed venue");
        }
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let doc = db.get_doc_vault_row(cid, id)?
                .ok_or_else(|| StoreError::NotFound(format!("document #{id}")))?;
            if matches!(doc.category.as_str(), "payroll_hr" | "tax_notice" | "bank_statement") {
                return Err(StoreError::Forbidden("Venue-scoped staff cannot link restricted fiscal or payroll documents".to_owned()));
            }
            let dv = doc.venue.trim();
            if !dv.is_empty() && !dv.eq_ignore_ascii_case("general") && !dv.eq_ignore_ascii_case("all") {
                check_venue_store(&session, dv)?;
            }
            let bookings = db.list_banquet_bookings(cid)?;
            if let Some(prev_bid) = doc.linked_booking_id
                && let Some(prev_bk) = bookings.iter().find(|x| x.id == prev_bid)
            {
                check_venue_store(&session, &prev_bk.venue_name)?;
            }
            if let Some(bid) = b.linked_booking_id {
                let target_bk = bookings.iter().find(|x| x.id == bid)
                    .ok_or_else(|| StoreError::NotFound(format!("booking #{bid}")))?;
                check_venue_store(&session, &target_bk.venue_name)?;
            }
        }
        db.link_doc_vault_relations(cid, id, b.linked_booking_id, b.linked_contact_id)
    }) {
        Ok(doc) => {
            st.emit_for(cid, "docs", &format!("Linked document #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "document": doc }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// `GET /api/v3/banquet/bookings/{id}/documents` — list documents directly linked to a booking.
pub async fn api_v3_banquet_documents(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_banquet_read(&session) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.read(|db| {
        let bk = db.list_banquet_bookings(cid)?.into_iter().find(|b| b.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("booking #{id}")))?;
        check_venue_store(&session, &bk.venue_name)?;
        db.list_docs_for_booking(cid, id)
    }) {
        Ok(documents) => (StatusCode::OK, Json(json!({ "ok": true, "booking_id": id, "documents": documents }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// `GET /api/v3/crm/contacts/{id}/documents` — list vaulted documents attached to a CRM contact.
pub async fn api_v3_contact_documents(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from CRM contact documents");
    }
    if let Err(r) = deny_external_fiscal(&session, "CRM contact documents") { return r; }
    if let Err(r) = deny_venue_scoped(&session, "CRM contact documents") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| {
        let ct = db.get_crm_contact(id)?;
        if ct.company_id != cid { return Err(StoreError::NotFound(format!("contact #{id}"))); }
        db.list_docs_for_contact(cid, id)
    }) {
        Ok(documents) => (StatusCode::OK, Json(json!({ "ok": true, "contact_id": id, "documents": documents }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// `POST /api/v3/banquet/bookings/{id}/extended` — update structured BEO, deposit & milestone fields.
pub async fn api_v3_banquet_extended(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(upd): Json<UpdateBanquetExtended>,
) -> impl IntoResponse {
    let cid = match enforce_banquet_write(&st, &session) { Ok(c) => c, Err(r) => return r };
    for (lbl, raw) in [
        ("run_of_show_json", upd.run_of_show_json.as_ref()),
        ("menu_spec_json", upd.menu_spec_json.as_ref()),
        ("av_equipment_json", upd.av_equipment_json.as_ref()),
        ("logistics_json", upd.logistics_json.as_ref()),
    ] {
        if let Err(msg) = validate_optional_json(lbl, raw) { return json_err(StatusCode::BAD_REQUEST, msg); }
    }
    match st.pool.write(|db| {
        let bookings = db.list_banquet_bookings(cid)?;
        let orig = bookings.iter().find(|b| b.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("booking #{id}")))?;
        check_venue_store(&session, &orig.venue_name)?;
        if let Some(Some(parent_bid)) = upd.parent_event_id {
            let parent = bookings.iter().find(|b| b.id == parent_bid)
                .ok_or_else(|| StoreError::NotFound(format!("parent booking #{parent_bid}")))?;
            check_venue_store(&session, &parent.venue_name)?;
        }
        if let Some(Some(order_id)) = upd.sales_order_id {
            let ord = db.get_sales_order(order_id)?;
            if ord.company_id != cid { return Err(StoreError::NotFound(format!("sales order #{order_id}"))); }
            if !session.allowed_venues.is_empty() {
                if ord.venue_name.trim().is_empty() {
                    return Err(StoreError::Forbidden("Venue-scoped staff cannot link unscoped company-wide sales orders".to_owned()));
                }
                check_venue_store(&session, &ord.venue_name)?;
            }
        }
        let booking = db.update_banquet_extended(cid, id, &upd)?;
        let warn = compute_capacity_warning(db, cid, &booking);
        Ok((booking, warn))
    }) {
        Ok((booking, capacity_warning)) => {
            st.emit_for_venue(cid, &booking.venue_name, "banquet", &format!("Updated function sheet for booking #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "booking": booking, "capacity_warning": capacity_warning }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SubFunctionBody {
    #[serde(default)] pub venue_name: String,
    pub room_name: String,
    pub title: String,
    #[serde(default)] pub contact_id: Option<u64>,
    #[serde(default)] pub opportunity_id: Option<u64>,
    #[serde(default)] pub contact_name: String,
    #[serde(default)] pub event_type: String,
    #[serde(default)] pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    #[serde(default)] pub event_start: String,
    #[serde(default)] pub event_end: String,
    #[serde(default = "default_option_state")] pub state: String,
    #[serde(default)] pub option_expires_at: String,
    #[serde(default)] pub notes: String,
    #[serde(default)] pub seating_style: String,
}

fn default_option_state() -> String { "option".to_owned() }

/// `POST /api/v3/banquet/bookings/{id}/sub-functions` — create a child room/time block under a parent event.
pub async fn api_v3_banquet_sub_function(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(parent_id): AxumPath<u64>,
    Json(b): Json<SubFunctionBody>,
) -> impl IntoResponse {
    let cid = match enforce_banquet_write(&st, &session) { Ok(c) => c, Err(r) => return r };
    if !b.venue_name.trim().is_empty() && let Err(r) = enforce_venue_access(&session, &b.venue_name) {
        return r;
    }
    let spec = NewBanquetBooking {
        venue_name: b.venue_name, room_name: b.room_name, title: b.title, contact_id: b.contact_id,
        opportunity_id: b.opportunity_id, contact_name: b.contact_name, event_type: b.event_type,
        guests: b.guests, occ_from: b.occ_from, occ_until: b.occ_until, event_start: b.event_start,
        event_end: b.event_end, state: b.state, option_expires_at: b.option_expires_at, notes: b.notes,
    };
    match st.pool.write(|db| {
        let parent = db.list_banquet_bookings(cid)?.into_iter().find(|x| x.id == parent_id)
            .ok_or_else(|| StoreError::NotFound(format!("parent booking #{parent_id}")))?;
        check_venue_store(&session, &parent.venue_name)?;
        let booking = db.create_banquet_sub_function(cid, parent_id, &spec, &b.seating_style)?;
        let warn = compute_capacity_warning(db, cid, &booking);
        Ok((booking, warn))
    }) {
        Ok((booking, capacity_warning)) => {
            st.emit_for_venue(cid, &booking.venue_name, "banquet", &format!("Created sub-function #{} under #{parent_id}", booking.id));
            (StatusCode::OK, Json(json!({ "ok": true, "booking": booking, "capacity_warning": capacity_warning }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// `GET /api/v3/banquet/bookings/{id}/group` — parent event + sub-functions + linked documents + capacity warnings.
pub async fn api_v3_banquet_group(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_banquet_read(&session) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    match st.pool.read(|db| {
        let all = db.list_banquet_bookings(cid)?;
        let requested = all.iter().find(|b| b.id == id).cloned()
            .ok_or_else(|| StoreError::NotFound(format!("booking #{id}")))?;
        check_venue_store(&session, &requested.venue_name)?;
        let root_id = requested.ext.parent_event_id.unwrap_or(requested.id);
        let parent = all.iter()
            .find(|b| b.id == root_id && check_venue_store(&session, &b.venue_name).is_ok())
            .cloned().unwrap_or(requested);
        let sub_functions: Vec<BanquetBookingRow> = all.into_iter()
            .filter(|b| b.ext.parent_event_id == Some(parent.id) && check_venue_store(&session, &b.venue_name).is_ok())
            .collect();
        let mut seen_docs = BTreeSet::new();
        let mut documents = Vec::new();
        for bid in std::iter::once(parent.id).chain(sub_functions.iter().map(|s| s.id)) {
            for doc in db.list_docs_for_booking(cid, bid)? {
                if seen_docs.insert(doc.id) { documents.push(doc); }
            }
        }
        let parent_warn = compute_capacity_warning(db, cid, &parent);
        let warnings: Vec<Value> = std::iter::once(&parent).chain(sub_functions.iter())
            .filter_map(|bk| compute_capacity_warning(db, cid, bk).map(|w| json!({ "booking_id": bk.id, "room_name": bk.room_name, "warning": w })))
            .collect();
        Ok((parent, sub_functions, documents, parent_warn, warnings))
    }) {
        Ok((parent, sub_functions, documents, parent_warning, group_warnings)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "parent": parent, "sub_functions": sub_functions, "documents": documents, "capacity_warning": parent_warning, "capacity_warnings": group_warnings })),
        ).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloneBanquetBody {
    pub target_date: String,
    #[serde(default)] pub title: Option<String>,
    #[serde(default = "default_include_subs")] pub include_sub_functions: bool,
    #[serde(default = "default_option_state")] pub state: String,
}

const fn default_include_subs() -> bool { true }

/// `POST /api/v3/banquet/bookings/{id}/clone` — 1-click clone event (+ sub-functions) to a new date.
pub async fn api_v3_banquet_clone(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<CloneBanquetBody>,
) -> impl IntoResponse {
    let cid = match enforce_banquet_write(&st, &session) { Ok(c) => c, Err(r) => return r };
    let title_ovr = b.title.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    match st.pool.write(|db| {
        let all = db.list_banquet_bookings(cid)?;
        let src = all.iter().find(|x| x.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("booking #{id}")))?;
        check_venue_store(&session, &src.venue_name)?;
        if b.include_sub_functions && !session.allowed_venues.is_empty() {
            for ch in all.iter().filter(|x| x.ext.parent_event_id == Some(id)) {
                check_venue_store(&session, &ch.venue_name)?;
            }
        }
        let cloned = db.clone_banquet_event(cid, id, &b.target_date, title_ovr.as_deref(), b.include_sub_functions, &b.state)?;
        let warnings: Vec<Value> = cloned.iter()
            .filter_map(|bk| compute_capacity_warning(db, cid, bk).map(|w| json!({ "booking_id": bk.id, "room_name": bk.room_name, "warning": w })))
            .collect();
        Ok((cloned, warnings))
    }) {
        Ok((cloned, capacity_warnings)) => {
            if let Some(first) = cloned.first() {
                st.emit_for_venue(cid, &first.venue_name, "banquet", &format!("Cloned booking #{id} -> #{} ({} item(s))", first.id, cloned.len()));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "count": cloned.len(), "booking": cloned.first(), "cloned": cloned, "capacity_warnings": capacity_warnings }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// `GET /api/v3/banquet/search` — filtered banquet archive & active schedule search.
pub async fn api_v3_banquet_search(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BanquetSearchFilter>,
) -> impl IntoResponse {
    if let Err(r) = enforce_banquet_read(&session) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    let allowed = session.allowed_venues;
    match st.pool.read(|db| db.search_banquet_bookings(cid, &q, &allowed)) {
        Ok(bookings) => (StatusCode::OK, Json(json!({ "ok": true, "count": bookings.len(), "bookings": bookings }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct KitchenPrepQuery {
    #[serde(default)] pub from: String,
    #[serde(default)] pub to: String,
    #[serde(default)] pub venue: Option<String>,
}

/// `GET /api/v3/banquet/kitchen-prep` — aggregated daily/weekly kitchen prep sheet across banquets & reservations.
pub async fn api_v3_banquet_kitchen_prep(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<KitchenPrepQuery>,
) -> impl IntoResponse {
    if let Err(r) = enforce_banquet_read(&session) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    let allowed = session.allowed_venues;
    match st.pool.read(|db| db.build_kitchen_prep_report(cid, &q.from, &q.to, q.venue.as_deref(), &allowed)) {
        Ok(report) => (StatusCode::OK, Json(json!({ "ok": true, "report": report }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

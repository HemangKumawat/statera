//! Protected Host Desk / Waiter / Manager HTTP Routes (`Action::BookTable`).

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::omarchy_workflows::can_access_module_endpoint;
use statera_store::reservations_store::DiningBookRequest;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, enforce_venue_access, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct HostOverviewQuery {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub venue: String,
}

fn require_reservations_module(st: &AppState, cid: u64) -> Result<(), axum::response::Response> {
    let enabled = st
        .pool
        .read(|db| db.is_module_enabled(cid, "reservations-host"))
        .unwrap_or(false);
    if !can_access_module_endpoint(false, enabled) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'reservations-host' is disabled for this company. Install it in App Store.",
        ));
    }
    Ok(())
}

pub async fn api_reservations_host_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<HostOverviewQuery>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations & PII");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    let date_f = if q.date.trim().is_empty() {
        None
    } else {
        Some(q.date.trim().to_owned())
    };
    let venue_f = if q.venue.trim().is_empty() || q.venue == "ALL" {
        None
    } else {
        Some(q.venue.trim().to_owned())
    };
    let allowed_venues = session.allowed_venues;
    match st.pool.read(|db| {
        let mut shifts = db.list_dining_service_shifts(cid, venue_f.as_deref())?;
        let mut reservations =
            db.list_dining_reservations(cid, date_f.as_deref(), venue_f.as_deref())?;
        let mut waitlist = db.list_waitlist(cid, date_f.as_deref())?;
        let mut reviews = db.list_dining_reviews(cid, venue_f.as_deref())?;
        let mut tables = db.list_pos_tables(cid)?;
        if let Some(vn) = venue_f.as_deref() {
            tables.retain(|t| t.venue_name.eq_ignore_ascii_case(vn));
        }
        if !allowed_venues.is_empty() {
            shifts.retain(|s| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&s.venue_name)));
            reservations
                .retain(|r| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&r.venue_name)));
            waitlist
                .retain(|w| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&w.venue_name)));
            reviews.retain(|rv| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&rv.venue_name)));
            tables.retain(|t| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&t.venue_name)));
        }
        Ok((shifts, reservations, waitlist, reviews, tables))
    }) {
        Ok((shifts, reservations, waitlist, reviews, tables)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "shifts": shifts,
                "reservations": reservations,
                "waitlist": waitlist,
                "reviews": reviews,
                "tables": tables,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpsertShiftBody {
    pub venue_name: String,
    pub name: String,
    #[serde(default = "default_days")]
    pub days_mask: String,
    pub start_time: String,
    pub end_time: String,
    #[serde(default = "default_30")]
    pub slot_interval_mins: u64,
    #[serde(default = "default_120")]
    pub turn_duration_mins: u64,
    #[serde(default = "default_24")]
    pub max_covers_per_slot: u64,
    #[serde(default = "default_1")]
    pub min_party_size: u64,
    #[serde(default = "default_12")]
    pub max_party_size: u64,
    #[serde(default)]
    pub no_show_fee_minor: u64,
}

fn default_days() -> String {
    "Mon-Sun".to_owned()
}
const fn default_30() -> u64 {
    30
}
const fn default_120() -> u64 {
    120
}
const fn default_24() -> u64 {
    24
}
const fn default_1() -> u64 {
    1
}
const fn default_12() -> u64 {
    12
}

pub async fn api_reservations_upsert_shift(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpsertShiftBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only Owner or Manager may edit service pacing shifts",
        );
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) {
        return resp;
    }
    match st.pool.write(|db| {
        db.upsert_dining_service_shift(
            cid,
            &b.venue_name,
            &b.name,
            &b.days_mask,
            &b.start_time,
            &b.end_time,
            b.slot_interval_mins,
            b.turn_duration_mins,
            b.max_covers_per_slot,
            b.min_party_size,
            b.max_party_size,
            b.no_show_fee_minor,
        )
    }) {
        Ok(shift) => (StatusCode::OK, Json(json!({ "ok": true, "shift": shift }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_reservations_host_book(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DiningBookRequest>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations & PII");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) {
        return resp;
    }
    match st.pool.write(|db| db.book_dining_reservation(cid, &b)) {
        Ok(booking) => {
            st.emit_for_venue(
                cid,
                &booking.venue_name,
                "pos",
                &format!("Host booked reservation #{} ({}p · {} {} @ {})", booking.id, booking.party_size, booking.res_date, booking.start_time, booking.table_label),
            );
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "reservation": booking })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct StageUpdateBody {
    pub stage: String,
    #[serde(default)]
    pub actual_guests: Option<u64>,
}

pub async fn api_reservations_update_stage(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<StageUpdateBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations & PII");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_reservation_venue(cid, id)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        db.update_reservation_stage(cid, id, &b.stage, b.actual_guests)
    }) {
        Ok(res) => {
            st.emit_for_venue(
                cid,
                &res.venue_name,
                "pos",
                &format!("Reservation #{id} -> {}", res.dining_stage),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "reservation": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PromoteWaitlistBody {
    pub table_id: u64,
}

pub async fn api_reservations_promote_waitlist(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<PromoteWaitlistBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations & PII");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_waitlist_entry_venue(cid, id)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
            let tbl = db
                .list_pos_tables(cid)?
                .into_iter()
                .find(|t| t.id == b.table_id)
                .ok_or_else(|| {
                    statera_store::db::StoreError::NotFound(format!("POS table #{}", b.table_id))
                })?;
            crate::web::auth::check_venue_store(&session, &tbl.venue_name)?;
        }
        db.promote_waitlist_to_table(cid, id, b.table_id)
    }) {
        Ok(res) => {
            st.emit_for_venue(
                cid,
                &res.venue_name,
                "pos",
                &format!("Promoted waitlist #{id} -> {}", res.table_label),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "reservation": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ReplyReviewBody {
    pub reply: String,
}

pub async fn api_reservations_reply_review(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ReplyReviewBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only Owner or Manager may reply to dining reviews",
        );
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_dining_review_venue(cid, id)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        db.reply_dining_review(cid, id, &b.reply)
    }) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ExternalReservationSyncBody {
    /// Source partner keeping native Google Maps Reserve traffic (e.g. `google_reserve`, `quandoo`, `dish`, `thefork`, external portals).
    pub provider: String,
    pub external_ref: String,
    pub venue_name: String,
    pub res_date: String,
    pub start_time: String,
    pub party_size: u64,
    pub guest_name: String,
    #[serde(default)]
    pub guest_email: String,
    #[serde(default)]
    pub guest_phone: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default = "default_ext_status")]
    pub status: String,
}

fn default_ext_status() -> String {
    "booked".to_owned()
}

/// Hybrid Reserve-with-Google / external booking portal sync endpoint (`POST /api/v3/reservations/external-sync`).
/// Keeps Google Maps Reserve volume intact on partner venues while unifying all guests onto Statera's floor plan.
pub async fn api_reservations_external_sync(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ExternalReservationSyncBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations & PII");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reservations_module(&st, cid) {
        return resp;
    }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) {
        return resp;
    }
    let provider = b.provider.trim().to_ascii_lowercase();
    let ext_ref = b.external_ref.trim();
    if provider.is_empty() || ext_ref.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "provider and external_ref are required");
    }
    let marker = format!("[ext:{provider}:{ext_ref}]");
    let cancel_req = b.status.eq_ignore_ascii_case("cancelled") || b.status.eq_ignore_ascii_case("canceled");
    match st.pool.write(|db| {
        let existing = db
            .list_dining_reservations(cid, Some(b.res_date.trim()), Some(b.venue_name.trim()))?
            .into_iter()
            .find(|r| r.notes.contains(&marker));
        if let Some(ex) = existing {
            if cancel_req && ex.status != "cancelled" {
                let updated = db.update_reservation_stage(cid, ex.id, "cancelled", None)?;
                return Ok((updated, true, "cancelled"));
            }
            return Ok((ex, true, "deduplicated"));
        }
        if cancel_req {
            return Err(statera_store::db::StoreError::NotFound(format!("external reservation {marker}")));
        }
        let notes = if b.notes.trim().is_empty() {
            marker.clone()
        } else {
            format!("{} {marker}", b.notes.trim())
        };
        let row = db.book_dining_reservation(
            cid,
            &DiningBookRequest {
                venue_name: b.venue_name.trim().to_owned(),
                res_date: b.res_date.trim().to_owned(),
                start_time: b.start_time.trim().to_owned(),
                party_size: b.party_size.max(1),
                guest_name: b.guest_name.trim().to_owned(),
                guest_email: b.guest_email.trim().to_owned(),
                guest_phone: b.guest_phone.trim().to_owned(),
                dietary_tags: String::new(),
                notes,
                source: format!("{provider}_bridge"),
                preferred_table_id: None,
            },
        )?;
        Ok((row, false, "created"))
    }) {
        Ok((reservation, deduplicated, action)) => {
            if !deduplicated || action == "cancelled" {
                st.emit_for_venue(cid, &reservation.venue_name, "pos", &format!("External {provider} sync ({action}): reservation #{}", reservation.id));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "action": action, "deduplicated": deduplicated, "reservation": reservation }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

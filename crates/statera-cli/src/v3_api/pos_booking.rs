//! Live POS Dining-Table Check-In Seating & Cancellation APIs (delegated to canonical `update_reservation_stage`).

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, enforce_venue_access, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct SeatReservationBody {
    #[serde(default)]
    pub actual_guests: Option<u64>,
}

fn check_res_venue(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
    cid: u64,
    id: u64,
) -> Result<(), axum::response::Response> {
    if !session.allowed_venues.is_empty() {
        let vn = st
            .pool
            .read(|db| db.get_zenchef_reservation_venue(cid, id))
            .map_err(|e| store_err_response(&e))?;
        enforce_venue_access(session, &vn)?;
    }
    Ok(())
}

pub async fn api_v3_seat_table_reservation(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SeatReservationBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = check_res_venue(&st, &session, cid, id) {
        return resp;
    }
    match st
        .pool
        .write(|db| db.update_reservation_stage(cid, id, "seated", b.actual_guests))
    {
        Ok(res) => {
            st.emit_for(cid, "pos", &format!("Seated {} ({} guests) at {}", res.guest_name, res.party_size, res.table_label));
            (StatusCode::OK, Json(json!({ "ok": true, "reservation": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_cancel_table_reservation(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from guest dining reservations");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = check_res_venue(&st, &session, cid, id) {
        return resp;
    }
    match st
        .pool
        .write(|db| db.update_reservation_stage(cid, id, "cancelled", None))
    {
        Ok(_) => {
            st.emit_for(cid, "pos", &format!("Cancelled table reservation #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

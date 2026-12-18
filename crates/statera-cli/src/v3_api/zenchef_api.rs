//! Public Zenchef-Replacement HTTP API (`/reserve.js` embed, paced availability,
//! smart auto-table/combo booking, waitlist, guest self-service `/booking/{token}`, and reviews).

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::json;
use statera_core::growth::Channel;
use statera_store::zenchef_store::ZenchefBookRequest;

use crate::v3_api::zenchef_host_api::{
    api_zenchef_external_sync, api_zenchef_host_book, api_zenchef_host_overview,
    api_zenchef_promote_waitlist, api_zenchef_reply_review, api_zenchef_update_stage,
    api_zenchef_upsert_shift,
};
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

/// 1-line zero-commission embeddable Zenchef-replacement booking widget (`GET /reserve.js`).
pub async fn api_reserve_embed_js() -> impl IntoResponse {
    let js = r"(function(){
  var s = document.currentScript;
  var base = s && s.src ? new URL(s.src).origin : window.location.origin;
  var venue = (s && s.getAttribute('data-venue')) || '';
  var height = (s && s.getAttribute('data-height')) || '720';
  var iframe = document.createElement('iframe');
  iframe.src = base + '/book?embed=1' + (venue ? '&venue=' + encodeURIComponent(venue) : '');
  iframe.style.width = '100%';
  iframe.style.minHeight = height + 'px';
  iframe.style.border = '0';
  iframe.style.borderRadius = '12px';
  iframe.title = 'Statera Live Table Reservations';
  iframe.loading = 'lazy';
  if (s && s.parentNode) s.parentNode.insertBefore(iframe, s.nextSibling);
})();";
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        js,
    )
}

#[derive(Debug, Deserialize)]
pub struct ZenchefAvailQuery {
    #[serde(default)] pub company_id: Option<u64>,
    #[serde(default)] pub venue: String,
    #[serde(default)] pub date: String,
    #[serde(default = "default_two")] pub party_size: u64,
}

const fn default_two() -> u64 { 2 }

fn sanitize_public_reservation(res: &statera_store::zenchef_store::ZenchefReservationRow) -> serde_json::Value {
    let mut v = serde_json::to_value(res).unwrap_or_else(|_| json!({}));
    if let Some(obj) = v.as_object_mut() {
        obj.remove("guest_no_show_count");
        obj.remove("guest_visit_count");
        obj.remove("guest_vip");
    }
    v
}

pub async fn api_public_zenchef_availability(
    State(st): State<AppState>,
    Query(q): Query<ZenchefAvailQuery>,
) -> impl IntoResponse {
    let _ = q.company_id;
    let cid = 1_u64;
    let (today, _) = statera_store::slice9::berlin_today_and_hhmm();
    let date = if q.date.trim().is_empty() { today } else { q.date.trim().to_owned() };
    let party = q.party_size.clamp(1, 30);
    let venue_req = q.venue.trim().to_owned();

    let res = st.pool.read(|db| {
        let all_tables = db.list_pos_tables(cid)?;
        let venues: Vec<String> = all_tables.iter().map(|t| t.venue_name.clone()).collect::<BTreeSet<_>>().into_iter().collect();
        let active_venue = if venue_req.is_empty() { venues.first().cloned().unwrap_or_default() } else { venue_req };
        let slots = db.query_zenchef_availability(cid, &active_venue, &date, party)?;
        let reviews = db.list_public_dining_reviews(cid, Some(&active_venue))?;
        let review_count = reviews.len();
        let avg_rating_x10 = if review_count == 0 {
            0_u64
        } else {
            let sum: u64 = reviews.iter().map(|r| r.rating).fold(0_u64, u64::saturating_add);
            sum.saturating_mul(10) / u64::try_from(review_count).unwrap_or(1)
        };
        let scoped: Vec<_> = all_tables
            .iter()
            .filter(|t| active_venue.is_empty() || t.venue_name.eq_ignore_ascii_case(&active_venue))
            .collect();
        let guests_inside_now: u64 = scoped
            .iter()
            .filter(|t| t.status == "occupied")
            .map(|t| t.guest_count)
            .fold(0_u64, u64::saturating_add);
        let total_seats: u64 = scoped.iter().map(|t| t.seats).fold(0_u64, u64::saturating_add);
        Ok((
            active_venue,
            venues,
            slots,
            reviews,
            avg_rating_x10,
            guests_inside_now,
            total_seats,
        ))
    });
    match res {
        Ok((venue, venues, slots, reviews, avg_x10, guests_inside_now, total_seats)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "date": date,
                "party_size": party,
                "venue": venue,
                "venues": venues,
                "slots": slots,
                "rating": {
                    "avg": f64::from(u32::try_from(avg_x10).unwrap_or(0)) / 10.0,
                    "count": reviews.len(),
                },
                "recent_reviews": reviews.into_iter().take(5).collect::<Vec<_>>(),
                "live_occupancy": {
                    "guests_inside_now": guests_inside_now,
                    "total_seats": total_seats,
                }
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PublicZenchefBookBody {
    #[serde(default)] pub company_id: Option<u64>,
    pub venue_name: String,
    pub res_date: String,
    pub start_time: String,
    pub party_size: u64,
    pub guest_name: String,
    #[serde(default)] pub guest_email: String,
    #[serde(default)] pub guest_phone: String,
    #[serde(default)] pub dietary_tags: String,
    #[serde(default)] pub notes: String,
    #[serde(default)] pub dsgvo_consent: bool,
}

pub async fn api_public_zenchef_book(
    State(st): State<AppState>,
    Json(b): Json<PublicZenchefBookBody>,
) -> impl IntoResponse {
    if b.guest_name.trim().is_empty() || b.guest_name.chars().count() > 120 {
        return json_err(StatusCode::BAD_REQUEST, "valid guest_name required");
    }
    if NaiveDate::parse_from_str(b.res_date.trim(), "%Y-%m-%d").is_err() {
        return json_err(StatusCode::BAD_REQUEST, "res_date must be YYYY-MM-DD");
    }
    let _ = b.company_id;
    let cid = 1_u64;
    let res = st.pool.write(|db| {
        let booking = db.book_zenchef_reservation(
            cid,
            &ZenchefBookRequest {
                venue_name: b.venue_name.clone(),
                res_date: b.res_date.clone(),
                start_time: b.start_time.clone(),
                party_size: b.party_size,
                guest_name: b.guest_name.clone(),
                guest_email: b.guest_email.clone(),
                guest_phone: b.guest_phone.clone(),
                dietary_tags: b.dietary_tags.clone(),
                notes: b.notes.clone(),
                source: "online".to_owned(),
                preferred_table_id: None,
            },
        )?;
        if !b.guest_email.trim().is_empty() {
            let (c, _) = db.find_or_create_public_crm_contact(
                cid,
                b.guest_name.trim(),
                b.guest_email.trim(),
                b.guest_phone.trim(),
                "zenchef-online-book",
            )?;
            if b.dsgvo_consent && !db.has_explicit_consent(c.id, Channel::Email)? {
                // UWG § 7 Double-Opt-In: record pending_doi (granted=0) & enqueue verification email.
                db.initiate_double_opt_in(c.id, Channel::Email, "zenchef-online-book")?;
            }
        }
        crate::v3_api::gutschein_api::on_public_booking_created(db, cid, &booking);
        Ok(booking)
    });
    match res {
        Ok(booking) => {
            let manage_path = format!("/booking/{}", booking.manage_token);
            st.emit_for(
                cid,
                "pos",
                &format!(
                    "Online reservation: {} ({}p · {} {} @ {})",
                    booking.guest_name,
                    booking.party_size,
                    booking.res_date,
                    booking.start_time,
                    booking.table_label
                ),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "reservation": sanitize_public_reservation(&booking),
                    "manage_path": manage_path,
                    "ics_path": format!("/api/v3/public/reservations/{}/invite.ics", booking.manage_token),
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PublicWaitlistBody {
    #[serde(default)]
    pub company_id: Option<u64>,
    pub venue_name: String,
    pub res_date: String,
    pub desired_time: String,
    pub guest_name: String,
    #[serde(default)]
    pub guest_email: String,
    #[serde(default)]
    pub guest_phone: String,
    pub party_size: u64,
    #[serde(default)]
    pub notes: String,
}

pub async fn api_public_waitlist_join(
    State(st): State<AppState>,
    Json(b): Json<PublicWaitlistBody>,
) -> impl IntoResponse {
    let _ = b.company_id;
    let cid = 1_u64;
    match st.pool.write(|db| {
        db.add_waitlist_entry(
            cid,
            &b.venue_name,
            &b.res_date,
            &b.desired_time,
            &b.guest_name,
            &b.guest_email,
            &b.guest_phone,
            b.party_size,
            &b.notes,
        )
    }) {
        Ok(entry) => {
            st.emit_for(
                cid,
                "pos",
                &format!(
                    "Waitlist joined: {} ({}p · {} {})",
                    entry.guest_name, entry.party_size, entry.res_date, entry.desired_time
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "waitlist": entry }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_public_booking_get(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    match st.pool.read(|db| db.get_reservation_by_manage_token(&token)) {
        Ok(Some(res)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "reservation": sanitize_public_reservation(&res) })),
        )
            .into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "booking link not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct GuestManageActionBody {
    pub action: String,
}

pub async fn api_public_booking_action(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(b): Json<GuestManageActionBody>,
) -> impl IntoResponse {
    let stage = match b.action.trim().to_ascii_lowercase().as_str() {
        "confirm" => "confirmed",
        "cancel" => "cancelled",
        _ => return json_err(StatusCode::BAD_REQUEST, "action must be 'confirm' or 'cancel'"),
    };
    let res = st.pool.write(|db| {
        let Some(existing) = db.get_reservation_by_manage_token(&token)? else {
            return Err(statera_store::db::StoreError::NotFound(
                "booking link not found".to_owned(),
            ));
        };
        if existing.status != "booked" {
            return Err(statera_store::db::StoreError::Conflict(format!(
                "Cannot {stage} reservation in status '{}' — contact the host desk",
                existing.status
            )));
        }
        db.update_reservation_stage(existing.company_id, existing.id, stage, None)
    });
    match res {
        Ok(updated) => {
            st.emit_for(
                updated.company_id,
                "pos",
                &format!("Guest {} -> {} ({})", updated.guest_name, stage, updated.table_label),
            );
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "reservation": sanitize_public_reservation(&updated) })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct GuestModifyBookingBody {
    #[serde(default)]
    pub res_date: String,
    pub start_time: String,
    pub party_size: u64,
    #[serde(default)]
    pub dietary_tags: Option<String>,
}

pub async fn api_public_booking_modify(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(b): Json<GuestModifyBookingBody>,
) -> impl IntoResponse {
    if b.party_size == 0 || b.start_time.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "start_time and party_size > 0 required");
    }
    if !b.res_date.trim().is_empty() && NaiveDate::parse_from_str(b.res_date.trim(), "%Y-%m-%d").is_err() {
        return json_err(StatusCode::BAD_REQUEST, "res_date must be YYYY-MM-DD");
    }
    let res = st.pool.write(|db| {
        let Some(existing) = db.get_reservation_by_manage_token(&token)? else {
            return Err(statera_store::db::StoreError::NotFound("booking link not found".to_owned()));
        };
        db.modify_zenchef_reservation(
            existing.company_id,
            existing.id,
            &b.res_date,
            &b.start_time,
            b.party_size,
            b.dietary_tags.as_deref(),
        )
    });
    match res {
        Ok(updated) => {
            let manage_path = format!("/booking/{}", updated.manage_token);
            st.emit_for(updated.company_id, "pos", &format!("Guest {} modified booking -> {} {} ({}p @ {})", updated.guest_name, updated.res_date, updated.start_time, updated.party_size, updated.table_label));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "reservation": sanitize_public_reservation(&updated), "manage_path": manage_path })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PublicReviewBody {
    pub rating: u64,
    #[serde(default = "default_five")]
    pub food_rating: u64,
    #[serde(default = "default_five")]
    pub service_rating: u64,
    #[serde(default = "default_five")]
    pub ambiance_rating: u64,
    #[serde(default)]
    pub comment: String,
}

const fn default_five() -> u64 {
    5
}

pub async fn api_public_booking_review(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(b): Json<PublicReviewBody>,
) -> impl IntoResponse {
    let res = st.pool.write(|db| {
        let Some(existing) = db.get_reservation_by_manage_token(&token)? else {
            return Err(statera_store::db::StoreError::NotFound(
                "booking link not found".to_owned(),
            ));
        };
        if matches!(existing.status.as_str(), "cancelled" | "no_show") {
            return Err(statera_store::db::StoreError::Conflict(
                "cancelled or no-show bookings cannot submit a dining review".to_owned(),
            ));
        }
        if db
            .list_dining_reviews(existing.company_id, None)?
            .iter()
            .any(|r| r.reservation_id == Some(existing.id))
        {
            return Err(statera_store::db::StoreError::Conflict(
                "a dining review has already been submitted for this booking".to_owned(),
            ));
        }
        db.submit_dining_review(
            existing.company_id,
            &existing.venue_name,
            Some(existing.id),
            &existing.guest_name,
            &existing.guest_email,
            b.rating,
            b.food_rating,
            b.service_rating,
            b.ambiance_rating,
            &b.comment,
        )
    });
    match res {
        Ok(review) => (StatusCode::OK, Json(json!({ "ok": true, "review": review }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Public UWG § 7 / DSGVO Double-Opt-In confirmation link (`GET /api/v3/public/consent/confirm/{token}`).
pub async fn api_public_consent_confirm(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    match st.pool.write(|db| db.confirm_double_opt_in(&token)) {
        Ok(Some((contact_id, channel))) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            format!(
                "<!doctype html><meta charset=utf-8><title>Einwilligung bestaetigt</title>\
                 <main style='font-family:system-ui;max-width:520px;margin:48px auto;padding:24px'>\
                 <h1>Einwilligung bestaetigt (UWG &sect; 7 Double-Opt-In)</h1>\
                 <p>Contact #{contact_id} ({channel}) opt-in is now sealed in the ML-DSA-65 audit chain.</p></main>"
            ),
        )
            .into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "double-opt-in confirmation token not found"),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_zenchef_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/reserve.js", get(api_reserve_embed_js))
        .route("/api/v3/public/reservations/availability", get(api_public_zenchef_availability))
        .route("/api/v3/public/reservations/book", post(api_public_zenchef_book))
        .route("/api/v3/public/waitlist", post(api_public_waitlist_join))
        .route("/api/v3/public/booking/{token}", get(api_public_booking_get))
        .route("/api/v3/public/booking/{token}/action", post(api_public_booking_action))
        .route("/api/v3/public/booking/{token}/modify", post(api_public_booking_modify))
        .route("/api/v3/public/booking/{token}/review", post(api_public_booking_review))
        .route("/api/v3/public/consent/confirm/{token}", get(api_public_consent_confirm))
}

pub fn attach_zenchef_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/zenchef/overview", get(api_zenchef_host_overview))
        .route("/api/v3/zenchef/shifts", post(api_zenchef_upsert_shift))
        .route("/api/v3/zenchef/reservations", post(api_zenchef_host_book))
        .route("/api/v3/zenchef/reservations/{id}/stage", post(api_zenchef_update_stage))
        .route("/api/v3/zenchef/waitlist/{id}/promote", post(api_zenchef_promote_waitlist))
        .route("/api/v3/zenchef/reviews/{id}/reply", post(api_zenchef_reply_review))
        .route("/api/v3/zenchef/external-sync", post(api_zenchef_external_sync))
}

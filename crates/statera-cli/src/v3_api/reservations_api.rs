//! Public Hospitality HTTP API (`/reserve.js` embed, paced availability,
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
use statera_store::reservations_store::DiningBookRequest;

use crate::v3_api::reservations_host_api::{
    api_reservations_external_sync, api_reservations_host_book, api_reservations_host_overview,
    api_reservations_import_csv, api_reservations_promote_waitlist, api_reservations_reply_review,
    api_reservations_update_stage, api_reservations_upsert_shift,
};
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

/// 1-line zero-commission embeddable zero-commission booking widget (`GET /reserve.js`).
pub async fn api_reserve_embed_js() -> impl IntoResponse {
    let js = r"(function(){
  var s = document.currentScript;
  var base = s && s.src ? new URL(s.src).origin : window.location.origin;
  var venue = (s && s.getAttribute('data-venue')) || '';
  var company = (s && s.getAttribute('data-company')) || '';
  var height = (s && s.getAttribute('data-height')) || '720';
  var iframe = document.createElement('iframe');
  iframe.src = base + '/book?embed=1' + (venue ? '&venue=' + encodeURIComponent(venue) : '') + (company ? '&company=' + encodeURIComponent(company) : '');
  iframe.style.width = '100%';
  iframe.style.minHeight = height + 'px';
  iframe.style.border = '0';
  iframe.style.borderRadius = '12px';
  iframe.title = 'Statera Live Table Reservations';
  iframe.loading = 'lazy';
  if (s && s.parentNode) s.parentNode.insertBefore(iframe, s.nextSibling);
})();";
    (StatusCode::OK, [
        (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (header::HeaderName::from_static("cross-origin-resource-policy"), "cross-origin"),
    ], js)
}

#[derive(Debug, Deserialize)]
pub struct ReservationAvailQuery {
    #[serde(default, alias = "company")] pub company_id: Option<u64>,
    #[serde(default)] pub venue: String,
    #[serde(default)] pub date: String,
    #[serde(default = "default_two")] pub party_size: u64,
}

const fn default_two() -> u64 { 2 }

fn sanitize_public_reservation(res: &statera_store::reservations_store::DiningReservationRow) -> serde_json::Value {
    let mut v = serde_json::to_value(res).unwrap_or_else(|_| json!({}));
    if let Some(obj) = v.as_object_mut() {
        obj.remove("guest_no_show_count");
        obj.remove("guest_visit_count");
        obj.remove("guest_vip");
    }
    v
}

pub async fn api_public_reservations_availability(
    State(st): State<AppState>,
    Query(q): Query<ReservationAvailQuery>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, q.company_id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, "reservations-host") {
        return r;
    }
    let (today, _) = statera_store::slice9::berlin_today_and_hhmm();
    let date = if q.date.trim().is_empty() { today } else { q.date.trim().to_owned() };
    let party = q.party_size.clamp(1, 30);
    let venue_req = q.venue.trim().to_owned();

    let res = st.pool.read(|db| {
        let all_tables = db.list_pos_tables(cid)?;
        let venues: Vec<String> = all_tables.iter().map(|t| t.venue_name.clone()).collect::<BTreeSet<_>>().into_iter().collect();
        let active_venue = if venue_req.is_empty() { venues.first().cloned().unwrap_or_default() } else { venue_req };
        let slots = db.query_reservation_availability(cid, &active_venue, &date, party)?;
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
pub struct PublicReservationBookBody {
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

pub async fn api_public_reservations_book(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    Json(b): Json<PublicReservationBookBody>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company.or(b.company_id)) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, "reservations-host") {
        return r;
    }
    if b.guest_name.trim().is_empty() || b.guest_name.chars().count() > 120 {
        return json_err(StatusCode::BAD_REQUEST, "valid guest_name required");
    }
    if NaiveDate::parse_from_str(b.res_date.trim(), "%Y-%m-%d").is_err() {
        return json_err(StatusCode::BAD_REQUEST, "res_date must be YYYY-MM-DD");
    }
    let res = st.pool.write(|db| {
        let booking = db.book_dining_reservation(
            cid,
            &DiningBookRequest {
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
                "online-reservation-book",
            )?;
            if b.dsgvo_consent && !db.has_explicit_consent(c.id, Channel::Email)? {
                // UWG § 7 Double-Opt-In: record pending_doi (granted=0) & enqueue verification email.
                db.initiate_double_opt_in(c.id, Channel::Email, "online-reservation-book")?;
            }
        }
        crate::v3_api::gutschein_api::on_public_booking_created(db, cid, st.fiscal_mode, &booking);
        Ok(booking)
    });
    match res {
        Ok(booking) => {
            let manage_path = format!("/booking/{}", booking.manage_token);
            st.emit_for_venue(
                cid,
                &booking.venue_name,
                "pos",
                &format!("Online reservation #{} ({}p · {} {} @ {})", booking.id, booking.party_size, booking.res_date, booking.start_time, booking.table_label),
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
    #[serde(default)] pub company_id: Option<u64>,
    pub venue_name: String, pub res_date: String, pub desired_time: String, pub guest_name: String,
    #[serde(default)] pub guest_email: String, #[serde(default)] pub guest_phone: String,
    pub party_size: u64, #[serde(default)] pub notes: String,
}

pub async fn api_public_waitlist_join(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    Json(b): Json<PublicWaitlistBody>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company.or(b.company_id)) { Ok(c) => c, Err(r) => return r };
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, "reservations-host") { return r; }
    match st.pool.write(|db| {
        db.add_waitlist_entry(cid, &b.venue_name, &b.res_date, &b.desired_time, &b.guest_name, &b.guest_email, &b.guest_phone, b.party_size, &b.notes)
    }) {
        Ok(entry) => {
            st.emit_for_venue(cid, &entry.venue_name, "pos", &format!("Waitlist #{} joined ({}p · {} {})", entry.id, entry.party_size, entry.res_date, entry.desired_time));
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
        Ok(Some(res)) => {
            if let Err(r) = crate::web::auth::enforce_module_enabled(&st, res.company_id, "reservations-host") {
                return r;
            }
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "company_id": res.company_id, "reservation": sanitize_public_reservation(&res) })),
            )
                .into_response()
        }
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
            return Err(statera_store::db::StoreError::NotFound("booking link not found".to_owned()));
        };
        if !db.is_module_enabled(existing.company_id, "reservations-host")? {
            return Err(statera_store::db::StoreError::Forbidden("Module 'reservations-host' is disabled for this workspace.".to_owned()));
        }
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
            st.emit_for_venue(
                updated.company_id,
                &updated.venue_name,
                "pos",
                &format!("Reservation #{} -> {} ({})", updated.id, stage, updated.table_label),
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
        if !db.is_module_enabled(existing.company_id, "reservations-host")? {
            return Err(statera_store::db::StoreError::Forbidden("Module 'reservations-host' is disabled for this workspace.".to_owned()));
        }
        db.modify_dining_reservation(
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
            st.emit_for_venue(updated.company_id, &updated.venue_name, "pos", &format!("Reservation #{} modified -> {} {} ({}p @ {})", updated.id, updated.res_date, updated.start_time, updated.party_size, updated.table_label));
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
    #[serde(default = "default_five")] pub food_rating: u64,
    #[serde(default = "default_five")] pub service_rating: u64,
    #[serde(default = "default_five")] pub ambiance_rating: u64,
    #[serde(default)] pub comment: String,
}
const fn default_five() -> u64 { 5 }

pub async fn api_public_booking_review(State(st): State<AppState>, AxumPath(token): AxumPath<String>, Json(b): Json<PublicReviewBody>) -> impl IntoResponse {
    let res = st.pool.write(|db| {
        let Some(existing) = db.get_reservation_by_manage_token(&token)? else {
            return Err(statera_store::db::StoreError::NotFound("booking link not found".to_owned()));
        };
        if !db.is_module_enabled(existing.company_id, "reservations-host")? {
            return Err(statera_store::db::StoreError::Forbidden("Module 'reservations-host' is disabled for this workspace.".to_owned()));
        }
        if matches!(existing.status.as_str(), "cancelled" | "no_show") {
            return Err(statera_store::db::StoreError::Conflict("cancelled or no-show bookings cannot submit a dining review".to_owned()));
        }
        if db.list_dining_reviews(existing.company_id, None)?.iter().any(|r| r.reservation_id == Some(existing.id)) {
            return Err(statera_store::db::StoreError::Conflict("a dining review has already been submitted for this booking".to_owned()));
        }
        db.submit_dining_review(existing.company_id, &existing.venue_name, Some(existing.id), &existing.guest_name, &existing.guest_email, b.rating, b.food_rating, b.service_rating, b.ambiance_rating, &b.comment)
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
    match st.pool.write(|db| {
        let Some((contact_id, channel)) = db.confirm_double_opt_in(&token)? else {
            return Ok(None);
        };
        let cid: u64 = db.contact_company_id(contact_id)?.unwrap_or(1);
        let lp = db.get_company_legal_profile(cid).ok();
        Ok(Some((cid, channel, lp)))
    }) {
        Ok(Some((cid, channel, lp))) => {
            let ch_de = match channel.trim().to_ascii_lowercase().as_str() {
                "email" => "E-Mail", "sms" => "SMS", "whatsapp" => "WhatsApp", "phone" => "Telefon", _ => "Kommunikation",
            };
            let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
            let safe_u = |u: &str| {
                let t = u.trim();
                ((t.starts_with("https://") || t.starts_with("http://") || (t.starts_with('/') && !t.starts_with("//")))
                    && !t.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>')))
                    .then(|| esc(t))
            };
            let mut links = Vec::new();
            if let Some(ref p) = lp {
                if let Some(u) = safe_u(&p.impressum_url) { links.push(format!(r#"<a href="{u}" target="_blank" rel="noopener">Impressum (§ 5 DDG)</a>"#)); }
                if let Some(u) = safe_u(&p.datenschutz_url) { links.push(format!(r#"<a href="{u}" target="_blank" rel="noopener">Datenschutz (DSGVO)</a>"#)); }
                if let Some(u) = safe_u(&p.bfsg_statement_url) { links.push(format!(r#"<a href="{u}" target="_blank" rel="noopener">Barrierefreiheit (BFSG)</a>"#)); }
            }
            links.push(format!(r#"<a href="/widerruf?company_id={cid}">Vertrag widerrufen (§ 356a BGB)</a>"#));
            let footer_html = links.join(" · ");
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                format!(
                    "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Einwilligung bestätigt</title></head>\
                     <body style=\"font-family:system-ui,-apple-system,sans-serif;max-width:540px;margin:48px auto;padding:24px;color:#15181c\">\
                     <main><h1>Einwilligung bestätigt (§ 7 UWG Double-Opt-In)</h1>\
                     <p>Vielen Dank. Ihre Einwilligung für den Kanal <strong>{ch_de}</strong> wurde erfolgreich bestätigt und nachweisbar gespeichert.</p>\
                     <p style=\"font-size:13px;color:#5b6472\">Sie können Ihre Einwilligung jederzeit mit Wirkung für die Zukunft widerrufen.</p></main>\
                     <footer aria-label=\"Rechtliche Hinweise\" style=\"margin-top:32px;padding-top:12px;border-top:1px solid #e2dfd7;font-size:12px;color:#5b6472\">{footer_html}</footer></body></html>"
                ),
            ).into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "double-opt-in confirmation token not found"),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_reservations_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/reserve.js", get(api_reserve_embed_js))
        .route("/api/v3/public/reservations/availability", get(api_public_reservations_availability))
        .route("/api/v3/public/reservations/book", post(api_public_reservations_book))
        .route("/api/v3/public/waitlist", post(api_public_waitlist_join))
        .route("/api/v3/public/booking/{token}", get(api_public_booking_get))
        .route("/api/v3/public/booking/{token}/action", post(api_public_booking_action))
        .route("/api/v3/public/booking/{token}/modify", post(api_public_booking_modify))
        .route("/api/v3/public/booking/{token}/review", post(api_public_booking_review))
        .route("/api/v3/public/consent/confirm/{token}", get(api_public_consent_confirm))
}

pub fn attach_reservations_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/reservations/overview", get(api_reservations_host_overview))
        .route("/api/v3/reservations/shifts", post(api_reservations_upsert_shift))
        .route("/api/v3/reservations/reservations", post(api_reservations_host_book))
        .route("/api/v3/reservations/reservations/{id}/stage", post(api_reservations_update_stage))
        .route("/api/v3/reservations/waitlist/{id}/promote", post(api_reservations_promote_waitlist))
        .route("/api/v3/reservations/reviews/{id}/reply", post(api_reservations_reply_review))
        .route("/api/v3/reservations/external-sync", post(api_reservations_external_sync))
        .route("/api/v3/reservations/import-csv", post(api_reservations_import_csv))
}

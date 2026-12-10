//! Live POS Dining-Table Availability, Online Table Booking, Check-In Seating, & Clear APIs.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use chrono::{NaiveDate, NaiveTime, Utc};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::growth::{Channel, ConsentBasis};
use statera_store::slice9::NewTableReservation;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct PublicTablesQuery {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub venue: String,
    #[serde(default)]
    pub party_size: Option<u64>,
    #[serde(default)]
    pub company_id: Option<u64>,
}

/// Live dining-table availability backed directly by `pos_tables` + `pos_table_reservations`.
/// Once a table pays in full (`checkout_pos_table`), it flips immediately to `free` (0 guests)
/// and opens up here right away.
pub async fn api_v3_public_tables(
    State(st): State<AppState>,
    Query(q): Query<PublicTablesQuery>,
) -> impl IntoResponse {
    let cid = q.company_id.unwrap_or(1);
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let date = if q.date.trim().is_empty() {
        today.clone()
    } else {
        q.date.trim().to_owned()
    };
    let party_min = q.party_size.unwrap_or(1).max(1);
    let res = st.pool.read(|db| {
        let tables = db.list_pos_tables(cid)?;
        let reservations = db.list_pos_table_reservations(cid, Some(&date))?;
        Ok((tables, reservations))
    });
    let Ok((all_tables, reservations)) = res else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let venues: Vec<String> = all_tables
        .iter()
        .map(|t| t.venue_name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let active_venue = if q.venue.trim().is_empty() {
        venues.first().cloned().unwrap_or_default()
    } else {
        q.venue.trim().to_owned()
    };
    let filtered: Vec<_> = all_tables
        .iter()
        .filter(|t| active_venue.is_empty() || t.venue_name.eq_ignore_ascii_case(&active_venue))
        .collect();

    let guests_inside_now: u64 = filtered
        .iter()
        .filter(|t| t.status == "occupied")
        .map(|t| t.guest_count)
        .sum();
    let total_seats: u64 = filtered.iter().map(|t| t.seats).sum();
    let occupied_tables = filtered.iter().filter(|t| t.status == "occupied").count();
    let booked_tables = filtered.iter().filter(|t| t.status == "reserved").count();
    let empty_tables = filtered.iter().filter(|t| t.status == "free").count();

    let windows = [
        ("12:00", "14:00"),
        ("14:00", "16:00"),
        ("18:00", "20:00"),
        ("20:00", "22:00"),
    ];
    let mut slots = Vec::new();
    for t in &filtered {
        if t.seats < party_min {
            continue;
        }
        for (start, end) in windows {
            let res_busy = reservations.iter().any(|r| {
                r.table_id == t.id
                    && (r.status == "booked" || r.status == "seated")
                    && r.start_time.as_str() < end
                    && start < r.end_time.as_str()
            });
            let live_occupied = date == today && t.status == "occupied";
            let reason = if live_occupied {
                "occupied_now"
            } else if res_busy {
                "booked"
            } else {
                "free"
            };
            slots.push(json!({
                "table_id": t.id,
                "venue_name": t.venue_name,
                "floor_name": t.floor_name,
                "table_label": t.label,
                "seats": t.seats,
                "date": date,
                "start": start,
                "end": end,
                "available": !res_busy && !live_occupied,
                "reason": reason,
            }));
        }
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "date": date,
            "venue": active_venue,
            "venues": venues,
            "live_occupancy": {
                "guests_inside_now": guests_inside_now,
                "total_seats": total_seats,
                "occupied_tables": occupied_tables,
                "booked_tables": booked_tables,
                "empty_tables": empty_tables,
            },
            "slots": slots,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct PublicTableBookBody {
    #[serde(default)]
    pub company_id: Option<u64>,
    pub table_id: u64,
    pub guest_name: String,
    #[serde(default)]
    pub guest_email: String,
    #[serde(default)]
    pub guest_phone: String,
    pub party_size: u64,
    pub date: String,
    pub start: String,
    pub end: String,
    #[serde(default)]
    pub notes: String,
    /// GDPR Art. 7 opt-in consent — defaults to `false`, never pre-ticked.
    #[serde(default)]
    pub dsgvo_consent: bool,
}

pub async fn api_v3_public_table_book(
    State(st): State<AppState>,
    Json(b): Json<PublicTableBookBody>,
) -> impl IntoResponse {
    if b.guest_name.trim().is_empty()
        || b.guest_name.chars().count() > 120
        || b.guest_email.chars().count() > 160
        || b.guest_phone.chars().count() > 40
        || b.notes.chars().count() > 500
    {
        return json_err(
            StatusCode::BAD_REQUEST,
            "Invalid guest booking fields (name required, length limits enforced)",
        );
    }
    let Ok(_) = NaiveDate::parse_from_str(b.date.trim(), "%Y-%m-%d") else {
        return json_err(StatusCode::BAD_REQUEST, "date must be YYYY-MM-DD");
    };
    let (Ok(st_t), Ok(en_t)) = (
        NaiveTime::parse_from_str(b.start.trim(), "%H:%M"),
        NaiveTime::parse_from_str(b.end.trim(), "%H:%M"),
    ) else {
        return json_err(StatusCode::BAD_REQUEST, "start and end must be HH:MM");
    };
    if en_t <= st_t {
        return json_err(StatusCode::BAD_REQUEST, "end time must be after start time");
    }
    let cid = b.company_id.unwrap_or(1);
    let res = st.pool.write(|db| {
        let booking = db.book_pos_table(
            cid,
            &NewTableReservation {
                table_id: b.table_id,
                guest_name: b.guest_name.clone(),
                guest_email: b.guest_email.clone(),
                guest_phone: b.guest_phone.clone(),
                party_size: b.party_size,
                res_date: b.date.clone(),
                start_time: b.start.clone(),
                end_time: b.end.clone(),
                notes: b.notes.clone(),
            },
        )?;
        if !b.guest_email.trim().is_empty()
            && let Ok(c) = db.upsert_crm_contact(
                cid,
                b.guest_name.trim(),
                b.guest_email.trim(),
                b.guest_phone.trim(),
                "public-table-book",
                None,
            )
            && b.dsgvo_consent
        {
            let _ = db.record_crm_consent(
                c.id,
                Channel::Email,
                ConsentBasis::Consent,
                true,
                "public-table-book",
            );
        }
        Ok(booking)
    });
    match res {
        Ok(booking) => {
            st.emit_for(
                cid,
                "pos",
                &format!(
                    "Table {} booked for {} ({}p, {} {}–{})",
                    booking.table_label, booking.guest_name, booking.party_size, booking.res_date, booking.start_time, booking.end_time
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "reservation": booking }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SeatReservationBody {
    #[serde(default)]
    pub actual_guests: Option<u64>,
}

pub async fn api_v3_seat_table_reservation(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SeatReservationBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.seat_pos_table_reservation(cid, id, b.actual_guests))
    {
        Ok(res) => {
            st.emit_for(
                cid,
                "pos",
                &format!("Seated {} ({} guests) at {}", res.guest_name, res.party_size, res.table_label),
            );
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
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.cancel_pos_table_reservation(cid, id)) {
        Ok(()) => {
            st.emit_for(cid, "pos", &format!("Cancelled table reservation #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

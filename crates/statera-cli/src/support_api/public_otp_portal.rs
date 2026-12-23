//! Public 6-digit OTP verification, OTP-gated live booking reschedule, and Host-locked
//! custom-domain Customer Support Portal endpoints (`/support`, `/support/{slug}`, `/api/v3/support/portal/*`).

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use statera_core::support_desk::{OtpDecision, SensitiveAction};
use statera_store::slice9::FiscalMode;
use statera_store::support_desk::SupportWidgetConfig;

use crate::support_api::portal_assets::render_support_portal_html;
use crate::support_api::public_widget::load_widget_cfg;
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct OtpRequestBody {
    #[serde(default)]
    pub session_token: Option<String>,
    pub email: String,
    #[serde(default = "default_email_ch")]
    pub channel: String,
}
fn default_email_ch() -> String {
    "email".to_owned()
}

/// `POST /api/v3/support/widget/{public_key}/otp/request` — issue CSPRNG 6-digit OTP.
pub async fn public_widget_otp_request(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
    Json(b): Json<OtpRequestBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let cid = cfg.company_id;
    let session = match st.pool.write(|db| {
        db.upsert_support_session(cid, b.session_token.as_deref(), "", &b.email, "", "/", "")
    }) {
        Ok(s) => s,
        Err(e) => return store_err_response(&e),
    };
    let echo = st.fiscal_mode == FiscalMode::DevSandbox;
    match st
        .pool
        .write(|db| db.issue_support_otp(cid, session.id, &b.email, &b.channel, echo))
    {
        Ok(chal) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "session_id": session.id,
                "session_token": session.session_token,
                "challenge_id": chal.challenge_id,
                "email_lower": chal.email_lower,
                "channel": chal.channel,
                "expires_at_secs": chal.expires_at_secs,
                "dev_code_echo": chal.dev_code_echo,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct OtpVerifyBody {
    pub session_token: String,
    pub code: String,
}

/// `POST /api/v3/support/widget/{public_key}/otp/verify` — verify 6-digit OTP & unlock guest bookings/orders.
pub async fn public_widget_otp_verify(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
    Json(b): Json<OtpVerifyBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let cid = cfg.company_id;
    let Some(sess) = st
        .pool
        .read(|db| db.get_support_session_by_token(cid, &b.session_token))
        .ok()
        .flatten()
    else {
        return json_err(StatusCode::NOT_FOUND, "unknown support session");
    };
    match st.pool.write(|db| db.verify_support_otp(cid, sess.id, &b.code)) {
        Ok(out) => {
            let bookings = if out.verified
                && crate::web::auth::enforce_module_enabled(&st, cid, "reservations-host").is_ok()
            {
                st.pool
                    .read(|db| db.list_verified_guest_reservations(cid, sess.id))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let orders = if out.verified {
                st.pool
                    .read(|db| db.list_verified_visitor_orders(cid, sess.id))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            (
                StatusCode::OK,
                Json(json!({
                    "ok": out.verified,
                    "verified": out.verified,
                    "decision": out.decision,
                    "verified_email": out.verified_email,
                    "attempts_remaining": out.attempts_remaining,
                    "bookings": bookings,
                    "orders": orders,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct OtpRescheduleBody {
    pub session_token: String,
    pub reservation_id: u64,
    pub new_date: String,
    pub new_start_time: String,
    pub new_end_time: String,
    #[serde(default)]
    pub new_party_size: Option<u64>,
}

/// `POST /api/v3/support/widget/{public_key}/booking/reschedule` — OTP-gated live Floor Plan table reschedule.
pub async fn public_widget_booking_reschedule(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
    Json(b): Json<OtpRescheduleBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !cfg.booking_actions_enabled {
        return json_err(StatusCode::FORBIDDEN, "booking actions are disabled for this support widget");
    }
    let cid = cfg.company_id;
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, "reservations-host") {
        return r;
    }
    let Some(sess) = st
        .pool
        .read(|db| db.get_support_session_by_token(cid, &b.session_token))
        .ok()
        .flatten()
    else {
        return json_err(StatusCode::NOT_FOUND, "unknown support session");
    };
    match st.pool.write(|db| {
        db.reschedule_pos_table_reservation_otp(
            cid,
            sess.id,
            b.reservation_id,
            &b.new_date,
            &b.new_start_time,
            &b.new_end_time,
            b.new_party_size,
        )
    }) {
        Ok(res) => {
            st.emit_for_venue(
                cid,
                &res.venue_name,
                "pos",
                &format!(
                    "Widget OTP rescheduled table booking #{} -> {} {}",
                    res.id, res.res_date, res.start_time
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "reservation": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// `GET /support` — Host-header-locked custom-domain portal (ignores spoofed `X-Tenant-Id`).
pub async fn public_support_portal_host(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let cfg = match st.pool.read(|db| db.resolve_support_portal_by_host(host)) {
        Ok(Some(c)) => {
            if let Err(r) = crate::web::auth::enforce_module_enabled(&st, c.company_id, "support-desk") {
                return r;
            }
            c
        }
        Ok(None) => {
            // Fail closed if Host matches any verified tenant custom domain (even when disabled).
            match st.pool.read(|db| db.has_custom_support_domain(host)) {
                Ok(true) => return json_err(StatusCode::FORBIDDEN, "custom support portal domain is disabled"),
                Ok(false) => {}
                Err(e) => return store_err_response(&e),
            }
            let norm_host = statera_core::support_desk::normalize_host_header(host);
            let pub_host = std::env::var("STATERA_PUBLIC_URL").ok().map(|u| {
                statera_core::support_desk::normalize_host_header(
                    u.trim().trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or(""),
                )
            }).filter(|h| !h.is_empty());
            let is_primary_or_local = norm_host.is_empty()
                || norm_host == "localhost"
                || norm_host == "127.0.0.1"
                || norm_host == "::1"
                || pub_host.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&norm_host));
            if !is_primary_or_local {
                return json_err(StatusCode::NOT_FOUND, "unknown support portal host");
            }
            if let Err(r) = crate::web::auth::enforce_module_enabled(&st, 1, "support-desk") {
                return r;
            }
            match st.pool.read(|db| db.get_support_widget_config(1)) {
                Ok(Some(c)) => c,
                Ok(None) => return json_err(StatusCode::NOT_FOUND, "support portal not configured"),
                Err(e) => return store_err_response(&e),
            }
        }
        Err(e) => return store_err_response(&e),
    };
    if !cfg.portal_enabled {
        return json_err(StatusCode::FORBIDDEN, "public support portal is disabled");
    }
    render_portal_resp(&st, &cfg)
}

/// `GET /support/{slug}` — hosted tenant Customer Support Portal.
pub async fn public_support_portal_slug(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    let Ok(Some(cfg)) = st.pool.read(|db| db.find_support_widget_by_slug(&slug)) else {
        return json_err(StatusCode::NOT_FOUND, "unknown support portal slug");
    };
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cfg.company_id, "support-desk") {
        return r;
    }
    if !cfg.portal_enabled {
        return json_err(StatusCode::FORBIDDEN, "public support portal is disabled");
    }
    render_portal_resp(&st, &cfg)
}

fn render_portal_resp(st: &AppState, cfg: &SupportWidgetConfig) -> Response {
    let cid = cfg.company_id;
    let public_tickets = st
        .pool
        .read(|db| db.list_portal_tickets(cid, None))
        .unwrap_or_default();
    let kb_docs = st
        .pool
        .read(|db| db.list_support_kb_docs(cid))
        .unwrap_or_default();
    let legal = st
        .pool
        .read(|db| db.get_company_legal_profile(cid))
        .ok();
    Html(render_support_portal_html(cfg, &public_tickets, &kb_docs, legal.as_ref())).into_response()
}

/// `GET /api/v3/support/portal/resolve` — strict HTTP `Host` header tenant resolution check.
pub async fn public_portal_host_resolve(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    match st.pool.read(|db| db.resolve_support_portal_by_host(host)) {
        Ok(Some(cfg)) => {
            if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cfg.company_id, "support-desk") {
                return r;
            }
            if !cfg.portal_enabled {
                return json_err(StatusCode::NOT_FOUND, "support portal is disabled for this workspace");
            }
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "resolved_by": "http_host_header_only",
                    "company_id": cfg.company_id,
                    "brand_title": cfg.brand_title,
                    "public_key": cfg.public_key,
                    "custom_domain": cfg.custom_domain,
                })),
            )
                .into_response()
        }
        Ok(None) => json_err(
            StatusCode::NOT_FOUND,
            "no verified custom support domain matches Host header",
        ),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PortalTicketsQuery {
    pub public_key: String,
    #[serde(default)]
    pub session_token: String,
}

pub async fn public_portal_list_tickets(
    State(st): State<AppState>,
    Query(q): Query<PortalTicketsQuery>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &q.public_key) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !cfg.portal_enabled {
        return json_err(StatusCode::FORBIDDEN, "public support portal is disabled");
    }
    let cid = cfg.company_id;
    let verified_email = if q.session_token.trim().is_empty() {
        None
    } else {
        st.pool
            .read(|db| {
                let Some(sess) = db.get_support_session_by_token(cid, &q.session_token)? else {
                    return Ok(None);
                };
                let (dec, em) =
                    db.check_session_otp_gate(cid, sess.id, SensitiveAction::AccessPrivateTicket)?;
                Ok((dec == OtpDecision::Allow).then_some(em))
            })
            .ok()
            .flatten()
    };
    match st.pool.read(|db| db.list_portal_tickets(cid, verified_email.as_deref())) {
        Ok(mut tickets) => {
            // Strip requester_email PII from public tickets unless belonging to the caller's OTP-verified email.
            for t in &mut tickets {
                let is_own = verified_email
                    .as_deref()
                    .is_some_and(|em| em.eq_ignore_ascii_case(&t.requester_email));
                if !is_own {
                    t.requester_email.clear();
                }
            }
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "verified_email": verified_email, "tickets": tickets })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PortalCreateTicketBody {
    pub public_key: String,
    pub session_token: String,
    pub subject: String,
    pub body: String,
    #[serde(default = "default_priv")]
    pub visibility: String,
}
fn default_priv() -> String {
    "private".to_owned()
}

pub async fn public_portal_create_ticket(
    State(st): State<AppState>,
    Json(b): Json<PortalCreateTicketBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &b.public_key) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !cfg.portal_enabled {
        return json_err(StatusCode::FORBIDDEN, "Public support portal is disabled for this company");
    }
    let cid = cfg.company_id;
    let Some(sess) = st
        .pool
        .read(|db| db.get_support_session_by_token(cid, &b.session_token))
        .ok()
        .flatten()
    else {
        return json_err(StatusCode::UNAUTHORIZED, "valid OTP session required");
    };
    let gate = st
        .pool
        .read(|db| db.check_session_otp_gate(cid, sess.id, SensitiveAction::AccessPrivateTicket))
        .unwrap_or((OtpDecision::DenyNeedsOtp, String::new()));
    if gate.0 != OtpDecision::Allow {
        return json_err(
            StatusCode::FORBIDDEN,
            "6-digit OTP verification required to create portal tickets",
        );
    }
    match st.pool.write(|db| {
        db.create_support_ticket(
            cid,
            Some(sess.id),
            sess.contact_id,
            &sess.visitor_name,
            &gate.1,
            &b.subject,
            &b.body,
            &b.visibility,
            "normal",
            false,
        )
    }) {
        Ok(ticket) => {
            st.emit_for(cid, "support", &format!("Portal ticket {} created", ticket.ticket_number));
            (StatusCode::OK, Json(json!({ "ok": true, "ticket": ticket }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

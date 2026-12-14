//! Ring-1 `SupportDesk` HTTP API: overview, tickets, live session takeover/reply, Agent Assist,
//! and public/protected Axum route wiring.

pub mod admin_kb;
pub mod agent;
pub mod crawler_assist;
pub mod portal_assets;
pub mod public_otp_portal;
pub mod public_widget;
pub mod widget_loader;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;

use crate::support_api::crawler_assist::run_human_agent_assist;
use crate::support_api::public_widget::widget_vault_dir;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, store_err_response};

/// `GET /api/v3/support/overview` — full `SupportDesk` workspace payload.
pub async fn api_v3_support_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk overview") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let cfg = db.ensure_support_widget_config(cid)?;
        let metrics = db.support_deflection_metrics(cid)?;
        let kb_docs = db.list_support_kb_docs(cid)?;
        let unanswered = db.list_unanswered_questions(cid)?;
        let mut sessions = db.list_support_sessions(cid, 40)?;
        for s in &mut sessions {
            "[REDACTED]".clone_into(&mut s.session_token);
        }
        let tickets = db.list_support_tickets(cid)?;
        Ok((cfg, metrics, kb_docs, unanswered, sessions, tickets))
    });
    match res {
        Ok((config, metrics, kb_docs, unanswered, sessions, tickets)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "config": config,
                "metrics": metrics,
                "kb_docs": kb_docs,
                "unanswered": unanswered,
                "sessions": sessions,
                "tickets": tickets,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateTicketBody {
    pub requester_name: String,
    #[serde(default)]
    pub requester_email: String,
    pub subject: String,
    pub body: String,
    #[serde(default = "default_priv")]
    pub visibility: String,
    #[serde(default = "default_norm")]
    pub priority: String,
}
fn default_priv() -> String {
    "private".to_owned()
}
fn default_norm() -> String {
    "normal".to_owned()
}

pub async fn api_v3_support_create_ticket(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CreateTicketBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk tickets") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_support_ticket(
            cid,
            None,
            None,
            &b.requester_name,
            &b.requester_email,
            &b.subject,
            &b.body,
            &b.visibility,
            &b.priority,
            false,
        )
    }) {
        Ok(ticket) => {
            st.emit_for(cid, "support", &format!("Created ticket {}", ticket.ticket_number));
            (StatusCode::OK, Json(json!({ "ok": true, "ticket": ticket }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TicketReplyBody {
    pub body: String,
    #[serde(default)]
    pub internal_note: bool,
}

pub async fn api_v3_support_ticket_replies(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk ticket replies") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_support_ticket_replies(cid, id)) {
        Ok(replies) => (StatusCode::OK, Json(json!({ "ok": true, "replies": replies }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_support_reply_ticket(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TicketReplyBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk ticket replies") { return resp; }
    let cid = session.active_company_id;
    let role = if b.internal_note { "internal_note" } else { "agent" };
    match st
        .pool
        .write(|db| db.add_support_ticket_reply(cid, id, role, &session.user_email, &b.body))
    {
        Ok(reply) => (StatusCode::OK, Json(json!({ "ok": true, "reply": reply }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TicketStatusBody {
    pub status: String,
    #[serde(default)]
    pub assignee: Option<String>,
}

pub async fn api_v3_support_ticket_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TicketStatusBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk ticket status") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.update_support_ticket_status(cid, id, &b.status, b.assignee.as_deref()))
    {
        Ok(ticket) => (StatusCode::OK, Json(json!({ "ok": true, "ticket": ticket }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SessionReplyBody {
    pub body: String,
}

/// `POST /api/v3/support/sessions/{id}/reply` — pushes human reply live via SSE to visitor widget!
pub async fn api_v3_support_session_reply(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SessionReplyBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk session reply") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let sess = db.set_support_session_takeover(cid, id, true)?;
        let msg = db.append_support_message(cid, id, "agent", &b.body, "[]", "human_reply")?;
        Ok((sess, msg))
    });
    match res {
        Ok((sess, msg)) => {
            let sse_payload = json!({
                "id": msg.id,
                "sender_role": "agent",
                "body": msg.body,
                "citations": [],
                "action_taken": "human_reply",
            })
            .to_string();
            st.emit_for(cid, &format!("support_session:{}", sess.session_token), &sse_payload);
            (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TakeoverBody {
    pub human_takeover: bool,
}

pub async fn api_v3_support_session_takeover(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TakeoverBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk session takeover") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.set_support_session_takeover(cid, id, b.human_takeover)) {
        Ok(mut sess) => {
            "[REDACTED]".clone_into(&mut sess.session_token);
            (StatusCode::OK, Json(json!({ "ok": true, "session": sess }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_support_session_messages(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk session messages") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_support_messages(cid, id)) {
        Ok(messages) => (StatusCode::OK, Json(json!({ "ok": true, "messages": messages }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AgentAssistBody {
    #[serde(default = "default_assist_mode")]
    pub mode: String,
    pub contact_name: String,
    pub latest_message: String,
    #[serde(default = "default_assist_ch")]
    pub channel: String,
}
fn default_assist_mode() -> String {
    "draft_reply".to_owned()
}
fn default_assist_ch() -> String {
    "web_widget".to_owned()
}

/// `POST /api/v3/support/assist` — Human Agent Assist (`draft_reply` | `suggest_replies` | `internal_note`).
pub async fn api_v3_support_assist(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AgentAssistBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk agent assist") { return resp; }
    let cid = session.active_company_id;
    let vault_dir = widget_vault_dir(&st);
    let out = run_human_agent_assist(
        &st,
        &vault_dir,
        cid,
        &b.mode,
        &b.contact_name,
        &b.latest_message,
        &b.channel,
    )
    .await;
    (StatusCode::OK, Json(json!({ "ok": true, "assist": out }))).into_response()
}

pub fn attach_support_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/w.js", get(public_widget::public_widget_loader_js))
        .route("/widget/{public_key}", get(public_widget::public_widget_iframe))
        .route("/support", get(public_otp_portal::public_support_portal_host))
        .route("/support/{slug}", get(public_otp_portal::public_support_portal_slug))
        .route("/api/v3/support/widget/{public_key}/config", get(public_widget::public_widget_config))
        .route("/api/v3/support/widget/{public_key}/message", post(public_widget::public_widget_message))
        .route("/api/v3/support/widget/{public_key}/stream/{session_token}", get(public_widget::public_widget_stream))
        .route("/api/v3/support/widget/{public_key}/otp/request", post(public_otp_portal::public_widget_otp_request))
        .route("/api/v3/support/widget/{public_key}/otp/verify", post(public_otp_portal::public_widget_otp_verify))
        .route("/api/v3/support/widget/{public_key}/booking/reschedule", post(public_otp_portal::public_widget_booking_reschedule))
        .route("/api/v3/support/widget/{public_key}/escalate", post(public_widget::public_widget_escalate))
        .route("/api/v3/support/widget/{public_key}/resolve", post(public_widget::public_widget_resolve))
        .route("/api/v3/support/portal/resolve", get(public_otp_portal::public_portal_host_resolve))
        .route(
            "/api/v3/support/portal/tickets",
            get(public_otp_portal::public_portal_list_tickets)
                .post(public_otp_portal::public_portal_create_ticket),
        )
}

pub fn attach_support_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/support/overview", get(api_v3_support_overview))
        .route("/api/v3/support/config", post(admin_kb::api_v3_support_update_config))
        .route("/api/v3/support/domain/verify", post(admin_kb::api_v3_support_verify_domain))
        .route("/api/v3/support/kb/faq", post(admin_kb::api_v3_support_kb_faq))
        .route("/api/v3/support/kb/crawl", post(admin_kb::api_v3_support_kb_crawl))
        .route("/api/v3/support/kb/sync-live", post(admin_kb::api_v3_support_kb_sync_live))
        .route("/api/v3/support/kb/search", post(admin_kb::api_v3_support_kb_search))
        .route("/api/v3/support/kb/{id}/delete", post(admin_kb::api_v3_support_kb_delete))
        .route("/api/v3/support/unanswered/{id}/promote", post(admin_kb::api_v3_support_promote_unanswered))
        .route("/api/v3/support/unanswered/{id}/dismiss", post(admin_kb::api_v3_support_dismiss_unanswered))
        .route("/api/v3/support/tickets", post(api_v3_support_create_ticket))
        .route(
            "/api/v3/support/tickets/{id}/replies",
            get(api_v3_support_ticket_replies).post(api_v3_support_reply_ticket),
        )
        .route("/api/v3/support/tickets/{id}/status", post(api_v3_support_ticket_status))
        .route("/api/v3/support/sessions/{id}/messages", get(api_v3_support_session_messages))
        .route("/api/v3/support/sessions/{id}/reply", post(api_v3_support_session_reply))
        .route("/api/v3/support/sessions/{id}/takeover", post(api_v3_support_session_takeover))
        .route("/api/v3/support/assist", post(api_v3_support_assist))
}

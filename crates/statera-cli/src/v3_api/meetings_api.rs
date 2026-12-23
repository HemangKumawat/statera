//! Module-gated REST v3 API for the optional Ring-1 `meeting-crm` plugin.
//!
//! Every route enforces:
//! - Role `Owner | Manager` + Cedar policy (`ExportPii` for reads, `EditCrm` for writes)
//! - Company-wide scope (`deny_venue_scoped`)
//! - Strict plugin enablement (`db.is_module_enabled(cid, "meeting-crm")` -> 403 when off)

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::auth::AuthenticatedSession;
use statera_store::meetings_store::{IngestMeetingInput, NewPromiseInput, UpdatePromisePatch};

use crate::v3_api::meetings_actions;
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

pub fn meetings_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/meetings/overview", get(api_meetings_overview))
        .route("/api/v3/meetings", get(api_list_meetings))
        .route("/api/v3/meetings/ingest", post(api_ingest_meeting))
        .route("/api/v3/meetings/seed-demo", post(api_seed_demo_meetings))
        .route("/api/v3/meetings/promises", get(api_list_promises).post(api_add_promise))
        .route("/api/v3/meetings/promises/{id}", post(api_update_promise))
        .route(
            "/api/v3/meetings/recap-settings",
            get(api_get_recap_settings).post(api_save_recap_settings),
        )
        .route("/api/v3/meetings/ask", post(meetings_actions::api_ask_meetings))
        .route("/api/v3/meetings/intro-path", get(meetings_actions::api_intro_path))
        .route("/api/v3/meetings/{id}", get(api_get_meeting))
        .route("/api/v3/meetings/{id}/privacy", post(api_set_privacy))
        .route("/api/v3/meetings/{id}/archive", post(api_set_archived))
        .route("/api/v3/meetings/{id}/analyze", post(meetings_actions::api_analyze_meeting))
        .route(
            "/api/v3/meetings/{id}/participants/{pid}/link",
            post(meetings_actions::api_link_participant),
        )
        .route(
            "/api/v3/meetings/{id}/create-deal",
            post(meetings_actions::api_create_deal_from_meeting),
        )
        .route(
            "/api/v3/meetings/{id}/recap-draft",
            post(meetings_actions::api_recap_draft),
        )
}

pub(crate) fn require_meeting_crm_access(
    st: &AppState,
    session: &AuthenticatedSession,
    action: Action,
) -> Result<u64, axum::response::Response> {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Meeting Intelligence & Promise CRM requires Owner or Manager role",
        ));
    }
    enforce_cedar(session, action, false)?;
    deny_venue_scoped(session, "Meeting Intelligence & Promise CRM")?;
    let cid = session.active_company_id;
    match st.pool.read(|db| db.is_module_enabled(cid, "meeting-crm")) {
        Ok(true) => Ok(cid),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'meeting-crm' is not installed for this company (install it in App Store)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

#[derive(Debug, Default, Deserialize)]
struct MeetingsQuery {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    include_private: bool,
    #[serde(default)]
    include_archived: bool,
    #[serde(default = "def_limit")]
    limit: usize,
}
const fn def_limit() -> usize { 60 }

async fn api_meetings_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let res = st.pool.read(|db| {
        let daily_brief = db.build_daily_brief(cid)?;
        let weekly_digest = db.build_weekly_digest(cid)?;
        let recap_settings = db.get_recap_settings(cid)?;
        let meetings = db.list_meetings(cid, None, true, false, 60)?;
        let promises = db.list_promises(cid, None, None, None, false)?;
        let contacts = db.list_crm_contacts(cid)?;
        let smtp_live = crate::transports::mail_sync_svc::is_email_live_send_enabled(db, cid);
        Ok((daily_brief, weekly_digest, recap_settings, meetings, promises, contacts, smtp_live))
    });
    match res {
        Ok((daily_brief, weekly_digest, recap_settings, meetings, promises, contacts, smtp_live)) => {
            let contact_choices: Vec<_> = contacts
                .into_iter()
                .map(|c| json!({ "id": c.id, "name": c.name, "email": c.email_lower, "global_dnd": c.global_dnd }))
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "daily_brief": daily_brief,
                    "weekly_digest": weekly_digest,
                    "recap_settings": recap_settings,
                    "smtp_live": smtp_live,
                    "meetings": meetings,
                    "promises": promises,
                    "contacts": contact_choices,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_list_meetings(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<MeetingsQuery>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.read(|db| {
        db.list_meetings(cid, q.q.as_deref(), q.include_private, q.include_archived, q.limit)
    }) {
        Ok(meetings) => (StatusCode::OK, Json(json!({ "ok": true, "meetings": meetings }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_ingest_meeting(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut input): Json<IngestMeetingInput>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if input.transcript.len() > 2_000_000 {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "Transcript exceeds 2 MB safety limit");
    }
    if input.self_name.trim().is_empty() {
        input.self_name.clone_from(&session.user_email);
    }
    match st.pool.write(|db| db.ingest_meeting(cid, &input)) {
        Ok(outcome) => {
            if outcome.created {
                let notice = if outcome.detail.is_private {
                    "Ingested private meeting locally".to_owned()
                } else {
                    format!("Ingested meeting: {}", outcome.detail.title)
                };
                st.emit_for(cid, "meetings", &notice);
            }
            (StatusCode::OK, Json(json!({ "ok": true, "outcome": outcome }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_seed_demo_meetings(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
        return json_err(StatusCode::FORBIDDEN, "Demo meeting seeding is disabled in production de_prod mode");
    }
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| db.seed_demo_meetings(cid)) {
        Ok(created) => {
            st.emit_for(cid, "meetings", &format!("Loaded {created} sample meetings"));
            (StatusCode::OK, Json(json!({ "ok": true, "created": created }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_get_meeting(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.read(|db| db.get_meeting_detail(cid, id, true)) {
        Ok(detail) => (StatusCode::OK, Json(json!({ "ok": true, "meeting": detail }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ToggleBoolBody {
    value: bool,
}

async fn api_set_privacy(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ToggleBoolBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| db.set_meeting_privacy(cid, id, b.value)) {
        Ok(detail) => {
            st.emit_for(cid, "meetings", &format!("Meeting #{id} privacy set to {}", b.value));
            (StatusCode::OK, Json(json!({ "ok": true, "meeting": detail }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_set_archived(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ToggleBoolBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| db.set_meeting_archived(cid, id, b.value)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "archived": b.value }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct PromisesQuery {
    #[serde(default)]
    direction: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    meeting_id: Option<u64>,
}

async fn api_list_promises(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<PromisesQuery>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.read(|db| {
        db.list_promises(cid, q.direction.as_deref(), q.status.as_deref(), q.meeting_id, false)
    }) {
        Ok(promises) => (StatusCode::OK, Json(json!({ "ok": true, "promises": promises }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct AddPromiseBody {
    #[serde(default)]
    meeting_id: Option<u64>,
    #[serde(default)]
    contact_id: Option<u64>,
    #[serde(default = "def_dir")]
    direction: String,
    #[serde(default)]
    owner_name: String,
    text: String,
    #[serde(default)]
    due_date: String,
}
fn def_dir() -> String { "i_owe".to_owned() }

async fn api_add_promise(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AddPromiseBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.add_promise(
            cid,
            &NewPromiseInput {
                meeting_id: b.meeting_id,
                contact_id: b.contact_id,
                direction: &b.direction,
                owner_name: &b.owner_name,
                text: &b.text,
                due_date: &b.due_date,
            },
            true,
        )
    }) {
        Ok(promise) => {
            st.emit_for(cid, "meetings", "Added meeting promise");
            (StatusCode::OK, Json(json!({ "ok": true, "promise": promise }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct UpdatePromiseBody {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    snooze_until: Option<String>,
    #[serde(default)]
    due_date: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

async fn api_update_promise(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<UpdatePromiseBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.update_promise(
            cid,
            id,
            &UpdatePromisePatch {
                status: b.status.as_deref(),
                snooze_until: b.snooze_until.as_deref(),
                due_date: b.due_date.as_deref(),
                text: b.text.as_deref(),
            },
            true,
        )
    }) {
        Ok(promise) => (StatusCode::OK, Json(json!({ "ok": true, "promise": promise }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_get_recap_settings(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.read(|db| db.get_recap_settings(cid)) {
        Ok(settings) => (StatusCode::OK, Json(json!({ "ok": true, "settings": settings }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct SaveRecapSettingsBody {
    review_mode: bool,
    client_sending: bool,
    #[serde(default)]
    sender_name: String,
    #[serde(default)]
    template_text: String,
}

async fn api_save_recap_settings(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SaveRecapSettingsBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.save_recap_settings(cid, b.review_mode, b.client_sending, &b.sender_name, &b.template_text)
    }) {
        Ok(settings) => (StatusCode::OK, Json(json!({ "ok": true, "settings": settings }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

//! Opt-in `voice-blackbox` HTTP API (RAM-only ±1h diagnostic ring + 30s pre/post capture).
//!
//! - `GET  /api/v3/blackbox/status` — RAM ring telemetry (`ssd_writes_idle: 0`, `module_enabled`)
//! - `GET  /api/v3/blackbox/reports` · `POST /api/v3/blackbox/reports`
//! - `GET  /api/v3/blackbox/reports/{id}` · `PATCH /api/v3/blackbox/reports/{id}`
//! - `POST /api/v3/blackbox/reports/{id}/post-logs` — 1-shot client post-1h tail flush

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Action;
use statera_store::blackbox_store::NewBlackboxReport;

use crate::v3_api::pwa_sync_api::{pwa_and_surface_routes, require_any_workspace_role};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};
use crate::web::blackbox_ring::{RING_WINDOW_SECS, now_epoch_secs};

pub use crate::v3_api::pwa_sync_api::attach_pwa_public_routes;

pub fn blackbox_and_surface_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/blackbox/status", get(api_blackbox_status))
        .route(
            "/api/v3/blackbox/reports",
            get(api_blackbox_list_reports).post(api_blackbox_submit_report),
        )
        .route(
            "/api/v3/blackbox/reports/{id}",
            get(api_blackbox_get_report).patch(api_blackbox_triage_report),
        )
        .route(
            "/api/v3/blackbox/reports/{id}/post-logs",
            post(api_blackbox_attach_post_logs),
        )
        .merge(pwa_and_surface_routes())
        .merge(crate::v3_api::reputation_api::reputation_routes())
}

fn check_blackbox_enabled(st: &AppState, cid: u64) -> Result<bool, axum::response::Response> {
    st.pool
        .read(|db| db.is_module_enabled(cid, "voice-blackbox"))
        .map_err(|e| store_err_response(&e))
}

async fn api_blackbox_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let enabled = match check_blackbox_enabled(&st, cid) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "module_id": "voice-blackbox",
            "module_enabled": enabled,
            "ring": st.blackbox_ring.stats(),
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    #[serde(default)]
    limit: Option<usize>,
}

async fn api_blackbox_list_reports(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<ListQuery>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match check_blackbox_enabled(&st, cid) {
        Ok(true) => {}
        Ok(false) => {
            return json_err(
                StatusCode::FORBIDDEN,
                "Module 'voice-blackbox' is disabled for this company (enable it in Modules Manager)",
            );
        }
        Err(resp) => return resp,
    }
    let limit = q.limit.unwrap_or(50);
    match st.pool.read(|db| db.list_blackbox_reports(cid, limit)) {
        Ok(reports) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "reports": reports,
                "ring": st.blackbox_ring.stats(),
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct SubmitBlackboxBody {
    #[serde(default = "default_cat")]
    category: String,
    title: String,
    #[serde(default)]
    transcript: String,
    #[serde(default = "default_route")]
    route: String,
    #[serde(default)]
    viewport: Value,
    #[serde(default = "default_replay_mode")]
    replay_mode: String,
    #[serde(default)]
    replay_json: String,
    #[serde(default)]
    audio_data_url: String,
    #[serde(default)]
    pre_client_logs: Value,
}

fn default_cat() -> String {
    "bug".to_owned()
}
fn default_route() -> String {
    "overview".to_owned()
}
fn default_replay_mode() -> String {
    "rrweb".to_owned()
}

async fn api_blackbox_submit_report(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SubmitBlackboxBody>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match check_blackbox_enabled(&st, cid) {
        Ok(true) => {}
        Ok(false) => {
            return json_err(
                StatusCode::FORBIDDEN,
                "Module 'voice-blackbox' is disabled for this company",
            );
        }
        Err(resp) => return resp,
    }
    let now_epoch = now_epoch_secs();
    let pre_server = st.blackbox_ring.snapshot_pre_window(now_epoch);
    let pre_server_json = serde_json::to_string(&pre_server).unwrap_or_else(|_| "[]".to_owned());
    let pre_client_json = if b.pre_client_logs.is_array() {
        serde_json::to_string(&b.pre_client_logs).unwrap_or_else(|_| "[]".to_owned())
    } else {
        "[]".to_owned()
    };
    let viewport_json = if b.viewport.is_object() {
        serde_json::to_string(&b.viewport).unwrap_or_else(|_| "{}".to_owned())
    } else {
        "{}".to_owned()
    };
    let replay_json = if b.replay_json.trim().is_empty() {
        "[]".to_owned()
    } else {
        b.replay_json
    };
    let post_until = now_epoch.saturating_add(RING_WINDOW_SECS);
    let role_str = format!("{:?}", session.role);
    let report_id = match st.pool.write(|db| {
        db.insert_blackbox_report(&NewBlackboxReport {
            company_id: cid,
            user_email: &session.user_email,
            user_role: &role_str,
            category: &b.category,
            title: &b.title,
            transcript: &b.transcript,
            route: &b.route,
            viewport_json: &viewport_json,
            replay_mode: &b.replay_mode,
            replay_json: &replay_json,
            audio_data_url: &b.audio_data_url,
            pre_client_logs_json: &pre_client_json,
            pre_server_logs_json: &pre_server_json,
            post_window_until_epoch: post_until,
        })
    }) {
        Ok(id) => id,
        Err(e) => return store_err_response(&e),
    };
    let watcher_until = st.blackbox_ring.register_post_watcher(report_id, cid, now_epoch);
    st.emit_for(
        cid,
        "blackbox",
        &format!("Voice blackbox #{report_id} filed by {}: {}", session.user_email, b.title),
    );
    (
        StatusCode::CREATED,
        Json(json!({
            "ok": true,
            "id": report_id,
            "pre_server_log_count": pre_server.len(),
            "post_window_until_epoch": watcher_until,
        })),
    )
        .into_response()
}

async fn api_blackbox_get_report(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(report_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let live_post = st.blackbox_ring.snapshot_post_window(report_id, cid);
    if let Some(ref post_entries) = live_post
        && !post_entries.is_empty()
        && let Ok(serialized) = serde_json::to_string(post_entries)
    {
        let _ = st
            .pool
            .write(|db| db.update_blackbox_post_logs(cid, report_id, None, Some(&serialized)));
    }
    match st.pool.read(|db| db.get_blackbox_report(cid, report_id)) {
        Ok(Some(mut detail)) => {
            if let Some(post_entries) = live_post
                && !post_entries.is_empty()
            {
                detail.post_server_logs = json!(post_entries);
            }
            (StatusCode::OK, Json(json!({ "ok": true, "report": detail }))).into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Blackbox report not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct PostClientLogsBody {
    post_client_logs: Value,
}

async fn api_blackbox_attach_post_logs(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(report_id): AxumPath<u64>,
    Json(b): Json<PostClientLogsBody>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let client_json = if b.post_client_logs.is_array() {
        serde_json::to_string(&b.post_client_logs).unwrap_or_else(|_| "[]".to_owned())
    } else {
        return json_err(StatusCode::BAD_REQUEST, "post_client_logs must be a JSON array");
    };
    let server_post_json = st
        .blackbox_ring
        .snapshot_post_window(report_id, cid)
        .and_then(|v| serde_json::to_string(&v).ok());
    match st.pool.write(|db| {
        db.update_blackbox_post_logs(cid, report_id, Some(&client_json), server_post_json.as_deref())
    }) {
        Ok(true) => (StatusCode::OK, Json(json!({ "ok": true, "id": report_id }))).into_response(),
        Ok(false) => json_err(StatusCode::NOT_FOUND, "Blackbox report not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct TriageBody {
    status: String,
}

async fn api_blackbox_triage_report(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(report_id): AxumPath<u64>,
    Json(b): Json<TriageBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.update_blackbox_status(cid, report_id, &b.status)) {
        Ok(true) => {
            st.emit_for(cid, "blackbox", &format!("Blackbox #{report_id} -> {}", b.status));
            (StatusCode::OK, Json(json!({ "ok": true, "id": report_id, "status": b.status })))
                .into_response()
        }
        Ok(false) => json_err(StatusCode::NOT_FOUND, "Blackbox report not found"),
        Err(e) => store_err_response(&e),
    }
}

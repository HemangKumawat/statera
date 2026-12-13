//! Phase 17 HTTP REST API:
//! - Opt-in `postiz-social-autopilot` (`/api/v3/social-autopilot/*`)
//! - Opt-in `venue-edge-ops` (`/api/v3/edge/*`)

#[path = "ngo_api.rs"]
pub mod ngo_api;
#[path = "ngo_ops_api.rs"]
pub mod ngo_ops_api;
#[path = "ota_api.rs"]
pub mod ota_api;
#[path = "phase18_api.rs"]
pub mod phase18_api;
#[path = "staff_diag_api.rs"]
pub mod staff_diag_api;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_store::edge_ops_store::{
    IngestCameraEventInput, LogCameraViewingInput, UpsertCameraInput, UpsertWifiNodeInput,
};
use statera_store::social_autopilot_store::{
    SyncSocialCommentInput, UpsertChannelInput, UpsertComplaintInput, UpsertPostInput,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

pub fn phase17_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/social-autopilot/overview", get(api_social_overview))
        .route("/api/v3/social-autopilot/channels", post(api_social_upsert_channel))
        .route("/api/v3/social-autopilot/posts", post(api_social_upsert_post))
        .route("/api/v3/social-autopilot/posts/{id}/approve", post(api_social_approve_post))
        .route("/api/v3/social-autopilot/posts/{id}/publish", post(api_social_publish_post))
        .route("/api/v3/social-autopilot/sync-comment", post(api_social_sync_comment))
        .route("/api/v3/social-autopilot/complaints", post(api_social_upsert_complaint))
        .route("/api/v3/edge/overview", get(api_edge_overview))
        .route("/api/v3/edge/cameras", post(api_edge_upsert_camera))
        .route("/api/v3/edge/cameras/events", post(api_edge_camera_event))
        .route("/api/v3/edge/cameras/viewing-log", post(api_edge_camera_viewing))
        .route("/api/v3/edge/wifi/nodes", post(api_edge_upsert_wifi))
        .route("/api/v3/edge/wifi/evidence/{node_id}", get(api_edge_wifi_evidence))
        .merge(phase18_api::phase18_routes())
        .merge(ngo_api::ngo_routes())
        .merge(staff_diag_api::phase19_staff_diag_routes())
        .merge(ota_api::phase20_ota_routes())
}

fn require_mod(st: &AppState, cid: u64, mod_id: &str) -> Result<(), axum::response::Response> {
    match st.pool.read(|db| db.is_module_enabled(cid, mod_id)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            format!("Module '{mod_id}' is disabled for this company (enable it in Modules Manager)"),
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

#[derive(Debug, Deserialize)]
struct VenueQuery {
    #[serde(default)]
    venue: Option<String>,
}

async fn api_social_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<VenueQuery>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    match st.pool.read(|db| db.social_autopilot_overview(cid, q.venue.as_deref())) {
        Ok(overview) => (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_social_upsert_channel(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertChannelInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    match st.pool.write(|db| db.upsert_social_channel(cid, &inp)) {
        Ok(id) => {
            st.emit_for(cid, "social_autopilot", &format!("Updated social channel #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "channel_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_social_upsert_post(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertPostInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    match st.pool.write(|db| db.upsert_social_post(cid, &inp)) {
        Ok((id, fp)) => {
            st.emit_for(cid, "social_autopilot", &format!("Drafted social post #{id}"));
            (StatusCode::CREATED, Json(json!({ "ok": true, "post_id": id, "content_fingerprint": fp }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ApproveBody {
    content_fingerprint: String,
}

async fn api_social_approve_post(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<ApproveBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    let approver = session.user_email;
    match st.pool.write(|db| db.approve_social_post(cid, id, &b.content_fingerprint, &approver)) {
        Ok(status) => {
            st.emit_for(cid, "social_autopilot", &format!("Approved social post #{id} -> {status}"));
            (StatusCode::OK, Json(json!({ "ok": true, "post_id": id, "status": status }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct PublishBody {
    #[serde(default)]
    external_post_url: String,
    #[serde(default)]
    reach_count: Option<i64>,
    #[serde(default)]
    likes_count: Option<i64>,
    #[serde(default)]
    comments_count: Option<i64>,
}

async fn api_social_publish_post(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<PublishBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    match st.pool.write(|db| {
        db.publish_autopilot_post(cid, id, &b.external_post_url, b.reach_count, b.likes_count, b.comments_count)
    }) {
        Ok(()) => {
            st.emit_for(cid, "social_autopilot", &format!("Published social post #{id}"));
            st.emit_for(cid, "marketing", &format!("Synced reach from post #{id} to Web Presence Hub"));
            (StatusCode::OK, Json(json!({ "ok": true, "post_id": id, "status": "published" }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_social_sync_comment(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<SyncSocialCommentInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    match st.pool.write(|db| db.sync_social_comment_to_sentiment(cid, &inp)) {
        Ok((review_id, complaint_id)) => {
            st.emit_for(cid, "marketing", &format!("Synced social comment to Sentiment Radar #{review_id}"));
            st.emit_for(cid, "social_autopilot", &format!("Social sentiment sync review #{review_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "review_id": review_id, "complaint_id": complaint_id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_social_upsert_complaint(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertComplaintInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "postiz-social-autopilot") { return r; }
    match st.pool.write(|db| db.upsert_guest_complaint(cid, &inp)) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "complaint_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<VenueQuery>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.read(|db| db.edge_ops_overview(cid, q.venue.as_deref())) {
        Ok(overview) => (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_upsert_camera(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertCameraInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| db.upsert_edge_camera(cid, &inp)) {
        Ok(id) => {
            st.emit_for(cid, "edge_ops", &format!("Updated local DSGVO camera #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "camera_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_camera_event(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<IngestCameraEventInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| db.ingest_edge_camera_event(cid, &inp)) {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "ok": true, "event_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_camera_viewing(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut inp): Json<LogCameraViewingInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    if inp.viewer_email.trim().is_empty() {
        inp.viewer_email.clone_from(&session.user_email);
    }
    match st.pool.write(|db| db.log_edge_camera_viewing(cid, &inp)) {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "ok": true, "viewing_log_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_upsert_wifi(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertWifiNodeInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| db.upsert_edge_wifi_node(cid, &inp)) {
        Ok(id) => {
            st.emit_for(cid, "edge_ops", &format!("Updated venue Wi-Fi node #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "wifi_node_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_wifi_evidence(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(node_id): AxumPath<i64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.read(|db| db.build_wifi_abmahnung_evidence_pack(cid, node_id)) {
        Ok(pack) => (StatusCode::OK, Json(json!({ "ok": true, "evidence_pack": pack }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

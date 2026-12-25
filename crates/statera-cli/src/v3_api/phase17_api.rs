//! Phase 17 HTTP REST API:
//! - Opt-in `social-autopilot` (`/api/v3/social-autopilot/*`)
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
use statera_core::banking::{Action, Role};
use statera_store::edge_ops_store::{
    IngestCameraEventInput, LogCameraViewingInput, UpsertCameraInput, UpsertWifiNodeInput,
};
use statera_store::social_autopilot_store::{
    SyncSocialCommentInput, UpsertChannelInput, UpsertComplaintInput, UpsertPostInput,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, check_venue_store, enforce_cedar, enforce_venue_access, json_err, store_err_response};

pub fn phase17_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/social-autopilot/overview", get(api_social_overview))
        .route("/api/v3/social-autopilot/channels", post(api_social_upsert_channel))
        .route("/api/v3/social-autopilot/posts", post(api_social_upsert_post))
        .route("/api/v3/social-autopilot/posts/{id}/approve", post(api_social_approve_post))
        .route("/api/v3/social-autopilot/posts/{id}/publish", post(api_social_publish_post))
        .route("/api/v3/social-autopilot/sync-comment", post(api_social_sync_comment))
        .route("/api/v3/social-autopilot/complaints", post(api_social_upsert_complaint))
        .route("/api/v3/social-autopilot/media", post(super::social_media_api::api_social_upload_media))
        .route("/api/v3/social-autopilot/media/{id}", get(super::social_media_api::api_social_get_media))
        .route("/api/v3/social-autopilot/bridge", post(super::social_media_api::api_social_connect_bridge))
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

fn deny_external_fiscal(session: &statera_store::auth::AuthenticatedSession, area: &str) -> Result<(), axum::response::Response> {
    if matches!(session.role, statera_core::banking::Role::Betriebspruefer | statera_core::banking::Role::TaxAdvisor) {
        return Err(json_err(StatusCode::FORBIDDEN, format!("External fiscal role '{}' cannot access {area}", session.role.as_str())));
    }
    Ok(())
}

async fn api_social_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<VenueQuery>,
) -> impl IntoResponse {
    if let Err(r) = deny_external_fiscal(&session, "Social Autopilot") { return r; }
    if let Err(r) = enforce_cedar(&session, Action::ExportPii, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    let req_venue = q.venue.as_deref().map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"));
    if let Some(v) = req_venue && let Err(r) = enforce_venue_access(&session, v) { return r; }
    let allowed = session.allowed_venues;
    match st.pool.read(|db| db.social_autopilot_overview(cid, req_venue)) {
        Ok(mut overview) => {
            if !allowed.is_empty() {
                let vok = |v: &str| !v.trim().is_empty() && allowed.iter().any(|a| a.eq_ignore_ascii_case(v.trim()));
                overview.channels.retain(|c| vok(&c.venue_name));
                overview.posts.retain(|p| vok(&p.venue_name));
                overview.complaints.retain(|c| vok(&c.venue_name));
                overview.stale_channels_48h = overview.channels.iter().filter(|c| c.stale_48h).map(|c| format!("{} ({})", c.handle, c.platform)).collect();
                let mut themes: std::collections::BTreeMap<String, (usize, usize)> = std::collections::BTreeMap::new();
                for c in &overview.complaints {
                    let e = themes.entry(c.theme_tag.clone()).or_insert((0, 0));
                    e.0 += 1;
                    if c.guest_satisfied != "yes" && c.guest_satisfied != "resolved" { e.1 += 1; }
                }
                overview.repeat_complaint_themes = themes.into_iter().map(|(theme_tag, (count, open_count))| statera_store::social_autopilot_store::ThemeCount { theme_tag, count, open_count }).collect();
                overview.awaiting_approval_count = overview.posts.iter().filter(|p| p.status == "draft" || p.status == "in_review").count();
                overview.scheduled_count = overview.posts.iter().filter(|p| p.status == "scheduled" || p.status == "approved").count();
                overview.published_count = overview.posts.iter().filter(|p| p.status == "published").count();
                overview.total_post_reach = overview.posts.iter().filter_map(|p| p.reach_count).fold(0_i64, i64::saturating_add);
            }
            (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_social_upsert_channel(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertChannelInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = enforce_venue_access(&session, &inp.venue_name) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty()
            && let Some(existing_v) = db.find_social_channel_venue_by_handle(cid, &inp.platform, &inp.handle)?
        {
            check_venue_store(&session, &existing_v)?;
        }
        db.upsert_social_channel(cid, &inp)
    }) {
        Ok(id) => {
            st.emit_for_venue(cid, &inp.venue_name, "social_autopilot", &format!("Updated social channel #{id}"));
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
    if let Err(r) = enforce_venue_access(&session, &inp.venue_name) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            if let Some(pid) = inp.id {
                let cur_v = db.get_social_post_venue(cid, pid)?;
                check_venue_store(&session, &cur_v)?;
            }
            let ch_v = db.get_social_channel_venue(cid, inp.channel_id)?;
            check_venue_store(&session, &ch_v)?;
        }
        db.upsert_social_post(cid, &inp)
    }) {
        Ok((id, fp)) => {
            st.emit_for_venue(cid, &inp.venue_name, "social_autopilot", &format!("Drafted social post #{id}"));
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
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    let approver = session.user_email.clone();
    match st.pool.write(|db| {
        let venue = db.get_social_post_venue(cid, id)?;
        if !session.allowed_venues.is_empty() { check_venue_store(&session, &venue)?; }
        Ok((venue, db.approve_social_post(cid, id, &b.content_fingerprint, &approver)?))
    }) {
        Ok((venue, status)) => {
            st.emit_for_venue(cid, &venue, "social_autopilot", &format!("Approved social post #{id} -> {status}"));
            (StatusCode::OK, Json(json!({ "ok": true, "post_id": id, "status": status }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct PublishBody {
    #[serde(default)] external_post_url: String,
    #[serde(default)] reach_count: Option<i64>,
    #[serde(default)] likes_count: Option<i64>,
    #[serde(default)] comments_count: Option<i64>,
}

async fn api_social_publish_post(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<i64>, Json(b): Json<PublishBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    let mut final_url = b.external_post_url.trim().to_owned();
    let allowed = session.allowed_venues.clone();
    let claimed_live = final_url.is_empty();
    let mut dispatch_mode = "manual_confirmed";
    if claimed_live {
        let (post, prev_status) = match st.pool.write(|db| {
            db.claim_autopilot_post_publishing_scoped(cid, id, &allowed, true)
        }) {
            Ok(pair) => pair,
            Err(e) => return store_err_response(&e),
        };
        let vault_dir = crate::v2_api::vault_dir_for_db(&st.db_path);
        let social_key = statera_store::connectors_store::read_connector_secret_0600(&vault_dir, cid, "social-bridge");
        let social_row = st.pool.read(|db| db.list_service_connectors_status(cid)).ok()
            .and_then(|list| list.into_iter().find(|s| s.installed && s.manifest.slug == "social-bridge"));
        let social_cfg = social_row.as_ref().and_then(|s| serde_json::from_str::<serde_json::Value>(&s.config_public_json).ok());
        let social_ep = social_cfg.as_ref()
            .and_then(|v| v["endpoint_url"].as_str().or_else(|| v["target"].as_str()).map(ToOwned::to_owned))
            .filter(|u| !u.trim().is_empty())
            .or_else(|| social_row.as_ref().and_then(|s| (!s.manifest.endpoint_url.is_empty()).then(|| s.manifest.endpoint_url.clone())));
        let (Some(api_key), Some(ep)) = (social_key.filter(|k| !k.is_empty()), social_ep) else {
            if let Err(re) = st.pool.write(|db| db.revert_autopilot_post_publishing(cid, id, &prev_status)) {
                eprintln!("[statera][social] failed to revert publishing claim for post #{id}: {re}");
                st.emit_for_venue(cid, &post.venue_name, "social_autopilot", &format!("Alert: failed to release publishing lock on post #{id}"));
            }
            return json_err(StatusCode::FAILED_DEPENDENCY, "No live social publisher bridge is connected yet. Connect a social bridge in Settings, or provide the live external_post_url after posting manually.");
        };
        let (client, parsed_url) = match crate::egress::pqc_client_for_url(&ep, crate::egress::EgressPolicy::ConnectorOrLocal, std::time::Duration::from_secs(20)).await {
            Ok(pair) => pair,
            Err(e) => {
                if let Err(re) = st.pool.write(|db| db.revert_autopilot_post_publishing(cid, id, &prev_status)) {
                    eprintln!("[statera][social] failed to revert publishing claim for post #{id}: {re}");
                    st.emit_for_venue(cid, &post.venue_name, "social_autopilot", &format!("Alert: failed to release publishing lock on post #{id}"));
                }
                return json_err(StatusCode::BAD_GATEWAY, format!("Social publisher bridge egress rejected: {e}"));
            }
        };
        let integration_id = social_cfg.as_ref().and_then(|v| v["integration_id"].as_str().map(ToOwned::to_owned)).unwrap_or_else(|| post.platform.clone());
        let media_arr: Vec<serde_json::Value> = if post.media_ref.trim().is_empty() { Vec::new() } else { vec![json!({ "path": post.media_ref.trim() })] };
        let mut resp = match client.post(parsed_url).header("Authorization", api_key)
            .json(&json!({
                "type": "now", "date": chrono::Utc::now().to_rfc3339(), "shortLink": false, "tags": [],
                "posts": [{ "integration": { "id": integration_id }, "value": [{ "content": post.copy_text, "image": media_arr }], "settings": { "__type": post.platform } }]
            })).send().await
        {
            Ok(r) => r,
            Err(e) => {
                if let Err(re) = st.pool.write(|db| db.revert_autopilot_post_publishing(cid, id, &prev_status)) {
                    eprintln!("[statera][social] failed to revert publishing claim for post #{id}: {re}");
                    st.emit_for_venue(cid, &post.venue_name, "social_autopilot", &format!("Alert: failed to release publishing lock on post #{id}"));
                }
                return json_err(StatusCode::BAD_GATEWAY, format!("Social publisher bridge publish request failed: {e}"));
            }
        };
        let status = resp.status();
        let mut body_buf = Vec::new();
        while let Ok(Some(chunk)) = resp.chunk().await {
            let take = (64 * 1024_usize).saturating_sub(body_buf.len());
            if take == 0 { break; }
            body_buf.extend_from_slice(&chunk[..chunk.len().min(take)]);
        }
        let txt = String::from_utf8_lossy(&body_buf).into_owned();
        if !status.is_success() {
            if let Err(re) = st.pool.write(|db| db.revert_autopilot_post_publishing(cid, id, &prev_status)) {
                eprintln!("[statera][social] failed to revert publishing claim for post #{id}: {re}");
                st.emit_for_venue(cid, &post.venue_name, "social_autopilot", &format!("Alert: failed to release publishing lock on post #{id}"));
            }
            let snippet: String = txt.chars().take(256).collect();
            return json_err(StatusCode::BAD_GATEWAY, format!("Social publisher bridge rejected publish (HTTP {status}): {snippet}"));
        }
        let parsed_url_opt = serde_json::from_str::<serde_json::Value>(&txt).ok().and_then(|v| {
            let obj = v.as_array().and_then(|a| a.first()).unwrap_or(&v);
            obj.get("releaseURL")
                .or_else(|| obj.get("url"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
                .map(ToOwned::to_owned)
        });
        final_url = parsed_url_opt.unwrap_or_default();
        dispatch_mode = "social_bridge_live";
    }

    match st.pool.write(|db| {
        db.publish_autopilot_post_scoped(cid, id, &final_url, b.reach_count, b.likes_count, b.comments_count, &allowed, claimed_live)
    }) {
        Ok((venue, was_pub)) => {
            if !claimed_live && was_pub { dispatch_mode = "metrics_sync"; }
            if venue.trim().is_empty() {
                st.emit_for(cid, "social_autopilot", &format!("Published social post #{id} ({dispatch_mode})"));
                st.emit_for(cid, "marketing", &format!("Synced reach from post #{id} to Web Presence Hub"));
            } else {
                st.emit_for_venue(cid, &venue, "social_autopilot", &format!("Published social post #{id} ({dispatch_mode})"));
                st.emit_for_venue(cid, &venue, "marketing", &format!("Synced reach from post #{id} to Web Presence Hub"));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "post_id": id, "status": "published", "dispatch_mode": dispatch_mode, "external_post_url": final_url }))).into_response()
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
    if let Err(r) = enforce_venue_access(&session, &inp.venue_name) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    let allowed = session.allowed_venues;
    match st.pool.write(|db| db.sync_social_comment_to_sentiment_scoped(cid, &inp, &allowed)) {
        Ok((review_id, complaint_id)) => {
            st.emit_for_venue(cid, &inp.venue_name, "marketing", &format!("Synced social comment to Sentiment Radar #{review_id}"));
            st.emit_for_venue(cid, &inp.venue_name, "social_autopilot", &format!("Social sentiment sync review #{review_id}"));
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
    if let Err(r) = require_mod(&st, cid, "social-autopilot") { return r; }
    if !session.allowed_venues.is_empty() && let Err(r) = enforce_venue_access(&session, &inp.venue_name) { return r; }
    match st.pool.write(|db| {
        if let Some(rid) = inp.linked_review_id {
            let rid_u = u64::try_from(rid).map_err(|_| statera_store::db::StoreError::NotFound(format!("review #{rid}")))?;
            let rev_venue = db.get_sentiment_review_venue(cid, rid_u)?;
            if !session.allowed_venues.is_empty() {
                check_venue_store(&session, &rev_venue)?;
            }
        }
        if !session.allowed_venues.is_empty()
            && let Some(id) = inp.id
        {
            let cur_venue = db.get_guest_complaint_venue(cid, id)?;
            check_venue_store(&session, &cur_venue)?;
        }
        db.upsert_guest_complaint(cid, &inp)
    }) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "complaint_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<VenueQuery>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::Technician) {
        return json_err(StatusCode::FORBIDDEN, "Edge Ops requires Owner, Manager, or Technician role");
    }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    let req_venue = q.venue.as_deref().map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"));
    if let Some(v) = req_venue && let Err(r) = enforce_venue_access(&session, v) { return r; }
    let allowed = session.allowed_venues;
    match st.pool.read(|db| db.edge_ops_overview(cid, req_venue)) {
        Ok(mut overview) => {
            if !allowed.is_empty() {
                let vok = |v: &str| !v.trim().is_empty() && allowed.iter().any(|a| a.eq_ignore_ascii_case(v.trim()));
                overview.cameras.retain(|c| vok(&c.venue_name));
                let cam_ids: std::collections::HashSet<i64> = overview.cameras.iter().map(|c| c.id).collect();
                overview.camera_events.retain(|e| cam_ids.contains(&e.camera_id));
                overview.viewing_log.retain(|v| cam_ids.contains(&v.camera_id));
                overview.wifi_nodes.retain(|w| vok(&w.venue_name));
                let node_ids: std::collections::HashSet<i64> = overview.wifi_nodes.iter().map(|w| w.id).collect();
                overview.wifi_alerts.retain(|a| node_ids.contains(&a.node_id));
                overview.dsgvo_blocked_cameras = overview.cameras.iter().filter(|c| c.status == "blocked_dsgvo").count();
                overview.dsgvo_compliant_cameras = overview.cameras.len().saturating_sub(overview.dsgvo_blocked_cameras);
                overview.wifi_online_nodes = overview.wifi_nodes.iter().filter(|w| w.status == "online").count();
                overview.wifi_total_active_clients = overview.wifi_nodes.iter().map(|w| w.active_clients).fold(0_i64, i64::saturating_add);
                overview.open_wifi_alerts = overview.wifi_alerts.iter().filter(|a| !a.resolved).count();
            }
            (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_upsert_camera(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertCameraInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = enforce_venue_access(&session, &inp.venue_name) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| db.upsert_edge_camera(cid, &inp)) {
        Ok(id) => {
            st.emit_for_venue(cid, &inp.venue_name, "edge_ops", &format!("Updated local DSGVO camera #{id}"));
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
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_edge_camera_venue(cid, inp.camera_id)?;
            check_venue_store(&session, &venue)?;
        }
        db.ingest_edge_camera_event(cid, &inp)
    }) {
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
    inp.viewer_email.clone_from(&session.user_email);
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_edge_camera_venue(cid, inp.camera_id)?;
            check_venue_store(&session, &venue)?;
        }
        db.log_edge_camera_viewing(cid, &inp)
    }) {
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
    if let Err(r) = enforce_venue_access(&session, &inp.venue_name) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| db.upsert_edge_wifi_node(cid, &inp)) {
        Ok(id) => {
            st.emit_for_venue(cid, &inp.venue_name, "edge_ops", &format!("Updated venue Wi-Fi node #{id}"));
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
    if !matches!(session.role, Role::Owner | Role::Manager | Role::Technician) {
        return json_err(StatusCode::FORBIDDEN, "Edge Ops Wi-Fi evidence requires Owner, Manager, or Technician role");
    }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.read(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_edge_wifi_node_venue(cid, node_id)?;
            check_venue_store(&session, &venue)?;
        }
        db.build_wifi_abmahnung_evidence_pack(cid, node_id)
    }) {
        Ok(pack) => (StatusCode::OK, Json(json!({ "ok": true, "evidence_pack": pack }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

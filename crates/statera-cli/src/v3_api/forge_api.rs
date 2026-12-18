//! HTTP REST v3 API for the opt-in `statera-forge` maintainer control plane plugin.
//!
//! Strictly gated by `is_module_enabled(company_id, "statera-forge")` (`403 FORBIDDEN` when
//! disabled so ordinary businesses never see maintainer surfaces) + Owner/Manager Cedar RBAC.

use axum::Json;
use axum::Router;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::forge_control::{ForgeChannel, ForgeReleaseGate};
use statera_store::forge_store::{NewForgeRoadmapInput, StageForgeReleaseInput};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

pub fn forge_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/forge/overview", get(api_forge_overview))
        .route("/api/v3/forge/roadmap", post(api_forge_create_roadmap))
        .route("/api/v3/forge/roadmap/{id}/status", post(api_forge_roadmap_status))
        .route("/api/v3/forge/promote-blackbox/{id}", post(api_forge_promote_blackbox))
        .route("/api/v3/forge/releases", post(api_forge_stage_release))
        .route("/api/v3/forge/releases/{id}/canary-pass", post(api_forge_canary_pass))
        .route("/api/v3/forge/releases/{id}/promote", post(api_forge_promote_release))
}

fn require_forge_enabled(
    st: &AppState,
    cid: u64,
) -> Result<(), axum::response::Response> {
    match st.pool.read(|db| db.is_module_enabled(cid, "statera-forge")) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'statera-forge' is disabled for this workspace (enable it in App Store)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn require_forge_admin(
    session: &statera_store::auth::AuthenticatedSession,
) -> Result<(), axum::response::Response> {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Statera Forge requires Owner or Manager role",
        ));
    }
    deny_venue_scoped(session, "Statera Forge control plane")
}

async fn api_forge_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) {
        return r;
    }
    if let Err(r) = require_forge_admin(&session) {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    match st.pool.read(|db| db.forge_overview(cid)) {
        Ok(ov) => (StatusCode::OK, Json(json!({ "ok": true, "forge": ov }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_forge_create_roadmap(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<NewForgeRoadmapInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = require_forge_admin(&session) {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    let actor = session.user_email;
    match st
        .pool
        .write(|db| db.create_forge_roadmap_item(cid, &actor, &inp, "manual", ""))
    {
        Ok(item) => {
            st.emit_for(cid, "forge", &format!("Created roadmap item '{}'", item.title));
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct RoadmapStatusBody {
    status: String,
}

async fn api_forge_roadmap_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<RoadmapStatusBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = require_forge_admin(&session) {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    let actor = session.user_email;
    match st
        .pool
        .write(|db| db.update_forge_roadmap_status(cid, &actor, id, &b.status))
    {
        Ok(item) => {
            st.emit_for(cid, "forge", &format!("Roadmap #{id} -> {}", item.status));
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_forge_promote_blackbox(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(report_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = require_forge_admin(&session) {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    let actor = session.user_email;
    match st
        .pool
        .write(|db| db.promote_blackbox_to_forge_roadmap(cid, &actor, report_id))
    {
        Ok((item, created)) => {
            st.emit_for(cid, "forge", &format!("Promoted Blackbox #{report_id} to roadmap"));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "created": created, "item": item })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_forge_stage_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<StageForgeReleaseInput>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session)
    {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    let actor = session.user_email;
    match st.pool.write(|db| db.stage_forge_release(cid, &actor, &inp)) {
        Ok(rel) => {
            st.emit_for(cid, "forge", &format!("Staged release {} (seq {})", rel.version, rel.release_seq));
            (StatusCode::OK, Json(json!({ "ok": true, "release": rel }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_forge_canary_pass(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session)
    {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    let actor = session.user_email;
    match st.pool.write(|db| db.mark_forge_canary_passed(cid, &actor, id)) {
        Ok(rel) => {
            st.emit_for(cid, "forge", &format!("Canary soak passed for {}", rel.version));
            (StatusCode::OK, Json(json!({ "ok": true, "release": rel }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct PromoteReleaseBody {
    target_channel: String,
}

async fn api_forge_promote_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<PromoteReleaseBody>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session)
    {
        return r;
    }
    let cid = session.active_company_id;
    if let Err(r) = require_forge_enabled(&st, cid) {
        return r;
    }
    let ch = ForgeChannel::parse(&b.target_channel);
    let actor = session.user_email;
    match st.pool.write(|db| db.promote_forge_release(cid, &actor, id, ch)) {
        Ok((rel, decision)) => {
            if decision != ForgeReleaseGate::AllowPromotion {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "ok": false, "decision": decision, "release": rel })),
                )
                    .into_response();
            }
            st.emit_for(
                cid,
                "forge",
                &format!("Promoted {} to {}", rel.version, rel.channel),
            );
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "decision": decision, "release": rel })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

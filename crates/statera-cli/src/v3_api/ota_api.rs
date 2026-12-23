//! Phase 20 (`v0.8.0`) HTTP REST API for PQC-Signed OTA Updates & A/B Rollback:
//! - `GET  /api/v3/ota/overview`
//! - `POST /api/v3/ota/policy`
//! - `POST /api/v3/ota/releases/stage`
//! - `POST /api/v3/ota/releases/{id}/evaluate`
//! - `POST /api/v3/ota/releases/{id}/apply`
//! - `POST /api/v3/ota/releases/{id}/rollback`
//! - `POST /api/v3/ota/fleet/nodes`
//! - `GET  /api/v3/ota/export-runner`

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Role;
use statera_core::ota_update::render_ota_runner_bundle;
use statera_store::ota_store::{
    StageOtaReleaseInput, UpdateOtaPolicyInput, UpsertOtaFleetNodeInput,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

pub fn phase20_ota_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/ota/overview", get(api_ota_overview))
        .route("/api/v3/ota/policy", post(api_ota_update_policy))
        .route("/api/v3/ota/releases/stage", post(api_ota_stage_release))
        .route("/api/v3/ota/releases/{id}/evaluate", post(api_ota_evaluate_release))
        .route("/api/v3/ota/releases/{id}/apply", post(api_ota_apply_release))
        .route("/api/v3/ota/releases/{id}/rollback", post(api_ota_rollback_release))
        .route("/api/v3/ota/fleet/nodes", post(api_ota_upsert_fleet_node))
        .route("/api/v3/ota/export-runner", get(api_ota_export_runner))
}

fn require_ops_role(role: Role, write: bool) -> Result<(), axum::response::Response> {
    let ok = if write {
        role == Role::Owner
    } else {
        matches!(role, Role::Owner | Role::Manager | Role::Technician | Role::LabTechnician)
    };
    if ok {
        Ok(())
    } else {
        Err(json_err(
            StatusCode::FORBIDDEN,
            "OTA patch mutations require Owner role (read-only for Manager/Technician)",
        ))
    }
}

async fn api_ota_overview(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(r) = require_ops_role(session.role, false) { return r; }
    if let Err(r) = crate::web::auth::deny_venue_scoped(&session, "host OTA overview") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.ota_overview(cid)) {
        Ok(ov) => (StatusCode::OK, Json(json!({ "ok": true, "ota": ov }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct UpdateOtaPolicyBody {
    #[serde(flatten)]
    policy: UpdateOtaPolicyInput,
    #[serde(default)]
    stepup_token: String,
}

async fn api_ota_update_policy(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpdateOtaPolicyBody>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session) {
        return r;
    }
    let feed = b.policy.release_feed_url.trim();
    if !feed.is_empty()
        && let Err(msg) = crate::egress::validate_egress_url(feed, crate::egress::EgressPolicy::PublicHttps)
    {
        return json_err(StatusCode::BAD_REQUEST, format!("Invalid OTA release_feed_url: {msg}"));
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let ph = statera_pqc::sha3_256_hex(
        format!(
            "ota_policy|{cid}|{}|{}|{}|{feed}|{}|{}|{}|{}|{}",
            b.policy.channel.trim(),
            b.policy.update_hold,
            b.policy.rollout_ring,
            b.policy.auto_apply_security,
            b.policy.auto_apply_kev_immediately,
            b.policy.maintenance_window_start.trim(),
            b.policy.maintenance_window_end.trim(),
            b.policy.health_watchdog_sec
        )
        .as_bytes(),
    );
    match st.pool.write(|db| {
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "ota_policy", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden(
                "Valid step-up verification token required for OTA policy update".to_owned(),
            ));
        }
        db.upsert_ota_policy(cid, &b.policy)
    }) {
        Ok(pol) => {
            st.emit_for(cid, "security", &format!("Updated OTA update policy (channel={}, hold={})", pol.channel.as_str(), pol.update_hold));
            (StatusCode::OK, Json(json!({ "ok": true, "policy": pol }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ota_stage_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut inp): Json<StageOtaReleaseInput>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session) {
        return r;
    }
    let is_de_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    if is_de_prod {
        inp.sign_with_local_key = false;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.stage_ota_release_for_mode(cid, &inp, is_de_prod)) {
        Ok((id, sig_ok)) => (StatusCode::CREATED, Json(json!({ "ok": true, "release_id": id, "sig_verified": sig_ok }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct EvalApplyBody {
    #[serde(default)]
    owner_override: bool,
    #[serde(default)]
    pre_backup_verified: Option<bool>,
    #[serde(default)]
    simulate_health_failure: bool,
    #[serde(default)]
    stepup_token: String,
}

async fn api_ota_evaluate_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<EvalApplyBody>,
) -> impl IntoResponse {
    if let Err(r) = require_ops_role(session.role, false) { return r; }
    if let Err(r) = crate::web::auth::deny_venue_scoped(&session, "host OTA gate evaluation") { return r; }
    let cid = session.active_company_id;
    let is_de_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    match st.pool.read(|db| db.evaluate_ota_release_for_mode(cid, id, b.pre_backup_verified.unwrap_or(false), b.owner_override, is_de_prod)) {
        Ok(ev) => (StatusCode::OK, Json(json!({ "ok": true, "evaluation": ev }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_ota_apply_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<EvalApplyBody>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session) {
        return r;
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let is_de_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    if is_de_prod && b.simulate_health_failure {
        return json_err(StatusCode::FORBIDDEN, "simulate_health_failure is forbidden in de_prod");
    }
    let pre_ack = b.pre_backup_verified.unwrap_or(false);
    let ph = statera_pqc::sha3_256_hex(format!("ota_apply|{cid}|{id}|{pre_ack}|{}", b.owner_override).as_bytes());
    match st.pool.write(|db| {
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "ota_apply", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden(
                "Valid step-up verification token required for OTA apply".to_owned(),
            ));
        }
        db.apply_ota_release_for_mode(cid, id, &actor, b.owner_override, pre_ack, b.simulate_health_failure, is_de_prod)
    }) {
        Ok(res) => {
            st.emit_for(cid, "security", &format!("Recorded OTA release #{id} ({}) in audit ledger -> {:?} (host runner required to swap binary)", res.version, res.gate_decision));
            (StatusCode::OK, Json(json!({ "ok": true, "host_binary_swapped": false, "audit_ledger_staged": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct RollbackBody {
    #[serde(default)]
    reason: String,
    #[serde(default)]
    stepup_token: String,
}

async fn api_ota_rollback_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<RollbackBody>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session) {
        return r;
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let reason = if b.reason.trim().is_empty() { "Owner triggered instant A/B rollback" } else { b.reason.trim() };
    let ph = statera_pqc::sha3_256_hex(format!("ota_rollback|{cid}|{id}").as_bytes());
    match st.pool.write(|db| {
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "ota_rollback", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden(
                "Valid step-up verification token required for OTA rollback".to_owned(),
            ));
        }
        db.manual_rollback_ota(cid, id, &actor, reason)
    }) {
        Ok(slot) => {
            st.emit_for(cid, "security", &format!("Recorded OTA rollback intent #{id} targeting {slot} (host runner required to swap binary)"));
            (StatusCode::OK, Json(json!({ "ok": true, "host_binary_swapped": false, "active_slot": slot }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ota_upsert_fleet_node(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertOtaFleetNodeInput>,
) -> impl IntoResponse {
    if let Err(r) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session) {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_ota_fleet_node(cid, &inp)) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "node_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_ota_export_runner(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(r) = require_ops_role(session.role, false) { return r; }
    if let Err(r) = crate::web::auth::deny_venue_scoped(&session, "host OTA runner export") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.get_ota_policy(cid)) {
        Ok(p) => {
            let script = render_ota_runner_bundle(
                p.channel,
                &p.maintenance_window_start,
                &p.maintenance_window_end,
                p.health_watchdog_sec,
                &p.release_feed_url,
            );
            (StatusCode::OK, Json(json!({ "ok": true, "channel": p.channel, "runner_script": script }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

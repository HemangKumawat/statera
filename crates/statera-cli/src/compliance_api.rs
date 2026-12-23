//! Wave 2.3 HTTP Endpoints:
//! - Live German Compliance Radar (`L1–L9, L12–L14` + `L10/L11` readiness cards)
//! - Contract Register (`L12` AGB trap guard) & Property/Lease Register (`L13`)
//! - Consolidation Bridges: `Lightspeed`, `Bluepos`, Portal Payouts, Legacy PMS, & `SHA3-256` OCR Batch Ingestor.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::bridges::{
    BlueposZReport, LegacyPmsBooking, LightspeedDailySummary, PortalPayoutSpec,
};
use statera_store::compliance::{NewContractEntry, NewPropertyLease};

use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, enforce_venue_access, json_err, store_err_response,
};

pub async fn api_v3_compliance_radar(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Compliance radar requires Owner or Manager role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "compliance radar") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.evaluate_compliance_radar(cid)) {
        Ok(cards) => (StatusCode::OK, Json(json!({ "ok": true, "cards": cards }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_contracts(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager | statera_core::banking::Role::TaxAdvisor) {
        return json_err(StatusCode::FORBIDDEN, "Contracts register requires Owner, Manager, or TaxAdvisor role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "contracts register") { return resp; }
    match st.pool.read(|db| db.list_contract_entries(session.active_company_id)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "contracts": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_add_contract(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<NewContractEntry>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "contracts register") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.add_contract_entry(cid, &b)) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "contract": row }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct LeaseQuery {
    #[serde(default)]
    pub owner_scope: Option<String>,
}

pub async fn api_v3_list_leases(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<LeaseQuery>,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager | statera_core::banking::Role::TaxAdvisor) {
        return json_err(StatusCode::FORBIDDEN, "Property leases register requires Owner, Manager, or TaxAdvisor role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "property leases register") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| db.list_property_leases(cid, q.owner_scope.as_deref()))
    {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "leases": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_add_lease(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<NewPropertyLease>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "property leases register") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.add_property_lease(cid, &b)) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "lease": row }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_bridge_lightspeed(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<LightspeedDailySummary>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "Lightspeed GL bridge") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.import_lightspeed_daily_gl(cid, &b)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_bridge_bluepos(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BlueposZReport>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "Bluepos Z-report bridge") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.import_bluepos_z_report(cid, &b)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_bridge_portal_payout(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PortalPayoutSpec>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "portal payout reconciliation") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.reconcile_portal_payout(cid, &b)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PmsImportBody {
    pub bookings: Vec<LegacyPmsBooking>,
}

pub async fn api_v3_bridge_pms(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PmsImportBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only Owner or Manager may bulk-import legacy PMS archives",
        );
    }
    for bk in &b.bookings {
        if let Err(resp) = enforce_venue_access(&session, &bk.venue_name) {
            return resp;
        }
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.import_legacy_pms_archive(cid, &b.bookings)) {
        Ok(count) => (StatusCode::OK, Json(json!({ "ok": true, "imported": count }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct OcrFileItem {
    pub filename: String,
    pub content_b64: String,
    #[serde(default)]
    pub ocr_text: String,
}

#[derive(Debug, Deserialize)]
pub struct OcrBatchBody {
    pub batch_name: String,
    #[serde(default)]
    pub offsite_backup_verified: bool,
    pub files: Vec<OcrFileItem>,
}

pub async fn api_v3_bridge_ocr_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<OcrBatchBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "OCR scan batch ingest") { return resp; }
    let mut decoded = Vec::with_capacity(b.files.len());
    for f in b.files {
        let Ok(raw) = STANDARD.decode(f.content_b64.trim()) else {
            return json_err(StatusCode::BAD_REQUEST, format!("invalid base64 for {}", f.filename));
        };
        decoded.push((f.filename, raw, f.ocr_text));
    }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    match st.pool.write(|db| {
        db.ingest_ocr_scan_batch(cid, &b.batch_name, &decoded, &vault_root, b.offsite_backup_verified)
    }) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_compliance_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/compliance/radar", get(api_v3_compliance_radar))
        .route(
            "/api/v3/compliance/contracts",
            get(api_v3_list_contracts).post(api_v3_add_contract),
        )
        .route(
            "/api/v3/compliance/leases",
            get(api_v3_list_leases).post(api_v3_add_lease),
        )
        .route("/api/v3/bridges/lightspeed", post(api_v3_bridge_lightspeed))
        .route("/api/v3/bridges/bluepos", post(api_v3_bridge_bluepos))
        .route("/api/v3/bridges/portal-payout", post(api_v3_bridge_portal_payout))
        .route("/api/v3/bridges/pms", post(api_v3_bridge_pms))
        .route("/api/v3/bridges/ocr-batch", post(api_v3_bridge_ocr_batch))
}

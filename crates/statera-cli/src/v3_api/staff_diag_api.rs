//! Phase 19 (`v0.7.0`) HTTP REST API:
//! - Granular staff roles & auto-expiring temporary/contractor leases (`/api/v3/staff/leases*`)
//! - Opt-in scoped break-glass diagnostic grants & secret-free/frame-free probes (`/api/v3/diagnostics/*`)
//! - External system outage incidents & offline fallback tracking (`/api/v3/diagnostics/outages*`)
//! - Facility sweeper/cleaner & technician turnaround tasks (`/api/v3/facility/tasks*`)

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::staff_diagnostics::{DiagnosticScope, EXTERNAL_SYSTEM_SPECS};
use statera_store::staff_diag_store::{
    CreateDiagnosticGrantInput, CreateFacilityTaskInput, CreateStaffLeaseInput,
    ReportExternalOutageInput,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

pub fn phase19_staff_diag_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/diagnostics/overview", get(api_diag_overview))
        .route("/api/v3/staff/leases", post(api_create_staff_lease))
        .route("/api/v3/staff/leases/{id}/revoke", post(api_revoke_staff_lease))
        .route("/api/v3/diagnostics/grants", post(api_grant_diagnostic_access))
        .route("/api/v3/diagnostics/grants/{id}/revoke", post(api_revoke_diagnostic_grant))
        .route("/api/v3/diagnostics/probe/{scope}", get(api_run_diagnostic_probe))
        .route("/api/v3/diagnostics/outages", post(api_report_external_outage))
        .route("/api/v3/diagnostics/outages/{id}/resolve", post(api_resolve_external_outage))
        .route("/api/v3/facility/tasks", post(api_create_facility_task))
        .route("/api/v3/facility/tasks/{id}/complete", post(api_complete_facility_task))
}

async fn api_diag_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(
        session.role,
        Role::Owner | Role::Manager | Role::Technician | Role::LabTechnician | Role::Cleaner | Role::TempWorker
    ) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Access requires Owner, Manager, Technician, Lab Technician, Cleaner, or Temp Worker role",
        );
    }
    let cid = session.active_company_id;
    let role = session.role;
    let email = session.user_email;
    match st.pool.read(|db| db.staff_diagnostics_overview(cid)) {
        Ok(mut ov) => {
            // Least-privilege filtering: Cleaner/Temp/Technician only see their own leases/grants & relevant tasks!
            if !matches!(role, Role::Owner | Role::Manager) {
                ov.leases.retain(|l| l.user_email.eq_ignore_ascii_case(&email));
                ov.diagnostic_grants.retain(|g| g.grantee_email.eq_ignore_ascii_case(&email));
                ov.diagnostic_audit.retain(|a| a.actor_email.eq_ignore_ascii_case(&email));
                if role == Role::Cleaner {
                    ov.external_health.clear();
                    ov.outage_incidents.clear();
                }
            }
            let scopes: Vec<_> = DiagnosticScope::ALL
                .iter()
                .map(|s| json!({ "key": s.as_str(), "label": s.label() }))
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "overview": ov,
                    "diagnostic_scopes": scopes,
                    "external_system_specs": EXTERNAL_SYSTEM_SPECS,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_create_staff_lease(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateStaffLeaseInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may issue staff/temp access leases");
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| db.create_staff_access_lease(cid, &actor, &inp)) {
        Ok(id) => {
            st.emit_for(cid, "security", &format!("Issued access lease #{id} for {} ({})", inp.user_email, inp.role));
            (StatusCode::CREATED, Json(json!({ "ok": true, "lease_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_revoke_staff_lease(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may revoke staff access leases");
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| db.revoke_staff_access_lease(cid, id, &actor)) {
        Ok(email) => {
            st.emit_for(cid, "security", &format!("Revoked staff lease #{id} and sessions for {email}"));
            (StatusCode::OK, Json(json!({ "ok": true, "revoked_email": email }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_grant_diagnostic_access(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateDiagnosticGrantInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may grant break-glass diagnostic access");
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| db.grant_diagnostic_access(cid, &actor, &inp)) {
        Ok((id, sha)) => {
            st.emit_for(cid, "security", &format!("Granted break-glass diagnostics #{id} to {}", inp.grantee_email));
            (StatusCode::CREATED, Json(json!({ "ok": true, "grant_id": id, "grant_sha3_256": sha }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_revoke_diagnostic_grant(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may revoke diagnostic grants");
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| db.revoke_diagnostic_grant(cid, id, &actor)) {
        Ok(()) => {
            st.emit_for(cid, "security", &format!("Revoked break-glass diagnostic grant #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_run_diagnostic_probe(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(scope_str): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::RunDiagnostics, false) { return r; }
    let Some(scope) = DiagnosticScope::parse(&scope_str) else {
        return json_err(StatusCode::BAD_REQUEST, format!("unknown diagnostic scope '{scope_str}'"));
    };
    let cid = session.active_company_id;
    let actor = session.user_email;
    let role = session.role;
    match st.pool.write(|db| db.run_scoped_diagnostic_probe(cid, &actor, role, scope)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "probe": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_report_external_outage(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<ReportExternalOutageInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::FacilityTask, false) { return r; }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| db.report_external_outage(cid, &actor, &inp)) {
        Ok(id) => {
            st.emit_for(cid, "edge_ops", &format!("External outage #{id} reported on {}", inp.system_key));
            (StatusCode::CREATED, Json(json!({ "ok": true, "outage_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_resolve_external_outage(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ManageMaintenance, false) { return r; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.resolve_external_outage(cid, id)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_create_facility_task(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateFacilityTaskInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::FacilityTask, false) { return r; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.create_facility_task(cid, &inp)) {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "ok": true, "task_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_complete_facility_task(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::FacilityTask, false) { return r; }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| db.complete_facility_task(cid, id, &actor)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

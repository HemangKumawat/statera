//! Phase 19 (`v0.7.0`) HTTP REST API:
//! - Granular staff roles & auto-expiring temporary/contractor leases (`/api/v3/staff/leases*`)
//! - Opt-in scoped break-glass diagnostic grants & secret-free/frame-free probes (`/api/v3/diagnostics/*`)
//! - External system outage incidents & offline fallback tracking (`/api/v3/diagnostics/outages*`)
//! - Facility sweeper/cleaner & technician turnaround tasks (`/api/v3/facility/tasks*`)

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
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
    let allowed_venues = session.allowed_venues;
    let read_res = st.pool.read(|db| {
        let mut ov = db.staff_diagnostics_overview(cid)?;
        if !matches!(role, Role::Owner | Role::Manager) {
            ov.leases.retain(|l| l.user_email.eq_ignore_ascii_case(&email));
            ov.diagnostic_grants.retain(|g| g.grantee_email.eq_ignore_ascii_case(&email));
            ov.diagnostic_audit.retain(|a| a.actor_email.eq_ignore_ascii_case(&email));
            let has_active_grant = ov.diagnostic_grants.iter().any(|g| !g.revoked && g.active_now);
            if role == Role::Cleaner || (role == Role::TempWorker && !has_active_grant) {
                ov.external_health.clear();
                ov.outage_incidents.clear();
            }
        }
        if !allowed_venues.is_empty() {
            let v_ok = |vn: &str| !vn.trim().is_empty() && allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(vn.trim()));
            ov.facility_tasks.retain(|t| v_ok(&t.venue_name));
            ov.outage_incidents.retain(|o| v_ok(&o.venue_name));
            for h in &mut ov.external_health {
                h.open_outages = ov.outage_incidents.iter().filter(|o| o.status == "open" && o.system_key == h.key).count();
                if h.open_outages > 0 { "outage_fallback_active" } else { "healthy" }.clone_into(&mut h.status);
            }
            if matches!(role, Role::Owner | Role::Manager) {
                let mut scoped_emails = std::collections::HashSet::new();
                for u in db.list_app_users()? {
                    if u.allowed_companies.contains(&cid)
                        && let Some(au) = db.get_auth_user_by_email(&u.email)?
                        && !au.allowed_venues.is_empty()
                        && au.allowed_venues.iter().all(|v| v_ok(v))
                    {
                        scoped_emails.insert(u.email.to_ascii_lowercase());
                    }
                }
                ov.leases.retain(|l| scoped_emails.contains(&l.user_email.to_ascii_lowercase()));
                ov.diagnostic_grants.retain(|g| scoped_emails.contains(&g.grantee_email.to_ascii_lowercase()));
                ov.diagnostic_audit.retain(|a| scoped_emails.contains(&a.actor_email.to_ascii_lowercase()));
            }
        }
        Ok(ov)
    });
    match read_res {
        Ok(ov) => {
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
    headers: HeaderMap,
    Json(inp): Json<CreateStaffLeaseInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may issue staff/temp access leases");
    }
    let mut inp = inp;
    if !session.allowed_venues.is_empty() {
        if inp.allowed_venues.is_empty() {
            inp.allowed_venues.clone_from(&session.allowed_venues);
        } else if !inp.allowed_venues.iter().all(|v| session.allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v))) {
            return json_err(StatusCode::FORBIDDEN, "cannot issue staff lease for venues outside your scope");
        }
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    let parsed_role = Role::parse(&inp.role).unwrap_or(Role::TempWorker);
    match st.pool.write(|db| {
        if db.get_auth_user_by_email(&inp.user_email)?.is_some() {
            db.assert_can_manage_user_email(
                &inp.user_email,
                caller_role,
                &caller_companies,
                &caller_venues,
            )?;
        }
        let id = db.create_staff_access_lease(cid, &actor, &inp)?;
        let invite_opt = db.create_passkey_invite(
            cid,
            &inp.user_email,
            &inp.display_name,
            parsed_role,
            &[cid],
            &inp.allowed_venues,
            &actor,
            inp.duration_hours.clamp(1, 168),
        ).ok();
        Ok((id, invite_opt))
    }) {
        Ok((id, invite_opt)) => {
            let invite_json = invite_opt.map(|(raw_token, inv)| {
                let base = crate::web::staff_passkey_api::build_base_url(&headers, st.tls_enabled);
                let enroll_url = format!("{base}/enroll/{raw_token}");
                let qr_svg = statera_core::banking::render_qr_svg(&enroll_url, 180).unwrap_or_default();
                json!({
                    "enroll_url": enroll_url,
                    "qr_svg": qr_svg,
                    "expires_at": inv.expires_at,
                })
            });
            st.emit_for(cid, "security", &format!("Issued access lease #{id} for {} ({})", inp.user_email, inp.role));
            (StatusCode::CREATED, Json(json!({ "ok": true, "lease_id": id, "passkey_invite": invite_json }))).into_response()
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
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        let (target_email, target_venues) = db.get_staff_lease_target(cid, id)?;
        db.assert_can_manage_user_email(&target_email, caller_role, &caller_companies, &caller_venues)?;
        if !caller_venues.is_empty()
            && (target_venues.is_empty()
                || !target_venues.iter().all(|v| caller_venues.iter().any(|a| a.eq_ignore_ascii_case(v))))
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "cannot revoke staff lease spanning venues outside your scope".to_owned(),
            ));
        }
        db.revoke_staff_access_lease(cid, id, &actor)
    }) {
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
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        if !caller_venues.is_empty() && db.get_auth_user_by_email(&inp.grantee_email)?.is_none() {
            return Err(statera_store::db::StoreError::Forbidden(
                "venue-scoped manager can only grant diagnostics to existing staff in their venue".to_owned(),
            ));
        }
        db.assert_can_manage_user_email(&inp.grantee_email, caller_role, &caller_companies, &caller_venues)?;
        db.grant_diagnostic_access(cid, &actor, &inp)
    }) {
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
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        let grantee = db.get_diagnostic_grant_grantee(cid, id)?;
        db.assert_can_manage_user_email(&grantee, caller_role, &caller_companies, &caller_venues)?;
        db.revoke_diagnostic_grant(cid, id, &actor)
    }) {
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
    if !session.allowed_venues.is_empty() {
        let v = inp.venue_name.trim();
        if v.is_empty() || !session.allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v)) {
            return json_err(StatusCode::FORBIDDEN, "venue outside your allowed scope");
        }
    }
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
    let allowed_venues = session.allowed_venues;
    match st.pool.write(|db| {
        if !allowed_venues.is_empty() {
            let venue = db.get_external_outage_venue(cid, id)?;
            if venue.trim().is_empty()
                || !allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(&venue))
            {
                return Err(statera_store::db::StoreError::Forbidden(
                    "outage belongs to a venue outside your scope".to_owned(),
                ));
            }
        }
        db.resolve_external_outage(cid, id)
    }) {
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
    if !session.allowed_venues.is_empty() {
        let v = inp.venue_name.trim();
        if v.is_empty() || !session.allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v)) {
            return json_err(StatusCode::FORBIDDEN, "venue outside your allowed scope");
        }
    }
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
    let allowed_venues = session.allowed_venues;
    match st.pool.write(|db| {
        if !allowed_venues.is_empty() {
            let venue = db.get_facility_task_venue(cid, id)?;
            if venue.trim().is_empty()
                || !allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(&venue))
            {
                return Err(statera_store::db::StoreError::Forbidden(
                    "facility task belongs to a venue outside your scope".to_owned(),
                ));
            }
        }
        db.complete_facility_task(cid, id, &actor)
    }) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

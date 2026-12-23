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
        let mut ov = db.filtered_staff_diagnostics_overview(cid)?;
        let has_pos = db.is_module_enabled(cid, "hospitality-pos").unwrap_or(false);
        let has_delivery = db.is_module_enabled(cid, "delivery-aggregators").unwrap_or(false);
        let has_edge = db.is_module_enabled(cid, "venue-edge-ops").unwrap_or(false);
        let has_lab = db.is_module_enabled(cid, "science-lab-ops").unwrap_or(false);
        let has_blackbox = db.is_module_enabled(cid, "voice-blackbox").unwrap_or(false);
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
        Ok((ov, has_pos, has_delivery, has_edge, has_lab, has_blackbox))
    });
    match read_res {
        Ok((ov, has_pos, has_delivery, has_edge, has_lab, has_blackbox)) => {
            let scopes: Vec<_> = DiagnosticScope::ALL
                .iter()
                .filter(|s| match s {
                    DiagnosticScope::DiagPosTsePrinters => has_pos,
                    DiagnosticScope::DiagCctvHealth
                    | DiagnosticScope::DiagNetworkWifi
                    | DiagnosticScope::DiagRemoteDesk
                    | DiagnosticScope::DiagIpKvmPower => has_edge,
                    DiagnosticScope::DiagLabInstruments => has_lab,
                    DiagnosticScope::DiagBlackboxLogs => has_blackbox,
                    DiagnosticScope::DiagExternalBridges => true,
                })
                .map(|s| json!({ "key": s.as_str(), "label": s.label() }))
                .collect();
            let specs: Vec<_> = EXTERNAL_SYSTEM_SPECS
                .iter()
                .filter(|sp| match sp.key {
                    "tse_fiscal" | "ec_terminal" | "pos_printer" => has_pos,
                    "delivery_webhook" => has_delivery,
                    "frigate_nvr" | "wifi_gateway" => has_edge,
                    "lab_nas" | "freezer_sensor" => has_lab,
                    _ => true,
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "overview": ov,
                    "diagnostic_scopes": scopes,
                    "external_system_specs": specs,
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
    let Some(parsed_role) = Role::parse(&inp.role) else {
        return json_err(StatusCode::BAD_REQUEST, format!("Unknown staff role '{}'", inp.role));
    };
    if caller_role == Role::Manager
        && !matches!(
            parsed_role,
            Role::WaiterPos | Role::OrderTaker | Role::KitchenKds | Role::HostDesk | Role::Cleaner | Role::TempWorker
        )
    {
        return json_err(
            StatusCode::FORBIDDEN,
            format!("Managers may only issue floor/temp leases; provisioning '{}' requires Owner role", parsed_role.as_str()),
        );
    }
    let base = match crate::web::staff_passkey_api::build_base_url(&headers, st.tls_enabled, st.fiscal_mode) {
        Ok(u) => u,
        Err(msg) => return json_err(StatusCode::PRECONDITION_REQUIRED, msg),
    };
    match st.pool.write(|db| {
        db.run_atomic_tx("create_staff_lease", |db| {
            if db.get_auth_user_by_email(&inp.user_email)?.is_some() {
                db.assert_can_manage_user_email(
                    &inp.user_email,
                    caller_role,
                    &caller_companies,
                    &caller_venues,
                )?;
            }
            let id = db.create_staff_access_lease(cid, &actor, &inp)?;
            let invite = db.create_passkey_invite(
                cid,
                &inp.user_email,
                &inp.display_name,
                parsed_role,
                &[cid],
                &inp.allowed_venues,
                &actor,
                inp.duration_hours.clamp(1, 168),
            )?;
            Ok((id, Some(invite)))
        })
    }) {
        Ok((id, invite_opt)) => {
            let invite_json = invite_opt.map(|(raw_token, inv)| {
                let enroll_url = format!("{base}/enroll/{raw_token}");
                let qr_svg = statera_core::banking::render_qr_svg_with_label(&enroll_url, 180, "Staff Passkey Enrollment QR").unwrap_or_default();
                json!({
                    "enroll_url": enroll_url,
                    "qr_svg": qr_svg,
                    "expires_at": inv.expires_at,
                })
            });
            st.emit_for(cid, "security", &format!("Issued access lease #{id} ({})", inp.role));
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
            st.emit_for(cid, "security", &format!("Revoked staff lease #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "revoked_email": email }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

fn required_module_for_diag_scope(scope: DiagnosticScope) -> Option<&'static str> {
    match scope {
        DiagnosticScope::DiagPosTsePrinters => Some("hospitality-pos"),
        DiagnosticScope::DiagCctvHealth
        | DiagnosticScope::DiagNetworkWifi
        | DiagnosticScope::DiagRemoteDesk
        | DiagnosticScope::DiagIpKvmPower => Some("venue-edge-ops"),
        DiagnosticScope::DiagLabInstruments => Some("science-lab-ops"),
        DiagnosticScope::DiagBlackboxLogs => Some("voice-blackbox"),
        DiagnosticScope::DiagExternalBridges => None,
    }
}

fn required_module_for_system_key(key: &str) -> Result<Option<&'static str>, String> {
    statera_core::staff_diagnostics::normalize_external_system_key(key)
        .map(|(_, m)| m)
        .ok_or_else(|| format!("unknown external system_key '{}'", key.trim()))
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
    if let Err(r) = crate::web::auth::deny_venue_scoped(&session, "break-glass diagnostic grants") {
        return r;
    }
    for s in &inp.scopes {
        if let Some(scope) = DiagnosticScope::parse(s)
            && let Some(req_mod) = required_module_for_diag_scope(scope)
            && let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, req_mod)
        {
            return r;
        }
    }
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
        let grantee_venue = db.get_auth_user_by_email(&inp.grantee_email)?.and_then(|u| u.allowed_venues.into_iter().next()).unwrap_or_default();
        let (id, sha) = db.grant_diagnostic_access(cid, &actor, &inp)?;
        Ok((id, sha, grantee_venue))
    }) {
        Ok((id, sha, gvenue)) => {
            emit_diag_event(&st, cid, &gvenue, &format!("Granted break-glass diagnostics #{id} to {}", inp.grantee_email), "security");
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
    if let Err(r) = crate::web::auth::deny_venue_scoped(&session, "break-glass diagnostic grants") {
        return r;
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        let grantee = db.get_diagnostic_grant_grantee(cid, id)?;
        db.assert_can_manage_user_email(&grantee, caller_role, &caller_companies, &caller_venues)?;
        let gvenue = db.get_auth_user_by_email(&grantee)?.and_then(|u| u.allowed_venues.into_iter().next()).unwrap_or_default();
        db.revoke_diagnostic_grant(cid, id, &actor)?;
        Ok(gvenue)
    }) {
        Ok(gvenue) => {
            emit_diag_event(&st, cid, &gvenue, &format!("Revoked break-glass diagnostic grant #{id}"), "security");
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
    if let Some(req_mod) = required_module_for_diag_scope(scope)
        && let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, req_mod)
    {
        return r;
    }
    let actor = session.user_email;
    let role = session.role;
    let allowed_venues = session.allowed_venues;
    match st.pool.write(|db| db.run_scoped_diagnostic_probe(cid, &actor, role, scope, &allowed_venues)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "probe": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

fn emit_diag_event(st: &AppState, cid: u64, venue: &str, msg: &str, also_topic: &str) {
    if venue.trim().is_empty() { st.emit_for(cid, "diagnostics", msg); st.emit_for(cid, also_topic, msg); }
    else { st.emit_for_venue(cid, venue, "diagnostics", msg); st.emit_for_venue(cid, venue, also_topic, msg); }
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
    let req_mod = match required_module_for_system_key(&inp.system_key) {
        Ok(m) => m,
        Err(msg) => return json_err(StatusCode::UNPROCESSABLE_ENTITY, msg),
    };
    if let Some(m) = req_mod
        && let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, m)
    {
        return r;
    }
    let actor = session.user_email;
    match st.pool.write(|db| db.report_external_outage(cid, &actor, &inp)) {
        Ok(id) => {
            emit_diag_event(&st, cid, &inp.venue_name, &format!("External outage #{id} reported on {}", inp.system_key), "edge_ops");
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
        let (venue, sys_key) = db.get_external_outage_meta(cid, id)?;
        match required_module_for_system_key(&sys_key) {
            Ok(Some(req_mod)) if !db.is_module_enabled(cid, req_mod).unwrap_or(false) => {
                return Err(statera_store::db::StoreError::Forbidden(format!(
                    "Module '{req_mod}' is disabled for this company"
                )));
            }
            Err(msg) => return Err(statera_store::db::StoreError::Forbidden(msg)),
            _ => {}
        }
        if !allowed_venues.is_empty()
            && (venue.trim().is_empty()
                || !allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(&venue)))
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "outage belongs to a venue outside your scope".to_owned(),
            ));
        }
        db.resolve_external_outage(cid, id)?;
        Ok(venue)
    }) {
        Ok(venue) => {
            emit_diag_event(&st, cid, &venue, &format!("External outage #{id} resolved"), "edge_ops");
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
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
        Ok(id) => {
            if inp.venue_name.trim().is_empty() { st.emit_for(cid, "facility", &format!("Facility task #{id} created")); }
            else { st.emit_for_venue(cid, &inp.venue_name, "facility", &format!("Facility task #{id} created")); }
            (StatusCode::CREATED, Json(json!({ "ok": true, "task_id": id }))).into_response()
        }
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
        let venue = db.get_facility_task_venue(cid, id)?;
        if !allowed_venues.is_empty() && (venue.trim().is_empty() || !allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(&venue))) {
            return Err(statera_store::db::StoreError::Forbidden("facility task belongs to a venue outside your scope".to_owned()));
        }
        db.complete_facility_task(cid, id, &actor)?;
        Ok(venue)
    }) {
        Ok(venue) => {
            if venue.trim().is_empty() { st.emit_for(cid, "facility", &format!("Facility task #{id} completed")); }
            else { st.emit_for_venue(cid, &venue, "facility", &format!("Facility task #{id} completed")); }
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

//! Wave 3.2 & 3.3 HTTP APIs: AVCO/WMS/3-Way-Match/Recipes/HACCP, Edge POS Offline Delta Sync,
//! Staff Kiosk Timeclock (`ArbZG`/`MiLoG`/Cross-Entity Minijob/DATEV LODAS), Helpdesk SLA, & Expenses.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::edge_hr::StaffClockInput;

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_betriebspruefer, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

#[derive(Debug, Deserialize)]
pub struct EdgePosSyncBody {
    pub payload_json: String,
    pub signature_hex: String,
}

pub async fn api_v3_edge_pos_sync(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EdgePosSyncBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    if let Err(resp) = deny_venue_scoped(&session, "company-wide Edge POS sync") {
        return resp;
    }
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
        return json_err(
            StatusCode::FORBIDDEN,
            "Offline Edge POS batch sync is disabled in German KassenSichV de_prod without live BSI TSE transactions; use certified /api/v3/pos endpoints",
        );
    }
    match st.pool.write(|db| {
        db.sync_edge_pos_batch(session.active_company_id, b.payload_json.as_bytes(), &b.signature_hex)
    }) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "sync": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_staff_clock(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut b): Json<StaffClockInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only unscoped Owner or Manager may record staff timeclock entries",
        );
    }
    if b.company_id != 0 && b.company_id != session.active_company_id {
        return json_err(
            StatusCode::FORBIDDEN,
            "Cannot record staff timeclock for another company",
        );
    }
    b.company_id = session.active_company_id;
    let allowed_cos = session.allowed_companies;
    match st.pool.write(|db| db.record_staff_shift_scoped(&b, Some(&allowed_cos))) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "shift": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_export_lodas(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(month_key): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = deny_betriebspruefer(&session, "HR payroll LODAS export") {
        return resp;
    }
    if !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Company-wide LODAS payroll export requires unscoped access");
    }
    if !matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor) {
        return json_err(
            StatusCode::FORBIDDEN,
            "HR payroll LODAS export requires Owner, Manager, or TaxAdvisor",
        );
    }
    match st.pool.read(|db| db.export_datev_lodas(session.active_company_id, &month_key)) {
        Ok(txt) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            txt,
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct HelpdeskCreateBody {
    pub subject: String,
    #[serde(default = "default_norm")]
    pub priority: String,
    #[serde(default = "default_sla")]
    pub sla_target_mins: u64,
}
fn default_norm() -> String { "normal".to_owned() }
const fn default_sla() -> u64 { 240 }

pub async fn api_v3_helpdesk_create(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<HelpdeskCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company helpdesk tickets") { return resp; }
    match st.pool.write(|db| {
        db.create_helpdesk_ticket(session.active_company_id, &b.subject, &b.priority, b.sla_target_mins)
    }) {
        Ok(t) => (StatusCode::OK, Json(json!({ "ok": true, "ticket": t }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ExpenseBody {
    pub employee_name: String,
    pub description: String,
    pub net_minor: u64,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
}
const fn default_vat19() -> u64 { 1900 }

pub async fn api_v3_post_expense(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ExpenseBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company expense claims") { return resp; }
    match st.pool.write(|db| {
        db.post_expense_claim(
            session.active_company_id,
            &b.employee_name,
            &b.description,
            b.net_minor,
            b.vat_rate_bps,
        )
    }) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "expense": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_wms_hr_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/edge-pos/sync", post(api_v3_edge_pos_sync))
        .route("/api/v3/hr/clock", post(api_v3_staff_clock))
        .route("/api/v3/hr/lodas/{month}", get(api_v3_export_lodas))
        .route("/api/v3/helpdesk/tickets", post(api_v3_helpdesk_create))
        .route("/api/v3/expenses", post(api_v3_post_expense))
}

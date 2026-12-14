//! Deep NGO Operating System HTTP REST API — Overview, Funds/Grants, Courses/ZPP & Outreach/Chapters:
//! - `GET      /api/v3/ngo/overview` (admitted if any of the 6 `ngo-*` modules is enabled)
//! - `ngo-funds-grants`: `/donations`, `/grants`, `/grants/{id}/spend`, `/members`, `/stipends`
//! - `ngo-courses-zpp`: `/courses`, `/zpp-packets`, `/partner-checkins`
//! - `ngo-outreach-chapters`: `/chapters`, `/outreach`, `/contacts/dedupe?name=...`
//! - Merges `ngo_ops_api::ngo_ops_routes()` (`ngo-social-syndicator`, `ngo-ads-studio`, `ngo-watch-knowledge`).

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::banking::Action;
use statera_store::auth::AuthenticatedSession;
use statera_store::db::{StateraDb, StoreError};
use statera_store::ngo_store::{
    CreateCourseInput, CreateGrantInput, CreateOutreachOrgInput, IssueZppPacketInput,
    PartnerCheckinInput, RecordDonationInput, RecordStipendInput, SpendGrantInput,
    UpsertChapterInput, UpsertMemberInput,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

const MOD_FUNDS: &str = "ngo-funds-grants";
const MOD_COURSES: &str = "ngo-courses-zpp";
const MOD_OUTREACH: &str = "ngo-outreach-chapters";

const NGO_MODULES: [&str; 6] = [
    MOD_FUNDS,
    MOD_COURSES,
    MOD_OUTREACH,
    "ngo-social-syndicator",
    "ngo-ads-studio",
    "ngo-watch-knowledge",
];

/// Mount all Deep NGO Operating System endpoints (merges operational routes from `ngo_ops_api`).
pub fn ngo_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/ngo/overview", get(api_ngo_overview))
        .route(
            "/api/v3/ngo/donations",
            get(api_ngo_list_donations).post(api_ngo_record_donation),
        )
        .route(
            "/api/v3/ngo/grants",
            get(api_ngo_list_grants).post(api_ngo_create_grant),
        )
        .route("/api/v3/ngo/grants/{id}/spend", post(api_ngo_spend_grant))
        .route(
            "/api/v3/ngo/members",
            get(api_ngo_list_members).post(api_ngo_upsert_member),
        )
        .route(
            "/api/v3/ngo/stipends",
            get(api_ngo_list_stipends).post(api_ngo_record_stipend),
        )
        .route(
            "/api/v3/ngo/courses",
            get(api_ngo_list_courses).post(api_ngo_create_course),
        )
        .route(
            "/api/v3/ngo/zpp-packets",
            get(api_ngo_list_zpp_packets).post(api_ngo_issue_zpp_packet),
        )
        .route(
            "/api/v3/ngo/partner-checkins",
            get(api_ngo_list_partner_checkins).post(api_ngo_record_partner_checkin),
        )
        .route(
            "/api/v3/ngo/chapters",
            get(api_ngo_list_chapters).post(api_ngo_upsert_chapter),
        )
        .route(
            "/api/v3/ngo/outreach",
            get(api_ngo_list_outreach).post(api_ngo_create_outreach),
        )
        .route("/api/v3/ngo/contacts/dedupe", get(api_ngo_contact_dedupe))
        .merge(super::ngo_ops_api::ngo_ops_routes())
}

fn require_ngo_module(st: &AppState, cid: u64, module_id: &str) -> Result<(), Response> {
    match st.pool.read(|db| db.is_module_enabled(cid, module_id)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            format!(
                "Module '{module_id}' is disabled for this company (enable it in Modules Manager)"
            ),
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn require_any_ngo_module(st: &AppState, cid: u64) -> Result<(), Response> {
    match st.pool.read(|db| {
        for mod_id in NGO_MODULES {
            if db.is_module_enabled(cid, mod_id)? {
                return Ok(true);
            }
        }
        Ok(false)
    }) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "No NGO module is enabled for this company (apply profile 'ngo-verein-de' or enable an NGO module)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

pub(super) fn guard_ngo_read(
    st: &AppState,
    session: &AuthenticatedSession,
    module_id: &str,
) -> Result<u64, Response> {
    crate::web::auth::deny_external_fiscal(session, "NGO operational modules")?;
    crate::web::auth::deny_venue_scoped(session, "NGO operational modules")?;
    if session.role == statera_core::banking::Role::AiAgent {
        return Err(json_err(StatusCode::FORBIDDEN, "NGO member & ZPP participant PII is excluded from AI agent scope"));
    }
    enforce_cedar(session, Action::ReadLedger, false)?;
    let cid = session.active_company_id;
    require_ngo_module(st, cid, module_id)?;
    Ok(cid)
}

pub(super) fn guard_ngo_write(
    st: &AppState,
    session: &AuthenticatedSession,
    module_id: &str,
) -> Result<u64, Response> {
    crate::web::auth::deny_venue_scoped(session, "NGO operational mutations")?;
    enforce_cedar(session, Action::MutateLedger, false)?;
    let cid = session.active_company_id;
    require_ngo_module(st, cid, module_id)?;
    Ok(cid)
}

pub(super) fn run_ngo_list<T: Serialize>(
    st: &AppState,
    session: &AuthenticatedSession,
    module_id: &str,
    f: impl FnOnce(&StateraDb, u64) -> Result<Vec<T>, StoreError>,
) -> Response {
    let cid = match guard_ngo_read(st, session, module_id) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    match st.pool.read(|db| f(db, cid)) {
        Ok(items) => (StatusCode::OK, Json(json!({ "ok": true, "items": items }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub(super) fn run_ngo_item<T: Serialize>(
    st: &AppState,
    session: &AuthenticatedSession,
    module_id: &str,
    summary: &str,
    f: impl FnOnce(&mut StateraDb, u64) -> Result<T, StoreError>,
) -> Response {
    let cid = match guard_ngo_write(st, session, module_id) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    match st.pool.write(|db| f(db, cid)) {
        Ok(item) => {
            st.emit_for(cid, "ngo", summary);
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub(super) fn run_ngo_read_result<T: Serialize>(
    st: &AppState,
    session: &AuthenticatedSession,
    module_id: &str,
    f: impl FnOnce(&StateraDb, u64) -> Result<T, StoreError>,
) -> Response {
    let cid = match guard_ngo_read(st, session, module_id) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    match st.pool.read(|db| f(db, cid)) {
        Ok(result) => {
            (StatusCode::OK, Json(json!({ "ok": true, "result": result }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ngo_overview(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::deny_external_fiscal(&session, "NGO operational modules") {
        return resp;
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "NGO operational modules") {
        return resp;
    }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "NGO member & ZPP participant PII is excluded from AI agent scope");
    }
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_any_ngo_module(&st, cid) {
        return resp;
    }
    match st.pool.read(|db| db.ngo_overview(cid)) {
        Ok(overview) => {
            (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ngo_list_donations(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_FUNDS, StateraDb::ngo_list_donations)
}

async fn api_ngo_record_donation(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<RecordDonationInput>,
) -> impl IntoResponse {
    let msg = format!("Recorded NGO donation from {}", inp.donor_name.trim());
    run_ngo_item(&st, &session, MOD_FUNDS, &msg, |db, cid| db.ngo_record_donation(cid, &inp))
}

async fn api_ngo_list_grants(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_FUNDS, StateraDb::ngo_list_grants)
}

async fn api_ngo_create_grant(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateGrantInput>,
) -> impl IntoResponse {
    let msg = format!("Created NGO grant '{}'", inp.title.trim());
    run_ngo_item(&st, &session, MOD_FUNDS, &msg, |db, cid| db.ngo_create_grant(cid, &inp))
}

async fn api_ngo_spend_grant(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(grant_id): AxumPath<u64>,
    Json(inp): Json<SpendGrantInput>,
) -> impl IntoResponse {
    let msg = format!("Spent {} cents from NGO grant #{grant_id}", inp.amount_cents);
    run_ngo_item(&st, &session, MOD_FUNDS, &msg, |db, cid| db.ngo_spend_grant(cid, grant_id, &inp))
}

async fn api_ngo_list_members(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_FUNDS, StateraDb::ngo_list_members)
}

async fn api_ngo_upsert_member(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertMemberInput>,
) -> impl IntoResponse {
    let msg = format!("Saved NGO member '{}'", inp.full_name.trim());
    run_ngo_item(&st, &session, MOD_FUNDS, &msg, |db, cid| db.ngo_upsert_member(cid, &inp))
}

async fn api_ngo_list_stipends(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_FUNDS, StateraDb::ngo_list_stipends)
}

async fn api_ngo_record_stipend(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<RecordStipendInput>,
) -> impl IntoResponse {
    let msg = format!("Recorded NGO stipend for {}", inp.volunteer_name.trim());
    run_ngo_item(&st, &session, MOD_FUNDS, &msg, |db, cid| db.ngo_record_stipend(cid, &inp))
}

async fn api_ngo_list_courses(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_COURSES, StateraDb::ngo_list_courses)
}

async fn api_ngo_create_course(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateCourseInput>,
) -> impl IntoResponse {
    let msg = format!("Created NGO course '{}'", inp.title.trim());
    run_ngo_item(&st, &session, MOD_COURSES, &msg, |db, cid| db.ngo_create_course(cid, &inp))
}

async fn api_ngo_list_zpp_packets(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_COURSES, StateraDb::ngo_list_zpp_packets)
}

async fn api_ngo_issue_zpp_packet(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<IssueZppPacketInput>,
) -> impl IntoResponse {
    let msg = format!("Issued ZPP § 20 SGB V packet for {}", inp.participant_name.trim());
    run_ngo_item(&st, &session, MOD_COURSES, &msg, |db, cid| db.ngo_issue_zpp_packet(cid, &inp))
}

async fn api_ngo_list_partner_checkins(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_COURSES, StateraDb::ngo_list_partner_checkins)
}

async fn api_ngo_record_partner_checkin(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<PartnerCheckinInput>,
) -> impl IntoResponse {
    let msg = format!("Recorded {} partner check-in", inp.partner_network.trim());
    run_ngo_item(&st, &session, MOD_COURSES, &msg, |db, cid| db.ngo_record_partner_checkin(cid, &inp))
}

async fn api_ngo_list_chapters(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_OUTREACH, StateraDb::ngo_list_chapters)
}

async fn api_ngo_upsert_chapter(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertChapterInput>,
) -> impl IntoResponse {
    let msg = format!("Saved NGO chapter '{}' ({})", inp.name.trim(), inp.city.trim());
    run_ngo_item(&st, &session, MOD_OUTREACH, &msg, |db, cid| db.ngo_upsert_chapter(cid, &inp))
}

async fn api_ngo_list_outreach(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_OUTREACH, StateraDb::ngo_list_outreach_orgs)
}

async fn api_ngo_create_outreach(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateOutreachOrgInput>,
) -> impl IntoResponse {
    let msg = format!("Created NGO outreach org '{}'", inp.name.trim());
    run_ngo_item(&st, &session, MOD_OUTREACH, &msg, |db, cid| db.ngo_create_outreach_org(cid, &inp))
}

#[derive(Debug, Deserialize)]
struct DedupeQuery {
    #[serde(default)]
    name: String,
}

async fn api_ngo_contact_dedupe(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DedupeQuery>,
) -> impl IntoResponse {
    run_ngo_read_result(&st, &session, MOD_OUTREACH, |db, cid| db.ngo_check_contact_dedupe(cid, &q.name))
}

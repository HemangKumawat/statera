//! REST API routes for the optional Ring-1 `prompt-commons` plugin.
//!
//! Every route enforces authentication, organization membership (Owner | Manager),
//! and `prompt-commons` module activation. Prompts pass through byte-for-byte verbatim.

#![forbid(unsafe_code)]

use axum::Json;
use axum::Router;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::Value;
use statera_core::banking::{Action, Role};
use statera_core::prompt_commons::DEFAULT_WINDOW_SEC;
use statera_store::auth::AuthenticatedSession;
use statera_store::db::StoreError;
use statera_store::prompt_commons_store::{SubmitPromptInput, UpsertDonorInput};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_external_fiscal, enforce_cedar, json_err, store_err_response,
};

pub fn prompt_commons_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/prompts/overview", get(api_overview))
        .route("/api/v3/prompts/submit", post(api_submit))
        .route("/api/v3/prompts/donor", post(api_donor))
        .route("/api/v3/prompts/distribute", post(api_distribute))
        .route("/api/v3/prompts/{id}/claim", post(api_claim))
        .route("/api/v3/prompts/{id}/release", post(api_release))
        .route("/api/v3/prompts/{id}/complete", post(api_complete))
}

fn require_prompts(
    st: &AppState,
    session: &AuthenticatedSession,
    write: bool,
) -> Result<(u64, u64, String, bool), Response> {
    deny_external_fiscal(session, "AI Prompt Commons")?;
    crate::web::auth::deny_venue_scoped(session, "AI Prompt Commons")?;
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "AI Commons requires an organization member (Owner or Manager)",
        ));
    }
    let action = if write {
        Action::EditCrm
    } else {
        Action::ExportPii
    };
    enforce_cedar(session, action, false)?;
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| db.is_module_enabled(cid, "prompt-commons"))
    {
        Ok(true) => Ok((
            cid,
            session.user_id,
            session.user_email.clone(),
            session.role == Role::Owner,
        )),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'prompt-commons' is not installed for this company (install it in App Store)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn finish(res: Result<Value, StoreError>) -> Response {
    match res {
        Ok(mut body) => {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("ok".to_owned(), Value::Bool(true));
            }
            (StatusCode::OK, Json(body)).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_overview(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> Response {
    let (cid, uid, email, _) = match require_prompts(&st, &session, false) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.read(|db| db.pc_get_overview(cid, uid, &email)))
}

#[derive(Debug, Deserialize)]
struct SubmitBody {
    title: String,
    prompt_body: String,
    #[serde(default)]
    expected_output: String,
    #[serde(default)]
    sensitivity: String,
    #[serde(default = "default_true")]
    is_heavy: bool,
    #[serde(default)]
    preferred_tools: String,
    #[serde(default)]
    tags: String,
}

const fn default_true() -> bool {
    true
}

async fn api_submit(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<SubmitBody>,
) -> Response {
    let (cid, uid, email, _) = match require_prompts(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let input = SubmitPromptInput {
        title: &body.title,
        prompt_body: &body.prompt_body,
        expected_output: &body.expected_output,
        sensitivity: &body.sensitivity,
        is_heavy: body.is_heavy,
        preferred_tools: &body.preferred_tools,
        tags: &body.tags,
    };
    finish(st.pool.write(|db| db.pc_submit_task(cid, uid, &email, &input)))
}

#[derive(Debug, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "donor schedule update body mirrors four independent user toggles"
)]
struct DonorBody {
    opted_in: bool,
    #[serde(default)]
    auto_distribute: bool,
    #[serde(default)]
    reset_at_sec: u64,
    #[serde(default = "default_window")]
    window_sec: u64,
    #[serde(default = "default_max")]
    max_per_cycle: u32,
    #[serde(default)]
    allow_internal: bool,
    #[serde(default)]
    tools_csv: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    reset_cycle_counter: bool,
}

const fn default_window() -> u64 {
    DEFAULT_WINDOW_SEC
}

const fn default_max() -> u32 {
    3
}

async fn api_donor(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<DonorBody>,
) -> Response {
    let (cid, uid, email, _) = match require_prompts(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let input = UpsertDonorInput {
        opted_in: body.opted_in,
        auto_distribute: body.auto_distribute,
        reset_at_sec: body.reset_at_sec,
        window_sec: body.window_sec,
        max_per_cycle: body.max_per_cycle,
        allow_internal: body.allow_internal,
        tools_csv: &body.tools_csv,
        notes: &body.notes,
        reset_cycle_counter: body.reset_cycle_counter,
    };
    finish(st.pool.write(|db| db.pc_upsert_donor(cid, uid, &email, &input)))
}

#[derive(Debug, Default, Deserialize)]
struct DistributeBody {
    #[serde(default)]
    now_sec: Option<u64>,
    #[serde(default = "default_dist_max")]
    max_assignments: usize,
}

const fn default_dist_max() -> usize {
    25
}

async fn api_distribute(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body: Option<Json<DistributeBody>>,
) -> Response {
    let (cid, _, _, _) = match require_prompts(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let req = body.map(|Json(b)| b).unwrap_or_default();
    finish(
        st.pool
            .write(|db| db.pc_run_distribute(cid, req.now_sec, req.max_assignments)),
    )
}

async fn api_claim(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let (cid, uid, email, _) = match require_prompts(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| db.pc_claim_task(cid, id, uid, &email)))
}

async fn api_release(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let (cid, uid, _, is_owner) = match require_prompts(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| db.pc_release_task(cid, id, uid, is_owner)))
}

#[derive(Debug, Deserialize)]
struct CompleteBody {
    result_md: String,
}

async fn api_complete(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<CompleteBody>,
) -> Response {
    let (cid, uid, email, is_owner) = match require_prompts(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(
        st.pool
            .write(|db| db.pc_complete_task(cid, id, uid, &email, is_owner, &body.result_md)),
    )
}

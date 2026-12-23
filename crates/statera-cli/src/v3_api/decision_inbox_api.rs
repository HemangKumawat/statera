//! Routes for the optional Ring-1 `decision-inbox` plugin.
//!
//! Every route returns 403 when the module is off, and blocks external fiscal roles.

#![forbid(unsafe_code)]

use axum::Json;
use axum::Router;
use axum::extract::Path as AxumPath;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::Value;
use statera_core::banking::{Action, Role};
use statera_store::auth::AuthenticatedSession;
use statera_store::db::StoreError;
use statera_store::decision_inbox_store::{DecideInput, ProposeDecisionInput, ProposeMarks};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_external_fiscal, enforce_cedar, json_err, store_err_response,
};

pub fn decision_inbox_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/decisions/inbox", get(api_inbox))
        .route("/api/v3/decisions/propose", post(api_propose))
        .route("/api/v3/decisions/{id}/decide", post(api_decide))
        .route("/api/v3/decisions/batch-approve", post(api_batch))
        .route(
            "/api/v3/decisions/rules/{id}/quarantine",
            post(api_quarantine),
        )
        .route("/api/v3/decisions/rules/{id}/restore", post(api_restore))
        .route("/api/v3/decisions/seed-starter", post(api_seed))
}

fn require_inbox(
    st: &AppState,
    session: &AuthenticatedSession,
    write: bool,
) -> Result<(u64, u64), Response> {
    deny_external_fiscal(session, "Decision Inbox")?;
    crate::web::auth::deny_venue_scoped(session, "Decision Inbox")?;
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Decision Inbox requires an organization member (Owner or Manager)",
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
        .read(|db| db.is_module_enabled(cid, "decision-inbox"))
    {
        Ok(true) => Ok((cid, session.user_id)),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'decision-inbox' is not installed for this company (install it in App Store)",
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

async fn api_inbox(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> Response {
    let (cid, actor) = match require_inbox(&st, &session, false) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.read(|db| db.di_get_inbox(cid, actor)))
}

#[derive(Debug, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "proposal flags are independent kernel marks plus inverse and shared inbox"
)]
struct ProposeBody {
    source_kind: String,
    dedupe_key: String,
    title: String,
    why: String,
    consequence: String,
    #[serde(default)]
    floor: String,
    #[serde(default)]
    undo_class: String,
    #[serde(default)]
    draft_verb: String,
    #[serde(default)]
    requester_key: String,
    #[serde(default)]
    topic_key: String,
    #[serde(default)]
    draft_json: String,
    #[serde(default)]
    rollback_text: String,
    #[serde(default)]
    due_at: String,
    #[serde(default)]
    expires_at: String,
    #[serde(default)]
    urgency_bp: Option<u16>,
    #[serde(default)]
    impact_bp: Option<u16>,
    #[serde(default)]
    confidence_bp: Option<u16>,
    #[serde(default)]
    requester_rank: Option<i64>,
    #[serde(default)]
    topic_rank: Option<i64>,
    #[serde(default)]
    t1: bool,
    #[serde(default)]
    art9: bool,
    #[serde(default)]
    destructive: bool,
    #[serde(default)]
    privilege: bool,
    #[serde(default)]
    has_inverse: bool,
    #[serde(default)]
    org_shared: bool,
}

fn proposal_from(body: &ProposeBody) -> ProposeDecisionInput<'_> {
    let mut input = ProposeDecisionInput::new(
        &body.source_kind,
        &body.dedupe_key,
        &body.title,
        &body.why,
        &body.consequence,
    );
    input.floor = &body.floor;
    input.undo_class = &body.undo_class;
    input.draft_verb = &body.draft_verb;
    input.requester_key = &body.requester_key;
    input.topic_key = &body.topic_key;
    input.draft_json = &body.draft_json;
    input.rollback_text = &body.rollback_text;
    input.due_at = &body.due_at;
    input.expires_at = &body.expires_at;
    input.urgency_bp = body.urgency_bp;
    input.impact_bp = body.impact_bp;
    input.confidence_bp = body.confidence_bp;
    input.requester_rank = body.requester_rank;
    input.topic_rank = body.topic_rank;
    input.has_inverse = body.has_inverse;
    input.org_shared = body.org_shared;
    input.marks = ProposeMarks {
        t1: body.t1,
        art9: body.art9,
        destructive: body.destructive,
        privilege: body.privilege,
    };
    input
}

async fn api_propose(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<ProposeBody>,
) -> Response {
    let (cid, actor) = match require_inbox(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| {
        let input = proposal_from(&body);
        db.di_propose(cid, actor, &input)
    }))
}

#[derive(Debug, Deserialize)]
struct DecideBody {
    verdict: String,
    payload_hash: String,
    #[serde(default)]
    edited_json: Option<Value>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    dwell_ms: u64,
    #[serde(default)]
    defer_hours: i64,
    #[serde(default)]
    delegate_actor_id: Option<u64>,
    #[serde(default)]
    delegate_email: Option<String>,
}

async fn api_decide(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<DecideBody>,
) -> Response {
    let (cid, actor) = match require_inbox(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let email = session.user_email;
    let edited_str = match &body.edited_json {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    };
    let note_str = match body.delegate_email.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) if body.note.trim().is_empty() => format!("Delegated to {d}"),
        Some(d) => format!("Delegated to {d}: {}", body.note.trim()),
        None => body.note.clone(),
    };
    finish(st.pool.write(|db| {
        let mut input = DecideInput::new(&body.verdict, &body.payload_hash);
        input.edited_json = &edited_str;
        input.note = &note_str;
        input.dwell_ms = body.dwell_ms;
        input.defer_hours = body.defer_hours;
        input.delegate_actor_id = body.delegate_actor_id;
        db.di_decide(cid, actor, &email, id, &input)
    }))
}

#[derive(Debug, Deserialize)]
struct BatchItem {
    id: i64,
    payload_hash: String,
}

#[derive(Debug, Deserialize)]
struct BatchBody {
    items: Vec<BatchItem>,
}

async fn api_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<BatchBody>,
) -> Response {
    let (cid, actor) = match require_inbox(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let email = session.user_email;
    let pairs: Vec<(i64, String)> = body
        .items
        .into_iter()
        .map(|item| (item.id, item.payload_hash))
        .collect();
    finish(
        st.pool
            .write(|db| db.di_batch_approve(cid, actor, &email, &pairs)),
    )
}

#[derive(Debug, Default, Deserialize)]
struct ReasonBody {
    #[serde(default)]
    reason: String,
}

async fn api_quarantine(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<ReasonBody>,
) -> Response {
    let (cid, actor) = match require_inbox(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(
        st.pool
            .write(|db| db.di_quarantine_rule(cid, actor, id, &body.reason)),
    )
}

async fn api_restore(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let (cid, actor) = match require_inbox(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| db.di_restore_rule(cid, actor, id)))
}

async fn api_seed(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> Response {
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
        return json_err(StatusCode::FORBIDDEN, "Starter example seeding is disabled in production mode");
    }
    let (cid, actor) = match require_inbox(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| db.di_seed_starter(cid, actor)))
}

//! REST API routes for the optional Ring-1 `upgrade-consolidation` plugin.
//!
//! Volunteers link their GitHub handle and push proposals (including private repos via
//! zero-secret collaborator/deploy-key commands); Admins promote via Lean 4 release gates.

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
use statera_core::consolidation_release::GateEvidence;
use statera_store::auth::AuthenticatedSession;
use statera_store::db::StoreError;
use statera_store::upgrades_store::{
    ApplyMigrationInput, LinkGithubInput, OrgPolicyInput, ProposeUpgradeInput,
};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_external_fiscal, enforce_cedar, json_err, store_err_response,
};

pub fn upgrades_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/upgrades/overview", get(api_overview))
        .route("/api/v3/upgrades/github-link", post(api_link_github))
        .route("/api/v3/upgrades/org-policy", post(api_org_policy))
        .route("/api/v3/upgrades/propose", post(api_propose))
        .route("/api/v3/upgrades/{id}/promote", post(api_promote))
        .route("/api/v3/upgrades/{id}/approve-share", post(api_approve_share))
        .route("/api/v3/upgrades/migrations/apply", post(api_apply_migration))
        .route("/api/v3/upgrades/polls", post(api_create_poll))
        .route("/api/v3/upgrades/polls/{id}/vote", post(api_vote_poll))
        .route("/api/v3/upgrades/polls/{id}/close", post(api_close_poll))
}

fn require_upgrades(
    st: &AppState,
    session: &AuthenticatedSession,
    write: bool,
) -> Result<(u64, u64, String, bool), Response> {
    deny_external_fiscal(session, "Upgrade Consolidation")?;
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Upgrades & Consolidation requires an organization member (Owner or Manager)",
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
        .read(|db| db.is_module_enabled(cid, "upgrade-consolidation"))
    {
        Ok(true) => Ok((
            cid,
            session.user_id,
            session.user_email.clone(),
            session.role == Role::Owner,
        )),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'upgrade-consolidation' is not installed for this company",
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
    let (cid, uid, email, is_owner) = match require_upgrades(&st, &session, false) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.read(|db| db.uc_get_overview(cid, uid, &email, is_owner)))
}

#[derive(Debug, Deserialize)]
struct LinkGithubBody {
    github_handle: String,
    #[serde(default)]
    default_repo_url: String,
    #[serde(default)]
    default_visibility: String,
    #[serde(default)]
    agent_lane: String,
}

async fn api_link_github(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<LinkGithubBody>,
) -> Response {
    let (cid, uid, email, _) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let input = LinkGithubInput {
        github_handle: &body.github_handle,
        default_repo_url: &body.default_repo_url,
        default_visibility: &body.default_visibility,
        agent_lane: &body.agent_lane,
    };
    finish(st.pool.write(|db| db.uc_link_github(cid, uid, &email, &input)))
}

#[derive(Debug, Deserialize)]
struct OrgPolicyBody {
    reviewer_github_handle: String,
    #[serde(default)]
    forgejo_base_url: String,
    #[serde(default)]
    deploy_pubkey_hint: String,
}

async fn api_org_policy(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<OrgPolicyBody>,
) -> Response {
    let (cid, _, _, is_owner) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let input = OrgPolicyInput {
        reviewer_github_handle: &body.reviewer_github_handle,
        forgejo_base_url: &body.forgejo_base_url,
        deploy_pubkey_hint: &body.deploy_pubkey_hint,
    };
    finish(st.pool.write(|db| db.uc_set_org_policy(cid, is_owner, &input)))
}

#[derive(Debug, Deserialize)]
struct ProposeBody {
    title: String,
    summary: String,
    #[serde(default)]
    upgrade_kind: String,
    repo_url: String,
    #[serde(default)]
    branch_or_pr: String,
    #[serde(default)]
    commit_sha: String,
    #[serde(default)]
    visibility: String,
    #[serde(default = "default_true")]
    private_share_ready: bool,
    #[serde(default)]
    artifact_url: String,
    #[serde(default)]
    migration_ts: u64,
    #[serde(default)]
    project_task_id: i64,
    #[serde(default)]
    share_scope: String,
    #[serde(default)]
    changelog_md: String,
}

const fn default_true() -> bool {
    true
}

async fn api_propose(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<ProposeBody>,
) -> Response {
    let (cid, uid, email, _) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let input = ProposeUpgradeInput {
        title: &body.title,
        summary: &body.summary,
        upgrade_kind: &body.upgrade_kind,
        repo_url: &body.repo_url,
        branch_or_pr: &body.branch_or_pr,
        commit_sha: &body.commit_sha,
        visibility: &body.visibility,
        private_share_ready: body.private_share_ready,
        artifact_url: &body.artifact_url,
        migration_ts: body.migration_ts,
        project_task_id: body.project_task_id,
        share_scope: &body.share_scope,
        changelog_md: &body.changelog_md,
    };
    finish(st.pool.write(|db| db.uc_propose_upgrade(cid, uid, &email, &input)))
}

#[derive(Debug, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors ConsolidationReleaseSafety.GateEvidence 1-to-1"
)]
struct PromoteBody {
    target_stage: String,
    #[serde(default)]
    ci_passed: bool,
    #[serde(default)]
    lean_passed: bool,
    #[serde(default)]
    visual_passed: bool,
    #[serde(default)]
    rc_soak_passed: bool,
    #[serde(default)]
    pq_signature_valid: bool,
    #[serde(default = "default_true")]
    migration_idempotent: bool,
    #[serde(default)]
    rollback_snapshot_ready: bool,
    #[serde(default)]
    review_note: String,
}

async fn api_promote(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<PromoteBody>,
) -> Response {
    let (cid, _, email, is_owner) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let ev = GateEvidence {
        ci_passed: body.ci_passed,
        lean_passed: body.lean_passed,
        visual_passed: body.visual_passed,
        rc_soak_passed: body.rc_soak_passed,
        pq_signature_valid: body.pq_signature_valid,
        migration_idempotent: body.migration_idempotent,
        rollback_snapshot_ready: body.rollback_snapshot_ready,
    };
    finish(st.pool.write(|db| {
        db.uc_promote_upgrade(cid, id, &email, is_owner, &body.target_stage, ev, &body.review_note)
    }))
}

#[derive(Debug, Deserialize)]
struct ApplyMigrationBody {
    #[serde(default)]
    proposal_id: i64,
    migration_ts: u64,
    title: String,
    #[serde(default)]
    snapshot_ready: bool,
    #[serde(default)]
    idempotent: bool,
    #[serde(default)]
    snapshot_ref: String,
}

async fn api_apply_migration(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<ApplyMigrationBody>,
) -> Response {
    let (cid, _, email, is_owner) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let input = ApplyMigrationInput {
        proposal_id: body.proposal_id,
        migration_ts: body.migration_ts,
        title: &body.title,
        snapshot_ready: body.snapshot_ready,
        idempotent: body.idempotent,
        snapshot_ref: &body.snapshot_ref,
    };
    finish(st.pool.write(|db| db.uc_apply_migration(cid, &email, is_owner, &input)))
}

#[derive(Debug, Deserialize)]
struct ApproveShareBody {
    decision: String,
    #[serde(default)]
    note: String,
}

async fn api_approve_share(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<ApproveShareBody>,
) -> Response {
    let (cid, _, email, is_owner) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| {
        db.uc_approve_share(cid, id, &email, is_owner, &body.decision, &body.note)
    }))
}

#[derive(Debug, Deserialize)]
struct CreatePollBody {
    title: String,
    #[serde(default)]
    description: String,
    options: Vec<String>,
}

async fn api_create_poll(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<CreatePollBody>,
) -> Response {
    let (cid, _, email, is_owner) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| {
        db.uc_create_poll(cid, &email, is_owner, &body.title, &body.description, &body.options)
    }))
}

#[derive(Debug, Deserialize)]
struct VotePollBody {
    option_idx: usize,
}

async fn api_vote_poll(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<VotePollBody>,
) -> Response {
    let (cid, uid, email, _) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| db.uc_vote_poll(cid, id, uid, &email, body.option_idx)))
}

async fn api_close_poll(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    let (cid, _, _, is_owner) = match require_upgrades(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(st.pool.write(|db| db.uc_close_poll(cid, id, is_owner)))
}

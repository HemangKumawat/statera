//! HTTP API for Universal LLM Raw-Data Intake Staging, Confidence Review & One-Click Filing (`Phase 21`).

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::intake_store::{
    ALLOWED_INTAKE_DOMAINS, StageIntakeInput, intake_domain_required_module,
};

use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub fn intake_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/intake/items", get(api_list_intake))
        .route("/api/v3/intake/stage", post(api_stage_intake))
        .route("/api/v3/intake/commit-batch", post(api_commit_batch))
        .route("/api/v3/intake/items/{id}/commit", post(api_commit_intake_one))
        .route("/api/v3/intake/items/{id}/reject", post(api_reject_intake_one))
        .route("/api/v3/intake/items/{id}/reassign", post(api_reassign_intake_one))
}

#[derive(Debug, Default, Deserialize)]
struct IntakeListQuery {
    #[serde(default)]
    status: Option<String>,
    #[serde(default = "def_limit")]
    limit: usize,
}
const fn def_limit() -> usize { 100 }

async fn api_list_intake(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<IntakeListQuery>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only company Owners and Managers can inspect raw-data intake items");
    }
    if let Err(r) = deny_venue_scoped(&session, "company raw-data intake queue") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| {
        Ok((
            db.intake_summary(cid)?,
            db.list_intake_items(cid, q.status.as_deref(), q.limit)?,
        ))
    }) {
        Ok((summary, items)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "summary": summary, "items": items })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct StageBatchBody {
    items: Vec<StageIntakeInput>,
    #[serde(default)]
    dry_run: bool,
    /// Optional confidence threshold (e.g. `9200` = 92%) for automatic commit when `dry_run == false`.
    /// Clamped to `>= 9000` so uncertain items ALWAYS pause for human review.
    #[serde(default)]
    auto_commit_min_bps: Option<u32>,
}

async fn api_stage_intake(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<StageBatchBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "company raw-data intake staging") { return r; }
    if b.items.len() > 200 {
        return json_err(StatusCode::BAD_REQUEST, "Maximum 200 intake items per staging batch");
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    if b.dry_run {
        if let Err(e) = st.pool.read(|db| {
            for inp in &b.items {
                let dom = inp.target_domain.trim().to_ascii_lowercase();
                if !ALLOWED_INTAKE_DOMAINS.contains(&dom.as_str()) {
                    return Err(statera_store::db::StoreError::Integrity(format!("Unsupported intake target_domain '{dom}'")));
                }
                if let Some(req_mod) = intake_domain_required_module(&dom) && !db.is_module_enabled(cid, req_mod)? {
                    return Err(statera_store::db::StoreError::Forbidden(format!("Module '{req_mod}' is disabled; cannot stage intake domain '{dom}'")));
                }
            }
            Ok(())
        }) {
            return store_err_response(&e);
        }
        let preview: Vec<_> = b
            .items
            .iter()
            .map(|i| json!({
                "title": i.title,
                "target_domain": i.target_domain,
                "confidence_bps": i.confidence_bps,
                "needs_review": i.confidence_bps < 9000,
            }))
            .collect();
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "dry_run": true, "would_stage": preview.len(), "preview": preview })),
        )
            .into_response();
    }
    let vault_root = vault_dir_for_db(&st.db_path);
    let auto_min = b.auto_commit_min_bps.map(|v| v.clamp(9000, 10_000));
    let res = st.pool.write(|db| {
        db.run_atomic_tx("stage_intake_batch", |db| {
            let mut staged = 0_u64;
            let mut duplicates = 0_u64;
            let mut auto_committed = 0_u64;
            let auto_commit_warnings: Vec<String> = Vec::new();
            let mut ids = Vec::with_capacity(b.items.len());
            for inp in &b.items {
                let sr = db.stage_intake_item(cid, inp, &actor)?;
                if sr.created { staged += 1; } else { duplicates += 1; }
                ids.push(sr.item.id);
                if let Some(min_bps) = auto_min
                    && sr.item.status == "staged"
                    && sr.item.confidence_bps >= min_bps
                {
                    db.commit_intake_item(cid, sr.item.id, Some(&vault_root), &actor)?;
                    auto_committed += 1;
                }
            }
            let summary = db.intake_summary(cid)?;
            Ok((staged, duplicates, auto_committed, auto_commit_warnings, ids, summary))
        })
    });
    match res {
        Ok((staged, duplicates, auto_committed, auto_commit_warnings, ids, summary)) => {
            st.emit_for(cid, "intake", &format!("Staged {staged} raw items ({auto_committed} auto-filed)"));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "staged": staged,
                    "duplicates_skipped": duplicates,
                    "auto_committed": auto_committed,
                    "auto_commit_warnings": auto_commit_warnings,
                    "ids": ids,
                    "summary": summary,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_commit_intake_one(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "company raw-data intake commit") { return r; }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    match st
        .pool
        .write(|db| db.commit_intake_item(cid, id, Some(&vault_root), &session.user_email))
    {
        Ok(out) => {
            st.emit_for(cid, "intake", &format!("Filed intake #{id} -> {} #{}", out.entity_type, out.entity_id));
            (StatusCode::OK, Json(json!({ "ok": true, "result": out }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_reject_intake_one(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "company raw-data intake reject") { return r; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.reject_intake_item(cid, id, &session.user_email))
    {
        Ok(item) => {
            st.emit_for(cid, "intake", &format!("Dismissed intake #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ReassignBody {
    target_company_id: u64,
}

async fn api_reassign_intake_one(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ReassignBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "company raw-data intake reassign") { return r; }
    if !session.allowed_companies.contains(&b.target_company_id) {
        return json_err(StatusCode::FORBIDDEN, "Not authorized to reassign item into target legal entity");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.reassign_intake_company(cid, id, b.target_company_id, &session.user_email)
    }) {
        Ok(item) => {
            st.emit_for(cid, "intake", &format!("Reassigned intake #{id} -> company #{}", b.target_company_id));
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct CommitBatchBody {
    #[serde(default)]
    ids: Vec<u64>,
    #[serde(default)]
    min_confidence_bps: Option<u32>,
}

async fn api_commit_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CommitBatchBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "company raw-data batch commit") { return r; }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    let res = st.pool.write(|db| {
        db.run_atomic_tx("commit_intake_batch", |db| {
            let target_ids: Vec<u64> = if b.ids.is_empty() {
                let min_bps = b.min_confidence_bps.unwrap_or(9000);
                db.list_intake_items(cid, Some("staged"), 200)?
                    .into_iter()
                    .filter(|i| i.confidence_bps >= min_bps)
                    .map(|i| i.id)
                    .collect()
            } else {
                b.ids.iter().copied().take(200).collect()
            };
            // Pre-validate every item's existence and Ring-1 module gate before committing any item.
            for &item_id in &target_ids {
                let item = db.get_intake_item(cid, item_id)?;
                if let Some(req_mod) = intake_domain_required_module(&item.target_domain)
                    && !db.is_module_enabled(cid, req_mod)?
                {
                    return Err(statera_store::db::StoreError::Forbidden(format!(
                        "Module '{req_mod}' is disabled; cannot commit intake item #{item_id} ('{}')",
                        item.target_domain
                    )));
                }
            }
            let mut committed = 0_u64;
            let errors: Vec<serde_json::Value> = Vec::new();
            for item_id in target_ids {
                db.commit_intake_item(cid, item_id, Some(&vault_root), &session.user_email)?;
                committed += 1;
            }
            let summary = db.intake_summary(cid)?;
            Ok((committed, errors, summary))
        })
    });
    match res {
        Ok((committed, errors, summary)) => {
            st.emit_for(cid, "intake", &format!("Approved & filed {committed} staged items"));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "committed": committed, "errors": errors, "summary": summary })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

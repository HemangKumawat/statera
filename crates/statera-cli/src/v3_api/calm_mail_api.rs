//! Statera v3 Calm Mail REST API & real-time multi-machine SSE broadcast.
//!
//! Endpoints:
//! - `GET  /api/v3/calm-mail/summary`  — full bucket counts, message states, sender rules & `mail_rev`
//! - `POST /api/v3/calm-mail/screen`   — human screens sender into `imbox` | `the_feed` | `paper_trail`
//! - `POST /api/v3/calm-mail/block`    — human-only Block -> `spam` (existing + future) or reversible Unblock
//! - `POST /api/v3/calm-mail/workflow` — set `reply_later` | `set_aside` | `bubble_up` | `none`

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::calm_mail::{CalmWorkflowFlag, MailBucket};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, store_err_response};

pub fn calm_mail_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/calm-mail/summary", get(api_v3_calm_mail_summary))
        .route("/api/v3/calm-mail/screen", post(api_v3_calm_mail_screen))
        .route("/api/v3/calm-mail/block", post(api_v3_calm_mail_block))
        .route("/api/v3/calm-mail/workflow", post(api_v3_calm_mail_workflow))
}

async fn api_v3_calm_mail_summary(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company Calm Mail inbox") { return resp; }
    let cid = session.active_company_id;
    let summary_res = match st.pool.read(|db| db.calm_mail_summary_readonly(cid)) {
        Ok(Some(s)) => Ok(s),
        Ok(None) => st.pool.write(|db| db.calm_mail_summary(cid)),
        Err(e) => Err(e),
    };
    match summary_res {
        Ok(summary) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "mail_rev": summary.mail_rev,
                "counts": summary.counts,
                "states": summary.states,
                "sender_rules": summary.sender_rules,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ScreenSenderBody {
    sender_key: String,
    bucket: String,
}

async fn api_v3_calm_mail_screen(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ScreenSenderBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company Calm Mail screening") { return resp; }
    let cid = session.active_company_id;
    let bucket = MailBucket::parse(&b.bucket);
    let actor = session.user_email;
    match st
        .pool
        .write(|db| db.calm_mail_screen_sender(cid, &b.sender_key, bucket, &actor))
    {
        Ok(res) => {
            let msg = format!(
                "Screened {} -> {} (rev #{})",
                res.sender_key,
                res.target_bucket.as_str(),
                res.mail_rev
            );
            st.emit_for(cid, "calm_mail", &msg);
            st.emit_for(cid, "inbox", &msg);
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct BlockSenderBody {
    sender_key: String,
    blocked: bool,
    #[serde(default = "default_imbox")]
    unblock_bucket: String,
}

fn default_imbox() -> String {
    "imbox".to_owned()
}

async fn api_v3_calm_mail_block(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BlockSenderBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company Calm Mail sender blocking") { return resp; }
    let cid = session.active_company_id;
    let unblock_bucket = MailBucket::parse(&b.unblock_bucket);
    let actor = session.user_email;
    match st.pool.write(|db| {
        db.calm_mail_set_sender_block(cid, &b.sender_key, b.blocked, unblock_bucket, &actor)
    }) {
        Ok(res) => {
            let verb = if b.blocked { "Blocked -> spam" } else { "Unblocked" };
            let msg = format!("{verb} {} (moved {}, rev #{})", res.sender_key, res.moved_existing_count, res.mail_rev);
            st.emit_for(cid, "calm_mail", &msg);
            st.emit_for(cid, "inbox", &msg);
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct WorkflowBody {
    message_id: u64,
    flag: String,
    #[serde(default)]
    bubble_up_at: String,
}

async fn api_v3_calm_mail_workflow(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<WorkflowBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company Calm Mail workflow flags") { return resp; }
    let cid = session.active_company_id;
    let flag = CalmWorkflowFlag::parse(&b.flag);
    let actor = session.user_email;
    match st.pool.write(|db| {
        db.calm_mail_set_workflow(cid, b.message_id, flag, &b.bubble_up_at, &actor)
    }) {
        Ok(mail_rev) => {
            let msg = format!(
                "Message #{} workflow -> {} (rev #{mail_rev})",
                b.message_id,
                flag.as_str()
            );
            st.emit_for(cid, "calm_mail", &msg);
            st.emit_for(cid, "inbox", &msg);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "message_id": b.message_id,
                    "flag": flag,
                    "mail_rev": mail_rev,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

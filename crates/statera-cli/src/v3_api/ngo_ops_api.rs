//! Deep NGO Operating System Operational HTTP REST API:
//! - `ngo-social-syndicator`: multi-channel event broadcast, owner pings, group relay & banner freshness
//! - `ngo-ads-studio`: Google Ad Grants pacing & content-hash-locked media approvals
//! - `ngo-watch-knowledge`: FTS5 quote gate, AEO clinical routing, media watch, legal reviews,
//!   center field device heartbeats & lineage-pinned board/funder reports

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Datelike as _, Utc};
use serde::Deserialize;
use serde_json::json;
use statera_store::db::StateraDb;
use statera_store::ngo_store::{
    AddVerifiedQuoteInput, ApproveMediaInput, BoardReportRequest, CreateAeoArticleInput,
    CreateLegalReviewInput, CreatePromoDropInput, HeartbeatFieldDeviceInput, RecordWatchItemInput,
    ShareToGroupInput, SubmitMediaApprovalInput, UpsertAdGrantCampaignInput,
    UpsertSocialChannelInput, UpsertTargetGroupInput,
};

use super::ngo_api::{
    guard_ngo_read, guard_ngo_write, run_ngo_item, run_ngo_list, run_ngo_read_result,
};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, store_err_response};

const MOD_SOCIAL: &str = "ngo-social-syndicator";
const MOD_ADS: &str = "ngo-ads-studio";
const MOD_WATCH: &str = "ngo-watch-knowledge";

/// Mount operational NGO endpoints (`ngo-social-syndicator`, `ngo-ads-studio`, `ngo-watch-knowledge`).
pub fn ngo_ops_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v3/ngo/social/channels",
            get(api_ngo_list_social_channels).post(api_ngo_upsert_social_channel),
        )
        .route(
            "/api/v3/ngo/social/drops",
            get(api_ngo_list_promo_drops).post(api_ngo_create_promo_drop),
        )
        .route(
            "/api/v3/ngo/social/drops/{id}/fanout",
            post(api_ngo_fanout_promo_drop),
        )
        .route(
            "/api/v3/ngo/social/groups",
            get(api_ngo_list_target_groups).post(api_ngo_upsert_target_group),
        )
        .route(
            "/api/v3/ngo/social/groups/share",
            post(api_ngo_share_drop_to_group),
        )
        .route(
            "/api/v3/ngo/social/banners/audit",
            get(api_ngo_audit_social_banners),
        )
        .route(
            "/api/v3/ngo/ad-grants",
            get(api_ngo_list_ad_grants).post(api_ngo_upsert_ad_grant),
        )
        .route(
            "/api/v3/ngo/media-approvals",
            get(api_ngo_list_media_approvals).post(api_ngo_submit_media_approval),
        )
        .route(
            "/api/v3/ngo/media-approvals/{id}/approve",
            post(api_ngo_approve_media),
        )
        .route(
            "/api/v3/ngo/media-approvals/{id}/publish",
            post(api_ngo_publish_media),
        )
        .route(
            "/api/v3/ngo/quotes",
            get(api_ngo_list_quotes).post(api_ngo_add_quote),
        )
        .route("/api/v3/ngo/quotes/verify", post(api_ngo_verify_quote))
        .route(
            "/api/v3/ngo/aeo-articles",
            get(api_ngo_list_aeo_articles).post(api_ngo_create_aeo_article),
        )
        .route(
            "/api/v3/ngo/watch-items",
            get(api_ngo_list_watch_items).post(api_ngo_record_watch_item),
        )
        .route(
            "/api/v3/ngo/legal-reviews",
            get(api_ngo_list_legal_reviews).post(api_ngo_create_legal_review),
        )
        .route(
            "/api/v3/ngo/field-devices",
            get(api_ngo_list_field_devices).post(api_ngo_heartbeat_field_device),
        )
        .route("/api/v3/ngo/board-report", post(api_ngo_board_report))
}

fn today_yyyymmdd() -> u64 {
    let d = Utc::now().date_naive();
    let y = u64::try_from(d.year()).unwrap_or(2026);
    y.saturating_mul(10_000)
        .saturating_add(u64::from(d.month()).saturating_mul(100))
        .saturating_add(u64::from(d.day()))
}

fn default_board_period() -> String {
    let d = Utc::now().date_naive();
    let q = (d.month().saturating_sub(1) / 3).saturating_add(1);
    format!("{}-Q{q}", d.year())
}

async fn api_ngo_list_social_channels(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_SOCIAL, StateraDb::ngo_list_social_channels)
}

async fn api_ngo_upsert_social_channel(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertSocialChannelInput>,
) -> impl IntoResponse {
    let msg = format!("Saved NGO social channel {} ({})", inp.platform.trim(), inp.handle.trim());
    run_ngo_item(&st, &session, MOD_SOCIAL, &msg, |db, cid| db.ngo_upsert_social_channel(cid, &inp))
}

async fn api_ngo_list_promo_drops(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_SOCIAL, StateraDb::ngo_list_promo_drops)
}

async fn api_ngo_create_promo_drop(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut inp): Json<CreatePromoDropInput>,
) -> impl IntoResponse {
    inp.created_by.clone_from(&session.user_email);
    let msg = format!("Created NGO event promo drop '{}'", inp.event_title.trim());
    run_ngo_item(&st, &session, MOD_SOCIAL, &msg, |db, cid| db.ngo_create_promo_drop(cid, &inp))
}

async fn api_ngo_fanout_promo_drop(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(drop_id): AxumPath<u64>,
) -> impl IntoResponse {
    let cid = match guard_ngo_write(&st, &session, MOD_SOCIAL) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    match st.pool.write(|db| db.ngo_fanout_promo_drop(cid, drop_id)) {
        Ok(result) => {
            st.emit_for(
                cid,
                "ngo",
                &format!(
                    "Prepared promo ready-kit for drop #{drop_id} across {} channel(s) (not posted externally without bridge)",
                    result.dispatches.len()
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "posted_externally": false, "result": result }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ngo_list_target_groups(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_SOCIAL, StateraDb::ngo_list_target_groups)
}

async fn api_ngo_upsert_target_group(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertTargetGroupInput>,
) -> impl IntoResponse {
    let msg = format!("Saved NGO target group '{}' ({})", inp.name.trim(), inp.platform.trim());
    run_ngo_item(&st, &session, MOD_SOCIAL, &msg, |db, cid| db.ngo_upsert_target_group(cid, &inp))
}

async fn api_ngo_share_drop_to_group(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<ShareToGroupInput>,
) -> impl IntoResponse {
    if let Err(r) = guard_ngo_write(&st, &session, MOD_SOCIAL) {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.ngo_share_drop_to_group(cid, &inp)) {
        Ok(item) => {
            st.emit_for(cid, "ngo", &format!("Queued promo ready-kit #{} for target group #{} (external relay required)", inp.drop_id, inp.group_id));
            (StatusCode::OK, Json(json!({
                "ok": true,
                "item": item,
                "posted_externally": false,
                "external_bridge_required": true,
                "notice": "Share kit logged after anti-spam/cooldown checks. No external Telegram/Discord/WhatsApp API was called by Statera."
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct BannerAuditQuery {
    #[serde(default)]
    current_day: Option<u64>,
}

async fn api_ngo_audit_social_banners(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BannerAuditQuery>,
) -> impl IntoResponse {
    let day = q.current_day.filter(|&d| d > 0).unwrap_or_else(today_yyyymmdd);
    run_ngo_list(&st, &session, MOD_SOCIAL, |db, cid| db.ngo_audit_social_banners(cid, day))
}

async fn api_ngo_list_ad_grants(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_ADS, StateraDb::ngo_list_ad_grants)
}

async fn api_ngo_upsert_ad_grant(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertAdGrantCampaignInput>,
) -> impl IntoResponse {
    let msg = format!("Saved NGO Ad Grants campaign '{}'", inp.name.trim());
    run_ngo_item(&st, &session, MOD_ADS, &msg, |db, cid| db.ngo_upsert_ad_grant(cid, &inp))
}

async fn api_ngo_list_media_approvals(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_ADS, StateraDb::ngo_list_media_approvals)
}

async fn api_ngo_submit_media_approval(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<SubmitMediaApprovalInput>,
) -> impl IntoResponse {
    let msg = format!("Submitted NGO media approval '{}'", inp.title.trim());
    run_ngo_item(&st, &session, MOD_ADS, &msg, |db, cid| db.ngo_submit_media_approval(cid, &inp))
}

#[derive(Debug, Deserialize)]
struct ApproveMediaBody {
    #[serde(default, alias = "approved_hash")]
    expected_hash: String,
}

async fn api_ngo_approve_media(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ApproveMediaBody>,
) -> impl IntoResponse {
    let approved_by = session.user_email.clone();
    let inp = ApproveMediaInput {
        approved_by,
        expected_hash: b.expected_hash,
    };
    let msg = format!("Approved NGO media item #{id}");
    run_ngo_item(&st, &session, MOD_ADS, &msg, |db, cid| db.ngo_approve_media(cid, id, &inp))
}

#[derive(Debug, Deserialize)]
struct PublishMediaBody {
    #[serde(default)]
    current_payload: String,
}

async fn api_ngo_publish_media(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<PublishMediaBody>,
) -> impl IntoResponse {
    if let Err(r) = guard_ngo_write(&st, &session, MOD_ADS) {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.ngo_publish_media(cid, id, &b.current_payload)) {
        Ok(item) => {
            st.emit_for(cid, "ngo", &format!("Approved & finalized NGO media item #{id} (ready for external export)"));
            (StatusCode::OK, Json(json!({
                "ok": true,
                "item": item,
                "posted_externally": false,
                "external_bridge_required": true,
                "notice": "Content hash and budget cap verified locally. Export or connect an external ad/social bridge to publish externally."
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ngo_list_quotes(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_WATCH, StateraDb::ngo_list_verified_quotes)
}

async fn api_ngo_add_quote(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<AddVerifiedQuoteInput>,
) -> impl IntoResponse {
    let msg = format!("Indexed verified quote from {}", inp.author.trim());
    run_ngo_item(&st, &session, MOD_WATCH, &msg, |db, cid| db.ngo_add_verified_quote(cid, &inp))
}

#[derive(Debug, Deserialize)]
struct VerifyQuoteBody {
    candidate: String,
}

async fn api_ngo_verify_quote(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<VerifyQuoteBody>,
) -> impl IntoResponse {
    run_ngo_read_result(&st, &session, MOD_WATCH, |db, cid| db.ngo_verify_quote(cid, &b.candidate))
}

async fn api_ngo_list_aeo_articles(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_WATCH, StateraDb::ngo_list_aeo_articles)
}

async fn api_ngo_create_aeo_article(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateAeoArticleInput>,
) -> impl IntoResponse {
    let msg = format!("Saved NGO AEO article '{}'", inp.slug.trim());
    run_ngo_item(&st, &session, MOD_WATCH, &msg, |db, cid| db.ngo_create_aeo_article(cid, &inp))
}

async fn api_ngo_list_watch_items(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_WATCH, StateraDb::ngo_list_watch_items)
}

async fn api_ngo_record_watch_item(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<RecordWatchItemInput>,
) -> impl IntoResponse {
    let msg = format!("Recorded NGO media watch item from {}", inp.source.trim());
    run_ngo_item(&st, &session, MOD_WATCH, &msg, |db, cid| db.ngo_record_watch_item(cid, &inp))
}

async fn api_ngo_list_legal_reviews(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_WATCH, StateraDb::ngo_list_legal_reviews)
}

async fn api_ngo_create_legal_review(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<CreateLegalReviewInput>,
) -> impl IntoResponse {
    let msg = format!("Created NGO legal review '{}'", inp.title.trim());
    run_ngo_item(&st, &session, MOD_WATCH, &msg, |db, cid| db.ngo_create_legal_review(cid, &inp))
}

async fn api_ngo_list_field_devices(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    run_ngo_list(&st, &session, MOD_WATCH, StateraDb::ngo_list_field_devices)
}

async fn api_ngo_heartbeat_field_device(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<HeartbeatFieldDeviceInput>,
) -> impl IntoResponse {
    let msg = format!("Recorded heartbeat for NGO field device '{}'", inp.device_name.trim());
    run_ngo_item(&st, &session, MOD_WATCH, &msg, |db, cid| db.ngo_heartbeat_field_device(cid, &inp))
}

#[derive(Debug, Deserialize)]
struct BoardReportBody {
    #[serde(default = "default_board_period")]
    period_label: String,
    #[serde(default)]
    extra_ungrounded_metrics: u64,
}

async fn api_ngo_board_report(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BoardReportBody>,
) -> impl IntoResponse {
    let cid = match guard_ngo_read(&st, &session, MOD_WATCH) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let req = BoardReportRequest {
        period_label: b.period_label,
        extra_ungrounded_metrics: b.extra_ungrounded_metrics,
    };
    match st.pool.read(|db| db.ngo_generate_board_report(cid, &req)) {
        Ok(report) => {
            (StatusCode::OK, Json(json!({ "ok": true, "report": report }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

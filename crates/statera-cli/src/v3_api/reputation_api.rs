//! Opt-In `reputation-reach` HTTP API:
//! - `GET  /api/v3/reputation/overview?venue=...` — aspect sentiment radar + consolidated reach card
//! - `POST /api/v3/reputation/reviews/ingest` — idempotent single/batch review ingestion + auto-scoring
//! - `POST /api/v3/reputation/reviews/{id}/reply-draft` — save/approve owner reply draft (draft-only)
//! - `POST /api/v3/reputation/presence/upsert` — idempotent single/batch external listing/event upsert
//! - `POST /api/v3/reputation/presence/request-scrape` — queue an AI agent scrape sweep across all places

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::sentiment::aspects_for_preset;
use statera_store::reputation_store::{IngestReviewInput, UpsertListingInput};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

pub fn reputation_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/reputation/overview", get(api_reputation_overview))
        .route("/api/v3/reputation/reviews/ingest", post(api_reputation_ingest_reviews))
        .route(
            "/api/v3/reputation/reviews/{id}/reply-draft",
            post(api_reputation_reply_draft),
        )
        .route("/api/v3/reputation/presence/upsert", post(api_presence_upsert))
        .route(
            "/api/v3/reputation/presence/request-scrape",
            post(api_presence_request_scrape),
        )
        .merge(crate::v3_api::phase17_api::phase17_routes())
}

fn require_reputation_module(st: &AppState, cid: u64) -> Result<(), axum::response::Response> {
    match st.pool.read(|db| db.is_module_enabled(cid, "reputation-reach")) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'reputation-reach' is disabled for this company (enable it in Modules Manager)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

#[derive(Debug, Deserialize)]
struct OverviewQuery {
    #[serde(default)]
    venue: Option<String>,
    #[serde(default)]
    preset: Option<String>,
}

async fn api_reputation_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<OverviewQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    let req_venue = q.venue.as_deref().map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"));
    if let Some(vn) = req_venue
        && let Err(resp) = crate::web::auth::enforce_venue_access(&session, vn)
    {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reputation_module(&st, cid) {
        return resp;
    }
    let effective_venue = if req_venue.is_some() {
        req_venue
    } else if session.allowed_venues.len() == 1 {
        Some(session.allowed_venues[0].as_str())
    } else {
        None
    };
    match st.pool.read(|db| db.reputation_and_reach_overview_scoped(cid, effective_venue, &session.allowed_venues)) {
        Ok(mut overview) => {
            let active_preset = q.preset.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&overview.preset).to_owned();
            let catalog = aspects_for_preset(&active_preset);
            if q.preset.as_deref().is_some_and(|p| !p.trim().is_empty() && p != overview.preset) {
                struct AspectAcc {
                    label: String,
                    sum: i64,
                    mentions: usize,
                    positive: usize,
                    negative: usize,
                    praise: String,
                    complaint: String,
                }
                let mut acc: std::collections::BTreeMap<String, AspectAcc> = std::collections::BTreeMap::new();
                for rev in &mut overview.reviews {
                    let res = statera_core::sentiment::analyze_review_sentiment(
                        &rev.review_text,
                        rev.rating_tenths,
                        &active_preset,
                    );
                    rev.aspects = res.aspects;
                    for hit in &rev.aspects {
                        let e = acc.entry(hit.aspect.clone()).or_insert_with(|| AspectAcc {
                            label: hit.label.clone(),
                            sum: 0,
                            mentions: 0,
                            positive: 0,
                            negative: 0,
                            praise: String::new(),
                            complaint: String::new(),
                        });
                        e.sum = e.sum.saturating_add(i64::from(hit.score));
                        e.mentions += 1;
                        if hit.score >= 20 {
                            e.positive += 1;
                            if e.praise.is_empty() { e.praise.clone_from(&hit.excerpt); }
                        } else if hit.score <= -15 {
                            e.negative += 1;
                            if e.complaint.is_empty() { e.complaint.clone_from(&hit.excerpt); }
                        }
                    }
                }
                overview.aspects = acc
                    .into_iter()
                    .map(|(aspect, a)| {
                        let avg_score = i32::try_from(a.sum / i64::try_from(a.mentions.max(1)).unwrap_or(1)).unwrap_or(0);
                        statera_store::reputation_store::AspectSummary {
                            aspect,
                            label: a.label,
                            avg_score,
                            mentions: a.mentions,
                            positive_count: a.positive,
                            negative_count: a.negative,
                            sample_praise: a.praise,
                            sample_complaint: a.complaint,
                        }
                    })
                    .collect();
                overview.preset.clone_from(&active_preset);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "overview": overview,
                    "aspects_catalog": catalog,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct IngestReviewsBody {
    #[serde(default)]
    review: Option<IngestReviewInput>,
    #[serde(default)]
    reviews: Vec<IngestReviewInput>,
}

async fn api_reputation_ingest_reviews(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<IngestReviewsBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reputation_module(&st, cid) {
        return resp;
    }
    let mut batch = b.reviews;
    if let Some(single) = b.review {
        batch.push(single);
    }
    if batch.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Provide 'review' or non-empty 'reviews' array");
    }
    if !session.allowed_venues.is_empty() {
        for item in &batch {
            if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &item.venue_name) {
                return resp;
            }
        }
    }
    let allowed = session.allowed_venues;
    match st.pool.write(|db| {
        let mut ids = Vec::with_capacity(batch.len());
        for item in &batch {
            ids.push(db.upsert_sentiment_review_scoped(cid, item, &allowed)?);
        }
        Ok(ids)
    }) {
        Ok(ids) => {
            let mut venues: Vec<&str> = batch.iter().map(|i| i.venue_name.trim()).filter(|v| !v.is_empty()).collect();
            venues.sort_unstable();
            venues.dedup();
            if venues.is_empty() {
                st.emit_for(cid, "marketing", &format!("Ingested {} review(s) into Sentiment Radar", ids.len()));
            } else {
                for v in venues { st.emit_for_venue(cid, v, "marketing", &format!("Ingested {} review(s) into Sentiment Radar", ids.len())); }
            }
            (StatusCode::CREATED, Json(json!({ "ok": true, "ingested": ids.len(), "ids": ids }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ReplyDraftBody {
    reply_draft: String,
    #[serde(default = "default_reply_status")]
    reply_status: String,
}

fn default_reply_status() -> String { "approved".to_owned() }

async fn api_reputation_reply_draft(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(review_id): AxumPath<u64>,
    Json(b): Json<ReplyDraftBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reputation_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| {
        let rev_venue = db.get_sentiment_review_venue(cid, review_id).unwrap_or_default();
        if !session.allowed_venues.is_empty() {
            crate::web::auth::check_venue_store(&session, &rev_venue)?;
        }
        let ok = db.save_review_reply_draft(cid, review_id, &b.reply_draft, &b.reply_status)?;
        Ok((ok, rev_venue))
    }) {
        Ok((true, vname)) => {
            st.emit_for_venue(cid, &vname, "marketing", &format!("Updated review #{review_id} reply draft ({})", b.reply_status));
            (StatusCode::OK, Json(json!({ "ok": true, "id": review_id, "reply_status": b.reply_status }))).into_response()
        }
        Ok((false, _)) => json_err(StatusCode::NOT_FOUND, "Review not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct UpsertPresenceBody {
    #[serde(default)]
    listing: Option<UpsertListingInput>,
    #[serde(default)]
    listings: Vec<UpsertListingInput>,
}

async fn api_presence_upsert(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpsertPresenceBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reputation_module(&st, cid) {
        return resp;
    }
    let mut batch = b.listings;
    if let Some(single) = b.listing {
        batch.push(single);
    }
    if batch.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Provide 'listing' or non-empty 'listings' array");
    }
    if !session.allowed_venues.is_empty() {
        for item in &batch {
            if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &item.venue_name) {
                return resp;
            }
        }
    }
    let allowed = session.allowed_venues;
    match st.pool.write(|db| {
        let mut ids = Vec::with_capacity(batch.len());
        for item in &batch {
            ids.push(db.upsert_web_presence_listing_scoped(cid, item, &allowed)?);
        }
        Ok(ids)
    }) {
        Ok(ids) => {
            let mut venues: Vec<&str> = batch.iter().map(|i| i.venue_name.trim()).filter(|v| !v.is_empty()).collect();
            venues.sort_unstable();
            venues.dedup();
            if venues.is_empty() {
                st.emit_for(cid, "marketing", &format!("Synced {} external web listing(s)", ids.len()));
            } else {
                for v in venues { st.emit_for_venue(cid, v, "marketing", &format!("Synced {} external web listing(s)", ids.len())); }
            }
            (StatusCode::CREATED, Json(json!({ "ok": true, "synced": ids.len(), "ids": ids }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ScrapeRequestBody {
    #[serde(default)]
    venue_name: String,
    #[serde(default)]
    targets: Vec<String>,
}

async fn api_presence_request_scrape(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ScrapeRequestBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_reputation_module(&st, cid) {
        return resp;
    }
    let scope = if b.venue_name.trim().is_empty() || b.venue_name == "ALL" {
        if !session.allowed_venues.is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Venue-scoped managers must specify an authorized venue for scrape requests");
        }
        "All Venues".to_owned()
    } else {
        if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &b.venue_name) {
            return resp;
        }
        b.venue_name.trim().to_owned()
    };
    let targets = if b.targets.is_empty() {
        "Google Maps, TripAdvisor, EventInc, Hochzeitsportal24, Instagram, Facebook Event Pages, Lieferando/Wolt/Uber Eats".to_owned()
    } else {
        b.targets.join(", ")
    };
    let title = format!("Scrape external web presence, event pages & reviews ({scope})");
    let body = format!(
        "Requested by {}. Scrape latest reach, clicks, opening-hours NAP consistency, and new reviews across: {targets}. Push fresh snapshots via MCP `statera_web_presence` (`upsert_listings`) & `statera_sentiment` (`ingest_reviews`).",
        session.user_email
    );
    match st.pool.write(|db| {
        db.create_agent_note(cid, "scrape_task", "reputation-scrape", &title, &body, "normal", &session.user_email)
    }) {
        Ok(note) => {
            let emit_v = if scope == "All Venues" { "" } else { scope.as_str() };
            st.emit_for_venue(cid, emit_v, "marketing", &format!("Queued agent research task #{} — not live-scraped by server", note.id));
            (StatusCode::CREATED, Json(json!({ "ok": true, "scraped_by_server": false, "agent_task_queued": true, "agent_note_id": note.id, "title": title }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

//! Wave 2.1 & 2.2 Operational HTTP APIs:
//! - Server-persisted `ink.js` canvas annotations (`GET/POST /api/v3/ink/{scope}`)
//! - Decision Cards + Huly importer, SOP checklists, Non-Zeroing Mail Triage
//! - Venue CMS, Digital Signage, Media/Photo Vault, Social Planner & 0%-Fee Event Ticketing (`cms_ticketing`).

pub mod cms_ticketing;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Action;
use statera_store::ops::HulyImportItem;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_venue_access, json_err, store_err_response};

fn enforce_ink_scope(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
    scope: &str,
) -> Result<(), axum::response::Response> {
    if session.allowed_venues.is_empty() {
        return Ok(());
    }
    if let Some(rest) = scope.strip_prefix("venue:") {
        let venue = rest.split(':').next().unwrap_or("").trim();
        return enforce_venue_access(session, venue);
    }
    if let Some(rest) = scope.strip_prefix("booking:") {
        let Ok(bid) = rest.split(':').next().unwrap_or("").trim().parse::<u64>() else {
            return Err(json_err(StatusCode::FORBIDDEN, "Invalid booking ink scope"));
        };
        let cid = session.active_company_id;
        return match st.pool.read(|db| {
            Ok(db.list_banquet_bookings(cid)?.into_iter().find(|b| b.id == bid).map(|b| b.venue_name))
        }) {
            Ok(Some(venue_name)) => enforce_venue_access(session, &venue_name),
            Ok(None) => Err(json_err(StatusCode::FORBIDDEN, "Booking not found in allowed venue scope")),
            Err(e) => Err(store_err_response(&e)),
        };
    }
    deny_venue_scoped(session, "company ink canvas annotations")
}

pub async fn api_v3_get_ink(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(scope): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = enforce_ink_scope(&st, &session, &scope) { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.get_ink_annotation(cid, &scope)) {
        Ok(ann) => (StatusCode::OK, Json(json!({ "ok": true, "annotation": ann }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SaveInkBody {
    pub strokes_json: String,
}

pub async fn api_v3_save_ink(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(scope): AxumPath<String>,
    Json(b): Json<SaveInkBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = enforce_ink_scope(&st, &session, &scope) { return resp; }
    let cid = session.active_company_id;
    let email = session.user_email;
    match st
        .pool
        .write(|db| db.save_ink_annotation(cid, &scope, &email, &b.strokes_json))
    {
        Ok(ann) => (StatusCode::OK, Json(json!({ "ok": true, "annotation": ann }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct DecisionBody {
    #[serde(default = "default_gen")]
    pub project_name: String,
    pub title: String,
    #[serde(default)]
    pub context_md: String,
    #[serde(default = "default_arr")]
    pub options_json: String,
    #[serde(default)]
    pub decision_text: String,
    #[serde(default = "default_prop")]
    pub status: String,
}

fn default_gen() -> String { "General".to_owned() }
fn default_arr() -> String { "[]".to_owned() }
fn default_prop() -> String { "proposed".to_owned() }

pub async fn api_v3_list_decisions(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company management decisions") { return resp; }
    match st.pool.read(|db| db.list_decision_cards(session.active_company_id)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "decisions": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_upsert_decision(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DecisionBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company management decisions") { return resp; }
    let cid = session.active_company_id;
    let email = session.user_email;
    match st.pool.write(|db| {
        db.upsert_decision_card(
            cid,
            &b.project_name,
            &b.title,
            &b.context_md,
            &b.options_json,
            &b.decision_text,
            &b.status,
            &email,
            None,
            None,
        )
    }) {
        Ok(card) => (StatusCode::OK, Json(json!({ "ok": true, "decision": card }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct HulyImportBody {
    pub items: Vec<HulyImportItem>,
}

pub async fn api_v3_import_huly(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<HulyImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company Huly decision imports") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.import_huly_decisions(cid, &b.items)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "imported": rows.len(), "decisions": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SopBody {
    #[serde(default)]
    pub venue_name: String,
    pub title: String,
    #[serde(default = "default_ops")]
    pub category: String,
    #[serde(default = "default_arr")]
    pub items_json: String,
}

fn default_ops() -> String { "ops".to_owned() }

pub async fn api_v3_upsert_sop(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SopBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if !session.allowed_venues.is_empty() {
        if b.venue_name.trim().is_empty() {
            return json_err(StatusCode::FORBIDDEN, "venue-scoped staff must specify an allowed venue_name for SOP checklists");
        }
        if let Err(resp) = enforce_venue_access(&session, &b.venue_name) { return resp; }
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.upsert_sop_checklist(cid, &b.venue_name, &b.title, &b.category, &b.items_json))
    {
        Ok(sop) => (StatusCode::OK, Json(json!({ "ok": true, "sop": sop }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct MailTriageBody {
    pub thread_ref: String,
    #[serde(default)]
    pub sender_email: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default = "default_open")]
    pub status: String,
    #[serde(default = "default_obj_val")]
    pub facts: Value,
    #[serde(default)]
    pub summary: String,
}

fn default_open() -> String { "open".to_owned() }
fn default_obj_val() -> Value { json!({}) }

pub async fn api_v3_mail_triage(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MailTriageBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company mail triage") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_mail_triage_item(
            cid,
            &b.thread_ref,
            &b.sender_email,
            &b.subject,
            &b.status,
            &b.facts,
            &b.summary,
        )
    }) {
        Ok(item) => (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_ops_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/signage/{venue}/{screen}", get(cms_ticketing::public_signage_html))
        .route("/events/{slug}", get(cms_ticketing::public_event_page))
        .route(
            "/api/v3/public/events/{slug}/checkout",
            post(cms_ticketing::api_v3_public_ticket_checkout),
        )
        .route(
            "/api/v3/public/tickets/{code}/qr.svg",
            get(cms_ticketing::api_v3_public_ticket_qr),
        )
}

pub fn attach_ops_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/ink/{scope}", get(api_v3_get_ink).post(api_v3_save_ink))
        .route("/api/v3/decisions", get(api_v3_list_decisions).post(api_v3_upsert_decision))
        .route("/api/v3/decisions/import-huly", post(api_v3_import_huly))
        .route("/api/v3/sops", post(api_v3_upsert_sop))
        .route("/api/v3/mail-triage", post(api_v3_mail_triage))
        .route("/api/v3/cms/sites", post(cms_ticketing::api_v3_upsert_cms_site))
        .route(
            "/api/v3/cms/sites/{slug}/publish",
            post(cms_ticketing::api_v3_publish_cms_site),
        )
        .route("/api/v3/cms/signage", post(cms_ticketing::api_v3_upsert_signage))
        .route("/api/v3/media", post(cms_ticketing::api_v3_ingest_media))
        .route("/api/v3/media/{id}/approve", post(cms_ticketing::api_v3_approve_media))
        .route("/api/v3/social/posts", post(cms_ticketing::api_v3_create_social_post))
        .route(
            "/api/v3/social/posts/{id}/publish",
            post(cms_ticketing::api_v3_publish_social_post),
        )
        .route("/api/v3/events", post(cms_ticketing::api_v3_upsert_event))
}

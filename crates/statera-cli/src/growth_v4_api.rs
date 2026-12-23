//! Phase 4 Complete Growth & Agency HTTP API (`#1–#36`).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::crm_parity::DomainAst;
use statera_store::growth_v4::AdversarialCrmContact;
use statera_store::growth_v4::agency_ai::SignedAgencySnapshot;
use statera_store::growth_v4::comms_cal::{LIVECHAT_WIDGET_JS, SipCallWebhookInput};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub async fn public_livechat_widget_js() -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::HeaderName::from_static("cross-origin-resource-policy"), "cross-origin"),
        ],
        LIVECHAT_WIDGET_JS,
    )
}

pub async fn public_cors_preflight() -> impl IntoResponse {
    (
        StatusCode::NO_CONTENT,
        [
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS"),
            (header::ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type"),
            (header::ACCESS_CONTROL_MAX_AGE, "86400"),
        ],
    )
}

#[derive(Debug, Deserialize)]
pub struct PublicChatMsgBody {
    pub visitor_uid: String,
    pub message: String,
    #[serde(default = "default_cid")]
    pub company_id: u64,
}
const fn default_cid() -> u64 { 1 }

pub async fn api_v3_public_chat_message(
    State(st): State<AppState>,
    Json(b): Json<PublicChatMsgBody>,
) -> impl IntoResponse {
    let mut resp = if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, 1, &["support-desk", "growth-automation"]) {
        r
    } else {
        let _ = b.company_id;
        let msg = b.message.trim();
        if msg.is_empty() || msg.chars().count() > 2_000 || b.visitor_uid.trim().is_empty() || b.visitor_uid.chars().count() > 120 {
            json_err(StatusCode::BAD_REQUEST, "valid visitor_uid and message (1..=2000 chars) required")
        } else {
            match st.pool.write(|db| db.record_chat_widget_message(1, b.visitor_uid.trim(), msg)) {
                Ok(cnt) => (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "message_count": cnt, "reply": "Vielen Dank! Unser Team meldet sich sofort." })),
                )
                    .into_response(),
                Err(e) => store_err_response(&e),
            }
        }
    };
    resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header::HeaderValue::from_static("*"));
    resp
}

pub async fn webhook_sip_provider(
    State(st): State<AppState>,
    AxumPath(provider): AxumPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, 1, "growth-automation") {
        return r;
    }
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !statera_pqc::verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &body, sig) {
        return json_err(
            StatusCode::UNAUTHORIZED,
            "Invalid or missing x-statera-signature HMAC",
        );
    }
    let mut b: SipCallWebhookInput = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid SIP webhook JSON: {e}")),
    };
    if b.provider.is_empty() {
        b.provider = provider;
    }
    match st.pool.write(|db| db.ingest_sip_call_event(1, &b)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "call": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SmartListBody {
    pub name: String,
    pub domain: DomainAst,
}

pub async fn api_v3_smart_list_eval(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SmartListBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM smart lists") { return resp; }
    match st.pool.write(|db| db.upsert_and_eval_smart_list(session.active_company_id, &b.name, &b.domain)) {
        Ok(ids) => (StatusCode::OK, Json(json!({ "ok": true, "matched_contact_ids": ids }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct WorkflowDispatchBody {
    pub contact_id: u64,
    pub trigger_id: String,
    pub action_id: String,
    #[serde(default)]
    pub visits: u64,
    #[serde(default = "default_max_v")]
    pub max_visits: u64,
}
const fn default_max_v() -> u64 { 5 }

pub async fn api_v3_workflow_registry_dispatch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<WorkflowDispatchBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company workflow dispatch") { return resp; }
    match st.pool.read(|db| {
        db.dispatch_typed_workflow_action(
            session.active_company_id,
            b.contact_id,
            &b.trigger_id,
            &b.action_id,
            b.visits,
            b.max_visits,
        )
    }) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "dispatch": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_crm_import_contacts(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(contacts): Json<Vec<AdversarialCrmContact>>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM contact import") { return resp; }
    match st.pool.write(|db| db.import_adversarial_crm_batch(session.active_company_id, &contacts)) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AiKbIndexBody {
    pub source_url: String,
    pub title: String,
    pub body_text: String,
}

pub async fn api_v3_ai_kb_index(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AiKbIndexBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company AI knowledge base") { return resp; }
    match st.pool.write(|db| db.index_ai_kb_doc(session.active_company_id, &b.source_url, &b.title, &b.body_text)) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "doc_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AiKbQueryBody {
    pub query: String,
}

pub async fn api_v3_ai_kb_search(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AiKbQueryBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company AI knowledge base") { return resp; }
    match st.pool.read(|db| db.search_ai_kb(session.active_company_id, &b.query, 5)) {
        Ok(hits) => (StatusCode::OK, Json(json!({ "ok": true, "hits": hits }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ApplyAgencySnapBody {
    pub snapshot: SignedAgencySnapshot,
    #[serde(default)]
    pub explicit_override: bool,
}

pub async fn api_v3_agency_snapshot_apply(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ApplyAgencySnapBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company agency snapshots") { return resp; }
    match st.pool.write(|db| {
        db.apply_signed_agency_snapshot(session.active_company_id, &b.snapshot, b.explicit_override)
    }) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "audit": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_growth_v4_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/widget.js", get(public_livechat_widget_js))
        .route("/api/v3/public/chat/message", post(api_v3_public_chat_message).options(public_cors_preflight))
        .route("/webhooks/sip/{provider}", post(webhook_sip_provider))
}

pub fn attach_growth_v4_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/crm/smart-lists/eval", post(api_v3_smart_list_eval))
        .route("/api/v3/workflows/registry/dispatch", post(api_v3_workflow_registry_dispatch))
        .route("/api/v3/crm/import-contacts", post(api_v3_crm_import_contacts))
        .route("/api/v3/ai/kb/index", post(api_v3_ai_kb_index))
        .route("/api/v3/ai/kb/search", post(api_v3_ai_kb_search))
        .route("/api/v3/agency/snapshots/apply", post(api_v3_agency_snapshot_apply))
}

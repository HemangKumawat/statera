//! Axum router, persistent WAL [`DbPool`], default-deny auth boundary, `O(1)` `/up` healthcheck,
//! live SSE broadcast channel, and optional native `TLS 1.3` `X25519MLKEM768` transport.

pub mod auth;
pub mod blackbox_ring;
pub mod google_sso;
pub mod live;
pub mod module_gate;
pub mod origin_security;
pub mod passkey_routes;
pub mod staff_passkey_api;
pub mod tls;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub use live::{LiveEvent, LiveEventLog};

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use statera_core::banking::Action;
use statera_core::connectors::{ThreadWebhookEvent, WebhookOutcome, default_dhh_connector_suite};
use statera_store::pool::DbPool;
use statera_store::slice9::FiscalMode;
use tokio::sync::broadcast;

use crate::web::auth::{
    AuthCtx, api_auth_login, api_auth_logout, api_auth_me, api_auth_switch_company,
    api_auth_totp_stepup, api_auth_webauthn_challenge, api_auth_webauthn_verify, enforce_cedar,
    json_err, require_auth, security_and_csrf_layer, store_err_response,
};

#[derive(Clone, Debug)]
pub struct AppState {
    pub db_path: Arc<PathBuf>,
    pub pool: Arc<DbPool>,
    pub webhook_secret: Arc<String>,
    pub fiscal_mode: FiscalMode,
    pub tls_enabled: bool,
    pub events: Arc<Mutex<LiveEventLog>>,
    pub tx_live: broadcast::Sender<LiveEvent>,
    pub blackbox_ring: blackbox_ring::BlackboxRing,
    pub eric_sidecar_url: Option<Arc<String>>,
    pub elster_hersteller_id: Option<Arc<String>>,
    pub mock_bank_loopback_port: Option<u16>,
    pub google_sso: Option<Arc<google_sso::GoogleSsoConfig>>,
    pub google_sso_states: google_sso::GoogleSsoStateStore,
    pub mail_oauth_states: crate::transports::mail_oauth::MailOAuthStateStore,
}

impl AppState {
    pub fn open(
        db_path: PathBuf,
        webhook_secret: String,
        fiscal_mode: FiscalMode,
        tls_enabled: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let pool = DbPool::open(&db_path, 4)?;
        pool.write(|db| {
            db.verify_audit_key_if_initialized()?;
            let (tip_ok, _) = db.verify_tip_fast()?;
            if !tip_ok {
                return Err(statera_store::db::StoreError::Integrity(
                    "audit_chain tip cryptographic verification failed at startup".to_owned(),
                ));
            }
            db.enforce_and_record_fiscal_mode(fiscal_mode == FiscalMode::DeProd)
        })?;
        let (tx_live, _) = broadcast::channel(256);
        Ok(Self {
            db_path: Arc::new(db_path),
            pool: Arc::new(pool),
            webhook_secret: Arc::new(webhook_secret),
            fiscal_mode,
            tls_enabled,
            events: Arc::new(Mutex::new(LiveEventLog::default())),
            tx_live,
            blackbox_ring: blackbox_ring::BlackboxRing::default(),
            eric_sidecar_url: std::env::var("STATERA_ERIC_SIDECAR_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(Arc::new),
            elster_hersteller_id: std::env::var("STATERA_ELSTER_HERSTELLER_ID")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(Arc::new),
            mock_bank_loopback_port: None,
            google_sso: google_sso::GoogleSsoConfig::from_env_for_mode(fiscal_mode).map(Arc::new),
            google_sso_states: google_sso::GoogleSsoStateStore::default(),
            mail_oauth_states: crate::transports::mail_oauth::MailOAuthStateStore::default(),
        })
    }

    pub fn emit(&self, topic: &str, summary: &str) {
        self.emit_scoped(None, None, topic, summary);
    }

    pub fn emit_for(&self, company_id: u64, topic: &str, summary: &str) {
        self.emit_scoped(Some(company_id), None, topic, summary);
    }

    pub fn emit_for_venue(&self, company_id: u64, venue_name: &str, topic: &str, summary: &str) {
        let vn = venue_name.trim();
        self.emit_scoped(Some(company_id), (!vn.is_empty()).then_some(vn), topic, summary);
    }

    fn emit_scoped(&self, company_id: Option<u64>, venue_name: Option<&str>, topic: &str, summary: &str) {
        if let Ok(mut guard) = self.events.lock() {
            let ev = guard.push_for_venue(company_id, venue_name.map(str::to_owned), topic, summary);
            let _ = self.tx_live.send(ev);
        }
    }

    pub fn current_seq(&self) -> u64 {
        self.events.lock().map_or(0, |g| g.seq)
    }

    pub fn events_since(&self, since: u64) -> (u64, Vec<LiveEvent>) {
        self.events.lock().map_or_else(|_| (0, Vec::new()), |g| g.since(since))
    }

    pub fn events_since_for(
        &self,
        since: u64,
        company_id: u64,
        allow_global: bool,
    ) -> (u64, Vec<LiveEvent>) {
        self.events
            .lock()
            .map_or_else(|_| (0, Vec::new()), |g| g.since_for(since, company_id, allow_global))
    }
}

/// Fast `O(1)` readiness check (`GET /up`): checks persistent WAL reader & latest `ML-DSA-65` tip
/// without blocking on long writer ops (e.g. hot `VACUUM INTO` backups).
async fn health_up(State(st): State<AppState>) -> impl IntoResponse {
    match st.pool.read(statera_store::db::StateraDb::verify_tip_fast) {
        Ok((true, _)) => (StatusCode::OK, "ok"),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "degraded"),
    }
}

async fn api_verify(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "company ledger verification") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.verify_company(cid)) {
        Ok(rep) => (StatusCode::OK, Json(json!(rep))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_connectors() -> impl IntoResponse {
    Json(default_dhh_connector_suite())
}

async fn api_describe(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "company ledger verification") { return resp; }
    let cid = session.active_company_id;
    let rep = match st.pool.read(|db| db.verify_company(cid)) {
        Ok(r) => r,
        Err(e) => return store_err_response(&e),
    };
    (StatusCode::OK, Json(json!({
        "product": "Statera",
        "version": statera_core::ota_update::compiled_release_version(),
        "fiscal_mode": st.fiscal_mode.as_str(),
        "once_compatible": true,
        "omarchy_server_door": "statera door",
        "mcp_entrypoint": "statera mcp",
        "thread_hook_route": "POST /threads/hooks/{source}",
        "auth_routes": [
            "POST /api/v3/auth/login", "POST /api/v3/auth/logout", "GET /api/v3/auth/me",
            "POST /api/v3/auth/switch-company", "POST /api/v3/auth/webauthn/challenge",
            "POST /api/v3/auth/webauthn/verify", "POST /api/v3/auth/totp/stepup"
        ],
        "stream_route": "GET /api/v3/stream",
        "json_2_route": "POST /json/2/{model}/{method} (Authorization: bearer <token>)",
        "web_version_route": "GET /web/version",
        "lean_theorems": statera_core::LEAN_THEOREMS,
        "verification": rep,
    })))
    .into_response()
}

async fn thread_webhook_ingest(
    State(st): State<AppState>,
    AxumPath(source): AxumPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !statera_pqc::verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &body, sig) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "outcome": "rejected_bad_hmac" })),
        )
            .into_response();
    }
    let Ok(mut event) = serde_json::from_slice::<ThreadWebhookEvent>(&body) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid statera.thread/1 JSON payload");
    };
    if event.source.is_empty() {
        event.source = source;
    }
    match st
        .pool
        .write(|db| db.ingest_thread_webhook(&body, sig, st.webhook_secret.as_bytes(), &event))
    {
        Ok(res) if res.outcome == WebhookOutcome::RejectedBadHmac => {
            (StatusCode::UNAUTHORIZED, Json(json!(res))).into_response()
        }
        Ok(res) => (StatusCode::OK, Json(json!(res))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_threads(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = crate::v3_api::backup_onboarding_api::require_full_instance_owner(&st, &session) { return resp; }
    match st.pool.read(statera_store::db::StateraDb::list_thread_events) {
        Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_approvals(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot access company workflow approvals");
    }
    if let Err(resp) = auth::deny_external_fiscal(&session, "workflow approvals") { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "workflow approvals") { return resp; }
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_proposals_for_company(cid)) {
        Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_approve_proposal(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "proposal approvals") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.approve_proposal_for_company(cid, id)) {
        Ok(res) => (StatusCode::OK, Json(json!(res))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn erp_json1_moves(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "JSON-1 journal moves") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_journal_moves(cid)) {
        Ok(mut moves) => {
            if session.role == statera_core::banking::Role::AiAgent { moves.iter_mut().for_each(crate::json2::redact_ai_journal_move); }
            (StatusCode::OK, Json(json!({ "model": "account.move", "count": moves.len(), "records": moves }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn erp_json1_trial_balance(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "JSON-1 trial balance") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.trial_balance(cid)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "model": "account.trial_balance", "count": rows.len(), "records": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn erp_json1_products(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "JSON-1 products") { return resp; }
    if matches!(session.role, statera_core::banking::Role::Betriebspruefer | statera_core::banking::Role::TaxAdvisor | statera_core::banking::Role::AiAgent) {
        return json_err(StatusCode::FORBIDDEN, "External fiscal / AI agent scope excludes operational product inventory");
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_products(cid)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "model": "product.product", "count": rows.len(), "records": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn erp_json1_orders(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "JSON-1 sales orders") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_sales_orders(cid)) {
        Ok(mut rows) => {
            if session.role == statera_core::banking::Role::AiAgent { for o in &mut rows { crate::json2::redact_ai_order(o); } }
            (StatusCode::OK, Json(json!({ "model": "sale.order", "count": rows.len(), "records": rows }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn erp_json1_pos_sessions(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "JSON-1 POS sessions") { return resp; }
    if matches!(session.role, statera_core::banking::Role::AiAgent) {
        return json_err(StatusCode::FORBIDDEN, "AI agent scope excludes operational POS sessions");
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_pos_sessions(cid)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "model": "pos.session", "count": rows.len(), "records": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn erp_json1_stock_quant(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = auth::deny_venue_scoped(&session, "JSON-1 stock quants") { return resp; }
    if matches!(session.role, statera_core::banking::Role::Betriebspruefer | statera_core::banking::Role::TaxAdvisor | statera_core::banking::Role::AiAgent) {
        return json_err(StatusCode::FORBIDDEN, "External fiscal / AI agent scope excludes operational stock quantities");
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_stock_quants(cid)) {
        Ok(rows) => {
            let records: Vec<_> = rows.into_iter().map(|(product_id, location_id, qty)| {
                json!({ "product_id": product_id, "location_id": location_id, "quantity": qty })
            }).collect();
            (StatusCode::OK, Json(json!({ "model": "stock.quant", "count": records.len(), "records": records }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// Build the full Axum [`Router`] with explicit public vs default-deny authenticated split (`D1`).
///
/// Legacy `/ui/*` and `/legacy` SSR routes are completely deleted.
pub fn build_router(state: AppState) -> Router {
    let public = crate::web::google_sso::attach_google_sso_public_routes(
        crate::v3_api::blackbox_api::attach_pwa_public_routes(
        crate::v3_api::delivery_api::attach_delivery_public_routes(
        crate::web::passkey_routes::attach_passkey_public_routes(
        crate::v3_api::reservations_api::attach_reservations_public_routes(
            crate::support_api::attach_support_public_routes(
                crate::growth_v4_api::attach_growth_v4_public_routes(
                    crate::ops_api::attach_ops_public_routes(
                        crate::transports::attach_transport_public_routes(
                            crate::v3_api::attach_v3_public_routes(crate::v2_api::attach_v2_public_routes(
                                Router::new()
                                    .route("/", get(crate::v2_api::serve_spa_index))
                                    .route("/up", get(health_up))
                                    .route("/health", get(health_up))
                                    .route("/llms.txt", get(crate::v3_api::agent_native_api::api_llms_txt))
                                    .route("/agent-build-guide.md", get(crate::v3_api::agent_native_api::api_agent_build_guide))
                                    .route("/web/version", get(crate::json2::web_version))
                                    .route(
                                        "/xmlrpc",
                                        post(crate::json2::deprecated_legacy_rpc)
                                            .get(crate::json2::deprecated_legacy_rpc),
                                    )
                                    .route(
                                        "/jsonrpc",
                                        post(crate::json2::deprecated_legacy_rpc)
                                            .get(crate::json2::deprecated_legacy_rpc),
                                    )
                                    .route("/json/2/{model}/{method}", post(crate::json2::json2_dispatch))
                                    .route("/t.js", get(crate::s7_web::tracking_js))
                                    .route("/t/collect", post(crate::s7_web::tracking_collect))
                                    .route("/r/{slug}", get(crate::s7_web::trigger_link_redirect))
                                    .route("/webhooks/meta/lead", post(crate::s7_web::webhook_meta_lead))
                                    .route("/webhooks/gbp/review", post(crate::s7_web::webhook_gbp_review))
                                    .route("/threads/hooks/{source}", post(thread_webhook_ingest))
                                    .route("/api/v3/auth/login", post(api_auth_login))
                                    .route("/api/v3/auth/logout", post(api_auth_logout))
                                    .route("/api/v3/auth/me", get(api_auth_me)),
                            )),
                        ),
                    ),
                ),
            ),
        ),
    ))));

    let protected = crate::v3_api::omarchy_workflows_api::attach_omarchy_workflow_routes(
        crate::v3_api::delivery_api::attach_delivery_protected_routes(
        crate::web::passkey_routes::attach_passkey_protected_routes(
        crate::v3_api::reservations_api::attach_reservations_protected_routes(
        crate::support_api::attach_support_protected_routes(
        crate::growth_v4_api::attach_growth_v4_protected_routes(
        crate::enterprise_api::attach_enterprise_protected_routes(
        crate::compliance_api::attach_compliance_protected_routes(
        crate::ops_api::attach_ops_protected_routes(
            crate::banking_live::attach_banking_protected_routes(
                crate::tse_live::attach_tse_protected_routes(
                    crate::fiscal_api::attach_fiscal_protected_routes(
                        crate::transports::attach_transport_protected_routes(
                            crate::v3_api::attach_v3_protected_routes(
                                crate::v2_api::attach_v2_protected_routes(
                                    Router::new()
                .route("/api/v3/auth/switch-company", post(api_auth_switch_company))
                .route("/api/v3/auth/webauthn/challenge", post(api_auth_webauthn_challenge))
                .route("/api/v3/auth/webauthn/verify", post(api_auth_webauthn_verify))
                .route("/api/v3/auth/totp/stepup", post(api_auth_totp_stepup))
                .route("/api/v1/verify", get(api_verify))
                .route("/api/v1/connectors", get(api_connectors))
                .route("/api/v1/describe", get(api_describe))
                .route("/api/v1/threads", get(api_threads))
                .route("/api/v1/approvals", get(api_approvals))
                .route("/api/v1/approvals/{id}/approve", post(api_approve_proposal))
                .route("/api/v1/roas", get(crate::s7_web::api_cash_roas))
                .route("/api/v1/docs", get(crate::s8_web::api_docs_list))
                .route("/api/v1/docs/ingest", post(crate::s8_web::api_docs_ingest))
                .route("/api/v1/orders/{id}/girocode.svg", get(crate::s8_web::order_girocode_svg))
                .route("/api/v2/orders/{id}/girocode.svg", get(crate::s8_web::order_girocode_svg))
                .route("/api/v1/export/datev.csv", get(crate::s8_web::api_export_datev_csv))
                .route("/json/1/account.move", get(erp_json1_moves))
                .route("/json/1/account.trial_balance", get(erp_json1_trial_balance))
                .route("/json/1/stock.quant", get(erp_json1_stock_quant))
                .route("/json/1/product.product", get(erp_json1_products))
                .route("/json/1/sale.order", get(erp_json1_orders))
                                        .route("/json/1/pos.session", get(erp_json1_pos_sessions)),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    ))))))));
    let protected = protected.route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    public
        .merge(protected)
        .layer(middleware::from_fn_with_state(state.clone(), blackbox_ring::blackbox_ring_layer))
        .layer(middleware::from_fn_with_state(state.clone(), security_and_csrf_layer))
        .with_state(state)
}

/// Start Statera HTTP or native `TLS 1.3` server.
pub async fn run_server(db_path: PathBuf, host: &str, port: u16, webhook_secret: String, fiscal_mode: FiscalMode, tls_cert: Option<&Path>, tls_key: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    run_server_inner(db_path, host, port, webhook_secret, fiscal_mode, tls_cert, tls_key, false).await
}

/// Start Statera inside container runtime (`container boot`) where `0.0.0.0` binds the container bridge.
pub async fn run_container_server(db_path: PathBuf, host: &str, port: u16, webhook_secret: String, fiscal_mode: FiscalMode, tls_cert: Option<&Path>, tls_key: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    run_server_inner(db_path, host, port, webhook_secret, fiscal_mode, tls_cert, tls_key, true).await
}

#[expect(clippy::too_many_arguments, reason = "explicit server bind and TLS arguments")]
async fn run_server_inner(db_path: PathBuf, host: &str, port: u16, webhook_secret: String, fiscal_mode: FiscalMode, tls_cert: Option<&Path>, tls_key: Option<&Path>, is_container_boot: bool) -> Result<(), Box<dyn std::error::Error>> {
    if tls_cert.is_some() != tls_key.is_some() { return Err("both --tls-cert and --tls-key must be provided together".into()); }
    let tls_enabled = tls_cert.is_some() && tls_key.is_some();
    let trust_proxy = std::env::var("STATERA_TRUST_PROXY").as_deref() == Ok("1");
    let container_bridge = is_container_boot
        || std::env::var("STATERA_CONTAINER_HTTP_BRIDGE").as_deref() == Ok("1");
    origin_security::validate_plain_http_bind_policy(host, fiscal_mode, tls_enabled, trust_proxy, container_bridge)?;
    if let (Some(cert), Some(key)) = (tls_cert, tls_key) { let _ = statera_pqc::build_tls13_pqc_server_config(cert, key)?; }
    let state = AppState::open(db_path, webhook_secret, fiscal_mode, tls_enabled)?;
    crate::transports::dispatcher::spawn_background_workers(state.clone());
    let app = build_router(state).into_make_service_with_connect_info::<tls::PeerAddr>();
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    match (tls_cert, tls_key) {
        (Some(cert), Some(key)) => axum::serve(tls::Tls13PqcListener::bind(addr, cert, key).await?, app).await?,
        (None, None) => axum::serve(tokio::net::TcpListener::bind(addr).await?, app).await?,
        _ => return Err("both --tls-cert and --tls-key must be provided together".into()),
    }
    Ok(())
}

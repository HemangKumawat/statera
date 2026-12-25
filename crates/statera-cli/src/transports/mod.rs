//! Wave 1.1 HTTP Endpoints:
//! - Public signed Payment Webhooks: `POST /webhooks/stripe` and `POST /webhooks/mollie`
//! - Protected Transport config, durable outbox queue, manual dispatch trigger, and IMAP inbound sync.

pub mod delivery_outbox;
pub mod dispatcher;
pub mod imap_client;
pub mod imap_discovery;
pub mod mail_api;
pub mod mail_mime;
pub mod mail_oauth;
pub mod mail_oauth_http;
pub mod mail_sync_svc;
pub mod payment_checkout;
pub mod payment_webhooks;
pub mod smtp_imap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_store::transports::{NewOutboxJob, UpsertTransportConfig};

use crate::transports::dispatcher::build_pqc_http_client;
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub use payment_webhooks::{webhook_mollie, webhook_stripe};

pub fn attach_transport_public_routes(r: Router<AppState>) -> Router<AppState> {
    r.route("/webhooks/stripe", post(webhook_stripe))
        .route("/webhooks/mollie", post(webhook_mollie))
        .route("/api/v3/transports/email/oauth/callback", get(mail_oauth::api_email_oauth_callback))
}

pub fn attach_transport_protected_routes(r: Router<AppState>) -> Router<AppState> {
    r.route(
        "/api/v3/transports/config",
        get(api_list_transport_configs).post(api_upsert_transport_config),
    )
    .route(
        "/api/v3/transports/outbox",
        get(api_list_outbox).post(api_enqueue_outbox),
    )
    .route("/api/v3/transports/outbox/dispatch", post(api_dispatch_outbox_now))
    .route("/api/v3/transports/imap/sync", post(mail_api::api_sync_imap_enhanced))
    .route("/api/v3/transports/email/status", get(mail_api::api_email_status))
    .route("/api/v3/transports/email/setup", post(mail_api::api_email_setup))
    .route("/api/v3/transports/email/test", post(mail_api::api_email_test))
    .route("/api/v3/transports/email/oauth/app", post(mail_oauth::api_email_oauth_save_app))
    .route("/api/v3/transports/email/oauth/start", get(mail_oauth::api_email_oauth_start))
    .route("/api/v3/transports/email/ingest-batch", post(mail_api::api_email_ingest_batch))
    .route("/api/v3/payments/webhooks", get(api_list_payment_webhooks))
}

#[derive(Debug, Deserialize)]
struct TransportConfigBody {
    channel: String,
    #[serde(default = "default_safe")] mode: String,
    #[serde(default)] endpoint: String,
    #[serde(default)] username: String,
    #[serde(default)] secret_ref: String,
    #[serde(default)] from_address: String,
    #[serde(default = "default_obj")] extra_json: String,
    #[serde(default = "default_true")] active: bool,
}
fn default_safe() -> String { "safe_outbox".to_owned() }
fn default_obj() -> String { "{}".to_owned() }
fn default_true() -> bool { true }

/// Fail-closed channel-scoped transport secret resolver (propagates vault decryption errors).
pub(crate) fn try_resolve_transport_secret(vault_dir: &std::path::Path, company_id: u64, channel: &str, secret_ref: &str) -> Result<String, statera_store::db::StoreError> {
    let trimmed = secret_ref.trim();
    let Some(slot) = trimmed.strip_prefix(mail_sync_svc::VAULT_REF_PREFIX) else {
        return Ok(trimmed.to_owned());
    };
    let ch = channel.trim().to_ascii_lowercase();
    let own_slot = format!("transport-secret-{ch}");
    let allowed = slot == own_slot
        || (matches!(ch.as_str(), "email" | "smtp" | "imap")
            && (slot.is_empty() || slot == mail_sync_svc::MAIL_VAULT_SLUG))
        || (matches!(ch.as_str(), "whatsapp" | "openwa") && slot == "openwa-whatsapp");
    if !allowed {
        return Ok(String::new());
    }
    let read_slot = if slot.is_empty() { mail_sync_svc::MAIL_VAULT_SLUG } else { slot };
    Ok(statera_store::connectors_store::try_read_connector_secret_0600(vault_dir, company_id, read_slot)?.unwrap_or_default())
}

fn redact_transport_row(r: &mut statera_store::transports::TransportConfigRow) {
    if !r.secret_ref.is_empty() { "[REDACTED]".clone_into(&mut r.secret_ref); }
    r.extra_json = statera_store::vault_pq::redact_config_json_secrets(&r.extra_json);
    let u = r.username.trim();
    if u.starts_with("sk_") || u.starts_with("rk_") || u.starts_with("live_") || u.starts_with("test_") {
        "[REDACTED]".clone_into(&mut r.username);
    }
}

async fn api_list_transport_configs(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may inspect transport configurations");
    }
    match st.pool.read(|db| db.list_transport_configs(session.active_company_id)) {
        Ok(mut rows) => {
            for r in &mut rows { redact_transport_row(r); }
            (StatusCode::OK, Json(json!({ "ok": true, "configs": rows }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_upsert_transport_config(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<TransportConfigBody>) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may configure company payment/mail transports");
    }
    let cid = session.active_company_id;
    let ch_lower = b.channel.trim().to_ascii_lowercase();
    let is_mail_ch = matches!(ch_lower.as_str(), "imap" | "smtp" | "email");
    let allow_local = st.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
    let ep_trim = b.endpoint.trim();
    if !ep_trim.is_empty() {
        if is_mail_ch {
            let ex: serde_json::Value = serde_json::from_str(&b.extra_json).unwrap_or_else(|_| json!({}));
            if ch_lower == "imap"
                && ep_trim.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imaps://"))
                && ex.get("use_tls").and_then(serde_json::Value::as_bool) == Some(false)
            {
                return json_err(StatusCode::BAD_REQUEST, "Conflicting imaps:// endpoint with use_tls=false");
            }
            let def_port = if ch_lower == "imap" {
                let (_, _, eff_tls) = mail_sync_svc::resolve_imap_endpoint_and_tls(ep_trim, ex.get("use_tls").and_then(serde_json::Value::as_bool));
                if eff_tls { 993 } else { 143 }
            } else {
                let tls_m = ex.get("tls_mode").and_then(serde_json::Value::as_str);
                let (_, _, eff_tls) = mail_sync_svc::resolve_smtp_endpoint_and_tls(ep_trim, tls_m);
                if matches!(eff_tls.to_ascii_lowercase().as_str(), "implicit" | "smtps" | "ssl" | "tls") { 465 } else { 587 }
            };
            if let Err(msg) = crate::egress::validate_mail_host_port(ep_trim, def_port, allow_local) {
                return json_err(StatusCode::BAD_REQUEST, format!("Invalid {ch_lower} endpoint: {msg}"));
            }
        } else {
            let policy = if matches!(ch_lower.as_str(), "whatsapp" | "openwa") || allow_local {
                crate::egress::EgressPolicy::ConnectorOrLocal
            } else {
                crate::egress::EgressPolicy::PublicHttps
            };
            if let Err(msg) = crate::egress::validate_egress_url(ep_trim, policy) {
                return json_err(StatusCode::BAD_REQUEST, format!("Invalid {ch_lower} endpoint URL: {msg}"));
            }
        }
    }
    let raw_sec = b.secret_ref.trim();
    let is_wa_ch = matches!(ch_lower.as_str(), "whatsapp" | "openwa");
    if is_mail_ch && let Some(slug) = raw_sec.strip_prefix(mail_sync_svc::VAULT_REF_PREFIX)
        && !slug.is_empty() && slug != mail_sync_svc::MAIL_VAULT_SLUG
    {
        return json_err(StatusCode::FORBIDDEN, "Mail transport vault reference may only target msg-smtp-imap");
    }
    if is_wa_ch && let Some(slug) = raw_sec.strip_prefix(mail_sync_svc::VAULT_REF_PREFIX)
        && slug != "openwa-whatsapp"
    {
        return json_err(StatusCode::FORBIDDEN, "WhatsApp/OpenWA transport vault reference may only target openwa-whatsapp");
    }
    if is_mail_ch && st.fiscal_mode != statera_store::slice9::FiscalMode::DevSandbox {
        let ex: serde_json::Value = serde_json::from_str(&b.extra_json).unwrap_or_else(|_| json!({}));
        let tls_bad = (ch_lower == "imap" && ex.get("use_tls").and_then(serde_json::Value::as_bool) == Some(false))
            || (ch_lower != "imap" && ex.get("tls_mode").and_then(serde_json::Value::as_str)
                .is_some_and(|m| smtp_imap::validate_smtp_tls_mode(m).unwrap_or(true)));
        if tls_bad {
            return json_err(StatusCode::BAD_REQUEST, "Plaintext IMAP/SMTP is disabled in production; enable TLS");
        }
    }
    let u_trim = b.username.trim();
    if statera_store::vault_pq::is_redacted_sentinel(u_trim)
        || u_trim.starts_with("sk_") || u_trim.starts_with("rk_") || u_trim.starts_with("live_") || u_trim.starts_with("test_")
    {
        return json_err(StatusCode::BAD_REQUEST, "Store PSP API keys in secret_value / extra_json.api_key (sealed to vault), not in username");
    }
    let vault_dir = vault_dir_for_db(&st.db_path);
    let sec_is_sentinel = statera_store::vault_pq::is_redacted_sentinel(raw_sec);
    let explicit_vault_ref = raw_sec.starts_with(mail_sync_svc::VAULT_REF_PREFIX);
    let prev_opt = match st.pool.read(|db| db.list_transport_configs(cid)) {
        Ok(cfgs) => cfgs.into_iter().find(|c| c.channel.eq_ignore_ascii_case(&ch_lower)),
        Err(e) => return store_err_response(&e),
    };
    let same_endpoint = prev_opt.as_ref().is_some_and(|p| p.endpoint.trim().eq_ignore_ascii_case(ep_trim));
    let prev_sec = prev_opt.as_ref().map_or("", |p| p.secret_ref.trim());
    let prev_has_secret = !prev_sec.is_empty();
    let sec_slot = format!("transport-secret-{ch_lower}");
    let sec_vault_marker = format!("{}{sec_slot}", mail_sync_svc::VAULT_REF_PREFIX);
    // Validate ALL inputs & redaction markers BEFORE mutating any vault slots!
    let extra_has_marker = statera_store::vault_pq::config_json_contains_redacted_marker(&b.extra_json);
    if !same_endpoint && extra_has_marker {
        return json_err(StatusCode::FORBIDDEN, "Cannot preserve redacted extra_json credentials when changing or initializing a transport endpoint");
    }
    if sec_is_sentinel && !(same_endpoint && prev_has_secret) {
        return json_err(StatusCode::BAD_REQUEST, "Cannot preserve redaction placeholder for an unset or changed transport endpoint");
    }
    if explicit_vault_ref {
        let prev_matches = same_endpoint && ((is_mail_ch && mail_sync_svc::is_vault_bound_mail_secret(prev_sec) && mail_sync_svc::is_vault_bound_mail_secret(raw_sec)) || prev_sec == raw_sec);
        if !prev_matches {
            return json_err(StatusCode::FORBIDDEN, "Cannot reuse or promote a vault transport reference on a new, changed, or non-vault endpoint");
        }
    }
    let extra_slot = format!("transport:{ch_lower}");
    let sealed_extra = match statera_store::vault_pq::seal_config_json_secrets_to_vault_reset(&vault_dir, cid, &extra_slot, &b.extra_json, !same_endpoint) {
        Ok(s) => s,
        Err(e) => return store_err_response(&e),
    };
    let resolved_secret = if sec_is_sentinel || explicit_vault_ref || (raw_sec.is_empty() && same_endpoint && prev_has_secret) {
        prev_sec.to_owned()
    } else if raw_sec.is_empty() {
        if !same_endpoint
            && let Err(e) = statera_store::vault_pq::save_connector_secret_pq(&vault_dir, cid, &sec_slot, "")
        {
            return store_err_response(&e);
        }
        String::new()
    } else {
        if let Err(e) = statera_store::vault_pq::save_connector_secret_pq(&vault_dir, cid, &sec_slot, raw_sec) {
            return store_err_response(&e);
        }
        sec_vault_marker
    };
    match st.pool.write(|db| db.run_atomic_tx("upsert_transport_config", |tx| {
        if b.active && b.mode.eq_ignore_ascii_case("live") {
            if matches!(ch_lower.as_str(), "smtp" | "email") && !mail_sync_svc::is_email_live_send_enabled(tx, cid) {
                let _ = tx.park_safe_email_inbox_drafts(cid)?;
            } else if matches!(ch_lower.as_str(), "whatsapp" | "openwa") && !mail_sync_svc::is_openwa_live_send_enabled(tx, cid) {
                let _ = tx.park_safe_channel_inbox_drafts(cid, "whatsapp")?;
            }
        }
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: &b.channel, mode: &b.mode, endpoint: &b.endpoint, username: &b.username,
            secret_ref: &resolved_secret, from_address: &b.from_address, extra_json: &sealed_extra, active: b.active,
        })
    })) {
        Ok(mut row) => {
            redact_transport_row(&mut row);
            st.emit_for(row.company_id, "transports", &format!("Updated transport {}", row.channel));
            (StatusCode::OK, Json(json!({ "ok": true, "config": row }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct EnqueueOutboxBody {
    channel: String,
    #[serde(default)] contact_id: Option<u64>,
    #[serde(default)] thread_key: String,
    destination: String,
    #[serde(default)] subject: String,
    payload_json: String,
    idempotency_key: String,
    #[serde(default = "default_max_att")] max_attempts: u32,
}
fn default_max_att() -> u32 { 5 }

async fn api_list_outbox(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Outbound transport outbox requires Owner or Manager role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "outbound transport outbox") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| Ok((db.list_outbox_jobs(cid, 100)?, db.outbox_metrics(cid)?))) {
        Ok((jobs, metrics)) => (StatusCode::OK, Json(json!({ "ok": true, "metrics": metrics, "jobs": jobs }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_enqueue_outbox(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<EnqueueOutboxBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company transport outbox") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if let Some(contact_id) = b.contact_id && db.get_crm_contact(contact_id)?.company_id != cid {
            return Err(statera_store::db::StoreError::Forbidden(format!("contact #{contact_id} does not belong to company #{cid}")));
        }
        let scoped_idem = format!("api:{cid}:{}", b.idempotency_key.trim());
        let scoped_thread = format!("inbox:{}", b.thread_key.trim());
        let ch_lc = b.channel.trim().to_ascii_lowercase();
        let safe_hold = (matches!(ch_lc.as_str(), "email" | "smtp") && !mail_sync_svc::is_email_live_send_enabled(db, cid))
            || (matches!(ch_lc.as_str(), "whatsapp" | "openwa") && !mail_sync_svc::is_openwa_live_send_enabled(db, cid));
        let job_req = NewOutboxJob {
            company_id: cid, channel: &b.channel, contact_id: b.contact_id, thread_key: &scoped_thread,
            destination: &b.destination, subject: &b.subject, payload_json: &b.payload_json,
            idempotency_key: &scoped_idem, max_attempts: b.max_attempts,
        };
        if safe_hold {
            db.enqueue_outbox_job_with_status(&job_req, "safe_draft", "safe_draft (transport not live)")
        } else {
            db.enqueue_outbox_job(&job_req)
        }
    }) {
        Ok(job) => (StatusCode::OK, Json(json!({ "ok": true, "job": job }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_dispatch_outbox_now(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "outbox dispatch") { return resp; }
    let Ok(client) = build_pqc_http_client() else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "HTTP client init failed");
    };
    let cid = session.active_company_id;
    let vault_dir = vault_dir_for_db(&st.db_path);
    let allow_local = st.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
    match dispatcher::dispatch_outbox_with_vault_scoped(&st.pool, &client, &st.webhook_secret, 5, Some(&vault_dir), Some(cid), allow_local).await {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => {
            eprintln!("[statera][outbox] dispatch failed: {e}");
            json_err(StatusCode::INTERNAL_SERVER_ERROR, "Outbox dispatch failed")
        }
    }
}

async fn api_list_payment_webhooks(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Payment webhook audit requires Owner or Manager role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "company payment webhooks") { return resp; }
    match st.pool.read(|db| db.list_payment_webhook_events(session.active_company_id)) {
        Ok(events) => (StatusCode::OK, Json(json!({ "ok": true, "events": events }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

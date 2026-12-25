//! HTTP handlers & CSRF-bound PKCE state store for Gmail & Microsoft 365 mailbox `OAuth2`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};
use statera_pqc::{random_token_b64url, sha256_hex};
use statera_store::connectors_store::save_connector_secret_0600;
use statera_store::slice9::FiscalMode;
use statera_store::transports::UpsertTransportConfig;

use super::mail_oauth::{
    MailOAuthProvider, StoredOAuthApp, StoredXOAuth2Token, resolve_oauth_app, sanitize_tenant,
};
use super::mail_sync_svc::{MAIL_VAULT_SLUG, VAULT_REF_PREFIX};
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

const MAIL_OAUTH_STATE_COOKIE: &str = "statera_mail_oauth_state";
const STATE_TTL: Duration = Duration::from_secs(600);
const MAX_PENDING_STATES: usize = 2048;

#[derive(Clone, Debug)]
struct PendingMailOAuth {
    company_id: u64,
    provider: MailOAuthProvider,
    code_verifier: String,
    redirect_uri: String,
    live_send: bool,
    expires_at: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct MailOAuthStateStore {
    inner: Arc<Mutex<HashMap<String, PendingMailOAuth>>>,
}

impl MailOAuthStateStore {
    fn issue(&self, state: String, entry: PendingMailOAuth) {
        let mut g = match self.inner.lock() { Ok(v) => v, Err(p) => p.into_inner() };
        let now = Instant::now();
        g.retain(|_, v| v.expires_at > now);
        if g.len() >= MAX_PENDING_STATES
            && let Some(oldest) = g.iter().min_by_key(|(_, v)| v.expires_at).map(|(k, _)| k.clone())
        {
            g.remove(&oldest);
        }
        g.insert(state, entry);
    }

    fn consume(&self, state: &str) -> Option<PendingMailOAuth> {
        let mut g = match self.inner.lock() { Ok(v) => v, Err(p) => p.into_inner() };
        let now = Instant::now();
        g.retain(|_, v| v.expires_at > now);
        g.remove(state)
    }
}

fn extract_state_cookie(headers: &HeaderMap) -> Option<String> {
    for hv in headers.get_all(header::COOKIE) {
        let Ok(raw) = hv.to_str() else { continue };
        for part in raw.split(';') {
            if let Some((k, v)) = part.trim().split_once('=') && k.trim() == MAIL_OAUTH_STATE_COOKIE {
                let c = v.trim();
                if !c.is_empty() { return Some(c.to_owned()); }
            }
        }
    }
    None
}

fn resolve_public_origin(st: &AppState, headers: &HeaderMap) -> Result<String, String> {
    if let Ok(raw) = std::env::var("STATERA_PUBLIC_ORIGIN").or_else(|_| std::env::var("STATERA_GOOGLE_SSO_PUBLIC_ORIGIN"))
        && let Some(u) = crate::web::origin_security::parse_canonical_origin(&raw)
    {
        return Ok(u.origin().ascii_serialization());
    }
    let host = headers.get("x-forwarded-host").or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok()).map(str::trim).filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing Host header for OAuth redirect URI".to_owned())?;
    let proto = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).map(str::trim)
        .filter(|p| matches!(*p, "http" | "https"))
        .unwrap_or(if st.tls_enabled { "https" } else { "http" });
    let parsed = crate::web::origin_security::parse_canonical_origin(&format!("{proto}://{host}"))
        .ok_or_else(|| "Invalid request origin for OAuth redirect URI".to_owned())?;
    let is_local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if st.fiscal_mode == FiscalMode::DeProd && parsed.scheme() != "https" && !is_local {
        return Err("OAuth2 mailbox sign-in requires HTTPS in production (or set STATERA_PUBLIC_ORIGIN)".to_owned());
    }
    Ok(parsed.origin().ascii_serialization())
}

pub fn build_oauth_providers_status(st: &AppState, headers: &HeaderMap, company_id: u64) -> Value {
    let vault_dir = vault_dir_for_db(&st.db_path);
    let origin = resolve_public_origin(st, headers).unwrap_or_else(|_| "https://your-statera-host".to_owned());
    let g = resolve_oauth_app(&vault_dir, company_id, MailOAuthProvider::Gmail);
    let m = resolve_oauth_app(&vault_dir, company_id, MailOAuthProvider::M365);
    json!({
        "redirect_uri": format!("{origin}/api/v3/transports/email/oauth/callback"),
        "gmail": { "configured": g.is_some(), "source": g.as_ref().map_or("none", |a| a.source) },
        "m365": { "configured": m.is_some(), "source": m.as_ref().map_or("none", |a| a.source), "tenant": m.as_ref().map_or("common", |a| a.tenant.as_str()) },
    })
}

#[derive(Debug, Deserialize)]
pub struct SaveOAuthAppBody {
    pub provider: String,
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub tenant: String,
}

pub async fn api_email_oauth_save_app(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SaveOAuthAppBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped company Owners can configure OAuth mailbox apps");
    }
    let Some(provider) = MailOAuthProvider::parse(&b.provider) else {
        return json_err(StatusCode::BAD_REQUEST, "Unsupported OAuth provider (expected 'gmail' or 'm365')");
    };
    let cid_str = b.client_id.trim();
    if cid_str.len() < 8 || cid_str.chars().any(char::is_control) {
        return json_err(StatusCode::BAD_REQUEST, "Valid OAuth Client ID is required");
    }
    if provider == MailOAuthProvider::Gmail && b.client_secret.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Google OAuth web clients require a Client Secret");
    }
    let tenant = match sanitize_tenant(&b.tenant) {
        Ok(t) => t,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    let payload = match serde_json::to_string(&StoredOAuthApp {
        client_id: cid_str.to_owned(), client_secret: b.client_secret.trim().to_owned(), tenant: tenant.clone(),
    }) {
        Ok(s) => s,
        Err(e) => return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("serialize oauth app failed: {e}")),
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    if let Err(e) = save_connector_secret_0600(&vault_dir, session.active_company_id, provider.vault_app_slot(), &payload) {
        return store_err_response(&e);
    }
    (StatusCode::OK, Json(json!({ "ok": true, "provider": provider.slug(), "tenant": tenant }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct StartMailOAuthQuery {
    pub provider: String,
    #[serde(default)]
    pub live_send: bool,
}

pub async fn api_email_oauth_start(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    headers: HeaderMap,
    Query(q): Query<StartMailOAuthQuery>,
) -> Response {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped company Owners can authorize mailboxes via OAuth");
    }
    let Some(provider) = MailOAuthProvider::parse(&q.provider) else {
        return json_err(StatusCode::BAD_REQUEST, "Unsupported OAuth provider (expected 'gmail' or 'm365')");
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    let Some(app) = resolve_oauth_app(&vault_dir, session.active_company_id, provider) else {
        return json_err(StatusCode::PRECONDITION_FAILED, format!("OAuth app for '{}' is not configured yet", provider.slug()));
    };
    let origin = match resolve_public_origin(&st, &headers) {
        Ok(o) => o,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    let redirect_uri = format!("{origin}/api/v3/transports/email/oauth/callback");
    let (Ok(state_tok), Ok(verifier)) = (random_token_b64url(24), random_token_b64url(32)) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG unavailable");
    };
    let challenge = match hex::decode(sha256_hex(verifier.as_bytes())) {
        Ok(bytes) => B64URL.encode(bytes),
        Err(_) => return json_err(StatusCode::INTERNAL_SERVER_ERROR, "PKCE challenge failed"),
    };
    st.mail_oauth_states.issue(state_tok.clone(), PendingMailOAuth {
        company_id: session.active_company_id, provider, code_verifier: verifier,
        redirect_uri: redirect_uri.clone(), live_send: q.live_send, expires_at: Instant::now() + STATE_TTL,
    });
    let Ok(mut url) = reqwest::Url::parse(&provider.authorize_url(&app.tenant)) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Invalid OAuth authorize URL");
    };
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("client_id", &app.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", provider.scopes())
            .append_pair("state", &state_tok)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        if provider == MailOAuthProvider::Gmail {
            qp.append_pair("access_type", "offline").append_pair("prompt", "consent");
        } else {
            qp.append_pair("prompt", "select_account");
        }
    }
    let sec = if st.tls_enabled || origin.starts_with("https://") { "; Secure" } else { "" };
    let cookie = format!("{MAIL_OAUTH_STATE_COOKIE}={state_tok}; Path=/api/v3/transports/email/oauth/callback; HttpOnly; SameSite=Lax; Max-Age=600{sec}");
    let mut resp = (StatusCode::OK, Json(json!({ "ok": true, "provider": provider.slug(), "authorize_url": url.as_str(), "redirect_uri": redirect_uri }))).into_response();
    if let Ok(hv) = cookie.parse() { resp.headers_mut().append(header::SET_COOKIE, hv); }
    resp
}

#[derive(Debug, Deserialize)]
pub struct MailOAuthCallbackQuery {
    #[serde(default)] pub code: Option<String>,
    #[serde(default)] pub state: Option<String>,
    #[serde(default)] pub error: Option<String>,
}

fn decode_email_from_id_token(id_token: &str) -> Option<String> {
    let payload_b64 = id_token.split('.').nth(1)?;
    let bytes = B64URL.decode(payload_b64).ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    claims.get("email").or_else(|| claims.get("preferred_username")).or_else(|| claims.get("upn"))
        .and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.contains('@') && !s.chars().any(char::is_control))
}

pub async fn api_email_oauth_callback(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<MailOAuthCallbackQuery>,
) -> Response {
    let clear_cookie = format!("{MAIL_OAUTH_STATE_COOKIE}=; Path=/api/v3/transports/email/oauth/callback; HttpOnly; SameSite=Lax; Max-Age=0{}", if st.tls_enabled { "; Secure" } else { "" });
    let finish = |target: String| {
        let mut r = Redirect::to(&target).into_response();
        if let Ok(hv) = clear_cookie.parse() { r.headers_mut().append(header::SET_COOKIE, hv); }
        r
    };
    if let Some(err) = q.error.as_deref().filter(|s| !s.is_empty()) {
        let clean: String = err.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).take(48).collect();
        return finish(format!("/?mail_oauth_error={clean}"));
    }
    let (Some(code), Some(state_tok)) = (q.code.as_deref().filter(|s| !s.is_empty()), q.state.as_deref().filter(|s| !s.is_empty())) else {
        return finish("/?mail_oauth_error=missing_code_or_state".to_owned());
    };
    let Some(cookie_state) = extract_state_cookie(&headers) else {
        return finish("/?mail_oauth_error=missing_state_cookie".to_owned());
    };
    if !statera_pqc::constant_time_eq(cookie_state.as_bytes(), state_tok.as_bytes()) {
        return finish("/?mail_oauth_error=state_mismatch".to_owned());
    }
    let Some(pending) = st.mail_oauth_states.consume(state_tok) else {
        return finish("/?mail_oauth_error=expired_state".to_owned());
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    let Some(app) = resolve_oauth_app(&vault_dir, pending.company_id, pending.provider) else {
        return finish("/?mail_oauth_error=oauth_app_missing".to_owned());
    };
    let allow_local = st.fiscal_mode == FiscalMode::DevSandbox;
    let token_url = pending.provider.token_url(&app.tenant, allow_local);
    let policy = if allow_local { crate::egress::EgressPolicy::ConnectorOrLocal } else { crate::egress::EgressPolicy::PublicHttps };
    let Ok((client, parsed_url)) = crate::egress::pqc_client_for_url(&token_url, policy, Duration::from_secs(20)).await else {
        return finish("/?mail_oauth_error=token_egress_failed".to_owned());
    };
    let mut form = vec![
        ("grant_type", "authorization_code".to_owned()), ("code", code.to_owned()),
        ("redirect_uri", pending.redirect_uri), ("client_id", app.client_id), ("code_verifier", pending.code_verifier),
    ];
    if !app.client_secret.is_empty() { form.push(("client_secret", app.client_secret)); }
    if pending.provider == MailOAuthProvider::M365 { form.push(("scope", pending.provider.scopes().to_owned())); }
    let Ok(resp) = client.post(parsed_url).form(&form).send().await else {
        return finish("/?mail_oauth_error=token_exchange_network".to_owned());
    };
    if !resp.status().is_success() {
        return finish(format!("/?mail_oauth_error=token_http_{}", resp.status().as_u16()));
    }
    let Ok(j) = crate::egress::read_response_json_capped::<Value>(resp, 128 * 1024, "mail oauth token").await else {
        return finish("/?mail_oauth_error=token_json_invalid".to_owned());
    };
    let Some(access_token) = j.get("access_token").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        return finish("/?mail_oauth_error=missing_access_token".to_owned());
    };
    let refresh_token = j.get("refresh_token").and_then(Value::as_str).map_or("", str::trim).to_owned();
    let expires_in = j.get("expires_in").and_then(Value::as_i64).unwrap_or(3500).clamp(60, 86_400);
    let email = j.get("id_token").and_then(Value::as_str).and_then(decode_email_from_id_token)
        .or_else(|| j.get("email").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).filter(|s| s.contains('@')))
        .unwrap_or_default();
    if email.is_empty() { return finish("/?mail_oauth_error=email_claim_missing".to_owned()); }
    let stored = StoredXOAuth2Token {
        statera_auth: "xoauth2".to_owned(), provider: pending.provider, email: email.clone(),
        access_token: access_token.to_owned(), refresh_token, expires_at: Utc::now().timestamp() + expires_in, tenant: app.tenant,
    };
    let Ok(ser) = serde_json::to_string(&stored) else { return finish("/?mail_oauth_error=vault_serialize".to_owned()); };
    if save_connector_secret_0600(&vault_dir, pending.company_id, MAIL_VAULT_SLUG, &ser).is_err() {
        return finish("/?mail_oauth_error=vault_save_failed".to_owned());
    }
    let cid = pending.company_id;
    let vault_marker = format!("{VAULT_REF_PREFIX}{MAIL_VAULT_SLUG}");
    let smtp_mode = if pending.live_send { "live" } else { "safe_outbox" };
    let imap_extra = json!({
        "provider_preset": pending.provider.slug(), "auth_mode": "xoauth2",
        "use_tls": true, "auto_sync": true, "poll_interval_secs": 180, "backfill_days": 30,
    }).to_string();
    let smtp_extra = json!({ "provider_preset": pending.provider.slug(), "auth_mode": "xoauth2", "tls_mode": "starttls" }).to_string();
    let write_res = st.pool.write(|db| db.run_atomic_tx("email_oauth_connect", |tx| {
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "imap", mode: "live", endpoint: pending.provider.imap_endpoint(),
            username: &email, secret_ref: &vault_marker, from_address: &email, extra_json: &imap_extra, active: true,
        })?;
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "smtp", mode: smtp_mode, endpoint: pending.provider.smtp_endpoint(),
            username: &email, secret_ref: &vault_marker, from_address: &email, extra_json: &smtp_extra, active: true,
        })?;
        Ok(())
    }));
    if write_res.is_err() { return finish("/?mail_oauth_error=db_save_failed".to_owned()); }
    st.emit_for(cid, "mail_sync", &format!("Connected {} mailbox via OAuth2 ({email})", pending.provider.slug()));
    finish(format!("/?mail_connected={}", pending.provider.slug()))
}

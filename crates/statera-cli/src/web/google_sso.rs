//! Native Google Workspace Hosted-Domain (`hd`) OAuth 2.0 + PKCE S256 Single Sign-On.
//!
//! Configured strictly via environment variables (zero secrets in SQLite or Git):
//! - `STATERA_GOOGLE_SSO_CLIENT_ID`
//! - `STATERA_GOOGLE_SSO_CLIENT_SECRET`
//! - `STATERA_GOOGLE_SSO_HOSTED_DOMAIN` (e.g. `example.org`)
//! - `STATERA_GOOGLE_SSO_PUBLIC_ORIGIN` (e.g. `https://statera.example.org`)
//! - `STATERA_GOOGLE_SSO_ADMIN_EMAILS` (comma-separated admin emails -> `Role::Owner`, others -> `Role::Manager`)
//! - `STATERA_GOOGLE_SSO_ONLY` (`true`/`1` -> hides password form & enforces SSO-only policy)
//!
//! Mirrors `proof/GoogleWorkspaceSso.lean` (`Statera.GoogleWorkspaceSso`) 1-to-1.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use statera_core::google_sso::{GoogleSsoDecision, evaluate_google_sso_claim};
use statera_pqc::{random_token_b64url, sha256_hex};

use crate::web::AppState;
use crate::web::auth::format_session_cookie;

const STATE_TTL: Duration = Duration::from_secs(600);
const MAX_PENDING_STATES: usize = 4096;
const SSO_STATE_COOKIE: &str = "statera_sso_state";

fn extract_sso_state_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    for hv in headers.get_all(header::COOKIE) {
        let Ok(raw) = hv.to_str() else { continue };
        for part in raw.split(';') {
            if let Some((k, v)) = part.trim().split_once('=')
                && k.trim() == SSO_STATE_COOKIE
            {
                let clean = v.trim();
                if !clean.is_empty() {
                    return Some(clean.to_owned());
                }
            }
        }
    }
    None
}

fn clear_sso_state_cookie(secure: bool) -> String {
    let sec = if secure { "; Secure" } else { "" };
    format!("{SSO_STATE_COOKIE}=; Path=/auth/callback; HttpOnly; SameSite=Lax; Max-Age=0{sec}")
}

#[derive(Clone, Debug)]
pub struct GoogleSsoConfig {
    pub client_id: String,
    pub client_secret: String,
    pub hosted_domain: String,
    pub public_origin: String,
    pub admin_emails: Vec<String>,
    pub sso_only: bool,
}

impl GoogleSsoConfig {
    /// Load optional Google Workspace SSO configuration from environment variables.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        Self::from_env_for_mode(statera_store::slice9::FiscalMode::from_env())
    }

    /// Mode-aware Google Workspace SSO loader enforcing canonical `scheme://host[:port]` origin
    /// and strict HTTPS in `DeProd` (derived from `AppState`'s `fiscal_mode`, never env-reparse drift).
    #[must_use]
    pub fn from_env_for_mode(fiscal_mode: statera_store::slice9::FiscalMode) -> Option<Self> {
        let client_id = std::env::var("STATERA_GOOGLE_SSO_CLIENT_ID").ok()?.trim().to_owned();
        let client_secret = std::env::var("STATERA_GOOGLE_SSO_CLIENT_SECRET").ok()?.trim().to_owned();
        let hosted_domain = std::env::var("STATERA_GOOGLE_SSO_HOSTED_DOMAIN")
            .ok()?
            .trim()
            .to_ascii_lowercase();
        let raw_origin = std::env::var("STATERA_GOOGLE_SSO_PUBLIC_ORIGIN").ok()?;
        let parsed_orig = crate::web::origin_security::parse_canonical_origin(&raw_origin)?;
        let public_origin = parsed_orig.origin().ascii_serialization();
        let is_https = parsed_orig.scheme() == "https";
        let is_local_http = parsed_orig.scheme() == "http"
            && matches!(parsed_orig.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            && fiscal_mode != statera_store::slice9::FiscalMode::DeProd;
        if client_id.is_empty()
            || client_secret.is_empty()
            || hosted_domain.is_empty()
            || public_origin.is_empty()
            || (!is_https && !is_local_http)
            || parsed_orig.host_str().is_none()
        {
            return None;
        }
        let admin_emails = std::env::var("STATERA_GOOGLE_SSO_ADMIN_EMAILS")
            .unwrap_or_default()
            .split([',', ';', '\n'])
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let sso_only = std::env::var("STATERA_GOOGLE_SSO_ONLY")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
        Some(Self {
            client_id,
            client_secret,
            hosted_domain,
            public_origin,
            admin_emails,
            sso_only,
        })
    }

    #[must_use]
    pub fn redirect_uri(&self) -> String {
        format!("{}/auth/callback", self.public_origin)
    }
}

type SsoStateMap = HashMap<String, (String, String, Instant)>;

#[derive(Clone, Debug, Default)]
pub struct GoogleSsoStateStore {
    inner: Arc<Mutex<SsoStateMap>>,
}

impl GoogleSsoStateStore {
    pub fn issue(&self, state: String, code_verifier: String, nonce: String) {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(p) => { eprintln!("[statera][google_sso] state mutex poisoned on issue; recovering"); p.into_inner() }
        };
        let now = Instant::now();
        guard.retain(|_, (_, _, exp)| *exp > now);
        if guard.len() >= MAX_PENDING_STATES
            && let Some(oldest_k) = guard.iter().min_by_key(|(_, (_, _, exp))| *exp).map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_k);
        }
        guard.insert(state, (code_verifier, nonce, now + STATE_TTL));
    }

    pub fn consume(&self, state: &str) -> Option<(String, String)> {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(p) => { eprintln!("[statera][google_sso] state mutex poisoned on consume; recovering"); p.into_inner() }
        };
        let now = Instant::now();
        guard.retain(|_, (_, _, exp)| *exp > now);
        guard.remove(state).map(|(verifier, nonce, _)| (verifier, nonce))
    }
}

pub fn attach_google_sso_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/auth/google/start", get(google_sso_start))
        .route("/auth/callback", get(google_sso_callback))
        .route("/auth/forward", get(google_sso_forward_auth))
}

/// `GET /auth/forward` — Caddy `forward_auth` gate so any AI-generated volunteer mini-app
/// gets organization Google Sign-In protection with zero auth code inside the mini-app.
pub async fn google_sso_forward_auth(
    State(st): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Response {
    match crate::web::auth::resolve_session_from_headers_checked(&st, &headers) {
        Ok(Some(session)) => {
            let mut resp = (StatusCode::OK, "ok").into_response();
            if let Ok(hv) = session.user_email.parse() { resp.headers_mut().insert("x-statera-user", hv); }
            if let Ok(hv) = session.role.as_str().parse() { resp.headers_mut().insert("x-statera-role", hv); }
            return resp;
        }
        Err(e) => {
            eprintln!("[statera][sso] forward_auth session lookup failed: {e}");
            return (StatusCode::SERVICE_UNAVAILABLE, "authentication service unavailable").into_response();
        }
        Ok(None) => {}
    }
    if let Some(cfg) = st.google_sso.as_ref() {
        let target = format!("{}/auth/google/start", cfg.public_origin);
        return Redirect::temporary(&target).into_response();
    }
    (StatusCode::UNAUTHORIZED, "authentication required").into_response()
}

fn sso_error_redirect(code: &str, secure_cookie: bool) -> Response {
    let url = format!("/?sso_error={code}");
    let mut resp = Redirect::to(&url).into_response();
    if let Ok(clear_hv) = clear_sso_state_cookie(secure_cookie).parse() {
        resp.headers_mut().append(header::SET_COOKIE, clear_hv);
    }
    resp
}

fn pkce_s256_challenge(verifier: &str) -> Option<String> {
    let hex_digest = sha256_hex(verifier.as_bytes());
    let raw = hex::decode(hex_digest).ok()?;
    Some(URL_SAFE_NO_PAD.encode(raw))
}

/// `GET /auth/google/start` — mint PKCE S256 + browser-bound single-use state cookie and redirect to Google `hd` Sign-In.
pub async fn google_sso_start(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: axum::http::HeaderMap,
) -> Response {
    let secure_cookie = crate::web::origin_security::request_is_https_with_peer(&st, &headers, peer.map(|c| c.0.0.0))
        || st.google_sso.as_ref().is_some_and(|c| c.public_origin.starts_with("https://"));
    let Some(cfg) = st.google_sso.as_ref() else {
        return sso_error_redirect("not_configured", secure_cookie);
    };
    let Ok(state_tok) = random_token_b64url(24) else {
        return sso_error_redirect("entropy_unavailable", secure_cookie);
    };
    let Ok(verifier) = random_token_b64url(32) else {
        return sso_error_redirect("entropy_unavailable", secure_cookie);
    };
    let Ok(nonce) = random_token_b64url(24) else {
        return sso_error_redirect("entropy_unavailable", secure_cookie);
    };
    let Some(challenge) = pkce_s256_challenge(&verifier) else {
        return sso_error_redirect("pkce_error", secure_cookie);
    };
    st.google_sso_states.issue(state_tok.clone(), verifier, nonce.clone());
    let Ok(mut auth_url) = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth") else {
        return sso_error_redirect("url_error", secure_cookie);
    };
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", &cfg.client_id)
        .append_pair("redirect_uri", &cfg.redirect_uri())
        .append_pair("response_type", "code")
        .append_pair("scope", "openid email profile")
        .append_pair("hd", &cfg.hosted_domain)
        .append_pair("prompt", "select_account")
        .append_pair("state", &state_tok)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    let sec = if secure_cookie { "; Secure" } else { "" };
    let state_cookie = format!(
        "{SSO_STATE_COOKIE}={state_tok}; Path=/auth/callback; HttpOnly; SameSite=Lax; Max-Age=600{sec}"
    );
    let mut out = Redirect::temporary(auth_url.as_str()).into_response();
    if let Ok(hv) = state_cookie.parse() {
        out.headers_mut().append(header::SET_COOKIE, hv);
    }
    out
}

#[derive(Debug, Deserialize)]
pub struct GoogleCallbackQuery {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResp {
    access_token: String,
    #[serde(default)]
    id_token: String,
}

#[derive(Debug, Deserialize)]
struct GoogleJwk { #[serde(default)] kid: String, #[serde(default)] kty: String, #[serde(default)] n: String, #[serde(default)] e: String }
#[derive(Debug, Deserialize)]
struct GoogleJwks { #[serde(default)] keys: Vec<GoogleJwk> }
#[derive(Debug, Deserialize)]
struct JwtHeader { #[serde(default)] alg: String, #[serde(default)] kid: String }
#[derive(Debug, Deserialize)]
struct GoogleIdClaims {
    #[serde(default)] iss: String,
    #[serde(default)] aud: String,
    #[serde(default)] exp: i64,
    #[serde(default)] nonce: String,
    #[serde(default)] email: String,
    #[serde(default)] email_verified: bool,
    #[serde(default)] name: String,
    #[serde(default)] hd: Option<String>,
}

async fn verify_google_id_token(id_token: &str, client_id: &str, expected_nonce: &str) -> Result<GoogleIdClaims, &'static str> {
    let parts: Vec<&str> = id_token.trim().split('.').collect();
    if parts.len() != 3 { return Err("id_token_malformed"); }
    let hdr_bytes = URL_SAFE_NO_PAD.decode(parts[0]).map_err(|_| "id_token_malformed")?;
    let hdr: JwtHeader = serde_json::from_slice(&hdr_bytes).map_err(|_| "id_token_malformed")?;
    if hdr.alg != "RS256" || hdr.kid.trim().is_empty() { return Err("id_token_alg"); }
    let claims_bytes = URL_SAFE_NO_PAD.decode(parts[1]).map_err(|_| "id_token_malformed")?;
    let claims: GoogleIdClaims = serde_json::from_slice(&claims_bytes).map_err(|_| "id_token_malformed")?;
    if !matches!(claims.iss.as_str(), "https://accounts.google.com" | "accounts.google.com") { return Err("id_token_iss"); }
    if claims.aud != client_id { return Err("id_token_aud"); }
    if claims.exp <= chrono::Utc::now().timestamp() { return Err("id_token_expired"); }
    if claims.nonce.is_empty() || !statera_pqc::constant_time_eq(claims.nonce.as_bytes(), expected_nonce.as_bytes()) {
        return Err("id_token_nonce");
    }
    let (jwks_client, jwks_url) = crate::egress::pqc_client_for_url(
        "https://www.googleapis.com/oauth2/v3/certs",
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(15),
    ).await.map_err(|_| "jwks_fetch_failed")?;
    let jwks_resp = jwks_client.get(jwks_url).send().await.map_err(|_| "jwks_fetch_failed")?;
    if !jwks_resp.status().is_success() { return Err("jwks_fetch_failed"); }
    let jwks: GoogleJwks = crate::egress::read_response_json_capped(jwks_resp, 256 * 1024, "Google JWKS").await.map_err(|_| "jwks_parse_failed")?;
    let Some(jwk) = jwks.keys.iter().find(|k| k.kty == "RSA" && k.kid == hdr.kid) else { return Err("id_token_kid_unknown"); };
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    if !statera_pqc::verify_rs256_jwk(&jwk.n, &jwk.e, signing_input.as_bytes(), parts[2]) { return Err("id_token_sig_invalid"); }
    Ok(claims)
}

#[derive(Debug, Deserialize)]
struct GoogleUserInfo {
    #[serde(default)]
    email: String,
    #[serde(default)]
    email_verified: bool,
    #[serde(default)]
    name: String,
    #[serde(default)]
    hd: Option<String>,
}

/// `GET /auth/callback` — verify state, exchange PKCE code, enforce Lean-proved `hd` + `email_verified`,
/// provision or refresh user role, mint DB-backed `statera_session`, and redirect into the app.
pub async fn google_sso_callback(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: axum::http::HeaderMap,
    Query(q): Query<GoogleCallbackQuery>,
) -> Response {
    let secure_cookie = crate::web::origin_security::request_is_https_with_peer(&st, &headers, peer.map(|c| c.0.0.0))
        || st.google_sso.as_ref().is_some_and(|c| c.public_origin.starts_with("https://"));
    let Some(cfg) = st.google_sso.as_ref() else {
        return sso_error_redirect("not_configured", secure_cookie);
    };
    if q.error.is_some() {
        return sso_error_redirect("access_denied", secure_cookie);
    }
    let Some(state_val) = q.state.as_deref().filter(|s| !s.trim().is_empty()) else {
        return sso_error_redirect("invalid_state", secure_cookie);
    };
    let Some(code_val) = q.code.as_deref().filter(|s| !s.trim().is_empty()) else {
        return sso_error_redirect("missing_code", secure_cookie);
    };
    let Some(cookie_state) = extract_sso_state_cookie(&headers) else {
        return sso_error_redirect("invalid_state", secure_cookie);
    };
    if !statera_pqc::constant_time_eq(cookie_state.as_bytes(), state_val.as_bytes()) {
        return sso_error_redirect("invalid_state", secure_cookie);
    }
    let Some((verifier, expected_nonce)) = st.google_sso_states.consume(state_val) else {
        return sso_error_redirect("invalid_state", secure_cookie);
    };
    let Ok((tok_client, tok_url)) = crate::egress::pqc_client_for_url(
        "https://oauth2.googleapis.com/token",
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(20),
    ).await else {
        return sso_error_redirect("http_client_error", secure_cookie);
    };
    let token_res = tok_client
        .post(tok_url)
        .form(&[
            ("code", code_val),
            ("client_id", cfg.client_id.as_str()),
            ("client_secret", cfg.client_secret.as_str()),
            ("redirect_uri", &cfg.redirect_uri()),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier.as_str()),
        ])
        .send()
        .await;
    let Ok(resp) = token_res else {
        return sso_error_redirect("token_exchange_failed", secure_cookie);
    };
    if !resp.status().is_success() {
        return sso_error_redirect("token_exchange_failed", secure_cookie);
    }
    let Ok(tok) = crate::egress::read_response_json_capped::<GoogleTokenResp>(resp, 256 * 1024, "Google token").await else {
        return sso_error_redirect("token_parse_failed", secure_cookie);
    };
    if tok.id_token.trim().is_empty() {
        return sso_error_redirect("missing_id_token", secure_cookie);
    }
    let id_claims = match verify_google_id_token(&tok.id_token, &cfg.client_id, &expected_nonce).await {
        Ok(c) => c,
        Err(code) => return sso_error_redirect(code, secure_cookie),
    };
    let Ok((ui_client, ui_url)) = crate::egress::pqc_client_for_url(
        "https://openidconnect.googleapis.com/v1/userinfo",
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(20),
    ).await else {
        return sso_error_redirect("http_client_error", secure_cookie);
    };
    let ui_res = ui_client
        .get(ui_url)
        .bearer_auth(&tok.access_token)
        .send()
        .await;
    let Ok(ui_resp) = ui_res else {
        return sso_error_redirect("userinfo_failed", secure_cookie);
    };
    if !ui_resp.status().is_success() {
        return sso_error_redirect("userinfo_failed", secure_cookie);
    }
    let Ok(info) = crate::egress::read_response_json_capped::<GoogleUserInfo>(ui_resp, 256 * 1024, "Google userinfo").await else {
        return sso_error_redirect("userinfo_parse_failed", secure_cookie);
    };
    if !id_claims.email.trim().eq_ignore_ascii_case(info.email.trim()) || !id_claims.email_verified {
        return sso_error_redirect("id_token_mismatch", secure_cookie);
    }
    let eff_hd = id_claims.hd.as_deref().or(info.hd.as_deref());
    let eff_name = if info.name.trim().is_empty() { &id_claims.name } else { &info.name };

    let decision = evaluate_google_sso_claim(
        true,
        true,
        &id_claims.email,
        id_claims.email_verified && info.email_verified,
        eff_hd,
        &cfg.hosted_domain,
        &cfg.admin_emails,
    );
    let Some(role) = decision.assigned_role() else {
        let code = match decision {
            GoogleSsoDecision::DenyWrongDomain => "wrong_domain",
            GoogleSsoDecision::DenyEmailUnverified => "email_unverified",
            _ => "sso_denied",
        };
        return sso_error_redirect(code, secure_cookie);
    };

    let email_norm = id_claims.email.trim().to_ascii_lowercase();
    let display_name = if eff_name.trim().is_empty() {
        email_norm.split('@').next().unwrap_or("Member").to_owned()
    } else {
        eff_name.trim().to_owned()
    };

    let session_res = st.pool.write(|db| {
        db.run_atomic_tx("google_sso_login", |db| {
            let user = if let Some(existing) = db.get_auth_user_by_email(&email_norm)? {
                if !existing.active {
                    return Err(statera_store::db::StoreError::Forbidden("account_disabled".to_owned()));
                }
                // Preserve existing role, company scope, and venue scope (never escalate floor roles or clobber multi-company access).
                existing
            } else {
                db.upsert_auth_user(&email_norm, &display_name, role, None, &[1])?
            };
            let active_cid = if user.allowed_companies.contains(&user.default_company_id) {
                user.default_company_id
            } else if let Some(&first_c) = user.allowed_companies.first() {
                first_c
            } else {
                return Err(statera_store::db::StoreError::Forbidden("no_company_access".to_owned()));
            };
            db.create_auth_session(user.id, &user.email, user.role, active_cid, &user.allowed_companies)
        })
    });
    let (raw_token, session) = match session_res {
        Ok(v) => v,
        Err(statera_store::db::StoreError::Forbidden(_)) => return sso_error_redirect("account_disabled", secure_cookie),
        Err(_) => return sso_error_redirect("session_create_failed", secure_cookie),
    };
    st.emit_for(
        session.active_company_id,
        "auth",
        &format!("Google SSO sign-in ({}) as {}", cfg.hosted_domain, session.role.as_str()),
    );
    let cookie = format_session_cookie(&raw_token, 43_200, secure_cookie);
    let mut out = (
        StatusCode::FOUND,
        [(header::LOCATION, "/?view=workspace".to_owned())],
    )
        .into_response();
    if let Ok(hv) = cookie.parse() {
        out.headers_mut().append(header::SET_COOKIE, hv);
    }
    if let Ok(clear_hv) = clear_sso_state_cookie(secure_cookie).parse() {
        out.headers_mut().append(header::SET_COOKIE, clear_hv);
    }
    out
}

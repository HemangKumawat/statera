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
const MAX_PENDING_STATES: usize = 256;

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
        let client_id = std::env::var("STATERA_GOOGLE_SSO_CLIENT_ID").ok()?.trim().to_owned();
        let client_secret = std::env::var("STATERA_GOOGLE_SSO_CLIENT_SECRET").ok()?.trim().to_owned();
        let hosted_domain = std::env::var("STATERA_GOOGLE_SSO_HOSTED_DOMAIN")
            .ok()?
            .trim()
            .to_ascii_lowercase();
        let public_origin = std::env::var("STATERA_GOOGLE_SSO_PUBLIC_ORIGIN")
            .ok()?
            .trim()
            .trim_end_matches('/')
            .to_owned();
        if client_id.is_empty()
            || client_secret.is_empty()
            || hosted_domain.is_empty()
            || public_origin.is_empty()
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

#[derive(Clone, Debug, Default)]
pub struct GoogleSsoStateStore {
    inner: Arc<Mutex<HashMap<String, (String, Instant)>>>,
}

impl GoogleSsoStateStore {
    pub fn issue(&self, state: String, code_verifier: String) {
        if let Ok(mut guard) = self.inner.lock() {
            let now = Instant::now();
            guard.retain(|_, (_, exp)| *exp > now);
            if guard.len() >= MAX_PENDING_STATES
                && let Some(oldest_k) = guard.iter().min_by_key(|(_, (_, exp))| *exp).map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_k);
            }
            guard.insert(state, (code_verifier, now + STATE_TTL));
        }
    }

    pub fn consume(&self, state: &str) -> Option<String> {
        let mut guard = self.inner.lock().ok()?;
        let now = Instant::now();
        guard.retain(|_, (_, exp)| *exp > now);
        guard.remove(state).map(|(verifier, _)| verifier)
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
    if let Some(session) = crate::web::auth::resolve_session_from_headers(&st, &headers) {
        let mut resp = (StatusCode::OK, "ok").into_response();
        if let Ok(hv) = session.user_email.parse() {
            resp.headers_mut().insert("x-seva-user", hv);
        }
        if let Ok(hv) = session.role.as_str().parse() {
            resp.headers_mut().insert("x-seva-role", hv);
        }
        return resp;
    }
    if let Some(cfg) = st.google_sso.as_ref() {
        let target = format!("{}/auth/google/start", cfg.public_origin);
        return Redirect::temporary(&target).into_response();
    }
    (StatusCode::UNAUTHORIZED, "authentication required").into_response()
}

fn sso_error_redirect(code: &str) -> Response {
    let url = format!("/?sso_error={code}");
    Redirect::to(&url).into_response()
}

fn pkce_s256_challenge(verifier: &str) -> Option<String> {
    let hex_digest = sha256_hex(verifier.as_bytes());
    let raw = hex::decode(hex_digest).ok()?;
    Some(URL_SAFE_NO_PAD.encode(raw))
}

/// `GET /auth/google/start` — mint PKCE S256 + single-use state and redirect straight to Google `hd` Sign-In.
pub async fn google_sso_start(State(st): State<AppState>) -> Response {
    let Some(cfg) = st.google_sso.as_ref() else {
        return sso_error_redirect("not_configured");
    };
    let Ok(state_tok) = random_token_b64url(24) else {
        return sso_error_redirect("entropy_unavailable");
    };
    let Ok(verifier) = random_token_b64url(32) else {
        return sso_error_redirect("entropy_unavailable");
    };
    let Some(challenge) = pkce_s256_challenge(&verifier) else {
        return sso_error_redirect("pkce_error");
    };
    st.google_sso_states.issue(state_tok.clone(), verifier);
    let Ok(mut auth_url) = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth") else {
        return sso_error_redirect("url_error");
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
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    Redirect::temporary(auth_url.as_str()).into_response()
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
    Query(q): Query<GoogleCallbackQuery>,
) -> Response {
    let Some(cfg) = st.google_sso.as_ref() else {
        return sso_error_redirect("not_configured");
    };
    if q.error.is_some() {
        return sso_error_redirect("access_denied");
    }
    let Some(state_val) = q.state.as_deref().filter(|s| !s.trim().is_empty()) else {
        return sso_error_redirect("invalid_state");
    };
    let Some(code_val) = q.code.as_deref().filter(|s| !s.trim().is_empty()) else {
        return sso_error_redirect("missing_code");
    };
    let Some(verifier) = st.google_sso_states.consume(state_val) else {
        return sso_error_redirect("invalid_state");
    };
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
    else {
        return sso_error_redirect("http_client_error");
    };
    let token_res = client
        .post("https://oauth2.googleapis.com/token")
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
        return sso_error_redirect("token_exchange_failed");
    };
    if !resp.status().is_success() {
        return sso_error_redirect("token_exchange_failed");
    }
    let Ok(tok) = resp.json::<GoogleTokenResp>().await else {
        return sso_error_redirect("token_parse_failed");
    };
    let ui_res = client
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(&tok.access_token)
        .send()
        .await;
    let Ok(ui_resp) = ui_res else {
        return sso_error_redirect("userinfo_failed");
    };
    if !ui_resp.status().is_success() {
        return sso_error_redirect("userinfo_failed");
    }
    let Ok(info) = ui_resp.json::<GoogleUserInfo>().await else {
        return sso_error_redirect("userinfo_parse_failed");
    };

    let decision = evaluate_google_sso_claim(
        true,
        true,
        &info.email,
        info.email_verified,
        info.hd.as_deref(),
        &cfg.hosted_domain,
        &cfg.admin_emails,
    );
    let Some(role) = decision.assigned_role() else {
        let code = match decision {
            GoogleSsoDecision::DenyWrongDomain => "wrong_domain",
            GoogleSsoDecision::DenyEmailUnverified => "email_unverified",
            _ => "sso_denied",
        };
        return sso_error_redirect(code);
    };

    let email_norm = info.email.trim().to_ascii_lowercase();
    let display_name = if info.name.trim().is_empty() {
        email_norm.split('@').next().unwrap_or("Volunteer").to_owned()
    } else {
        info.name.trim().to_owned()
    };

    let session_res = st.pool.write(|db| {
        let user = db.upsert_auth_user(&email_norm, &display_name, role, None, &[1])?;
        db.create_auth_session(user.id, &user.email, user.role, 1, &user.allowed_companies)
    });
    let Ok((raw_token, session)) = session_res else {
        return sso_error_redirect("session_create_failed");
    };
    st.emit(
        "auth",
        &format!("Google SSO sign-in ({}) as {}", cfg.hosted_domain, session.role.as_str()),
    );
    let secure_cookie = st.tls_enabled || cfg.public_origin.starts_with("https://");
    let cookie = format_session_cookie(&raw_token, 43_200, secure_cookie);
    let mut out = (
        StatusCode::FOUND,
        [(header::LOCATION, "/?view=workspace".to_owned())],
    )
        .into_response();
    if let Ok(hv) = cookie.parse() {
        out.headers_mut().insert(header::SET_COOKIE, hv);
    }
    out
}

//! Default-deny server-side authentication, `HttpOnly` session cookies, `Cedar` RBAC
//! enforcement, `WebAuthn` challenge/verify, and TOTP step-up token minting (`D1`, `D7`, `D15`).
//!
//! Client headers such as `X-Statera-Role` and `X-Statera-Passkey` are NEVER trusted.

use axum::Json;
use axum::body::Body;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use statera_core::CompanyId;
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_store::auth::{AuthenticatedSession, WebAuthnStepupProof};
use statera_store::db::StoreError;

use super::AppState;

pub const SESSION_COOKIE_NAME: &str = "statera_session";

/// Authenticated request context populated solely by [`require_auth`] from DB-backed sessions.
#[derive(Debug, Clone)]
pub struct AuthCtx(pub AuthenticatedSession);

impl<S> FromRequestParts<S> for AuthCtx
where
    S: Send + Sync,
{
    type Rejection = Response;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            parts
                .extensions
                .get::<AuthenticatedSession>()
                .cloned()
                .map(AuthCtx)
                .ok_or_else(|| json_err(StatusCode::UNAUTHORIZED, "authentication required")),
        )
    }
}

pub fn json_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

pub fn store_err_response(err: &StoreError) -> Response {
    match err {
        StoreError::Forbidden(m) => json_err(StatusCode::FORBIDDEN, m.clone()),
        StoreError::Conflict(m) => json_err(StatusCode::CONFLICT, m.clone()),
        StoreError::NotFound(m) => json_err(StatusCode::NOT_FOUND, m.clone()),
        _ => json_err(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

pub fn extract_session_token(headers: &HeaderMap) -> Option<String> {
    if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_hdr.split(';') {
            if let Some((k, v)) = part.trim().split_once('=')
                && k.trim() == SESSION_COOKIE_NAME
                && !v.trim().is_empty()
            {
                return Some(v.trim().to_owned());
            }
        }
    }
    if let Some(auth_hdr) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
        && let Some((scheme, tok)) = auth_hdr.trim().split_once(' ')
        && scheme.eq_ignore_ascii_case("bearer")
        && !tok.trim().is_empty()
    {
        return Some(tok.trim().to_owned());
    }
    None
}

pub fn resolve_session_from_headers(
    st: &AppState,
    headers: &HeaderMap,
) -> Option<AuthenticatedSession> {
    let raw = extract_session_token(headers)?;
    st.pool
        .read(|db| {
            if let Some(sess) = db.verify_auth_session(&raw)? {
                return Ok(Some(sess));
            }
            if let Some((email, role_s, cid)) = db.verify_bearer_token(&raw)? {
                let role = Role::parse(&role_s).unwrap_or(Role::WaiterPos);
                let allowed = db
                    .get_auth_user_by_email(&email)?
                    .map_or_else(|| vec![cid], |u| u.allowed_companies);
                return Ok(Some(AuthenticatedSession {
                    user_id: 0,
                    user_email: email,
                    role,
                    active_company_id: cid,
                    allowed_companies: allowed,
                    expires_at: String::new(),
                }));
            }
            Ok(None)
        })
        .ok()
        .flatten()
}

/// Axum middleware enforcing default-deny authentication on every protected route.
pub async fn require_auth(
    State(st): State<AppState>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    let Some(session) = resolve_session_from_headers(&st, req.headers()) else {
        return json_err(StatusCode::UNAUTHORIZED, "authentication required");
    };
    req.extensions_mut().insert(session);
    next.run(req).await
}

/// Enforce Lean-4-proved `Cedar` RBAC (`Statera.BankingAndSecurity.evalRolePolicy`) using ONLY
/// the server-resolved session role and server-minted step-up verification flag.
pub fn enforce_cedar(
    session: &AuthenticatedSession,
    action: Action,
    server_stepup_verified: bool,
) -> Result<(), Response> {
    if eval_role_policy(session.role, action, server_stepup_verified) == PolicyDecision::Allow {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "denied_by": "cedar_lean4",
                "role": session.role.as_str(),
                "action": action.as_str(),
                "error": format!(
                    "Cedar Policy Denied: role '{}' cannot execute '{}' (stepup_verified={server_stepup_verified})",
                    session.role.as_str(),
                    action.as_str()
                ),
            })),
        )
            .into_response())
    }
}

fn format_session_cookie(raw_token: &str, max_age_secs: i64, secure: bool) -> String {
    let sec = if secure { "; Secure" } else { "" };
    format!(
        "{SESSION_COOKIE_NAME}={raw_token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age_secs}{sec}"
    )
}

#[derive(Debug, Deserialize)]
pub struct LoginBody {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub company_id: Option<CompanyId>,
}

/// `POST /api/v3/auth/login` — verify `Argon2id` password and set `HttpOnly` session cookie.
pub async fn api_auth_login(
    State(st): State<AppState>,
    Json(b): Json<LoginBody>,
) -> impl IntoResponse {
    let res = st
        .pool
        .write(|db| db.login_with_password(&b.email, &b.password, b.company_id));
    match res {
        Ok((raw_token, session)) => {
            let cookie = format_session_cookie(&raw_token, 43_200, st.tls_enabled);
            st.emit("auth", &format!("Signed in {} ({})", session.user_email, session.role.as_str()));
            let mut resp = (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "session": session,
                    "token": raw_token,
                    "fiscal_mode": st.fiscal_mode.as_str(),
                })),
            )
                .into_response();
            if let Ok(hv) = cookie.parse() {
                resp.headers_mut().insert(header::SET_COOKIE, hv);
            }
            resp
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(e) => store_err_response(&e),
    }
}

/// `POST /api/v3/auth/logout` — revoke active DB session and clear `HttpOnly` cookie.
pub async fn api_auth_logout(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(raw) = extract_session_token(&headers) {
        let _ = st.pool.write(|db| db.revoke_auth_session(&raw));
    }
    let clear = format_session_cookie("", 0, st.tls_enabled);
    let mut resp = (StatusCode::OK, Json(json!({ "ok": true }))).into_response();
    if let Ok(hv) = clear.parse() {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

/// `GET /api/v3/auth/me` — returns `200` with live session or `401 Unauthorized`.
pub async fn api_auth_me(State(st): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let Some(session) = resolve_session_from_headers(&st, &headers) else {
        return json_err(StatusCode::UNAUTHORIZED, "not authenticated");
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "session": session,
            "fiscal_mode": st.fiscal_mode.as_str(),
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct SwitchCompanyBody {
    pub company_id: CompanyId,
}

/// `POST /api/v3/auth/switch-company` — switch active legal entity within `allowed_companies`.
pub async fn api_auth_switch_company(
    State(st): State<AppState>,
    headers: HeaderMap,
    AuthCtx(_sess): AuthCtx,
    Json(b): Json<SwitchCompanyBody>,
) -> impl IntoResponse {
    let Some(raw) = extract_session_token(&headers) else {
        return json_err(StatusCode::UNAUTHORIZED, "session token required");
    };
    match st
        .pool
        .write(|db| db.switch_session_company(&raw, b.company_id))
    {
        Ok(updated) => {
            st.emit(
                "auth",
                &format!(
                    "{} switched active company to #{}",
                    updated.user_email, updated.active_company_id
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "session": updated }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct WebAuthnChallengeBody {
    #[serde(default = "default_purpose")]
    pub purpose: String,
    pub action: String,
    #[serde(default)]
    pub payload_hash: String,
}

fn default_purpose() -> String {
    "stepup".to_owned()
}

/// `POST /api/v3/auth/webauthn/challenge` — mint single-use 5-minute `WebAuthn` challenge.
pub async fn api_auth_webauthn_challenge(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<WebAuthnChallengeBody>,
) -> impl IntoResponse {
    match st.pool.write(|db| {
        db.mint_webauthn_challenge(&session.user_email, &b.purpose, &b.action, &b.payload_hash)
    }) {
        Ok(challenge) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "challenge_b64url": challenge,
                "action": b.action,
                "payload_hash": b.payload_hash,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// `POST /api/v3/auth/webauthn/verify` — verify cryptographic `ES256`/`EdDSA` assertion,
/// advance monotonic `sign_count`, and mint one-time server `stepup_token`.
pub async fn api_auth_webauthn_verify(
    State(st): State<AppState>,
    AuthCtx(_session): AuthCtx,
    Json(proof): Json<WebAuthnStepupProof>,
) -> impl IntoResponse {
    match st
        .pool
        .write(|db| db.verify_webauthn_and_mint_stepup(&proof))
    {
        Ok((stepup_token, sign_count)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "stepup_token": stepup_token,
                "sign_count": sign_count,
            })),
        )
            .into_response(),
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(StoreError::Pqc(e)) => json_err(StatusCode::UNAUTHORIZED, e.to_string()),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TotpStepupBody {
    pub code: String,
    pub action: String,
    #[serde(default)]
    pub payload_hash: String,
}

/// `POST /api/v3/auth/totp/stepup` — verify RFC 6238 TOTP code and mint one-time `stepup_token`.
pub async fn api_auth_totp_stepup(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<TotpStepupBody>,
) -> impl IntoResponse {
    match st.pool.write(|db| {
        db.verify_totp_and_mint_stepup(&session.user_email, &b.code, &b.action, &b.payload_hash)
    }) {
        Ok(stepup_token) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "stepup_token": stepup_token })),
        )
            .into_response(),
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(e) => store_err_response(&e),
    }
}

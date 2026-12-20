//! Default-deny server-side authentication, `HttpOnly` session cookies, `Cedar` RBAC
//! enforcement, `WebAuthn` challenge/verify, and TOTP step-up token minting (`D1`, `D7`, `D15`).
//!
//! Client headers such as `X-Statera-Role` and `X-Statera-Passkey` are NEVER trusted.

use axum::Json;
use axum::body::Body;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use statera_core::CompanyId;
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_core::passkey_hospitality::{
    LoginMethod, LoginOutcome, effective_passkey_only, eval_login_policy,
};
use statera_pqc::verify_password_argon2;
use statera_store::auth::{AuthenticatedSession, WebAuthnStepupProof};
use statera_store::db::StoreError;
use statera_store::slice9::FiscalMode;
use tokio::sync::Semaphore;

use super::AppState;

pub const SESSION_COOKIE_NAME: &str = "statera_session";
static LOGIN_ARGON2_SLOTS: Semaphore = Semaphore::const_new(2);
const DUMMY_ARGON2_PHC: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$c3RhdGVyYWR1bW15c2FsdA$9B4vP6nA7K2xM8qT1wR3yU5zL0eF2jH4cV7bN9mK1pQ";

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

pub fn json_err(status: StatusCode, msg: impl Into<String>) -> Response { (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response() }

pub fn store_err_response(err: &StoreError) -> Response {
    match err {
        StoreError::Forbidden(m) => json_err(StatusCode::FORBIDDEN, m.clone()),
        StoreError::Conflict(m) => json_err(StatusCode::CONFLICT, m.clone()),
        StoreError::NotFound(m) => json_err(StatusCode::NOT_FOUND, m.clone()),
        _ => json_err(StatusCode::BAD_REQUEST, err.to_string()),
    }
}

/// Central venue-scoping guard: rejects empty or unauthorized venues whenever `session.allowed_venues` is restricted.
pub fn enforce_venue_access(session: &AuthenticatedSession, venue: &str) -> Result<(), Response> {
    if session.allowed_venues.is_empty() { return Ok(()); }
    let clean = venue.trim();
    if !clean.is_empty() && session.allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(clean)) {
        return Ok(());
    }
    Err(json_err(StatusCode::FORBIDDEN, format!("Staff account is not permitted to access venue '{clean}'")))
}

/// Central `GoBD` Z1 auditor isolation guard: external `Betriebspruefer` may read fiscal/ledger records only.
pub fn deny_betriebspruefer(session: &AuthenticatedSession, scope: &str) -> Result<(), Response> {
    if session.role == Role::Betriebspruefer {
        return Err(json_err(StatusCode::FORBIDDEN, format!("GoBD Z1 Betriebspruefer scope excludes {scope}")));
    }
    Ok(())
}

/// Block both external fiscal roles (`Betriebspruefer` and `TaxAdvisor`) from non-fiscal operational areas.
pub fn deny_external_fiscal(session: &AuthenticatedSession, scope: &str) -> Result<(), Response> {
    if matches!(session.role, Role::Betriebspruefer | Role::TaxAdvisor) {
        return Err(json_err(StatusCode::FORBIDDEN, format!("External fiscal role '{}' cannot access {scope}", session.role.as_str())));
    }
    Ok(())
}

/// Fail-closed guard for company-wide administration routes: venue-scoped staff cannot alter global company settings.
pub fn deny_venue_scoped(session: &AuthenticatedSession, scope: &str) -> Result<(), Response> {
    if !session.allowed_venues.is_empty() {
        return Err(json_err(StatusCode::FORBIDDEN, format!("Venue-scoped staff cannot access company-wide {scope}")));
    }
    Ok(())
}

/// Statutory German fiscal export gate (DATEV, `GoBD` Z3, ELSTER, `DSFinV-K`): permits unscoped Owner, Manager, `TaxAdvisor` & `Betriebspruefer` (denies `AiAgent`, floor, and venue-scoped roles).
pub fn enforce_fiscal_export(session: &AuthenticatedSession) -> Result<(), Response> {
    enforce_cedar(session, Action::ReadLedger, false)?;
    deny_venue_scoped(session, "statutory fiscal exports")?;
    if matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor | Role::Betriebspruefer) {
        return Ok(());
    }
    Err(json_err(StatusCode::FORBIDDEN, "Statutory fiscal exports require Owner, Manager, TaxAdvisor, or Betriebspruefer role"))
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
            if let Some((email, role_s, cid, allowed_venues)) = db.verify_bearer_token_scoped(&raw)? {
                let Some(role) = Role::parse(&role_s) else { return Ok(None); };
                let user_id = db.get_auth_user_by_email(&email)?.map_or(0, |u| u.id);
                return Ok(Some(AuthenticatedSession {
                    user_id,
                    user_email: email,
                    role,
                    active_company_id: cid,
                    allowed_companies: vec![cid],
                    allowed_venues,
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

pub(crate) fn format_session_cookie(raw_token: &str, max_age_secs: i64, secure: bool) -> String {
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

fn authority_hostname(authority: &str) -> &str {
    let t = authority.trim();
    t.strip_prefix('[').map_or_else(|| t.split(':').next().unwrap_or(t), |r| r.split(']').next().unwrap_or(t))
}

pub(crate) fn csrf_origin_matches_host(h: &axum::http::HeaderMap) -> bool {
    if let Some(site) = h.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        return matches!(site, "same-origin" | "none");
    }
    let Some(orig) = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return true };
    let Some((_, rest)) = orig.split_once("://") else { return false };
    let orig_auth = rest.split('/').next().unwrap_or(rest).trim();
    let orig_host = authority_hostname(orig_auth);
    if orig_host.is_empty() { return false; }
    let matches_cand = |cand: &str| !cand.is_empty() && (orig_auth.eq_ignore_ascii_case(cand) || orig_host.eq_ignore_ascii_case(authority_hostname(cand)));
    let host_hdr = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("").trim();
    let fwd_hdr = h.get("x-forwarded-host").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).unwrap_or("").trim();
    matches_cand(host_hdr) || matches_cand(fwd_hdr)
}

/// Global security-header + CSRF origin-verification middleware (handles Tailscale/Caddy port stripping).
pub async fn security_and_csrf_layer(req: Request<Body>, next: Next) -> Response {
    let h = req.headers();
    let has_cookie = !h.contains_key(header::AUTHORIZATION)
        && h.get(header::COOKIE).and_then(|v| v.to_str().ok()).is_some_and(|c| c.contains(SESSION_COOKIE_NAME));
    if has_cookie && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) && !csrf_origin_matches_host(h) {
        return json_err(StatusCode::FORBIDDEN, "cross-origin cookie request refused");
    }
    let mut resp = next.run(req).await;
    let out = resp.headers_mut();
    out.entry("x-content-type-options")
        .or_insert(HeaderValue::from_static("nosniff"));
    out.entry("referrer-policy")
        .or_insert(HeaderValue::from_static("no-referrer"));
    out.entry("content-security-policy").or_insert(HeaderValue::from_static(
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; form-action 'self'",
    ));
    resp
}

/// `POST /api/v3/auth/login` — verifies `Argon2id` off the WAL writer lock (`spawn_blocking`
/// bounded by `LOGIN_ARGON2_SLOTS`) with constant-work unknown-email verification, then creates
/// the DB session in sub-millisecond writer time.
pub async fn api_auth_login(
    State(st): State<AppState>,
    Json(b): Json<LoginBody>,
) -> impl IntoResponse {
    let email_norm = b.email.trim().to_ascii_lowercase();
    let cand = match st.pool.read(|db| db.load_login_candidate(&email_norm)) {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    let policy_cid = b.company_id.or_else(|| cand.as_ref().map(|c| c.4)).unwrap_or(1);
    let (stored_passkey_only, master_passkeys) = st
        .pool
        .read(|db| {
            let p1 = db.get_auth_policy(1)?.passkey_only;
            let pc = if policy_cid == 1 { p1 } else { db.get_auth_policy(policy_cid)?.passkey_only };
            let m = db.count_master_passkeys(1)?.max(db.count_master_passkeys(policy_cid)?);
            Ok((p1 || pc, m))
        })
        .unwrap_or((true, 1));
    let google_sso_configured = st.google_sso.is_some();
    let google_sso_only = st.google_sso.as_deref().is_some_and(|c| c.sso_only);
    if !statera_core::google_sso::allow_password_fallback(google_sso_configured, google_sso_only, false) {
        return (StatusCode::FORBIDDEN, Json(json!({ "ok": false, "code": "google_sso_only", "error": "Password login is disabled on this workspace. Sign in with your Google Workspace account." }))).into_response();
    }
    if eval_login_policy(effective_passkey_only(st.fiscal_mode == FiscalMode::DeProd, stored_passkey_only, master_passkeys), true, false, false, LoginMethod::Password)
        == LoginOutcome::DenyPasskeyOnly
    {
        return (StatusCode::FORBIDDEN, Json(json!({ "ok": false, "code": "passkey_only_policy", "error": "Passkey-only authentication is enforced for every account. Use Sign in with Passkey or redeem an owner QR invite." }))).into_response();
    }
    let hash_to_check = cand
        .as_ref()
        .filter(|(_, _, pw_hash, _, _, active)| *active && !pw_hash.is_empty())
        .map_or_else(|| DUMMY_ARGON2_PHC.to_owned(), |(_, _, h, _, _, _)| h.clone());
    let pw = b.password.clone();
    let _slot = LOGIN_ARGON2_SLOTS.acquire().await;
    let pw_ok = tokio::task::spawn_blocking(move || verify_password_argon2(&pw, &hash_to_check))
        .await
        .unwrap_or(false);
    let Some((uid, role_s, _, allowed_companies, def_c, active)) = cand else {
        return json_err(StatusCode::UNAUTHORIZED, "invalid credentials");
    };
    if !active || !pw_ok {
        return json_err(StatusCode::UNAUTHORIZED, "invalid credentials");
    }
    let Some(role) = Role::parse(&role_s) else {
        return json_err(StatusCode::UNAUTHORIZED, "account role invalid");
    };
    let active_company_id = match b.company_id {
        Some(cid) if allowed_companies.contains(&cid) => cid,
        Some(_) => return json_err(StatusCode::FORBIDDEN, "company not in user allowed_companies"),
        None => def_c,
    };
    let res = st.pool.write(|db| {
        db.create_auth_session(uid, &email_norm, role, active_company_id, &allowed_companies)
    });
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
    if let Some(raw) = extract_session_token(&headers)
        && let Err(e) = st.pool.write(|db| db.revoke_auth_session(&raw))
    {
        return store_err_response(&e);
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
        Ok(challenge) => (StatusCode::OK, Json(json!({ "ok": true, "challenge_b64url": challenge, "action": b.action, "payload_hash": b.payload_hash }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// `POST /api/v3/auth/webauthn/verify` — verify cryptographic `ES256`/`EdDSA`/`ML-DSA-65`
/// assertion bound to the authenticated session user and server host/origin, advance monotonic
/// `sign_count`, and mint one-time server `stepup_token`.
pub async fn api_auth_webauthn_verify(
    State(st): State<AppState>,
    headers: HeaderMap,
    AuthCtx(session): AuthCtx,
    Json(proof): Json<WebAuthnStepupProof>,
) -> impl IntoResponse {
    let (origin_hdr, host_rp) = match crate::web::passkey_routes::validated_webauthn_origin_rp(&st, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.verify_webauthn_and_mint_stepup_bound(&proof, Some(&session.user_email), origin_hdr.as_deref(), host_rp.as_deref())
    }) {
        Ok((stepup_token, sign_count)) => (StatusCode::OK, Json(json!({ "ok": true, "stepup_token": stepup_token, "sign_count": sign_count }))).into_response(),
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(StoreError::Pqc(e)) => json_err(StatusCode::UNAUTHORIZED, e.to_string()),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TotpStepupBody {
    pub code: String, pub action: String, #[serde(default)] pub payload_hash: String,
    #[serde(default)] pub sepa_msg_id: Option<String>, #[serde(default)] pub sepa_iban: Option<String>, #[serde(default)] pub sepa_amount_minor: Option<u64>,
}

/// `POST /api/v3/auth/totp/stepup` — verify RFC 6238 TOTP code and mint one-time `stepup_token`.
pub async fn api_auth_totp_stepup(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<TotpStepupBody>,
) -> impl IntoResponse {
    let mut bound_msg_id: Option<String> = None;
    let phash = if b.payload_hash.trim().is_empty() && b.action == "approve_sepa"
        && let (Some(iban), Some(amt)) = (b.sepa_iban.as_deref().map(str::trim).filter(|s| !s.is_empty()), b.sepa_amount_minor)
    {
        let mid = b.sepa_msg_id.as_deref().map(str::trim).filter(|s| !s.is_empty()).map_or_else(
            || format!("PAIN-{}", chrono::Utc::now().timestamp_millis() % 1_000_000), ToOwned::to_owned,
        );
        bound_msg_id = Some(mid.clone());
        crate::v2_api::commerce_bank::sepa_batch_payload_hash(session.active_company_id, &mid, iban, amt)
    } else {
        b.payload_hash
    };
    match st.pool.write(|db| db.verify_totp_and_mint_stepup(&session.user_email, &b.code, &b.action, &phash)) {
        Ok(stepup_token) => (StatusCode::OK, Json(json!({ "ok": true, "stepup_token": stepup_token, "msg_id": bound_msg_id }))).into_response(),
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(e) => store_err_response(&e),
    }
}

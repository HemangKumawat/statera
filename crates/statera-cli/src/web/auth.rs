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

impl<S: Send + Sync> FromRequestParts<S> for AuthCtx {
    type Rejection = Response;
    fn from_request_parts(parts: &mut Parts, _state: &S) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(parts.extensions.get::<AuthenticatedSession>().cloned().map(AuthCtx)
            .ok_or_else(|| json_err(StatusCode::UNAUTHORIZED, "authentication required")))
    }
}

pub fn json_err(status: StatusCode, msg: impl Into<String>) -> Response { (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response() }

pub fn store_err_response(err: &StoreError) -> Response {
    match err {
        StoreError::Forbidden(m) => json_err(StatusCode::FORBIDDEN, m.clone()),
        StoreError::Conflict(m) => json_err(StatusCode::CONFLICT, m.clone()),
        StoreError::NotFound(m) => json_err(StatusCode::NOT_FOUND, m.clone()),
        StoreError::Integrity(m) => json_err(StatusCode::BAD_REQUEST, m.clone()),
        StoreError::Ledger(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        StoreError::Stock(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        StoreError::Sql(_) | StoreError::Json(_) | StoreError::Pqc(_) | StoreError::Io(_) | StoreError::IntConv => {
            eprintln!("[statera][store] internal error: {err}");
            json_err(StatusCode::INTERNAL_SERVER_ERROR, "internal storage error")
        }
    }
}

/// Central venue-scoping guard: rejects empty or unauthorized venues whenever `session.allowed_venues` is restricted.
pub fn enforce_venue_access(session: &AuthenticatedSession, venue: &str) -> Result<(), Response> {
    check_venue_store(session, venue).map_err(|e| store_err_response(&e))
}

pub fn check_venue_store(session: &AuthenticatedSession, venue: &str) -> Result<(), statera_store::db::StoreError> {
    if session.allowed_venues.is_empty() { return Ok(()); }
    let clean = venue.trim();
    if !clean.is_empty() && session.allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(clean)) { return Ok(()); }
    Err(statera_store::db::StoreError::Forbidden(format!("Staff account is not permitted to access venue '{clean}'")))
}

/// Central `GoBD` Z1 auditor isolation guard: external `Betriebspruefer` may read fiscal/ledger records only.
pub fn deny_betriebspruefer(session: &AuthenticatedSession, scope: &str) -> Result<(), Response> {
    if session.role == Role::Betriebspruefer { Err(json_err(StatusCode::FORBIDDEN, format!("GoBD Z1 Betriebspruefer scope excludes {scope}"))) } else { Ok(()) }
}

/// Block both external fiscal roles (`Betriebspruefer` and `TaxAdvisor`) from non-fiscal operational areas.
pub fn deny_external_fiscal(session: &AuthenticatedSession, scope: &str) -> Result<(), Response> {
    if matches!(session.role, Role::Betriebspruefer | Role::TaxAdvisor) { Err(json_err(StatusCode::FORBIDDEN, format!("External fiscal role '{}' cannot access {scope}", session.role.as_str()))) } else { Ok(()) }
}

/// Fail-closed guard for company-wide administration routes: venue-scoped staff cannot alter global company settings.
pub fn deny_venue_scoped(session: &AuthenticatedSession, scope: &str) -> Result<(), Response> {
    if session.allowed_venues.is_empty() { Ok(()) } else { Err(json_err(StatusCode::FORBIDDEN, format!("Venue-scoped staff cannot access company-wide {scope}"))) }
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
    // Authorization takes strict precedence over Cookie (and never falls back to Cookie when present)
    // so a request carrying a dummy Authorization header cannot bypass CSRF yet auth via Cookie.
    if headers.contains_key(header::AUTHORIZATION) {
        if let Some(auth_hdr) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
            && let Some((scheme, tok)) = auth_hdr.trim().split_once(' ')
            && scheme.eq_ignore_ascii_case("bearer")
            && !tok.trim().is_empty()
        {
            return Some(tok.trim().to_owned());
        }
        return None;
    }
    for cookie_val in headers.get_all(header::COOKIE) {
        if let Ok(cookie_hdr) = cookie_val.to_str() {
            for part in cookie_hdr.split(';') {
                if let Some((k, v)) = part.trim().split_once('=')
                    && k.trim() == SESSION_COOKIE_NAME
                    && !v.trim().is_empty()
                {
                    return Some(v.trim().to_owned());
                }
            }
        }
    }
    None
}

pub fn resolve_session_from_headers_checked(st: &AppState, headers: &HeaderMap) -> Result<Option<AuthenticatedSession>, StoreError> {
    let Some(raw) = extract_session_token(headers) else { return Ok(None); };
    st.pool.read(|db| {
        if let Some(sess) = db.verify_auth_session(&raw)? { return Ok(Some(sess)); }
        if let Some((email, role_s, cid, allowed_venues)) = db.verify_bearer_token_scoped(&raw)? {
            let Some(role) = Role::parse(&role_s) else { return Ok(None); };
            let user_id = db.get_auth_user_by_email(&email)?.map_or(0, |u| u.id);
            return Ok(Some(AuthenticatedSession { user_id, user_email: email, role, active_company_id: cid, allowed_companies: vec![cid], allowed_venues, expires_at: String::new() }));
        }
        Ok(None)
    })
}

pub fn resolve_session_from_headers(st: &AppState, headers: &HeaderMap) -> Option<AuthenticatedSession> {
    resolve_session_from_headers_checked(st, headers).unwrap_or_else(|e| { eprintln!("[statera][auth] session lookup failed: {e}"); None })
}

/// Axum middleware enforcing default-deny authentication on every protected route.
pub async fn require_auth(State(st): State<AppState>, mut req: Request<Body>, next: Next) -> Response {
    let session = match resolve_session_from_headers_checked(&st, req.headers()) {
        Ok(Some(s)) => s,
        Ok(None) => return json_err(StatusCode::UNAUTHORIZED, "authentication required"),
        Err(e) => { eprintln!("[statera][auth] database error during session check: {e}"); return json_err(StatusCode::SERVICE_UNAVAILABLE, "authentication service unavailable"); }
    };
    let norm_path = match crate::web::module_gate::normalize_http_path_for_gate(req.uri().path()) {
        Ok(p) => p,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    let is_read_method = matches!(*req.method(), axum::http::Method::GET | axum::http::Method::HEAD);
    if !is_read_method && norm_path != "/api/v3/mcp"
        && let Some(raw_tok) = extract_session_token(req.headers())
        && st.pool.read(|db| db.is_readonly_bearer_token(&raw_tok)).unwrap_or(false)
    { return json_err(StatusCode::FORBIDDEN, "read-only bearer token cannot invoke mutating HTTP routes"); }
    if let Some(reqs) = crate::web::module_gate::required_any_module_for_http_path(&norm_path)
        && let Err(resp) = enforce_any_module_enabled(&st, session.active_company_id, reqs)
    { return resp; }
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
                "denied_by": "access_policy",
                "role": session.role.as_str(),
                "action": action.as_str(),
                "error": format!(
                    "Access Denied: role '{}' cannot execute '{}' (stepup_verified={server_stepup_verified})",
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
    pub email: String, pub password: String, #[serde(default)] pub company_id: Option<CompanyId>,
}

pub(crate) fn request_is_https_with_peer(st: &AppState, h: &axum::http::HeaderMap, peer: Option<std::net::SocketAddr>) -> bool {
    crate::web::origin_security::request_is_https_with_peer(st, h, peer)
}

pub(crate) fn csrf_origin_matches_host(st: &AppState, h: &axum::http::HeaderMap, peer: Option<std::net::SocketAddr>) -> bool {
    let proxy_trusted = crate::web::origin_security::peer_is_trusted_proxy(peer);
    let peer_local_or_bridge = peer.is_some_and(|a| crate::web::origin_security::is_loopback_or_private_bridge_ip(a.ip()));
    crate::web::origin_security::csrf_origin_matches_host_for_mode(h, proxy_trusted, st.tls_enabled, st.fiscal_mode, peer_local_or_bridge)
}

pub fn csrf_origin_matches_host_with_proxy(h: &axum::http::HeaderMap, proxy_trusted: bool) -> bool {
    crate::web::origin_security::csrf_origin_matches_host_strict(h, proxy_trusted, false)
}

/// Enforce that a Ring-1 module is enabled for the active company, returning `403 FORBIDDEN` when disabled.
pub fn enforce_module_enabled(st: &AppState, cid: u64, module_id: &str) -> Result<(), Response> {
    enforce_any_module_enabled(st, cid, &[module_id])
}

/// Enforce that at least one of the required Ring-1 modules is enabled for the active company.
pub fn enforce_any_module_enabled(st: &AppState, cid: u64, module_ids: &[&str]) -> Result<(), Response> {
    match st.pool.read(|db| {
        for &m in module_ids { if db.is_module_enabled(cid, m)? { return Ok(true); } }
        Ok(false)
    }) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(StatusCode::FORBIDDEN, format!("Module '{}' is disabled for this workspace. Enable it in App Store or Settings.", module_ids.join("' or '")))),
        Err(e) => Err(store_err_response(&e)),
    }
}

/// Global security-header + fail-closed CSRF origin-verification middleware.
pub async fn security_and_csrf_layer(State(st): State<AppState>, req: Request<Body>, next: Next) -> Response {
    let peer = req.extensions().get::<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>().map(|c| c.0.0);
    let h = req.headers();
    let is_https = request_is_https_with_peer(&st, h, peer);
    let no_store_path = matches!(req.uri().path(), p if p.starts_with("/auth/") || p.starts_with("/api/") || p.starts_with("/json/"));
    let has_cookie = !h.contains_key(header::AUTHORIZATION) && h.get_all(header::COOKIE).iter().any(|v| v.to_str().is_ok_and(|c| c.contains(SESSION_COOKIE_NAME)));
    let mut resp = if has_cookie && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) && !csrf_origin_matches_host(&st, h, peer) {
        json_err(StatusCode::FORBIDDEN, "cross-origin cookie request refused")
    } else {
        next.run(req).await
    };
    let out = resp.headers_mut();
    out.entry("x-content-type-options").or_insert(HeaderValue::from_static("nosniff"));
    out.entry("referrer-policy").or_insert(HeaderValue::from_static("no-referrer"));
    if no_store_path { out.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store")); }
    if is_https { out.entry("strict-transport-security").or_insert(HeaderValue::from_static("max-age=31536000; includeSubDomains")); }
    out.entry("content-security-policy").or_insert(HeaderValue::from_static(
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
    ));
    resp
}

/// `POST /api/v3/auth/login` — verifies `Argon2id` off the WAL writer lock (`spawn_blocking`
/// bounded by `LOGIN_ARGON2_SLOTS`) with constant-work unknown-email verification, then creates
/// the DB session in sub-millisecond writer time.
pub async fn api_auth_login(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
    Json(b): Json<LoginBody>,
) -> impl IntoResponse {
    let email_norm = b.email.trim().to_ascii_lowercase();
    let cand = match st.pool.read(|db| db.load_login_candidate(&email_norm)) {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    let policy_cid = b.company_id.or_else(|| cand.as_ref().map(|c| c.4)).unwrap_or(1);
    let is_de_prod = st.fiscal_mode == FiscalMode::DeProd;
    let (stored_passkey_only, master_passkeys) = match st.pool.read(|db| {
        let pc = db.get_auth_policy(policy_cid)?.passkey_only;
        let m = db.count_any_master_passkeys()?;
        Ok((pc, m))
    }) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[statera][auth] login policy check failed: {e}");
            return json_err(StatusCode::SERVICE_UNAVAILABLE, "authentication policy unavailable");
        }
    };
    let google_sso_configured = st.google_sso.is_some();
    let google_sso_only = st.google_sso.as_deref().is_some_and(|c| c.sso_only);
    if !statera_core::google_sso::allow_password_fallback(google_sso_configured, google_sso_only, false) {
        return (StatusCode::FORBIDDEN, Json(json!({ "ok": false, "code": "google_sso_only", "error": "Password login is disabled on this workspace. Sign in with your Google Workspace account." }))).into_response();
    }
    if eval_login_policy(effective_passkey_only(is_de_prod, is_de_prod || stored_passkey_only, master_passkeys), true, false, false, LoginMethod::Password)
        == LoginOutcome::DenyPasskeyOnly
    {
        return (StatusCode::FORBIDDEN, Json(json!({ "ok": false, "code": "passkey_only_policy", "error": "Passkey-only authentication is enforced for every account. Use Sign in with Passkey or redeem an owner QR invite." }))).into_response();
    }
    let hash_to_check = cand
        .as_ref()
        .filter(|(_, _, pw_hash, _, _, active)| *active && !pw_hash.is_empty())
        .map_or_else(|| DUMMY_ARGON2_PHC.to_owned(), |(_, _, h, _, _, _)| h.clone());
    let hash_for_recheck = hash_to_check.clone();
    let pw = b.password.clone();
    let _slot = LOGIN_ARGON2_SLOTS.acquire().await;
    let pw_ok = tokio::task::spawn_blocking(move || verify_password_argon2(&pw, &hash_to_check))
        .await
        .unwrap_or(false);
    if cand.is_none() || !pw_ok {
        return json_err(StatusCode::UNAUTHORIZED, "invalid credentials");
    }
    // Re-verify live app_users row + passkey_only policy inside the writer lock so concurrent deactivation/policy/password changes cannot mint a stale session.
    let res = st.pool.write(|db| {
        db.run_atomic_tx("auth_login", |db| {
            let Some((uid, role_s, live_hash, allowed_companies, def_c, active)) = db.load_login_candidate(&email_norm)? else { return Err(StoreError::Forbidden("invalid credentials".to_owned())); };
            if !active || live_hash != hash_for_recheck { return Err(StoreError::Forbidden("invalid credentials".to_owned())); }
            let Some(role) = Role::parse(&role_s) else { return Err(StoreError::Forbidden("account role invalid".to_owned())); };
            let active_company_id = match b.company_id {
                Some(cid) if allowed_companies.contains(&cid) => cid,
                Some(_) => return Err(StoreError::Conflict("company not in user allowed_companies".to_owned())),
                None if allowed_companies.contains(&def_c) => def_c,
                None => allowed_companies.first().copied().ok_or_else(|| StoreError::Conflict("user has no allowed companies".to_owned()))?,
            };
            let p_only = db.get_auth_policy(active_company_id)?.passkey_only;
            let live_mp = db.count_any_master_passkeys()?;
            if eval_login_policy(effective_passkey_only(is_de_prod, is_de_prod || p_only, live_mp), true, false, false, LoginMethod::Password) == LoginOutcome::DenyPasskeyOnly {
                return Err(StoreError::Conflict("passkey_only_policy".to_owned()));
            }
            db.create_auth_session(uid, &email_norm, role, active_company_id, &allowed_companies)
        })
    });
    match res {
        Ok((raw_token, session)) => {
            let cookie = format_session_cookie(&raw_token, 43_200, request_is_https_with_peer(&st, &headers, peer.map(|c| c.0.0.0)));
            st.emit_for(session.active_company_id, "auth", &format!("Session signed in ({})", session.role.as_str()));
            let mut resp = (StatusCode::OK, Json(json!({ "ok": true, "session": session, "token": raw_token, "fiscal_mode": st.fiscal_mode.as_str() }))).into_response();
            if let Ok(hv) = cookie.parse() { resp.headers_mut().insert(header::SET_COOKIE, hv); }
            resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            resp
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(StoreError::Conflict(m)) => json_err(StatusCode::FORBIDDEN, m),
        Err(e) => store_err_response(&e),
    }
}

/// `POST /api/v3/auth/logout` — revoke active DB session and clear `HttpOnly` cookie.
pub async fn api_auth_logout(
    State(st): State<AppState>, peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>, headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(raw) = extract_session_token(&headers) && let Err(e) = st.pool.write(|db| db.revoke_auth_session(&raw)) {
        return store_err_response(&e);
    }
    let clear = format_session_cookie("", 0, request_is_https_with_peer(&st, &headers, peer.map(|c| c.0.0.0)));
    let mut resp = (StatusCode::OK, Json(json!({ "ok": true }))).into_response();
    if let Ok(hv) = clear.parse() { resp.headers_mut().insert(header::SET_COOKIE, hv); }
    resp
}

/// `GET /api/v3/auth/me` — returns `200` with live session or `401 Unauthorized`.
pub async fn api_auth_me(State(st): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let session = match resolve_session_from_headers_checked(&st, &headers) {
        Ok(Some(s)) => s,
        Ok(None) => return json_err(StatusCode::UNAUTHORIZED, "not authenticated"),
        Err(e) => { eprintln!("[statera][auth] /me session lookup failed: {e}"); return json_err(StatusCode::SERVICE_UNAVAILABLE, "authentication service unavailable"); }
    };
    (StatusCode::OK, Json(json!({ "ok": true, "session": session, "fiscal_mode": st.fiscal_mode.as_str() }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct SwitchCompanyBody { pub company_id: CompanyId }

/// `POST /api/v3/auth/switch-company` — switch active legal entity within `allowed_companies`.
pub async fn api_auth_switch_company(
    State(st): State<AppState>, headers: HeaderMap, AuthCtx(_sess): AuthCtx, Json(b): Json<SwitchCompanyBody>,
) -> impl IntoResponse {
    let Some(raw) = extract_session_token(&headers) else { return json_err(StatusCode::UNAUTHORIZED, "session token required"); };
    match st.pool.write(|db| db.switch_session_company(&raw, b.company_id)) {
        Ok(updated) => {
            st.emit_for(updated.active_company_id, "auth", &format!("Switched active company to #{}", updated.active_company_id));
            (StatusCode::OK, Json(json!({ "ok": true, "session": updated }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct StepupScope {
    #[serde(default)] pub payload_hash: String,
    #[serde(default)] pub sepa_msg_id: Option<String>, #[serde(default)] pub sepa_iban: Option<String>, #[serde(default)] pub sepa_amount_minor: Option<u64>,
    #[serde(default)] pub sepa_vop_status: Option<statera_store::german::VopStatus>, #[serde(default)] pub sepa_allow_close_match_override: Option<bool>,
    #[serde(default)] pub remote_host_id: Option<u64>, #[serde(default)] pub remote_action: Option<String>,
    #[serde(default)] pub contact_id: Option<u64>, #[serde(default)] pub hard_delete: Option<bool>, #[serde(default)] pub legal_hold: Option<bool>,
    #[serde(default)] pub as_of_date: Option<String>, #[serde(default)] pub release_id: Option<i64>, #[serde(default)] pub pre_backup_verified: Option<bool>, #[serde(default)] pub owner_override: Option<bool>,
    #[serde(default)] pub ota_channel: Option<String>, #[serde(default)] pub ota_update_hold: Option<bool>, #[serde(default)] pub ota_rollout_ring: Option<u64>, #[serde(default)] pub ota_feed_url: Option<String>,
    #[serde(default)] pub ota_auto_apply_security: Option<bool>, #[serde(default)] pub ota_auto_apply_kev_immediately: Option<bool>,
    #[serde(default)] pub ota_maintenance_window_start: Option<String>, #[serde(default)] pub ota_maintenance_window_end: Option<String>, #[serde(default)] pub ota_health_watchdog_sec: Option<i64>,
    #[serde(default)] pub passkey_only: Option<bool>, #[serde(default)] pub allow_synced_passkeys: Option<bool>,
    #[serde(default)] pub filing_id: Option<u64>, #[serde(default)] pub target_ref: Option<String>,
    #[serde(default)] pub rulepack_url: Option<String>, #[serde(default)] pub rulepack_sig_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct WebAuthnChallengeBody { pub action: String, #[serde(flatten)] pub scope: StepupScope }

#[derive(Debug, Deserialize)]
pub struct TotpStepupBody { pub code: String, pub action: String, #[serde(flatten)] pub scope: StepupScope }

fn resolve_stepup_payload_hash(session: &AuthenticatedSession, action: &str, s: &StepupScope) -> (String, Option<String>) {
    if !s.payload_hash.trim().is_empty() { return (s.payload_hash.clone(), None); }
    let cid = session.active_company_id;
    let h = |raw: String| (statera_pqc::sha3_256_hex(raw.as_bytes()), None);
    match action {
        "approve_sepa" => {
            if let (Some(iban), Some(amt)) = (s.sepa_iban.as_deref().map(str::trim).filter(|x| !x.is_empty()), s.sepa_amount_minor) {
                let mid = s.sepa_msg_id.as_deref().map(str::trim).filter(|x| !x.is_empty()).map_or_else(|| format!("PAIN-{}", chrono::Utc::now().timestamp_millis() % 1_000_000), ToOwned::to_owned);
                let vop = s.sepa_vop_status.unwrap_or(statera_store::german::VopStatus::Match);
                let ov = s.sepa_allow_close_match_override.unwrap_or(false);
                return (crate::v2_api::commerce_bank::sepa_batch_payload_hash_vop(cid, &mid, iban, amt, vop, ov), Some(mid));
            }
            (String::new(), None)
        }
        "remote_kvm" => match (s.remote_host_id, s.remote_action.as_deref().map(str::trim).filter(|x| !x.is_empty())) {
            (Some(hid), Some(ract)) => h(format!("remote_kvm|{cid}|{hid}|{ract}")),
            _ => (String::new(), None),
        },
        "enroll_totp" => h(format!("enroll_totp|{}", session.user_email.to_ascii_lowercase())),
        "export_pq_key" => h(format!("export_pq_key|{cid}|{}", session.user_email.to_ascii_lowercase())),
        "export_raw_backup" => h(format!("export_raw_backup|{cid}|{}", session.user_email.to_ascii_lowercase())),
        "dsgvo_erase" => h(format!("dsgvo_erase|{cid}|{}|{}", s.contact_id.unwrap_or(0), s.hard_delete.unwrap_or(false))),
        "dsgvo_legal_hold" => h(format!("dsgvo_legal_hold|{cid}|{}|{}", s.contact_id.unwrap_or(0), s.legal_hold.unwrap_or(false))),
        "dsgvo_purge_applicants" => {
            let cutoff = s.as_of_date.as_deref().map(str::trim).filter(|x| !x.is_empty()).map_or_else(|| statera_store::slice9::berlin_today_and_hhmm().0, ToOwned::to_owned);
            h(format!("dsgvo_purge_applicants|{cid}|{cutoff}"))
        }
        "ota_apply" => h(format!("ota_apply|{cid}|{}|{}|{}", s.release_id.unwrap_or(0), s.pre_backup_verified.unwrap_or(false), s.owner_override.unwrap_or(false))),
        "ota_policy" => h(format!(
            "ota_policy|{cid}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            s.ota_channel.as_deref().map_or("security_only", str::trim), s.ota_update_hold.unwrap_or(false), s.ota_rollout_ring.unwrap_or(1), s.ota_feed_url.as_deref().map_or("", str::trim),
            s.ota_auto_apply_security.unwrap_or(true), s.ota_auto_apply_kev_immediately.unwrap_or(false),
            s.ota_maintenance_window_start.as_deref().map_or("03:00", str::trim), s.ota_maintenance_window_end.as_deref().map_or("05:00", str::trim), s.ota_health_watchdog_sec.unwrap_or(60),
        )),
        "ota_rollback" => h(format!("ota_rollback|{cid}|{}", s.release_id.unwrap_or(0))),
        "auth_policy" => h(format!("auth_policy|{cid}|{}|{}", s.passkey_only.unwrap_or(true), s.allow_synced_passkeys.unwrap_or(true))),
        "rulepack_sync" => {
            let tref = if let Some(t) = s.target_ref.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
                t.to_owned()
            } else if let Some(u) = s.rulepack_url.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
                let su = s.rulepack_sig_url.as_deref().map(str::trim).filter(|x| !x.is_empty())
                    .map_or_else(|| u.rsplit_once('/').map_or_else(|| format!("{u}.sig"), |(base, _)| format!("{base}/signature.hex")), ToOwned::to_owned);
                format!("url:{u}|sig:{su}")
            } else { String::new() };
            h(format!("rulepack_sync|{cid}|{tref}"))
        }
        "elster_submit" => h(format!("elster_submit|{cid}|{}", s.filing_id.unwrap_or(0))),
        _ => (String::new(), None),
    }
}

pub async fn api_auth_webauthn_challenge(
    State(st): State<AppState>, peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap, AuthCtx(session): AuthCtx, Json(b): Json<WebAuthnChallengeBody>,
) -> impl IntoResponse {
    let (_, host_rp) = match crate::web::origin_security::validated_webauthn_origin_rp(&st, &headers, peer.map(|c| c.0.0.0)) { Ok(v) => v, Err(r) => return r };
    let rp_id = host_rp.unwrap_or_else(|| "localhost".to_owned());
    let (phash, bound_msg_id) = resolve_stepup_payload_hash(&session, &b.action, &b.scope);
    match st.pool.write(|db| Ok((db.mint_webauthn_challenge(&session.user_email, "stepup", &b.action, &phash)?, db.list_active_webauthn_credential_ids(&session.user_email)?))) {
        Ok((challenge, allow_creds)) => (StatusCode::OK, Json(json!({ "ok": true, "challenge_b64url": challenge, "rp_id": rp_id, "allow_credentials": allow_creds, "action": b.action, "payload_hash": phash, "msg_id": bound_msg_id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_auth_webauthn_verify(
    State(st): State<AppState>, peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap, AuthCtx(session): AuthCtx, Json(proof): Json<WebAuthnStepupProof>,
) -> impl IntoResponse {
    let (origin_hdr, host_rp) = match crate::web::origin_security::validated_webauthn_origin_rp(&st, &headers, peer.map(|c| c.0.0.0)) { Ok(v) => v, Err(r) => return r };
    match st.pool.write(|db| db.verify_webauthn_and_mint_stepup_for_company(&proof, Some(&session.user_email), Some(session.active_company_id), origin_hdr.as_deref(), host_rp.as_deref())) {
        Ok((stepup_token, sign_count)) => (StatusCode::OK, Json(json!({ "ok": true, "stepup_token": stepup_token, "sign_count": sign_count }))).into_response(),
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::FORBIDDEN, m),
        Err(StoreError::Pqc(e)) => { eprintln!("[statera][webauthn] stepup verify error: {e}"); json_err(StatusCode::FORBIDDEN, "WebAuthn cryptographic verification failed") }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_auth_totp_stepup(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<TotpStepupBody>) -> impl IntoResponse {
    let (phash, bound_msg_id) = resolve_stepup_payload_hash(&session, &b.action, &b.scope);
    match st.pool.write(|db| db.verify_totp_and_mint_stepup(&session.user_email, &b.code, &b.action, &phash)) {
        Ok(stepup_token) => (StatusCode::OK, Json(json!({ "ok": true, "stepup_token": stepup_token, "msg_id": bound_msg_id }))).into_response(),
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::FORBIDDEN, m),
        Err(e) => store_err_response(&e),
    }
}

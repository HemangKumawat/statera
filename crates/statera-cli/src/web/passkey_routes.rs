//! Public Passkey-Only `WebAuthn` Login & Single-Use QR Enrollment HTTP Routes.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::CompanyId;
use statera_store::auth::{WebAuthnLoginProof, WebAuthnRegistrationProof};
use statera_store::db::StoreError;
use statera_store::slice9::FiscalMode;

use crate::web::AppState;
use crate::web::auth::{format_session_cookie, json_err, store_err_response};
use crate::web::staff_passkey_api::{
    api_revoke_passkey, api_staff_create_invite, api_staff_list, api_update_auth_policy,
};

fn strip_host_port(host: &str) -> String {
    let h = host.trim();
    if let Some(rest) = h.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(h).trim().to_owned();
    }
    if h.matches(':').count() == 1 {
        return h.split(':').next().unwrap_or(h).trim().to_owned();
    }
    h.to_owned()
}

pub(crate) fn validated_webauthn_origin_rp(
    st: &AppState,
    headers: &HeaderMap,
) -> Result<(Option<String>, Option<String>), Response> {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(|s| s.trim().to_owned());
    let rp_id = headers.get(header::HOST).and_then(|v| v.to_str().ok())
        .map(strip_host_port)
        .filter(|h| !h.is_empty());
    if let Ok(allowed) = std::env::var("STATERA_ALLOWED_ORIGINS") {
        let list: Vec<&str> = allowed.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        if !list.is_empty() {
            let Some(ref o) = origin else {
                return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin header required by STATERA_ALLOWED_ORIGINS"));
            };
            if !list.iter().any(|a| a.eq_ignore_ascii_case(o)) {
                return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin not in STATERA_ALLOWED_ORIGINS"));
            }
        }
    }
    let norm_url_host = |u: &str| {
        reqwest::Url::parse(u).ok().and_then(|p| p.host_str().map(|s| s.trim_matches(['[', ']']).to_owned()))
    };
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
        let Some(ref o) = origin else {
            return Err(json_err(StatusCode::FORBIDDEN, "de_prod WebAuthn requires an explicit https:// Origin header"));
        };
        let Some(ref rp) = rp_id else {
            return Err(json_err(StatusCode::FORBIDDEN, "de_prod WebAuthn requires an explicit Host header"));
        };
        if !o.starts_with("https://") {
            return Err(json_err(StatusCode::FORBIDDEN, "de_prod WebAuthn requires https:// Origin"));
        }
        if norm_url_host(o).as_deref() != Some(rp.as_str()) {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin host does not match Host RP ID"));
        }
    } else if let (Some(o), Some(rp)) = (origin.as_deref(), rp_id.as_deref())
        && norm_url_host(o).as_deref() != Some(rp)
    {
        return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin host does not match Host RP ID"));
    }
    Ok((origin, rp_id))
}

fn extract_origin_and_rp(headers: &HeaderMap) -> (Option<String>, Option<String>) {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let rp_id = headers.get(header::HOST).and_then(|v| v.to_str().ok()).map(strip_host_port).filter(|h| !h.is_empty());
    (origin, rp_id)
}

fn session_ok_response(
    st: &AppState,
    raw_token: &str,
    session: &statera_store::auth::AuthenticatedSession,
    extra: &serde_json::Value,
) -> Response {
    let cookie = format_session_cookie(raw_token, 43_200, st.tls_enabled);
    let mut map = serde_json::Map::new();
    map.insert("ok".to_owned(), json!(true));
    map.insert("session".to_owned(), json!(session));
    map.insert("token".to_owned(), json!(raw_token));
    map.insert("fiscal_mode".to_owned(), json!(st.fiscal_mode.as_str()));
    if let Some(obj) = extra.as_object() {
        for (k, v) in obj {
            map.insert(k.clone(), v.clone());
        }
    }
    let mut resp = (StatusCode::OK, Json(serde_json::Value::Object(map))).into_response();
    if let Ok(hv) = cookie.parse() {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

/// `GET /api/v3/auth/policy` — public passkey policy & (in `dev_sandbox` ONLY) quick preview accounts.
pub async fn api_auth_policy(State(st): State<AppState>) -> impl IntoResponse {
    let fiscal = st.fiscal_mode;
    let res = st.pool.read(move |db| {
        let policy = db.get_auth_policy(1)?;
        let master_passkeys = db.count_master_passkeys(1)?;
        let sandbox_accounts = if fiscal == FiscalMode::DevSandbox {
            db.list_staff_accounts_with_passkeys(1)?
                .into_iter()
                .filter(|u| u.active)
                .map(|u| {
                    json!({
                        "email": u.email,
                        "display_name": u.display_name,
                        "role": u.role.as_str(),
                        "allowed_venues": u.allowed_venues,
                        "passkey_count": u.passkey_count,
                    })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        Ok((policy, master_passkeys, sandbox_accounts))
    });
    match res {
        Ok((policy, master_passkeys, sandbox_accounts)) => {
            let effective = statera_core::passkey_hospitality::effective_passkey_only(
                fiscal == FiscalMode::DeProd,
                policy.passkey_only,
                master_passkeys,
            );
            let google_cfg = st.google_sso.as_deref();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "passkey_only": effective,
                    "auto_sealed": master_passkeys > 0,
                    "master_passkeys": master_passkeys,
                    "seal_mode": if effective { "sealed" } else { "open_kitchen" },
                    "allow_synced_passkeys": policy.allow_synced_passkeys,
                    "rp_name": policy.rp_name,
                    "fiscal_mode": fiscal.as_str(),
                    "lean_theorems": statera_core::LEAN_THEOREMS,
                    "sandbox_accounts": sandbox_accounts,
                    "google_sso_enabled": google_cfg.is_some(),
                    "google_sso_only": google_cfg.is_some_and(|c| c.sso_only),
                    "google_sso_domain": google_cfg.map(|c| c.hosted_domain.as_str()),
                    "google_sso_start_url": google_cfg.map(|_| "/auth/google/start"),
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PasskeyLoginOptionsBody {
    #[serde(default)]
    pub email: Option<String>,
}

pub async fn api_passkey_login_options(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<PasskeyLoginOptionsBody>,
) -> impl IntoResponse {
    let (_, rp_opt) = extract_origin_and_rp(&headers);
    let rp_id = rp_opt.unwrap_or_else(|| "localhost".to_owned());
    let email = b.email.filter(|s| !s.trim().is_empty());
    match st.pool.write(|db| {
        let policy = db.get_auth_policy(1)?;
        let (challenge, creds) = db.begin_passkey_login(email.as_deref())?;
        Ok((policy, challenge, creds))
    }) {
        Ok((policy, challenge, creds)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "challenge_b64url": challenge,
                "rp_id": rp_id,
                "rp_name": policy.rp_name,
                "allow_credentials": creds,
                "timeout_ms": 60_000,
                "user_verification": "preferred",
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_passkey_login_verify(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(proof): Json<WebAuthnLoginProof>,
) -> impl IntoResponse {
    let (origin_hdr, rp_hdr) = match validated_webauthn_origin_rp(&st, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.verify_passkey_login_and_create_session(
            &proof,
            origin_hdr.as_deref(),
            rp_hdr.as_deref(),
        )
    }) {
        Ok((raw_token, session, sign_count)) => {
            st.emit(
                "auth",
                &format!(
                    "Passkey sign-in {} ({})",
                    session.user_email,
                    session.role.as_str()
                ),
            );
            session_ok_response(&st, &raw_token, &session, &json!({ "sign_count": sign_count }))
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(StoreError::Pqc(e)) => json_err(StatusCode::UNAUTHORIZED, e.to_string()),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_passkey_peek_invite(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    let (_, rp_opt) = extract_origin_and_rp(&headers);
    let rp_id = rp_opt.unwrap_or_else(|| "localhost".to_owned());
    match st.pool.read(|db| {
        let inv = db.peek_passkey_invite(&token)?;
        let policy = db.get_auth_policy(inv.company_id)?;
        Ok((inv, policy))
    }) {
        Ok((invite, policy)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "invite": invite,
                "rp_id": rp_id,
                "rp_name": policy.rp_name,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct RegisterOptionsBody {
    pub invite_token: String,
}

pub async fn api_passkey_register_options(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<RegisterOptionsBody>,
) -> impl IntoResponse {
    let (_, rp_opt) = extract_origin_and_rp(&headers);
    let rp_id = rp_opt.unwrap_or_else(|| "localhost".to_owned());
    match st.pool.write(|db| {
        let inv = db.peek_passkey_invite(&b.invite_token)?;
        let policy = db.get_auth_policy(inv.company_id)?;
        let challenge = db.mint_webauthn_challenge(&inv.user_email, "register", "enroll", "")?;
        Ok((inv, policy, challenge))
    }) {
        Ok((inv, policy, challenge)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "challenge_b64url": challenge,
                "rp_id": rp_id,
                "rp_name": policy.rp_name,
                "user": {
                    "id_utf8": inv.user_email,
                    "name": inv.user_email,
                    "display_name": inv.display_name,
                    "role": inv.role.as_str(),
                    "allowed_venues": inv.allowed_venues,
                },
                "pub_key_cred_params": [-7, -8],
                "timeout_ms": 60_000,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_passkey_register_verify(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(proof): Json<WebAuthnRegistrationProof>,
) -> impl IntoResponse {
    let (origin_hdr, rp_hdr) = match validated_webauthn_origin_rp(&st, &headers) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.complete_passkey_invite_registration(&proof, origin_hdr.as_deref(), rp_hdr.as_deref())
    }) {
        Ok((raw_token, session)) => {
            let auto_sealed = matches!(
                session.role,
                statera_core::banking::Role::Owner | statera_core::banking::Role::Manager
            );
            st.emit(
                "auth",
                &format!(
                    "Enrolled passkey & signed in {} ({}){}",
                    session.user_email,
                    session.role.as_str(),
                    if auto_sealed { " — passkey-only auto-sealed" } else { "" }
                ),
            );
            session_ok_response(
                &st,
                &raw_token,
                &session,
                &json!({ "enrolled": true, "auto_sealed": auto_sealed }),
            )
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::FORBIDDEN, m),
        Err(StoreError::Pqc(e)) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SandboxPasskeyBody {
    pub email: String,
    #[serde(default)]
    pub company_id: Option<CompanyId>,
}

/// Strictly `dev_sandbox` ONLY: runs a real `Ed25519` `WebAuthn` challenge+verify roundtrip so
/// operators testing on plain HTTP Tailscale IPs (where browsers disable `navigator.credentials`)
/// can test every staff passkey tier immediately. Refused (`403`) in `de_prod`.
pub async fn api_sandbox_passkey_login(
    State(st): State<AppState>,
    Json(b): Json<SandboxPasskeyBody>,
) -> impl IntoResponse {
    if st.fiscal_mode != FiscalMode::DevSandbox {
        return json_err(
            StatusCode::FORBIDDEN,
            "Sandbox passkey emulator is disabled in de_prod mode — use a real HTTPS WebAuthn passkey",
        );
    }
    match st
        .pool
        .write(|db| db.sandbox_webauthn_login_for_email(&b.email, b.company_id))
    {
        Ok((raw_token, session)) => {
            st.emit(
                "auth",
                &format!(
                    "Sandbox passkey sign-in {} ({})",
                    session.user_email,
                    session.role.as_str()
                ),
            );
            session_ok_response(&st, &raw_token, &session, &json!({ "sandbox_webauthn": true }))
        }
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_passkey_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/enroll/{token}", get(crate::v2_api::serve_spa_index))
        .route("/booking/{token}", get(crate::v2_api::serve_spa_index))
        .route("/api/v3/auth/policy", get(api_auth_policy))
        .route(
            "/api/v3/auth/passkey/login/options",
            post(api_passkey_login_options),
        )
        .route(
            "/api/v3/auth/passkey/login/verify",
            post(api_passkey_login_verify),
        )
        .route("/api/v3/auth/enroll/{token}", get(api_passkey_peek_invite))
        .route(
            "/api/v3/auth/passkey/register/options",
            post(api_passkey_register_options),
        )
        .route(
            "/api/v3/auth/passkey/register/verify",
            post(api_passkey_register_verify),
        )
        .route(
            "/api/v3/auth/sandbox/passkey-login",
            post(api_sandbox_passkey_login),
        )
}

pub fn attach_passkey_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/auth/staff", get(api_staff_list))
        .route("/api/v3/auth/staff/invite", post(api_staff_create_invite))
        .route("/api/v3/auth/passkeys/{id}/revoke", post(api_revoke_passkey))
        .route("/api/v3/auth/policy", post(api_update_auth_policy))
}

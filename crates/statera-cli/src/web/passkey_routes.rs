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
    api_revoke_passkey, api_staff_create_invite, api_staff_list, api_staff_set_expiry,
    api_update_auth_policy,
};

use crate::web::origin_security::{
    extract_rp_for_get, request_is_https_with_peer, validated_webauthn_origin_rp,
};

fn session_ok_response_for_headers(
    st: &AppState,
    headers: Option<&HeaderMap>,
    peer_addr: Option<std::net::SocketAddr>,
    raw_token: &str,
    session: &statera_store::auth::AuthenticatedSession,
    extra: &serde_json::Value,
) -> Response {
    let secure = headers.map_or(st.tls_enabled, |h| request_is_https_with_peer(st, h, peer_addr));
    let cookie = format_session_cookie(raw_token, 43_200, secure);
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
    resp.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    resp
}

#[derive(Debug, Default, Deserialize)]
pub struct AuthPolicyQuery {
    #[serde(default)]
    pub company_id: Option<u64>,
}

/// `GET /api/v3/auth/policy` — public passkey policy & (in `dev_sandbox` ONLY) quick preview accounts.
pub async fn api_auth_policy(
    State(st): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<AuthPolicyQuery>,
) -> impl IntoResponse {
    let fiscal = st.fiscal_mode;
    let req_cid = q.company_id.unwrap_or(1);
    let res = st.pool.read(move |db| {
        let companies = db.list_companies()?;
        let cid = if companies.iter().any(|c| c.id == req_cid) { req_cid } else { companies.first().map_or(1, |c| c.id) };
        let policy = db.get_auth_policy(cid)?;
        let master_passkeys = db.count_any_master_passkeys()?;
        let sandbox_accounts = if fiscal == FiscalMode::DevSandbox {
            db.list_staff_accounts_with_passkeys(cid)?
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
            let is_prod = fiscal == FiscalMode::DeProd;
            let effective = statera_core::passkey_hospitality::effective_passkey_only(
                is_prod,
                is_prod || policy.passkey_only,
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
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
    Json(b): Json<PasskeyLoginOptionsBody>,
) -> impl IntoResponse {
    let (_, rp_opt) = match validated_webauthn_origin_rp(&st, &headers, peer.map(|c| c.0.0.0)) {
        Ok(v) => v,
        Err(r) => return r,
    };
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
                "user_verification": "required",
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_passkey_login_verify(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
    Json(proof): Json<WebAuthnLoginProof>,
) -> impl IntoResponse {
    let peer_addr = peer.map(|c| c.0.0.0);
    let (origin_hdr, rp_hdr) = match validated_webauthn_origin_rp(&st, &headers, peer_addr) {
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
            st.emit_for(session.active_company_id, "auth", &format!("Passkey sign-in ({})", session.role.as_str()));
            session_ok_response_for_headers(&st, Some(&headers), peer_addr, &raw_token, &session, &json!({ "sign_count": sign_count }))
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(StoreError::Pqc(e)) => { eprintln!("[statera][webauthn] passkey login verify error: {e}"); json_err(StatusCode::UNAUTHORIZED, "WebAuthn cryptographic verification failed") }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_passkey_peek_invite(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    let rp_id = extract_rp_for_get(&headers, peer.map(|c| c.0.0.0)).unwrap_or_else(|| "localhost".to_owned());
    match st.pool.read(|db| {
        let inv = db.peek_passkey_invite(&token)?;
        let policy = db.get_auth_policy(inv.company_id)?;
        Ok((inv, policy))
    }) {
        Ok((invite, policy)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "company_id": invite.company_id,
                "invite": invite,
                "rp_id": rp_id,
                "rp_name": policy.rp_name,
                "fiscal_mode": st.fiscal_mode.as_str(),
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
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
    Json(b): Json<RegisterOptionsBody>,
) -> impl IntoResponse {
    let (_, rp_opt) = match validated_webauthn_origin_rp(&st, &headers, peer.map(|c| c.0.0.0)) {
        Ok(v) => v,
        Err(r) => return r,
    };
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
                "user_verification": "required",
                "timeout_ms": 60_000,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_passkey_register_verify(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
    Json(proof): Json<WebAuthnRegistrationProof>,
) -> impl IntoResponse {
    let peer_addr = peer.map(|c| c.0.0.0);
    let (origin_hdr, rp_hdr) = match validated_webauthn_origin_rp(&st, &headers, peer_addr) {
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
            st.emit_for(
                session.active_company_id,
                "auth",
                &format!("Enrolled passkey ({}){}", session.role.as_str(), if auto_sealed { " — passkey-only auto-sealed" } else { "" }),
            );
            session_ok_response_for_headers(
                &st,
                Some(&headers),
                peer_addr,
                &raw_token,
                &session,
                &json!({ "enrolled": true, "auto_sealed": auto_sealed }),
            )
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::FORBIDDEN, m),
        Err(StoreError::Pqc(e)) => { eprintln!("[statera][webauthn] passkey registration verify error: {e}"); json_err(StatusCode::BAD_REQUEST, "WebAuthn registration cryptographic verification failed") }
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
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: HeaderMap,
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
            st.emit_for(session.active_company_id, "auth", &format!("Sandbox passkey sign-in ({})", session.role.as_str()));
            session_ok_response_for_headers(&st, Some(&headers), peer.map(|c| c.0.0.0), &raw_token, &session, &json!({ "sandbox_webauthn": true }))
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_auth_bootstrap_status(State(st): State<AppState>) -> impl IntoResponse {
    let has_passkey = match st.pool.read(|db| Ok(db.count_any_master_passkeys()? > 0)) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[statera][auth] bootstrap-status DB check failed: {e}");
            return json_err(StatusCode::SERVICE_UNAVAILABLE, "bootstrap status unavailable");
        }
    };
    let is_prod = st.fiscal_mode == FiscalMode::DeProd;
    let hint = if has_passkey {
        ""
    } else if is_prod {
        "First-boot owner setup required: open the one-time /enroll/<token> link printed in server logs (or run `statera auth invite --email owner@example.de --name \"Owner\" --role owner`) via https:// or http://localhost."
    } else {
        "Demo mode active: sign in with a sandbox passkey below, or register a hardware passkey via an enrollment link."
    };
    (StatusCode::OK, Json(json!({
        "ok": true,
        "has_owner_passkey": has_passkey,
        "needs_first_boot_setup": is_prod && !has_passkey,
        "fiscal_mode": st.fiscal_mode.as_str(),
        "setup_hint": hint,
    }))).into_response()
}

pub fn attach_passkey_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/enroll/{token}", get(crate::v2_api::serve_spa_index))
        .route("/booking/{token}", get(crate::v2_api::serve_spa_index))
        .route("/api/v3/auth/policy", get(api_auth_policy))
        .route("/api/v3/auth/bootstrap-status", get(api_auth_bootstrap_status))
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
        .route("/api/v3/auth/staff/expiry", post(api_staff_set_expiry))
        .route("/api/v3/auth/passkeys/{id}/revoke", post(api_revoke_passkey))
        .route("/api/v3/auth/policy", post(api_update_auth_policy))
}

//! Protected Owner/Manager Staff Passkey Management, QR Invite Minting & Instant Revocation.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::CompanyId;
use statera_core::banking::{Role, render_qr_svg};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

pub(crate) fn build_base_url(headers: &HeaderMap, tls_enabled: bool) -> String {
    if let Some(orig) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        return orig.trim_end_matches('/').to_owned();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:8080");
    let scheme = if tls_enabled { "https" } else { "http" };
    format!("{scheme}://{host}")
}

pub async fn api_staff_list(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only Owner or Manager may view staff passkey accounts",
        );
    }
    let cid = session.active_company_id;
    let allowed_venues = session.allowed_venues;
    match st.pool.read(|db| {
        let mut staff = db.list_staff_accounts_with_passkeys(cid)?;
        if !allowed_venues.is_empty() {
            staff.retain(|u| {
                !u.allowed_venues.is_empty()
                    && u.allowed_venues.iter().all(|v| allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v)))
            });
        }
        let policy = db.get_auth_policy(cid)?;
        Ok((staff, policy))
    }) {
        Ok((staff, policy)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "staff": staff, "policy": policy })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct StaffInviteBody {
    pub email: String,
    pub display_name: String,
    pub role: String,
    #[serde(default)]
    pub allowed_companies: Vec<CompanyId>,
    #[serde(default)]
    pub allowed_venues: Vec<String>,
    #[serde(default = "default_ttl_48")]
    pub ttl_hours: i64,
}

const fn default_ttl_48() -> i64 {
    48
}

pub async fn api_staff_create_invite(
    State(st): State<AppState>,
    headers: HeaderMap,
    AuthCtx(session): AuthCtx,
    Json(b): Json<StaffInviteBody>,
) -> impl IntoResponse {
    let Some(role) = Role::parse(&b.role) else {
        return json_err(StatusCode::BAD_REQUEST, format!("unknown role '{}'", b.role));
    };
    let can_invite = match session.role {
        Role::Owner => true,
        Role::Manager => role.is_hospitality_floor_role(),
        _ => false,
    };
    if !can_invite {
        return json_err(
            StatusCode::FORBIDDEN,
            "Owner can invite any role; Manager may invite Waiter POS, Order Taker, Kitchen KDS, or Host Desk",
        );
    }
    let companies = if b.allowed_companies.is_empty() {
        vec![session.active_company_id]
    } else {
        b.allowed_companies
    };
    if !companies.iter().all(|c| session.allowed_companies.contains(c)) {
        return json_err(
            StatusCode::FORBIDDEN,
            "cannot grant company access outside your scope",
        );
    }
    let venues = if session.allowed_venues.is_empty() {
        b.allowed_venues
    } else if b.allowed_venues.is_empty() {
        session.allowed_venues.clone()
    } else if b.allowed_venues.iter().all(|v| session.allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v))) {
        b.allowed_venues
    } else {
        return json_err(StatusCode::FORBIDDEN, "cannot grant venue access outside your scope");
    };
    let cid = session.active_company_id;
    let actor = session.user_email;
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        db.assert_can_manage_user_email(&b.email, caller_role, &caller_companies, &caller_venues)?;
        db.create_passkey_invite(
            cid,
            &b.email,
            &b.display_name,
            role,
            &companies,
            &venues,
            &actor,
            b.ttl_hours,
        )
    }) {
        Ok((raw_token, invite)) => {
            let enroll_path = format!("/enroll/{raw_token}");
            let base = build_base_url(&headers, st.tls_enabled);
            let enroll_url = format!("{base}{enroll_path}");
            let qr_svg = render_qr_svg(&enroll_url, 220).unwrap_or_default();
            st.emit_for(
                cid,
                "security",
                &format!(
                    "Issued passkey QR invite for {} ({})",
                    invite.user_email,
                    invite.role.as_str()
                ),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "invite": invite,
                    "enroll_token": raw_token,
                    "enroll_path": enroll_path,
                    "enroll_url": enroll_url,
                    "qr_svg": qr_svg,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_revoke_passkey(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only Owner or Manager may revoke passkeys",
        );
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st
        .pool
        .write(|db| db.revoke_passkey_credential_scoped(cid, id, &actor, caller_role, &caller_companies, &caller_venues))
    {
        Ok(revoked_email) => {
            st.emit_for(
                cid,
                "security",
                &format!("Revoked passkey #{id} for {revoked_email}"),
            );
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "revoked_email": revoked_email })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdatePolicyBody {
    pub passkey_only: bool,
    #[serde(default = "default_true")]
    pub allow_synced_passkeys: bool,
    #[serde(default)]
    pub rp_name: String,
}

const fn default_true() -> bool {
    true
}

pub async fn api_update_auth_policy(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpdatePolicyBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may change auth policy");
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| {
        db.set_auth_policy(
            cid,
            b.passkey_only,
            b.allow_synced_passkeys,
            &b.rp_name,
            &actor,
        )
    }) {
        Ok(policy) => (StatusCode::OK, Json(json!({ "ok": true, "policy": policy }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

//! Protected Owner/Manager Staff Passkey Management, QR Invite Minting & Instant Revocation.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::CompanyId;
use statera_core::banking::{Role, render_qr_svg_with_label};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

pub(crate) fn build_base_url(
    headers: &HeaderMap,
    tls_enabled: bool,
    fiscal_mode: statera_store::slice9::FiscalMode,
) -> Result<String, String> {
    crate::web::origin_security::resolve_public_base_url(headers, tls_enabled, fiscal_mode, true)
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
        let mut policy = db.get_auth_policy(cid)?;
        let is_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
        let master_pks = db.count_any_master_passkeys()?;
        policy.passkey_only = statera_core::passkey_hospitality::effective_passkey_only(
            is_prod,
            is_prod || policy.passkey_only,
            master_pks,
        );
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
    #[serde(default)]
    pub access_expires_at: String,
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
        Role::Manager => matches!(
            role,
            Role::WaiterPos
                | Role::OrderTaker
                | Role::KitchenKds
                | Role::HostDesk
                | Role::Cleaner
                | Role::TempWorker
        ),
        _ => false,
    };
    if !can_invite {
        return json_err(
            StatusCode::FORBIDDEN,
            "Owner can invite any role; Manager may invite floor/temp staff only (Waiter POS, Order Taker, Kitchen KDS, Host Desk, Cleaner, Temp Worker)",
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
    let base = match build_base_url(&headers, st.tls_enabled, st.fiscal_mode) {
        Ok(u) => u,
        Err(msg) => return json_err(StatusCode::PRECONDITION_REQUIRED, msg),
    };
    let validated_expiry = match statera_store::auth::validate_access_expires_at(&b.access_expires_at) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let cid = session.active_company_id;
    let actor = session.user_email;
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        db.assert_can_manage_user_email(&b.email, caller_role, &caller_companies, &caller_venues)?;
        let (raw_token, invite) = db.create_passkey_invite(
            cid,
            &b.email,
            &b.display_name,
            role,
            &companies,
            &venues,
            &actor,
            b.ttl_hours,
        )?;
        if !validated_expiry.is_empty() {
            db.set_user_access_expires_at(&b.email, &validated_expiry)?;
        }
        Ok((raw_token, invite))
    }) {
        Ok((raw_token, invite)) => {
            let enroll_path = format!("/enroll/{raw_token}");
            let enroll_url = format!("{base}{enroll_path}");
            let qr_svg = render_qr_svg_with_label(&enroll_url, 220, "Staff Passkey Enrollment QR").unwrap_or_default();
            st.emit_for(cid, "security", &format!("Issued passkey QR invite ({})", invite.role.as_str()));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "invite": invite,
                    "access_expires_at": validated_expiry,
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

#[derive(Debug, Deserialize)]
pub struct StaffExpiryBody {
    pub email: String,
    #[serde(default)]
    pub access_expires_at: String,
}

/// `POST /api/v3/auth/staff/expiry` — set or clear automatic temporary-substitute access expiry.
pub async fn api_staff_set_expiry(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<StaffExpiryBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may update staff access expiry");
    }
    let email_clean = b.email.trim().to_ascii_lowercase();
    if email_clean.is_empty() || !email_clean.contains('@') {
        return json_err(StatusCode::BAD_REQUEST, "valid staff email required");
    }
    let cid = session.active_company_id;
    let caller_role = session.role;
    let caller_companies = session.allowed_companies;
    let caller_venues = session.allowed_venues;
    match st.pool.write(|db| {
        db.assert_can_manage_user_email(&email_clean, caller_role, &caller_companies, &caller_venues)?;
        db.set_user_access_expires_at(&email_clean, &b.access_expires_at)
    }) {
        Ok(access_expires_at) => {
            st.emit_for(cid, "security", &format!("Updated access expiry for {email_clean}"));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "email": email_clean, "access_expires_at": access_expires_at })),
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
            st.emit_for(cid, "security", &format!("Revoked passkey #{id}"));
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
    #[serde(default)]
    pub stepup_token: String,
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
    let ph = statera_pqc::sha3_256_hex(format!("auth_policy|{cid}|{}|{}", b.passkey_only, b.allow_synced_passkeys).as_bytes());
    match st.pool.write(|db| {
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "auth_policy", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden(
                "Valid step-up verification token required to update auth policy".to_owned(),
            ));
        }
        db.set_auth_policy(
            cid,
            b.passkey_only,
            b.allow_synced_passkeys,
            &b.rp_name,
            &actor,
        )
    }) {
        Ok(policy) => {
            st.emit_for(cid, "security", &format!("Updated auth policy (passkey_only={})", policy.passkey_only));
            (StatusCode::OK, Json(json!({ "ok": true, "policy": policy }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

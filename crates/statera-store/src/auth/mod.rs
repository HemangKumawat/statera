//! Real server-side authentication, `Argon2id` passwords, `HttpOnly` sessions,
//! `WebAuthn`/FIDO2 challenge-response verification, and single-use server-minted
//! step-up tokens bound to `(user_email, action, payload_hash)`.

mod access_expiry;
mod passkey_invites;
mod passkey_login;
mod stepup;
mod totp_vault;

pub use access_expiry::validate_access_expires_at;
use access_expiry::is_access_expired;

pub use passkey_login::{
    AuthPolicyRow, PasskeyCredentialRow, PasskeyInviteRow, StaffAccountSummary,
    WebAuthnLoginProof, WebAuthnRegistrationProof,
};

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_core::staff_diagnostics::LeaseDecision;
use statera_pqc::{
    hash_password_argon2, random_token_hex, sha3_256_hex, verify_password_argon2,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthenticatedSession {
    pub user_id: u64,
    pub user_email: String,
    pub role: Role,
    pub active_company_id: CompanyId,
    pub allowed_companies: Vec<CompanyId>,
    #[serde(default)]
    pub allowed_venues: Vec<String>,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthUserRow {
    pub id: u64,
    pub email: String,
    pub display_name: String,
    pub role: Role,
    pub allowed_companies: Vec<CompanyId>,
    #[serde(default)]
    pub allowed_venues: Vec<String>,
    pub default_company_id: CompanyId,
    pub passkey_enabled: bool,
    pub active: bool,
    #[serde(default)]
    pub access_expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAuthnStepupProof {
    pub challenge_b64url: String,
    pub credential_id: String,
    pub origin: String,
    pub rp_id: String,
    pub authenticator_data_hex: String,
    pub client_data_json_utf8: String,
    pub signature_hex: String,
}

pub type LoginCandidateTuple = (u64, String, String, Vec<u64>, u64, bool);
type SessionJoinRow = (i64, String, String, i64, String, String, String, i64, i64, String);

impl StateraDb {
    /// Create or update an application user with an `Argon2id` password hash and allowed companies.
    pub fn upsert_auth_user(
        &mut self,
        email: &str,
        display_name: &str,
        role: Role,
        password_plain: Option<&str>,
        allowed_companies: &[CompanyId],
    ) -> Result<AuthUserRow, StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        if email_norm.is_empty() {
            return Err(StoreError::Integrity("user email required".to_owned()));
        }
        let companies = if allowed_companies.is_empty() {
            vec![1_u64]
        } else {
            allowed_companies.to_vec()
        };
        let default_cid = companies[0];
        let companies_json = serde_json::to_string(&companies)?;
        let now = Utc::now().to_rfc3339();
        let new_hash = match password_plain {
            Some(pw) if !pw.is_empty() => Some(hash_password_argon2(pw)?),
            _ => None,
        };

        let tx = self.conn_mut().savepoint()?;
        let prev_scope: Option<(String, String)> = tx
            .query_row(
                "SELECT role, allowed_companies_json FROM app_users WHERE LOWER(email) = ?1",
                params![email_norm],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let scope_changed = prev_scope.is_some_and(|(r, c)| r != role.as_str() || c != companies_json);
        tx.execute(
            "INSERT INTO app_users
             (email, display_name, role, password_hash, allowed_companies_json, default_company_id, passkey_enabled, active, created_at)
             VALUES (?1, ?2, ?3, COALESCE(?4, ''), ?5, ?6, 1, 1, ?7)
             ON CONFLICT(email) DO UPDATE SET
               display_name = excluded.display_name, role = excluded.role,
               password_hash = CASE WHEN ?4 IS NOT NULL THEN ?4 ELSE app_users.password_hash END,
               allowed_companies_json = excluded.allowed_companies_json, default_company_id = excluded.default_company_id",
            params![email_norm, display_name, role.as_str(), new_hash, companies_json, to_i64(default_cid)?, now],
        )?;
        if new_hash.is_some() || scope_changed {
            tx.execute("UPDATE auth_sessions SET revoked = 1 WHERE LOWER(user_email) = ?1", params![email_norm])?;
            tx.execute("UPDATE auth_tokens SET revoked = 1 WHERE LOWER(user_email) = ?1", params![email_norm])?;
            tx.execute("UPDATE stepup_tokens SET consumed = 1 WHERE LOWER(user_email) = ?1 AND consumed = 0", params![email_norm])?;
            tx.execute("UPDATE webauthn_challenges SET consumed = 1 WHERE LOWER(user_email) = ?1 AND consumed = 0", params![email_norm])?;
            tx.execute("UPDATE passkey_invites SET consumed = 1, consumed_at = ?1 WHERE LOWER(user_email) = ?2 AND consumed = 0", params![now, email_norm])?;
            tx.execute("UPDATE passkey_credentials SET role = ?1 WHERE LOWER(user_email) = ?2", params![role.as_str(), email_norm])?;
            tx.execute("UPDATE diagnostic_access_grants SET revoked = 1, revoked_by = 'auth.upsert', revoked_at = ?1 WHERE LOWER(grantee_email) = ?2 AND revoked = 0", params![now, email_norm])?;
        }
        tx.commit()?;
        self.get_auth_user_by_email(&email_norm)?
            .ok_or_else(|| StoreError::NotFound(format!("user {email_norm}")))
    }

    /// Enforce tenant-ownership, venue-scope, and upward-privilege guards before an HTTP caller mutates or revokes an account.
    pub fn assert_can_manage_user_email(
        &self,
        email: &str,
        caller_role: Role,
        caller_allowed_companies: &[CompanyId],
        caller_allowed_venues: &[String],
    ) -> Result<(), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let existing: Option<(String, String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT role, allowed_companies_json, COALESCE(allowed_venues_json, '[]') FROM app_users WHERE LOWER(email) = ?1",
                params![email_norm],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((ex_role_s, ex_comps_json, ex_venues_json)) = existing {
            let ex_comps: Vec<CompanyId> = serde_json::from_str(&ex_comps_json).map_err(|_| {
                StoreError::Forbidden(format!(
                    "account '{email_norm}' has unreadable company scope"
                ))
            })?;
            if ex_comps.is_empty() || !ex_comps.iter().all(|c| caller_allowed_companies.contains(c)) {
                return Err(StoreError::Forbidden(format!(
                    "account '{email_norm}' belongs to a company outside your authority"
                )));
            }
            if !caller_allowed_venues.is_empty() {
                let ex_venues: Vec<String> = serde_json::from_str(&ex_venues_json).map_err(|_| {
                    StoreError::Forbidden(format!("account '{email_norm}' has unreadable venue scope"))
                })?;
                if ex_venues.is_empty()
                    || !ex_venues
                        .iter()
                        .all(|v| caller_allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v)))
                {
                    return Err(StoreError::Forbidden(format!(
                        "account '{email_norm}' spans venues outside your venue scope"
                    )));
                }
            }
            if caller_role != Role::Owner {
                let ex_role = Role::parse(&ex_role_s);
                if ex_role.is_none()
                    || matches!(
                        ex_role,
                        Some(
                            Role::Owner
                                | Role::Manager
                                | Role::TaxAdvisor
                                | Role::Betriebspruefer
                                | Role::Technician
                                | Role::LabTechnician
                                | Role::AiAgent
                        )
                    )
                {
                    return Err(StoreError::Forbidden(format!(
                        "role '{}' cannot modify privileged or unrecognized account '{email_norm}' ({ex_role_s})",
                        caller_role.as_str()
                    )));
                }
            }
        } else if !caller_allowed_venues.is_empty() {
            return Err(StoreError::Forbidden(format!(
                "venue-scoped manager cannot manage unregistered or external account '{email_norm}'"
            )));
        }
        Ok(())
    }

    pub fn has_totp_enrolled(&self, email: &str) -> bool {
        let email_norm = email.trim().to_ascii_lowercase();
        self.conn_ref()
            .query_row(
                "SELECT totp_secret_hex FROM app_users WHERE email = ?1 AND active = 1",
                params![email_norm],
                |r| r.get::<_, String>(0),
            )
            .is_ok_and(|s| !s.trim().is_empty())
    }

    pub fn set_user_totp_secret(&mut self, email: &str, secret_hex: &str) -> Result<(), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let exists: Option<i64> = self
            .conn_ref()
            .query_row("SELECT 1 FROM app_users WHERE LOWER(email) = ?1", params![email_norm], |r| r.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(format!("user {email_norm}")));
        }
        let vault_dir = self.default_vault_dir();
        let stored = totp_vault::seal_totp_for_sqlite(vault_dir.as_deref(), &email_norm, false, secret_hex)?;
        let _ = totp_vault::clear_totp_vault_slot(vault_dir.as_deref(), &email_norm, true);
        self.conn_ref().execute(
            "UPDATE app_users SET totp_secret_hex = ?1, totp_pending_secret_hex = '' WHERE LOWER(email) = ?2",
            params![stored, email_norm],
        )?;
        Ok(())
    }

    pub fn get_auth_user_by_email(&self, email: &str) -> Result<Option<AuthUserRow>, StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        self.conn_ref()
            .query_row(
                "SELECT id, email, display_name, role, allowed_companies_json, allowed_venues_json,
                        default_company_id, passkey_enabled, active, COALESCE(access_expires_at, '')
                 FROM app_users WHERE email = ?1",
                params![email_norm],
                |r| {
                    let id: i64 = r.get(0)?;
                    let em: String = r.get(1)?;
                    let name: String = r.get(2)?;
                    let role_s: String = r.get(3)?;
                    let comps_j: String = r.get(4)?;
                    let ven_j: String = r.get(5)?;
                    let def_c: i64 = r.get(6)?;
                    let pk: i64 = r.get(7)?;
                    let act: i64 = r.get(8)?;
                    let acc_exp: String = r.get(9)?;
                    let allowed_companies: Vec<u64> = serde_json::from_str(&comps_j).map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
                    })?;
                    let allowed_venues: Vec<String> = serde_json::from_str(&ven_j).map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
                    })?;
                    let role = Role::parse(&role_s).ok_or_else(|| {
                        let io_err = std::io::Error::new(std::io::ErrorKind::InvalidData, format!("corrupt role '{role_s}'"));
                        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(io_err))
                    })?;
                    Ok(AuthUserRow {
                        id: u64::try_from(id).unwrap_or(0), email: em, display_name: name, role,
                        allowed_companies, allowed_venues, default_company_id: u64::try_from(def_c).unwrap_or(1),
                        passkey_enabled: pk != 0, active: act != 0, access_expires_at: acc_exp,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// Read-only login candidate lookup so `Argon2id` verification can run off the WAL writer lock.
    pub fn load_login_candidate(
        &self,
        email: &str,
    ) -> Result<Option<LoginCandidateTuple>, StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let row: Option<(i64, String, String, String, i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT id, role, password_hash, allowed_companies_json, default_company_id, active
                 FROM app_users WHERE email = ?1",
                params![email_norm],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((uid, role_s, pw_hash, comps_j, def_c, active)) = row else { return Ok(None); };
        let allowed_companies: Vec<u64> = serde_json::from_str(&comps_j)
            .map_err(|_| StoreError::Integrity("corrupt allowed_companies_json".to_owned()))?;
        Ok(Some((to_u64(uid)?, role_s, pw_hash, allowed_companies, to_u64(def_c)?, active != 0)))
    }

    /// Authenticate email + password via `Argon2id` and issue a server-backed session token.
    pub fn login_with_password(
        &mut self,
        email: &str,
        password_plain: &str,
        requested_company_id: Option<CompanyId>,
    ) -> Result<(String, AuthenticatedSession), StoreError> {
        if self.is_latched_de_prod()? || self.count_any_master_passkeys()? > 0 {
            return Err(StoreError::Forbidden("passkey_only_policy".to_owned()));
        }
        let email_norm = email.trim().to_ascii_lowercase();
        let row: Option<(i64, String, String, String, i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT id, role, password_hash, allowed_companies_json, default_company_id, active
                 FROM app_users WHERE email = ?1",
                params![email_norm],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((uid, role_s, pw_hash, comps_j, def_c, active)) = row else {
            return Err(StoreError::Forbidden("invalid credentials".to_owned()));
        };
        if active == 0 || pw_hash.is_empty() || !verify_password_argon2(password_plain, &pw_hash) {
            return Err(StoreError::Forbidden("invalid credentials".to_owned()));
        }
        let allowed_companies: Vec<u64> = serde_json::from_str(&comps_j).map_err(|_| StoreError::Integrity("corrupt allowed_companies_json".to_owned()))?;
        let active_company_id = match requested_company_id {
            Some(cid) if allowed_companies.contains(&cid) => cid,
            Some(_) => return Err(StoreError::Forbidden("company not in user allowed_companies".to_owned())),
            None => {
                let def = to_u64(def_c)?;
                if !allowed_companies.contains(&def) { return Err(StoreError::Forbidden("default company not in allowed_companies".to_owned())); }
                def
            }
        };
        let role = Role::parse(&role_s).ok_or_else(|| StoreError::Integrity(format!("corrupt user role '{role_s}'")))?;
        self.create_auth_session(to_u64(uid)?, &email_norm, role, active_company_id, &allowed_companies)
    }

    pub(super) fn create_auth_session_in_tx(
        conn: &rusqlite::Connection,
        user_id: u64,
        user_email: &str,
        role: Role,
        active_company_id: CompanyId,
        allowed_companies: &[CompanyId],
        passkey_synced: Option<bool>,
    ) -> Result<(String, AuthenticatedSession), StoreError> {
        let (via_passkey, synced_passkey) = match passkey_synced { Some(s) => (true, s), None => (false, false) };
        let lease_dec = crate::staff_diag_store::check_staff_lease_active_conn(conn, active_company_id, user_email, role)?;
        if lease_dec != LeaseDecision::Allow {
            return Err(StoreError::Forbidden(format!("Staff access lease inactive for '{user_email}' ({lease_dec:?})")));
        }
        let acc_exp: Option<String> = conn
            .query_row("SELECT COALESCE(access_expires_at, '') FROM app_users WHERE id = ?1", params![to_i64(user_id)?], |r| r.get(0))
            .optional()?;
        if let Some(ref ae) = acc_exp && is_access_expired(ae) {
            return Err(StoreError::Forbidden(format!("Temporary access for '{user_email}' expired at {ae}")));
        }
        let raw_token = random_token_hex(32)?;
        let hash = sha3_256_hex(raw_token.as_bytes());
        let now = Utc::now();
        let expires = now + Duration::hours(12);
        let comps_json = serde_json::to_string(allowed_companies)?;
        let user_email_norm = user_email.trim().to_ascii_lowercase();
        conn.execute(
            "INSERT INTO auth_sessions
             (session_sha3_hex, user_id, user_email, role, active_company_id, allowed_companies_json, created_at, expires_at, revoked, auth_via_passkey, auth_synced_passkey)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10)",
            params![hash, to_i64(user_id)?, user_email_norm, role.as_str(), to_i64(active_company_id)?, comps_json, now.to_rfc3339(), expires.to_rfc3339(), i64::from(via_passkey), i64::from(synced_passkey)],
        )?;
        let allowed_venues_raw: Option<String> = conn
            .query_row("SELECT allowed_venues_json FROM app_users WHERE id = ?1", params![to_i64(user_id)?], |r| r.get::<_, String>(0))
            .optional()?;
        let allowed_venues: Vec<String> = match allowed_venues_raw {
            Some(j) => serde_json::from_str(&j).map_err(|_| StoreError::Integrity("corrupt allowed_venues_json".to_owned()))?,
            None => Vec::new(),
        };
        Ok((raw_token, AuthenticatedSession { user_id, user_email: user_email.to_owned(), role, active_company_id, allowed_companies: allowed_companies.to_vec(), allowed_venues, expires_at: expires.to_rfc3339() }))
    }

    pub fn create_auth_session(
        &mut self,
        user_id: u64,
        user_email: &str,
        role: Role,
        active_company_id: CompanyId,
        allowed_companies: &[CompanyId],
    ) -> Result<(String, AuthenticatedSession), StoreError> {
        Self::create_auth_session_in_tx(self.conn_ref(), user_id, user_email, role, active_company_id, allowed_companies, None)
    }

    pub fn verify_auth_session(&self, raw_token: &str) -> Result<Option<AuthenticatedSession>, StoreError> {
        if raw_token.trim().is_empty() {
            return Ok(None);
        }
        let hash = sha3_256_hex(raw_token.trim().as_bytes());
        let now = Utc::now().to_rfc3339();
        let row: Option<SessionJoinRow> = self
            .conn_ref()
            .query_row(
                "SELECT s.user_id, s.user_email, COALESCE(u.role, s.role), s.active_company_id,
                        COALESCE(u.allowed_companies_json, s.allowed_companies_json),
                        COALESCE(u.allowed_venues_json, '[]'),
                        s.expires_at, s.revoked, COALESCE(u.active, 0), COALESCE(u.access_expires_at, '')
                 FROM auth_sessions s
                 LEFT JOIN app_users u ON u.id = s.user_id
                 WHERE s.session_sha3_hex = ?1",
                params![hash],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                    ))
                },
            )
            .optional()?;
        let Some((uid, email, role_s, cid, comps_j, ven_j, exp, rev, active, acc_exp)) = row else {
            return Ok(None);
        };
        if rev != 0 || active == 0 || exp <= now || is_access_expired(&acc_exp) {
            return Ok(None);
        }
        let Some(role) = Role::parse(&role_s) else {
            return Ok(None);
        };
        let active_cid = to_u64(cid)?;
        if self.check_staff_lease_active(active_cid, &email, role)? != LeaseDecision::Allow {
            return Ok(None);
        }
        let Ok(allowed_companies) = serde_json::from_str::<Vec<u64>>(&comps_j) else {
            return Ok(None);
        };
        let Ok(allowed_venues) = serde_json::from_str::<Vec<String>>(&ven_j) else {
            return Ok(None);
        };
        if !allowed_companies.contains(&active_cid) {
            return Ok(None);
        }
        Ok(Some(AuthenticatedSession {
            user_id: to_u64(uid)?,
            user_email: email,
            role,
            active_company_id: active_cid,
            allowed_companies,
            allowed_venues,
            expires_at: exp,
        }))
    }

    pub fn switch_session_company(
        &mut self,
        raw_token: &str,
        target_company_id: CompanyId,
    ) -> Result<AuthenticatedSession, StoreError> {
        let Some(mut sess) = self.verify_auth_session(raw_token)? else {
            return Err(StoreError::Forbidden("invalid or expired session".to_owned()));
        };
        if !sess.allowed_companies.contains(&target_company_id) {
            return Err(StoreError::Forbidden(format!("user '{}' is not permitted to access company #{target_company_id}", sess.user_email)));
        }
        if self.check_staff_lease_active(target_company_id, &sess.user_email, sess.role)? != LeaseDecision::Allow {
            return Err(StoreError::Forbidden(format!("staff access lease inactive for company #{target_company_id}")));
        }
        let hash = sha3_256_hex(raw_token.trim().as_bytes());
        let (synced, via_passkey): (i64, i64) = self.conn_ref().query_row(
            "SELECT auth_synced_passkey, auth_via_passkey FROM auth_sessions WHERE session_sha3_hex = ?1",
            params![hash], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let target_pol = self.get_auth_policy(target_company_id)?;
        if synced != 0 && !target_pol.allow_synced_passkeys {
            return Err(StoreError::Forbidden(format!("company #{target_company_id} requires hardware-bound passkey authentication (synced passkeys disabled)")));
        }
        let target_requires_passkey = target_pol.passkey_only || self.count_any_master_passkeys()? > 0 || self.is_latched_de_prod()?;
        if via_passkey == 0 && target_requires_passkey {
            return Err(StoreError::Forbidden(format!("company #{target_company_id} enforces passkey-only authentication; sign in with a passkey first")));
        }
        self.conn_ref().execute("UPDATE auth_sessions SET active_company_id = ?1 WHERE session_sha3_hex = ?2", params![to_i64(target_company_id)?, hash])?;
        sess.active_company_id = target_company_id;
        Ok(sess)
    }

    pub fn revoke_auth_session(&mut self, raw_token: &str) -> Result<(), StoreError> {
        let hash = sha3_256_hex(raw_token.trim().as_bytes());
        self.conn_ref().execute("UPDATE auth_sessions SET revoked = 1 WHERE session_sha3_hex = ?1", params![hash])?;
        self.conn_ref().execute("UPDATE auth_tokens SET revoked = 1 WHERE token_sha3_hex = ?1", params![hash])?;
        Ok(())
    }
}

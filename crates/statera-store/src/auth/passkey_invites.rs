//! Single-Use QR Passkey Enrollment Invites, Staff Passkey Inventory, and Instant Revocation.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_core::passkey_hospitality::{InviteOutcome, eval_passkey_invite};
use statera_pqc::{
    WebAuthnAlg, WebAuthnRegistrationInput, random_token_hex, sha3_256_hex,
    verify_webauthn_registration_spki,
};

use crate::auth::{
    AuthenticatedSession, PasskeyCredentialRow, PasskeyInviteRow, StaffAccountSummary,
    WebAuthnRegistrationProof,
};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

type InviteLookupTuple = (i64, String, String, String, String, String, String, String, String, i64, i64);

fn rfc3339_to_unix_secs(raw: &str) -> u64 {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .and_then(|dt| u64::try_from(dt.timestamp()).ok())
        .unwrap_or(0)
}

fn now_unix_secs() -> u64 {
    u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0)
}

impl StateraDb {
    /// Create or update a zero-password staff account and mint a single-use QR passkey invite token.
    #[expect(clippy::too_many_arguments, reason = "explicit staff invite parameters")]
    pub fn create_passkey_invite(
        &mut self,
        company_id: CompanyId,
        email: &str,
        display_name: &str,
        role: Role,
        allowed_companies: &[CompanyId],
        allowed_venues: &[String],
        created_by: &str,
        ttl_hours: i64,
    ) -> Result<(String, PasskeyInviteRow), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        if email_norm.is_empty() || !email_norm.contains('@') {
            return Err(StoreError::Integrity("valid staff email required".to_owned()));
        }
        let name = if display_name.trim().is_empty() {
            email_norm.split('@').next().unwrap_or("Staff").to_owned()
        } else {
            display_name.trim().to_owned()
        };
        let companies = if allowed_companies.is_empty() {
            vec![company_id]
        } else {
            allowed_companies.to_vec()
        };
        let default_cid = companies[0];
        let comps_json = serde_json::to_string(&companies)?;
        let venues_clean: Vec<String> = allowed_venues
            .iter()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .collect();
        let venues_json = serde_json::to_string(&venues_clean)?;
        let raw_token = random_token_hex(24)?;
        let token_hash = sha3_256_hex(raw_token.as_bytes());
        let now = Utc::now();
        let now_s = now.to_rfc3339();
        let expires_s = (now + Duration::hours(ttl_hours.clamp(1, 168))).to_rfc3339();
        let signer = self.audit_signer()?;

        let tx = self.conn_mut().savepoint()?;
        let prev_scope: Option<(String, String, String, i64)> = tx.query_row("SELECT role, allowed_companies_json, COALESCE(allowed_venues_json, '[]'), active FROM app_users WHERE LOWER(email) = ?1", params![email_norm], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?;
        tx.execute(
            "INSERT INTO app_users
             (email, display_name, role, password_hash, allowed_companies_json, allowed_venues_json,
              default_company_id, passkey_enabled, active, created_at)
             VALUES (?1, ?2, ?3, '', ?4, ?5, ?6, 1, 1, ?7)
             ON CONFLICT(email) DO UPDATE SET
               display_name = excluded.display_name, role = excluded.role,
               allowed_companies_json = excluded.allowed_companies_json, allowed_venues_json = excluded.allowed_venues_json,
               default_company_id = excluded.default_company_id, passkey_enabled = 1, active = 1",
            params![email_norm, name, role.as_str(), comps_json, venues_json, to_i64(default_cid)?, now_s],
        )?;
        // Always consume older pending invites and sync passkey_credentials.role before minting a new one.
        tx.execute("UPDATE passkey_invites SET consumed = 1, consumed_at = ?1 WHERE LOWER(user_email) = ?2 AND consumed = 0", params![now_s, email_norm])?;
        tx.execute("UPDATE passkey_credentials SET role = ?1 WHERE LOWER(user_email) = ?2", params![role.as_str(), email_norm])?;
        if prev_scope.is_some_and(|(r, c, v, a)| r != role.as_str() || c != comps_json || v != venues_json || a == 0) {
            tx.execute("UPDATE auth_sessions SET revoked = 1 WHERE LOWER(user_email) = ?1", params![email_norm])?;
            tx.execute("UPDATE auth_tokens SET revoked = 1 WHERE LOWER(user_email) = ?1", params![email_norm])?;
            tx.execute("UPDATE stepup_tokens SET consumed = 1 WHERE LOWER(user_email) = ?1 AND consumed = 0", params![email_norm])?;
            tx.execute("UPDATE webauthn_challenges SET consumed = 1 WHERE LOWER(user_email) = ?1 AND consumed = 0", params![email_norm])?;
            tx.execute("UPDATE diagnostic_access_grants SET revoked = 1, revoked_by = ?1, revoked_at = ?2 WHERE LOWER(grantee_email) = ?3 AND revoked = 0", params![created_by, now_s, email_norm])?;
        }
        tx.execute(
            "INSERT INTO passkey_invites
             (token_sha3_hex, company_id, user_email, display_name, role, allowed_companies_json,
              allowed_venues_json, created_by, created_at, expires_at, consumed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
            params![
                token_hash,
                to_i64(company_id)?,
                email_norm,
                name,
                role.as_str(),
                comps_json,
                venues_json,
                created_by,
                now_s,
                expires_s
            ],
        )?;
        let msg = format!(
            "auth.passkey_invite|company={company_id}|email={email_norm}|role={}|by={created_by}",
            role.as_str()
        );
        signer.append_tx(&tx, "auth.passkey_invite", msg.as_bytes())?;
        tx.commit()?;

        Ok((
            raw_token,
            PasskeyInviteRow {
                company_id,
                user_email: email_norm,
                display_name: name,
                role,
                allowed_companies: companies,
                allowed_venues: venues_clean,
                created_by: created_by.to_owned(),
                created_at: now_s,
                expires_at: expires_s,
                consumed: false,
            },
        ))
    }

    /// Inspect a single-use QR passkey invite token using the Lean-proved `eval_passkey_invite` gate.
    pub fn peek_passkey_invite(&self, raw_token: &str) -> Result<PasskeyInviteRow, StoreError> {
        let token_hash = sha3_256_hex(raw_token.trim().as_bytes());
        let row: Option<InviteLookupTuple> =
            self.conn_ref()
                .query_row(
                    "SELECT i.company_id, i.user_email, i.display_name, i.role, i.allowed_companies_json,
                            i.allowed_venues_json, i.created_by, i.created_at, i.expires_at, i.consumed,
                            COALESCE(u.active, 1)
                     FROM passkey_invites i
                     LEFT JOIN app_users u ON u.email = i.user_email
                     WHERE i.token_sha3_hex = ?1",
                    params![token_hash],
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
                            r.get(10)?,
                        ))
                    },
                )
                .optional()?;
        let Some((cid, em, dn, role_s, comps_j, ven_j, by, ca, exp, consumed, active)) = row else {
            return Err(StoreError::NotFound("passkey invite not found".to_owned()));
        };
        match eval_passkey_invite(
            consumed != 0,
            active != 0,
            now_unix_secs(),
            rfc3339_to_unix_secs(&exp),
        ) {
            InviteOutcome::AllowEnroll => Ok(PasskeyInviteRow {
                company_id: to_u64(cid)?,
                user_email: em,
                display_name: dn,
                role: Role::parse(&role_s).ok_or_else(|| StoreError::Integrity("corrupt user role".to_owned()))?,
                allowed_companies: serde_json::from_str(&comps_j)
                    .map_err(|_| StoreError::Integrity("corrupt allowed_companies_json".to_owned()))?,
                allowed_venues: serde_json::from_str(&ven_j)
                    .map_err(|_| StoreError::Integrity("corrupt allowed_venues_json".to_owned()))?,
                created_by: by,
                created_at: ca,
                expires_at: exp,
                consumed: false,
            }),
            InviteOutcome::DenyConsumed => {
                Err(StoreError::Forbidden("passkey invite already used".to_owned()))
            }
            InviteOutcome::DenyExpired => {
                Err(StoreError::Forbidden("passkey invite expired".to_owned()))
            }
            InviteOutcome::DenyInactive => {
                Err(StoreError::Forbidden("staff account is disabled".to_owned()))
            }
        }
    }

    /// Complete zero-password passkey enrollment from a single-use QR invite and immediately sign in.
    pub fn complete_passkey_invite_registration(
        &mut self,
        proof: &WebAuthnRegistrationProof,
        pinned_origin: Option<&str>,
        pinned_rp_id: Option<&str>,
    ) -> Result<(String, AuthenticatedSession), StoreError> {
        let invite = self.peek_passkey_invite(&proof.invite_token)?;
        let token_hash = sha3_256_hex(proof.invite_token.trim().as_bytes());
        let clean_cred_id = proof.credential_id.trim();
        if clean_cred_id.is_empty() || clean_cred_id.starts_with("sandbox-passkey-") {
            return Err(StoreError::Forbidden(
                "invalid or reserved credential_id for passkey registration".to_owned(),
            ));
        }
        let auth_data = hex::decode(&proof.authenticator_data_hex).map_err(statera_pqc::PqcError::from)?;
        let pk_raw_or_spki = hex::decode(&proof.public_key_hex).map_err(statera_pqc::PqcError::from)?;
        let expected_origin = pinned_origin.unwrap_or(&proof.origin);
        let expected_rp_id = pinned_rp_id.unwrap_or(&proof.rp_id);

        let (alg, raw_pk, initial_sc) = verify_webauthn_registration_spki(&WebAuthnRegistrationInput {
            expected_challenge_b64url: &proof.challenge_b64url,
            expected_origin,
            expected_rp_id,
            expected_credential_id_b64url: clean_cred_id,
            client_data_json: proof.client_data_json_utf8.as_bytes(),
            authenticator_data: &auth_data,
            public_key_spki_or_raw: &pk_raw_or_spki,
            cose_alg: proof.cose_alg,
            require_user_verified: true,
        })?;
        let alg_str = match alg {
            WebAuthnAlg::Es256 => "es256",
            WebAuthnAlg::EdDsa => "ed_dsa",
            WebAuthnAlg::MlDsa65 => "ml_dsa_65",
        };
        let label = if proof.label.trim().is_empty() {
            format!("{} Passkey", invite.display_name)
        } else {
            proof.label.trim().to_owned()
        };
        let now_s = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;

        let tx = self.conn_mut().savepoint()?;
        let ch: Option<(String, String, String, i64)> = tx
            .query_row(
                "SELECT user_email, purpose, expires_at, consumed FROM webauthn_challenges WHERE challenge_b64url = ?1",
                params![proof.challenge_b64url],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((ch_email, purpose, ch_exp, ch_consumed)) = ch else {
            return Err(StoreError::Forbidden("unknown registration challenge".to_owned()));
        };
        if purpose != "register"
            || ch_consumed != 0
            || ch_exp <= now_s
            || !ch_email.eq_ignore_ascii_case(&invite.user_email)
        {
            return Err(StoreError::Forbidden("invalid or expired registration challenge".to_owned()));
        }
        let inv_consumed: i64 = tx.query_row(
            "SELECT consumed FROM passkey_invites WHERE token_sha3_hex = ?1",
            params![token_hash],
            |r| r.get(0),
        )?;
        if inv_consumed != 0 {
            return Err(StoreError::Forbidden("passkey invite already used".to_owned()));
        }
        let Some((uid_i, live_role, live_act, def_cid_i, allowed_json)) = tx
            .query_row("SELECT id, role, active, default_company_id, allowed_companies_json FROM app_users WHERE LOWER(email) = LOWER(?1)", params![invite.user_email], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?)))
            .optional()?
        else { return Err(StoreError::Forbidden("passkey invite account not found".to_owned())); };
        if live_act == 0 || Role::parse(&live_role) != Some(invite.role) { return Err(StoreError::Forbidden("passkey invite role no longer matches live account role".to_owned())); }
        let allowed_companies: Vec<u64> = serde_json::from_str(&allowed_json)
            .map_err(|_| StoreError::Integrity("corrupt allowed_companies_json".to_owned()))?;
        let allow_synced: i64 = tx.query_row("SELECT COALESCE(MIN(allow_synced_passkeys), 1) FROM company_auth_policy WHERE company_id IN (?1, ?2)", params![to_i64(invite.company_id)?, def_cid_i], |r| r.get(0))?;
        if initial_sc == 0 && allow_synced == 0 { return Err(StoreError::Forbidden("company policy requires hardware-bound passkeys (synced passkeys disabled)".to_owned())); }

        tx.execute(
            "INSERT INTO passkey_credentials (company_id, credential_id, user_email, label, role, public_key_hex, alg, sign_count, device_hint, last_used_at, revoked, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?10)",
            params![to_i64(invite.company_id)?, proof.credential_id.trim(), invite.user_email, label, invite.role.as_str(), hex::encode(&raw_pk), alg_str, to_i64(initial_sc)?, proof.device_hint.trim(), now_s],
        )?;
        tx.execute(
            "UPDATE app_users SET password_hash = '', passkey_enabled = 1, totp_pending_secret_hex = '' WHERE email = ?1",
            params![invite.user_email],
        )?;
        tx.execute(
            "UPDATE passkey_invites SET consumed = 1, consumed_at = ?1 WHERE token_sha3_hex = ?2",
            params![now_s, token_hash],
        )?;
        tx.execute(
            "UPDATE webauthn_challenges SET consumed = 1 WHERE challenge_b64url = ?1",
            params![proof.challenge_b64url],
        )?;
        // Create session atomically inside tx BEFORE committing passkey/audit_chain so lease rejection leaves zero side effects.
        let (tok, sess) = Self::create_auth_session_in_tx(
            &tx,
            to_u64(uid_i)?,
            &invite.user_email,
            invite.role,
            to_u64(def_cid_i)?,
            &allowed_companies,
            Some(initial_sc == 0),
        )?;
        let audit = format!(
            "auth.passkey_enrolled|email={}|role={}|cred={}|alg={alg_str}",
            invite.user_email,
            invite.role.as_str(),
            proof.credential_id.trim()
        );
        signer.append_tx(&tx, "auth.passkey_enrolled", audit.as_bytes())?;
        // Progressive Passkey Auto-Seal: enrolling the first Master/Owner/Chef passkey
        // automatically locks EVERY company on the instance to passkey-only enforcement in the same atomic tx.
        if matches!(invite.role, Role::Owner | Role::Manager) {
            let mut seal_cids: Vec<u64> = {
                let mut st = tx.prepare("SELECT id FROM companies")?;
                let rows = st.query_map([], |r| r.get::<_, i64>(0))?;
                let mut out = Vec::new();
                for r in rows { out.push(to_u64(r?)?); }
                out
            };
            for c in &allowed_companies { if !seal_cids.contains(c) { seal_cids.push(*c); } }
            if !seal_cids.contains(&invite.company_id) { seal_cids.push(invite.company_id); }
            for seal_cid in seal_cids {
                tx.execute(
                    "INSERT INTO company_auth_policy (company_id, passkey_only, allow_synced_passkeys, rp_name, updated_at)
                     VALUES (?1, 1, 1, 'Statera', ?2)
                     ON CONFLICT(company_id) DO UPDATE SET
                       passkey_only = 1,
                       updated_at = excluded.updated_at",
                    params![to_i64(seal_cid)?, now_s],
                )?;
            }
            let seal_audit = format!(
                "auth.passkey_auto_sealed|company={}|actor={}|role={}",
                invite.company_id,
                invite.user_email,
                invite.role.as_str()
            );
            signer.append_tx(&tx, "auth.passkey_auto_sealed", seal_audit.as_bytes())?;
        }
        tx.commit()?;
        Ok((tok, sess))
    }

    /// List staff accounts + enrolled passkeys + pending QR invite expiry for Owner/Manager console.
    pub fn list_staff_accounts_with_passkeys(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<StaffAccountSummary>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, email, display_name, role, allowed_companies_json, allowed_venues_json, active
             FROM app_users ORDER BY id ASC",
        )?;
        let users: Vec<(i64, String, String, String, String, String, i64)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let now_s = Utc::now().to_rfc3339();
        let mut out = Vec::new();
        for (id, email, dn, role_s, comps_j, ven_j, active) in users {
            let comps: Vec<u64> = serde_json::from_str(&comps_j)
                .map_err(|_| StoreError::Integrity(format!("corrupt allowed_companies_json for '{email}'")))?;
            if !comps.contains(&company_id) {
                continue;
            }
            let venues: Vec<String> = serde_json::from_str(&ven_j)
                .map_err(|_| StoreError::Integrity(format!("corrupt allowed_venues_json for '{email}'")))?;
            let mut pk_stmt = self.conn_ref().prepare(
                "SELECT id, credential_id, user_email, label, role, alg, sign_count,
                        device_hint, last_used_at, revoked, created_at
                 FROM passkey_credentials WHERE LOWER(user_email) = LOWER(?1) ORDER BY id DESC",
            )?;
            let pks: Vec<PasskeyCredentialRow> = pk_stmt
                .query_map(params![email], |r| {
                    Ok(PasskeyCredentialRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        credential_id: r.get(1)?,
                        user_email: r.get(2)?,
                        label: r.get(3)?,
                        role: r.get(4)?,
                        alg: r.get(5)?,
                        sign_count: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                        device_hint: r.get(7)?,
                        last_used_at: r.get(8)?,
                        revoked: r.get::<_, i64>(9)? != 0,
                        created_at: r.get(10)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let pending_exp: Option<String> = self
                .conn_ref()
                .query_row(
                    "SELECT expires_at FROM passkey_invites
                     WHERE LOWER(user_email) = LOWER(?1) AND consumed = 0 AND expires_at > ?2
                     ORDER BY expires_at DESC LIMIT 1",
                    params![email, now_s],
                    |r| r.get(0),
                )
                .optional()?;
            let active_pk_count = pks.iter().filter(|p| !p.revoked).count();
            out.push(StaffAccountSummary {
                id: to_u64(id)?,
                email,
                display_name: dn,
                role: Role::parse(&role_s).ok_or_else(|| StoreError::Integrity(format!("corrupt user role '{role_s}'")))?,
                allowed_companies: comps,
                allowed_venues: venues,
                active: active != 0,
                passkey_count: active_pk_count,
                passkeys: pks,
                pending_invite_expires_at: pending_exp,
            });
        }
        Ok(out)
    }

    /// Revoke a passkey credential with strict company/venue/role scoping and terminate sessions + bearer tokens.
    pub fn revoke_passkey_credential_scoped(
        &mut self,
        company_id: CompanyId,
        credential_db_id: u64,
        actor_email: &str,
        caller_role: Role,
        caller_allowed_companies: &[CompanyId],
        caller_allowed_venues: &[String],
    ) -> Result<String, StoreError> {
        let found: Option<(String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT user_email, company_id FROM passkey_credentials WHERE id = ?1",
                params![to_i64(credential_db_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((target_email, cred_cid)) = found else {
            return Err(StoreError::NotFound(format!("passkey #{credential_db_id}")));
        };
        let cred_company_id = to_u64(cred_cid)?;
        if cred_company_id != company_id && !caller_allowed_companies.contains(&cred_company_id) {
            return Err(StoreError::NotFound(format!("passkey #{credential_db_id}")));
        }
        self.assert_can_manage_user_email(&target_email, caller_role, caller_allowed_companies, caller_allowed_venues)?;
        self.revoke_passkey_credential(cred_company_id, credential_db_id, actor_email)
    }

    /// Revoke a passkey credential immediately and terminate active sessions + bearer tokens for that user.
    pub fn revoke_passkey_credential(
        &mut self,
        company_id: CompanyId,
        credential_db_id: u64,
        actor_email: &str,
    ) -> Result<String, StoreError> {
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        let found: Option<(String, String)> = tx
            .query_row(
                "SELECT user_email, credential_id FROM passkey_credentials WHERE id = ?1 AND company_id = ?2",
                params![to_i64(credential_db_id)?, to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((user_email, cred_id)) = found else {
            return Err(StoreError::NotFound(format!("passkey #{credential_db_id}")));
        };
        tx.execute("UPDATE passkey_credentials SET revoked = 1 WHERE id = ?1 AND company_id = ?2", params![to_i64(credential_db_id)?, to_i64(company_id)?])?;
        tx.execute("UPDATE auth_sessions SET revoked = 1 WHERE LOWER(user_email) = LOWER(?1)", params![user_email])?;
        tx.execute("UPDATE auth_tokens SET revoked = 1 WHERE LOWER(user_email) = LOWER(?1)", params![user_email])?;
        tx.execute("UPDATE stepup_tokens SET consumed = 1 WHERE LOWER(user_email) = LOWER(?1) AND consumed = 0", params![user_email])?;
        tx.execute("UPDATE webauthn_challenges SET consumed = 1 WHERE LOWER(user_email) = LOWER(?1) AND consumed = 0", params![user_email])?;
        let rev_now = Utc::now().to_rfc3339();
        tx.execute("UPDATE passkey_invites SET consumed = 1, consumed_at = ?1 WHERE LOWER(user_email) = LOWER(?2) AND consumed = 0", params![rev_now, user_email])?;
        tx.execute("UPDATE diagnostic_access_grants SET revoked = 1, revoked_by = ?1, revoked_at = ?2 WHERE LOWER(grantee_email) = LOWER(?3) AND revoked = 0", params![actor_email, rev_now, user_email])?;
        let audit = format!(
            "auth.passkey_revoked|company={company_id}|email={user_email}|cred={cred_id}|by={actor_email}"
        );
        signer.append_tx(&tx, "auth.passkey_revoked", audit.as_bytes())?;
        tx.commit()?;
        Ok(user_email)
    }
}

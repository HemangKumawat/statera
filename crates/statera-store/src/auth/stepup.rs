//! `WebAuthn` FIDO2 challenge/assertion verification, TOTP step-up, and single-use server-minted
//! `stepup_tokens` bound to `(user_email, action, payload_hash)`.

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_pqc::{
    WebAuthnAlg, WebAuthnLoginAssertionInput, random_token_b64url, random_token_hex, sha3_256_hex,
    verify_totp_sha1_step, verify_webauthn_login_assertion,
};

use crate::auth::WebAuthnStepupProof;
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

impl StateraDb {
    /// Mint a single-use, 5-minute `WebAuthn` challenge bound to `(user_email, purpose, action, payload_hash)`.
    pub fn mint_webauthn_challenge(
        &mut self,
        user_email: &str,
        purpose: &str,
        action: &str,
        payload_hash: &str,
    ) -> Result<String, StoreError> {
        let challenge = random_token_b64url(32)?;
        let now = Utc::now();
        let expires = now + Duration::minutes(5);
        self.conn_ref().execute(
            "INSERT INTO webauthn_challenges (challenge_b64url, user_email, purpose, action, payload_hash, created_at, expires_at, consumed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
            params![challenge, user_email.trim().to_ascii_lowercase(), purpose, action, payload_hash, now.to_rfc3339(), expires.to_rfc3339()],
        )?;
        Ok(challenge)
    }

    /// Register a `WebAuthn` passkey credential (`ES256` or `EdDSA` raw public key hex).
    #[expect(clippy::too_many_arguments, reason = "explicit WebAuthn passkey enrollment columns")]
    pub fn enroll_webauthn_passkey(
        &mut self,
        company_id: CompanyId,
        user_email: &str,
        credential_id: &str,
        label: &str,
        role: Role,
        alg: WebAuthnAlg,
        public_key_hex: &str,
    ) -> Result<(), StoreError> {
        let alg_str = match alg {
            WebAuthnAlg::Es256 => "es256",
            WebAuthnAlg::EdDsa => "ed_dsa",
            WebAuthnAlg::MlDsa65 => "ml_dsa_65",
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO passkey_credentials (company_id, credential_id, user_email, label, role, public_key_hex, alg, sign_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
             ON CONFLICT(credential_id) DO UPDATE SET user_email = excluded.user_email, label = excluded.label, role = excluded.role, public_key_hex = excluded.public_key_hex, alg = excluded.alg",
            params![to_i64(company_id)?, credential_id, user_email.trim().to_ascii_lowercase(), label, role.as_str(), public_key_hex, alg_str, now],
        )?;
        Ok(())
    }

    /// Verify a real cryptographic `WebAuthn` assertion, advance monotonic `sign_count` atomically,
    /// consume the challenge, and mint a one-time server `stepup_token`.
    pub fn verify_webauthn_and_mint_stepup(
        &mut self,
        proof: &WebAuthnStepupProof,
    ) -> Result<(String, u64), StoreError> {
        self.verify_webauthn_and_mint_stepup_bound(proof, None, None, None)
    }

    /// Server-bound `WebAuthn` verification pinning session user, expected origin, and RP ID
    /// (prevents client-supplied origin/RP-ID self-spoofing and cross-user challenge consumption).
    pub fn verify_webauthn_and_mint_stepup_bound(
        &mut self,
        proof: &WebAuthnStepupProof,
        expected_session_user: Option<&str>,
        pinned_origin: Option<&str>,
        pinned_rp_id: Option<&str>,
    ) -> Result<(String, u64), StoreError> {
        self.verify_webauthn_and_mint_stepup_for_company(
            proof,
            expected_session_user,
            None,
            pinned_origin,
            pinned_rp_id,
        )
    }

    /// Server-bound `WebAuthn` step-up verification enforcing the strictest synced-passkey policy
    /// across credential company, active session company, and root company `1`.
    pub fn verify_webauthn_and_mint_stepup_for_company(
        &mut self,
        proof: &WebAuthnStepupProof,
        expected_session_user: Option<&str>,
        active_company_id: Option<u64>,
        pinned_origin: Option<&str>,
        pinned_rp_id: Option<&str>,
    ) -> Result<(String, u64), StoreError> {
        let signer = self.audit_signer()?;
        let now = Utc::now();
        let now_s = now.to_rfc3339();
        let expires_s = (now + Duration::minutes(5)).to_rfc3339();

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ch_row: Option<(String, String, String, String, i64, String)> = tx
            .query_row(
                "SELECT user_email, action, payload_hash, expires_at, consumed, COALESCE(purpose, 'stepup')
                 FROM webauthn_challenges WHERE challenge_b64url = ?1",
                params![proof.challenge_b64url],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((user_email, action, payload_hash, exp, consumed, purpose)) = ch_row else {
            return Err(StoreError::Forbidden("unknown WebAuthn challenge".to_owned()));
        };
        if purpose != "stepup" {
            return Err(StoreError::Forbidden(
                "WebAuthn challenge is not valid for step-up authorization".to_owned(),
            ));
        }
        if let Some(sess_user) = expected_session_user
            && !user_email.eq_ignore_ascii_case(sess_user)
        {
            return Err(StoreError::Forbidden(
                "WebAuthn challenge belongs to another user".to_owned(),
            ));
        }
        if consumed != 0 || exp <= now_s {
            return Err(StoreError::Forbidden(
                "expired or already-consumed WebAuthn challenge".to_owned(),
            ));
        }
        let cred_row: Option<(i64, i64, String, String, String, i64)> = tx
            .query_row(
                "SELECT id, company_id, user_email, public_key_hex, alg, sign_count
                 FROM passkey_credentials WHERE credential_id = ?1 AND revoked = 0",
                params![proof.credential_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((cred_db_id, cred_cid, cred_email, pk_hex, alg_s, stored_sc)) = cred_row else {
            return Err(StoreError::Forbidden("unknown WebAuthn credential".to_owned()));
        };
        if cred_email.is_empty() || !cred_email.eq_ignore_ascii_case(&user_email) {
            return Err(StoreError::Forbidden(
                "WebAuthn credential does not belong to user".to_owned(),
            ));
        }
        let active_cid_i = match active_company_id {
            Some(c) => to_i64(c)?,
            None => cred_cid,
        };
        let default_cid_i: i64 = tx
            .query_row(
                "SELECT default_company_id FROM app_users WHERE LOWER(email) = LOWER(?1)",
                params![user_email],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(cred_cid);
        let allow_synced: bool = tx
            .query_row(
                "SELECT MIN(allow_synced_passkeys) FROM company_auth_policy WHERE company_id IN (?1, ?2, ?3)",
                params![cred_cid, active_cid_i, default_cid_i],
                |r| r.get::<_, Option<i64>>(0),
            )?
            .is_none_or(|v| v != 0);

        let pk_bytes = hex::decode(&pk_hex).map_err(statera_pqc::PqcError::from)?;
        let auth_data =
            hex::decode(&proof.authenticator_data_hex).map_err(statera_pqc::PqcError::from)?;
        let sig_bytes = hex::decode(&proof.signature_hex).map_err(statera_pqc::PqcError::from)?;
        let alg = if alg_s.eq_ignore_ascii_case("es256") {
            WebAuthnAlg::Es256
        } else if alg_s.eq_ignore_ascii_case("ml_dsa_65") {
            WebAuthnAlg::MlDsa65
        } else {
            WebAuthnAlg::EdDsa
        };

        let expected_origin = pinned_origin.unwrap_or(&proof.origin);
        let expected_rp_id = pinned_rp_id.unwrap_or(&proof.rp_id);

        let new_sign_count = verify_webauthn_login_assertion(&WebAuthnLoginAssertionInput {
            expected_challenge_b64url: &proof.challenge_b64url,
            expected_origin,
            expected_rp_id,
            stored_sign_count: to_u64(stored_sc)?,
            allow_synced_zero_counter: allow_synced,
            public_key_bytes: &pk_bytes,
            alg,
            authenticator_data: &auth_data,
            client_data_json: proof.client_data_json_utf8.as_bytes(),
            signature: &sig_bytes,
            require_user_verified: true,
        })?;

        tx.execute(
            "UPDATE passkey_credentials SET sign_count = ?1 WHERE id = ?2",
            params![to_i64(new_sign_count)?, cred_db_id],
        )?;
        tx.execute(
            "UPDATE webauthn_challenges SET consumed = 1 WHERE challenge_b64url = ?1",
            params![proof.challenge_b64url],
        )?;

        let raw_stepup = random_token_hex(32)?;
        let token_hash = sha3_256_hex(raw_stepup.as_bytes());
        tx.execute(
            "INSERT INTO stepup_tokens
             (token_sha3_hex, user_email, action, payload_hash, verified_method, created_at, expires_at, consumed)
             VALUES (?1, ?2, ?3, ?4, 'webauthn', ?5, ?6, 0)",
            params![token_hash, user_email, action, payload_hash, now_s, expires_s],
        )?;
        let audit_msg = format!(
            "auth.webauthn_stepup|user={user_email}|cred={}|action={action}|sign_count={new_sign_count}",
            proof.credential_id
        );
        signer.append_tx(&tx, "auth.webauthn_stepup", audit_msg.as_bytes())?;
        tx.commit()?;
        Ok((raw_stepup, new_sign_count))
    }

    /// Stage a pending TOTP secret without overwriting any active secret until verified via `confirm_pending_totp_secret`.
    pub fn stage_pending_totp_secret(&mut self, email: &str, secret_hex: &str) -> Result<(), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let n = self.conn_ref().execute(
            "UPDATE app_users SET totp_pending_secret_hex = ?1 WHERE email = ?2 AND active = 1",
            params![secret_hex.trim(), email_norm],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("user {email_norm}")));
        }
        Ok(())
    }

    /// Confirm a staged pending TOTP secret with a live 6-digit RFC 6238 code, promote it atomically,
    /// record `totp_last_step`, and seal `auth.totp_enrolled` into the `ML-DSA-65` audit chain.
    pub fn confirm_pending_totp_secret(&mut self, email: &str, totp_code: &str) -> Result<(), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let signer = self.audit_signer()?;
        let now = Utc::now();
        let unix_secs = u64::try_from(now.timestamp().max(0)).unwrap_or(0);
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let pending_hex: Option<String> = tx
            .query_row(
                "SELECT totp_pending_secret_hex FROM app_users WHERE email = ?1 AND active = 1",
                params![email_norm],
                |r| r.get(0),
            )
            .optional()?;
        let Some(ph) = pending_hex.filter(|s| !s.trim().is_empty()) else {
            return Err(StoreError::Forbidden("no pending TOTP enrollment to confirm".to_owned()));
        };
        let secret_bytes = hex::decode(ph.trim()).map_err(statera_pqc::PqcError::from)?;
        let Some(matched_step) = verify_totp_sha1_step(&secret_bytes, totp_code, unix_secs, 1, None) else {
            return Err(StoreError::Forbidden("invalid 6-digit authenticator code".to_owned()));
        };
        tx.execute(
            "UPDATE app_users
             SET totp_secret_hex = ?1, totp_pending_secret_hex = '', totp_last_step = ?2
             WHERE email = ?3 AND active = 1",
            params![ph.trim(), to_i64(matched_step)?, email_norm],
        )?;
        let audit_msg = format!("auth.totp_enrolled|user={email_norm}|step={matched_step}");
        signer.append_tx(&tx, "auth.totp_enrolled", audit_msg.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Verify TOTP code against DB-persisted anti-replay `totp_last_step`, seal `auth.totp_stepup`,
    /// and mint a single-use server `stepup_token` atomically.
    pub fn verify_totp_and_mint_stepup(
        &mut self,
        user_email: &str,
        totp_code: &str,
        action: &str,
        payload_hash: &str,
    ) -> Result<String, StoreError> {
        let email_norm = user_email.trim().to_ascii_lowercase();
        let signer = self.audit_signer()?;
        let now = Utc::now();
        let unix_secs = u64::try_from(now.timestamp().max(0)).unwrap_or(0);
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let pk_cnt: i64 = tx.query_row(
            "SELECT COUNT(*) FROM passkey_credentials WHERE LOWER(user_email) = ?1 AND revoked = 0",
            params![email_norm], |r| r.get(0),
        )?;
        if pk_cnt > 0 {
            return Err(StoreError::Forbidden("TOTP step-up is disabled when a passkey is enrolled; confirm with your passkey".to_owned()));
        }
        let row: Option<(String, i64)> = tx
            .query_row(
                "SELECT totp_secret_hex, COALESCE(totp_last_step, 0) FROM app_users WHERE email = ?1 AND active = 1",
                params![email_norm],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((sh, last_step_i)) = row.filter(|(s, _)| !s.trim().is_empty()) else {
            return Err(StoreError::Forbidden("TOTP not enrolled".to_owned()));
        };
        let secret_bytes = hex::decode(sh.trim()).map_err(statera_pqc::PqcError::from)?;
        let last_step = u64::try_from(last_step_i).ok().filter(|&s| s > 0);
        let Some(matched_step) = verify_totp_sha1_step(&secret_bytes, totp_code, unix_secs, 1, last_step) else {
            return Err(StoreError::Forbidden("invalid or replayed TOTP code".to_owned()));
        };
        let updated = tx.execute(
            "UPDATE app_users SET totp_last_step = ?1 WHERE email = ?2 AND COALESCE(totp_last_step, 0) < ?1",
            params![to_i64(matched_step)?, email_norm],
        )?;
        if updated == 0 {
            return Err(StoreError::Forbidden("replayed TOTP code".to_owned()));
        }
        let raw_stepup = random_token_hex(32)?;
        let token_hash = sha3_256_hex(raw_stepup.as_bytes());
        let expires = (now + Duration::minutes(5)).to_rfc3339();
        tx.execute(
            "INSERT INTO stepup_tokens
             (token_sha3_hex, user_email, action, payload_hash, verified_method, created_at, expires_at, consumed)
             VALUES (?1, ?2, ?3, ?4, 'totp', ?5, ?6, 0)",
            params![token_hash, email_norm, action, payload_hash, now.to_rfc3339(), expires],
        )?;
        let audit_msg = format!("auth.totp_stepup|user={email_norm}|action={action}|step={matched_step}");
        signer.append_tx(&tx, "auth.totp_stepup", audit_msg.as_bytes())?;
        tx.commit()?;
        Ok(raw_stepup)
    }

    /// List active `WebAuthn` passkey credential IDs for `user_email` (for `allowCredentials`).
    pub fn list_active_webauthn_credential_ids(&self, user_email: &str) -> Result<Vec<String>, StoreError> {
        let email_norm = user_email.trim().to_ascii_lowercase();
        let mut st = self.conn_ref().prepare(
            "SELECT credential_id FROM passkey_credentials WHERE LOWER(user_email) = ?1 AND revoked = 0 ORDER BY id ASC",
        )?;
        let rows = st.query_map(params![email_norm], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// Atomically validate and consume a single-use server-minted `stepup_token`.
    pub fn consume_stepup_token(
        &mut self, raw_token: &str, expected_user_email: &str, expected_action: &str, expected_payload_hash: &str,
    ) -> Result<bool, StoreError> {
        self.consume_stepup_token_inner(raw_token, expected_user_email, expected_action, expected_payload_hash, false, false)
    }

    /// Atomically validate and consume a single-use `stepup_token` minted strictly via `WebAuthn` passkey.
    pub fn consume_stepup_token_webauthn_only(
        &mut self, raw_token: &str, expected_user_email: &str, expected_action: &str, expected_payload_hash: &str,
    ) -> Result<bool, StoreError> {
        self.consume_stepup_token_inner(raw_token, expected_user_email, expected_action, expected_payload_hash, true, false)
    }

    fn consume_stepup_token_inner(
        &mut self,
        raw_token: &str,
        expected_user_email: &str,
        expected_action: &str,
        expected_payload_hash: &str,
        require_webauthn: bool,
        enforce_passkey_if_enrolled: bool,
    ) -> Result<bool, StoreError> {
        if raw_token.trim().is_empty() || expected_user_email.trim().is_empty() || expected_payload_hash.trim().is_empty() {
            return Ok(false);
        }
        let token_hash = sha3_256_hex(raw_token.trim().as_bytes());
        let now_s = Utc::now().to_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, String, String, String, i64)> = tx
            .query_row(
                "SELECT user_email, action, payload_hash, verified_method, expires_at, consumed
                 FROM stepup_tokens WHERE token_sha3_hex = ?1",
                params![token_hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((em, act, ph, meth, exp, consumed)) = row else {
            return Ok(false);
        };
        let need_webauthn = require_webauthn || (enforce_passkey_if_enrolled && {
            let pk_cnt: i64 = tx.query_row(
                "SELECT COUNT(*) FROM passkey_credentials WHERE LOWER(user_email) = LOWER(?1) AND revoked = 0",
                params![expected_user_email.trim()], |r| r.get(0),
            )?;
            pk_cnt > 0
        });
        let matches_user = em.eq_ignore_ascii_case(expected_user_email.trim());
        let matches_payload = ph == expected_payload_hash;
        if consumed != 0 || exp <= now_s || !matches_user || act != expected_action || !matches_payload
            || (need_webauthn && meth != "webauthn")
        {
            return Ok(false);
        }
        let active: Option<i64> = tx
            .query_row("SELECT active FROM app_users WHERE LOWER(email) = LOWER(?1)", params![em], |r| r.get(0))
            .optional()?;
        if active != Some(1) {
            return Ok(false);
        }
        tx.execute("UPDATE stepup_tokens SET consumed = 1 WHERE token_sha3_hex = ?1", params![token_hash])?;
        tx.commit()?;
        Ok(true)
    }

    /// Consume a step-up token requiring `WebAuthn` whenever `expected_user_email` has an active passkey enrolled.
    pub fn consume_stepup_token_strict(
        &mut self,
        raw_token: &str,
        expected_user_email: &str,
        expected_action: &str,
        expected_payload_hash: &str,
    ) -> Result<bool, StoreError> {
        self.consume_stepup_token_inner(raw_token, expected_user_email, expected_action, expected_payload_hash, false, true)
    }

    /// Consume a step-up co-sign token strictly scoped to a company + unscoped authorized approver
    /// (`Owner` / `Manager` with empty `allowed_venues_json`). Passing `Some("")` fails closed.
    pub fn consume_stepup_token_for_company(
        &mut self,
        raw_token: &str,
        expected_user_email: Option<&str>,
        company_id: u64,
        expected_action: &str,
        expected_payload_hash: &str,
    ) -> Result<bool, StoreError> {
        if raw_token.trim().is_empty() || expected_payload_hash.trim().is_empty() {
            return Ok(false);
        }
        if let Some(exp_em) = expected_user_email
            && exp_em.trim().is_empty()
        {
            return Ok(false);
        }
        let token_hash = sha3_256_hex(raw_token.trim().as_bytes());
        let now_s = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, String, String, i64, String)> = tx
            .query_row(
                "SELECT user_email, action, payload_hash, expires_at, consumed, COALESCE(verified_method, '')
                 FROM stepup_tokens WHERE token_sha3_hex = ?1",
                params![token_hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((em, act, ph, exp, consumed, method)) = row else {
            return Ok(false);
        };
        let matches_user = expected_user_email.is_none_or(|exp_em| em.eq_ignore_ascii_case(exp_em.trim()));
        if consumed != 0 || exp <= now_s || !matches_user || act != expected_action || ph != expected_payload_hash {
            return Ok(false);
        }
        let has_pk: i64 = tx.query_row(
            "SELECT COUNT(*) FROM passkey_credentials WHERE LOWER(user_email) = LOWER(?1) AND revoked = 0",
            params![em],
            |r| r.get(0),
        )?;
        if has_pk > 0 && !method.eq_ignore_ascii_case("webauthn") {
            return Ok(false);
        }
        let approver: Option<(String, i64, String, String)> = tx
            .query_row(
                "SELECT role, active, allowed_companies_json, COALESCE(allowed_venues_json, '[]') FROM app_users WHERE LOWER(email) = LOWER(?1)",
                params![em],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((role_s, active, comps_json, venues_json)) = approver else {
            return Ok(false);
        };
        let Ok(comps) = serde_json::from_str::<Vec<u64>>(&comps_json) else { return Ok(false); };
        let Ok(venues) = serde_json::from_str::<Vec<String>>(&venues_json) else { return Ok(false); };
        if active == 0
            || !matches!(Role::parse(&role_s), Some(Role::Owner | Role::Manager))
            || !comps.contains(&company_id)
            || !venues.is_empty()
        {
            return Ok(false);
        }
        tx.execute(
            "UPDATE stepup_tokens SET consumed = 1 WHERE token_sha3_hex = ?1",
            params![token_hash],
        )?;
        tx.commit()?;
        Ok(true)
    }
}

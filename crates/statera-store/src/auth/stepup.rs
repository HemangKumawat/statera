//! `WebAuthn` FIDO2 challenge/assertion verification, TOTP step-up, and single-use server-minted
//! `stepup_tokens` bound to `(user_email, action, payload_hash)`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_pqc::{
    WebAuthnAlg, WebAuthnAssertionInput, random_token_b64url, random_token_hex, sha3_256_hex,
    verify_totp_sha1_step, verify_webauthn_assertion,
};

static TOTP_LAST_STEPS: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();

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
            "INSERT INTO webauthn_challenges
             (challenge_b64url, user_email, purpose, action, payload_hash, created_at, expires_at, consumed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
            params![
                challenge,
                user_email.trim().to_ascii_lowercase(),
                purpose,
                action,
                payload_hash,
                now.to_rfc3339(),
                expires.to_rfc3339()
            ],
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
            "INSERT INTO passkey_credentials
             (company_id, credential_id, user_email, label, role, public_key_hex, alg, sign_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
             ON CONFLICT(credential_id) DO UPDATE SET
               user_email = excluded.user_email,
               label = excluded.label,
               role = excluded.role,
               public_key_hex = excluded.public_key_hex,
               alg = excluded.alg",
            params![
                to_i64(company_id)?,
                credential_id,
                user_email.trim().to_ascii_lowercase(),
                label,
                role.as_str(),
                public_key_hex,
                alg_str,
                now
            ],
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
        let cred_row: Option<(i64, String, String, String, i64)> = tx
            .query_row(
                "SELECT id, user_email, public_key_hex, alg, sign_count
                 FROM passkey_credentials WHERE credential_id = ?1 AND revoked = 0",
                params![proof.credential_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((cred_db_id, cred_email, pk_hex, alg_s, stored_sc)) = cred_row else {
            return Err(StoreError::Forbidden("unknown WebAuthn credential".to_owned()));
        };
        if cred_email.is_empty() || !cred_email.eq_ignore_ascii_case(&user_email) {
            return Err(StoreError::Forbidden(
                "WebAuthn credential does not belong to user".to_owned(),
            ));
        }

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

        let new_sign_count = verify_webauthn_assertion(&WebAuthnAssertionInput {
            expected_challenge_b64url: &proof.challenge_b64url,
            expected_origin,
            expected_rp_id,
            stored_sign_count: to_u64(stored_sc)?,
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

    /// Verify TOTP code and mint a single-use server `stepup_token`.
    pub fn verify_totp_and_mint_stepup(
        &mut self,
        user_email: &str,
        totp_code: &str,
        action: &str,
        payload_hash: &str,
    ) -> Result<String, StoreError> {
        let email_norm = user_email.trim().to_ascii_lowercase();
        let secret_hex: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT totp_secret_hex FROM app_users WHERE email = ?1 AND active = 1",
                params![email_norm],
                |r| r.get(0),
            )
            .optional()?;
        let Some(sh) = secret_hex.filter(|s| !s.is_empty()) else {
            return Err(StoreError::Forbidden("TOTP not enrolled".to_owned()));
        };
        let secret_bytes = hex::decode(&sh).map_err(statera_pqc::PqcError::from)?;
        let now = Utc::now();
        let unix_secs = u64::try_from(now.timestamp().max(0)).unwrap_or(0);
        let step_map = TOTP_LAST_STEPS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = step_map
            .lock()
            .map_err(|_| StoreError::Integrity("TOTP replay guard unavailable".to_owned()))?;
        let last_step = guard.get(&email_norm).copied();
        let Some(matched_step) = verify_totp_sha1_step(&secret_bytes, totp_code, unix_secs, 1, last_step) else {
            return Err(StoreError::Forbidden("invalid or replayed TOTP code".to_owned()));
        };
        guard.insert(email_norm.clone(), matched_step);
        drop(guard);
        let raw_stepup = random_token_hex(32)?;
        let token_hash = sha3_256_hex(raw_stepup.as_bytes());
        let expires = (now + Duration::minutes(5)).to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO stepup_tokens
             (token_sha3_hex, user_email, action, payload_hash, verified_method, created_at, expires_at, consumed)
             VALUES (?1, ?2, ?3, ?4, 'totp', ?5, ?6, 0)",
            params![
                token_hash,
                email_norm,
                action,
                payload_hash,
                now.to_rfc3339(),
                expires
            ],
        )?;
        Ok(raw_stepup)
    }

    /// Atomically validate and consume a single-use server-minted `stepup_token`.
    pub fn consume_stepup_token(
        &mut self,
        raw_token: &str,
        expected_user_email: &str,
        expected_action: &str,
        expected_payload_hash: &str,
    ) -> Result<bool, StoreError> {
        if raw_token.trim().is_empty() {
            return Ok(false);
        }
        let token_hash = sha3_256_hex(raw_token.trim().as_bytes());
        let now_s = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, String, String, i64)> = tx
            .query_row(
                "SELECT user_email, action, payload_hash, expires_at, consumed
                 FROM stepup_tokens WHERE token_sha3_hex = ?1",
                params![token_hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((em, act, ph, exp, consumed)) = row else {
            return Ok(false);
        };
        let matches_user =
            expected_user_email.is_empty() || em.eq_ignore_ascii_case(expected_user_email);
        let matches_payload = expected_payload_hash.is_empty() || ph == expected_payload_hash;
        if consumed != 0 || exp <= now_s || !matches_user || act != expected_action || !matches_payload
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

    /// Consume a step-up co-sign token strictly scoped to a company + authorized approver role
    /// (`Owner` / `Manager`) — prevents cross-user, cross-tenant, and low-role step-up bypasses.
    pub fn consume_stepup_token_for_company(
        &mut self,
        raw_token: &str,
        expected_user_email: &str,
        company_id: u64,
        expected_action: &str,
        expected_payload_hash: &str,
    ) -> Result<bool, StoreError> {
        if raw_token.trim().is_empty() || expected_payload_hash.trim().is_empty() {
            return Ok(false);
        }
        let token_hash = sha3_256_hex(raw_token.trim().as_bytes());
        let now_s = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, String, String, i64)> = tx
            .query_row(
                "SELECT user_email, action, payload_hash, expires_at, consumed
                 FROM stepup_tokens WHERE token_sha3_hex = ?1",
                params![token_hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((em, act, ph, exp, consumed)) = row else {
            return Ok(false);
        };
        let matches_user =
            expected_user_email.is_empty() || em.eq_ignore_ascii_case(expected_user_email);
        if consumed != 0 || exp <= now_s || !matches_user || act != expected_action || ph != expected_payload_hash {
            return Ok(false);
        }
        let approver: Option<(String, i64, String)> = tx
            .query_row(
                "SELECT role, active, allowed_companies_json FROM app_users WHERE LOWER(email) = LOWER(?1)",
                params![em],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((role_s, active, comps_json)) = approver else {
            return Ok(false);
        };
        let comps: Vec<u64> = serde_json::from_str(&comps_json).unwrap_or_default();
        if active == 0
            || !matches!(Role::parse(&role_s), Some(Role::Owner | Role::Manager))
            || !comps.contains(&company_id)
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

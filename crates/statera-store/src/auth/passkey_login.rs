//! Passkey-Only Policy, W3C `WebAuthn` L3 Login Verification (`ES256` / `EdDSA` / `ML-DSA-65`),
//! and `dev_sandbox` Non-HTTPS Cryptographic Preview Helper.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_core::passkey_hospitality::{LoginMethod, LoginOutcome, eval_login_policy};
use statera_pqc::{
    WebAuthnAlg, WebAuthnLoginAssertionInput, verify_webauthn_login_assertion,
};

use crate::auth::AuthenticatedSession;
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthPolicyRow {
    pub company_id: CompanyId,
    pub passkey_only: bool,
    pub allow_synced_passkeys: bool,
    pub rp_name: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyCredentialRow {
    pub id: u64,
    pub credential_id: String,
    pub user_email: String,
    pub label: String,
    pub role: String,
    pub alg: String,
    pub sign_count: u64,
    pub device_hint: String,
    pub last_used_at: String,
    pub revoked: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyInviteRow {
    pub company_id: CompanyId,
    pub user_email: String,
    pub display_name: String,
    pub role: Role,
    pub allowed_companies: Vec<CompanyId>,
    pub allowed_venues: Vec<String>,
    pub created_by: String,
    pub created_at: String,
    pub expires_at: String,
    pub consumed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffAccountSummary {
    pub id: u64,
    pub email: String,
    pub display_name: String,
    pub role: Role,
    pub allowed_companies: Vec<CompanyId>,
    pub allowed_venues: Vec<String>,
    pub active: bool,
    pub passkey_count: usize,
    pub passkeys: Vec<PasskeyCredentialRow>,
    pub pending_invite_expires_at: Option<String>,
    #[serde(default)]
    pub access_expires_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WebAuthnLoginProof {
    pub challenge_b64url: String,
    pub credential_id: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub rp_id: String,
    pub authenticator_data_hex: String,
    pub client_data_json_utf8: String,
    pub signature_hex: String,
    #[serde(default)]
    pub company_id: Option<CompanyId>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WebAuthnRegistrationProof {
    pub invite_token: String,
    pub challenge_b64url: String,
    pub credential_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub device_hint: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub rp_id: String,
    pub client_data_json_utf8: String,
    pub authenticator_data_hex: String,
    pub public_key_hex: String,
    #[serde(default = "default_es256")]
    pub cose_alg: i32,
}

const fn default_es256() -> i32 {
    -7
}

impl StateraDb {
    /// Count active (non-revoked) real Master/Chef (`owner` or `manager`) passkeys for a company.
    /// Excludes ephemeral `sandbox-passkey-%` preview keys so `statera demo` remains Open-Kitchen
    /// until a real hardware/device Master/Chef passkey is enrolled.
    pub fn count_master_passkeys(&self, company_id: CompanyId) -> Result<usize, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT pc.company_id, COALESCE(u.allowed_companies_json, '[]')
             FROM passkey_credentials pc
             LEFT JOIN app_users u ON LOWER(u.email) = LOWER(pc.user_email)
             WHERE pc.revoked = 0
               AND COALESCE(u.role, pc.role) IN ('owner', 'manager')
               AND COALESCE(u.active, 1) != 0
               AND pc.credential_id NOT LIKE 'sandbox-passkey-%'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut count = 0_usize;
        for row in rows {
            let (pc_cid, allowed_json) = row?;
            let covers = pc_cid == cid_i
                || serde_json::from_str::<Vec<u64>>(&allowed_json)
                    .is_ok_and(|list| list.contains(&company_id));
            if covers {
                count = count.saturating_add(1);
            }
        }
        Ok(count)
    }

    /// Count active real Master/Chef (`owner` or `manager`) passkeys across the entire instance.
    pub fn count_any_master_passkeys(&self) -> Result<usize, StoreError> {
        let n: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM passkey_credentials pc
             LEFT JOIN app_users u ON LOWER(u.email) = LOWER(pc.user_email)
             WHERE pc.revoked = 0
               AND COALESCE(u.role, pc.role) IN ('owner', 'manager')
               AND pc.credential_id NOT LIKE 'sandbox-passkey-%'
               AND COALESCE(u.active, 1) != 0",
            [],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(n.max(0)).unwrap_or(0))
    }

    /// Load company authentication policy (`passkey_only` defaults to `true` for every company).
    pub fn get_auth_policy(&self, company_id: CompanyId) -> Result<AuthPolicyRow, StoreError> {
        let row: Option<(i64, i64, String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT passkey_only, allow_synced_passkeys, rp_name, updated_at
                 FROM company_auth_policy WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        Ok(match row {
            Some((po, sync, rp, upd)) => AuthPolicyRow {
                company_id,
                passkey_only: po != 0,
                allow_synced_passkeys: sync != 0,
                rp_name: rp,
                updated_at: upd,
            },
            None => AuthPolicyRow {
                company_id,
                passkey_only: true,
                allow_synced_passkeys: true,
                rp_name: "Statera".to_owned(),
                updated_at: String::new(),
            },
        })
    }

    /// Update authentication policy and record in the `ML-DSA-65` audit chain.
    pub fn set_auth_policy(
        &mut self,
        company_id: CompanyId,
        passkey_only: bool,
        allow_synced_passkeys: bool,
        rp_name: &str,
        actor_email: &str,
    ) -> Result<AuthPolicyRow, StoreError> {
        if !passkey_only && (self.count_any_master_passkeys()? > 0 || self.is_latched_de_prod()?) {
            return Err(StoreError::Conflict("cannot disable passkey-only authentication in de_prod or while Owner/Manager passkeys are enrolled".to_owned()));
        }
        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let clean_rp = if rp_name.trim().is_empty() {
            "Statera"
        } else {
            rp_name.trim()
        };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO company_auth_policy (company_id, passkey_only, allow_synced_passkeys, rp_name, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(company_id) DO UPDATE SET
               passkey_only = excluded.passkey_only,
               allow_synced_passkeys = excluded.allow_synced_passkeys,
               rp_name = excluded.rp_name,
               updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                i64::from(passkey_only),
                i64::from(allow_synced_passkeys),
                clean_rp,
                now
            ],
        )?;
        let msg = format!(
            "auth.policy|company={company_id}|passkey_only={passkey_only}|synced={allow_synced_passkeys}|actor={actor_email}"
        );
        signer.append_tx(&tx, "auth.policy", msg.as_bytes())?;
        tx.commit()?;
        self.get_auth_policy(company_id)
    }

    /// Mint a `WebAuthn` login challenge and return active credential IDs (optional email filter
    /// or empty list for discoverable resident passkey picker).
    pub fn begin_passkey_login(
        &mut self,
        email_opt: Option<&str>,
    ) -> Result<(String, Vec<String>), StoreError> {
        let email_norm = email_opt
            .map(|e| e.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let challenge = self.mint_webauthn_challenge(&email_norm, "login", "login", "")?;
        let cred_ids = if email_norm.is_empty() {
            Vec::new()
        } else {
            let mut stmt = self.conn_ref().prepare(
                "SELECT credential_id FROM passkey_credentials
                 WHERE LOWER(user_email) = ?1 AND revoked = 0 ORDER BY id ASC",
            )?;
            stmt.query_map(params![email_norm], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok((challenge, cred_ids))
    }

    /// Verify a real cryptographic `WebAuthn` login assertion (`ES256`/`EdDSA`/`ML-DSA-65`) and
    /// create an `HttpOnly` session for the authenticated user.
    pub fn verify_passkey_login_and_create_session(
        &mut self,
        proof: &WebAuthnLoginProof,
        pinned_origin: Option<&str>,
        pinned_rp_id: Option<&str>,
    ) -> Result<(String, AuthenticatedSession, u64), StoreError> {
        let now_s = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ch: Option<(String, String, String, i64)> = tx
            .query_row(
                "SELECT user_email, purpose, expires_at, consumed
                 FROM webauthn_challenges WHERE challenge_b64url = ?1",
                params![proof.challenge_b64url],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((ch_email, purpose, ch_exp, ch_consumed)) = ch else {
            return Err(StoreError::Forbidden("unknown WebAuthn login challenge".to_owned()));
        };
        if purpose != "login" || ch_consumed != 0 || ch_exp <= now_s {
            return Err(StoreError::Forbidden("expired or used WebAuthn login challenge".to_owned()));
        }

        let cred: Option<(i64, i64, String, String, String, i64, i64)> = tx
            .query_row(
                "SELECT id, company_id, user_email, public_key_hex, alg, sign_count, revoked
                 FROM passkey_credentials WHERE credential_id = ?1",
                params![proof.credential_id.trim()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((cred_db_id, cred_cid, cred_email, pk_hex, alg_s, stored_sc, revoked)) = cred else {
            return Err(StoreError::Forbidden("unknown passkey credential".to_owned()));
        };
        if revoked != 0 {
            return Err(StoreError::Forbidden("this passkey has been revoked".to_owned()));
        }
        if !ch_email.is_empty() && !ch_email.eq_ignore_ascii_case(&cred_email) {
            return Err(StoreError::Forbidden("passkey does not match login challenge email".to_owned()));
        }

        let user_row: Option<(i64, String, String, i64, i64)> = tx
            .query_row(
                "SELECT id, role, allowed_companies_json, default_company_id, active
                 FROM app_users WHERE LOWER(email) = LOWER(?1)",
                params![cred_email],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((uid, role_s, comps_j, def_c, active)) = user_row else {
            return Err(StoreError::Forbidden("passkey account not found".to_owned()));
        };
        let default_cid = to_u64(def_c)?;
        let allowed_companies: Vec<u64> = serde_json::from_str(&comps_j)
            .map_err(|_| StoreError::Integrity("corrupt allowed_companies_json".to_owned()))?;
        let active_cid = match proof.company_id {
            Some(cid) if allowed_companies.contains(&cid) => cid,
            Some(_) => {
                return Err(StoreError::Forbidden(
                    "company not in user allowed_companies".to_owned(),
                ));
            }
            None => {
                if !allowed_companies.contains(&default_cid) {
                    return Err(StoreError::Forbidden(
                        "default company not in user allowed_companies".to_owned(),
                    ));
                }
                default_cid
            }
        };
        let allow_synced: bool = tx
            .query_row(
                "SELECT MIN(allow_synced_passkeys) FROM company_auth_policy WHERE company_id IN (?1, ?2, ?3)",
                params![cred_cid, to_i64(active_cid)?, to_i64(default_cid)?],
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

        if eval_login_policy(true, active != 0, true, true, LoginMethod::Passkey)
            != LoginOutcome::Allow
        {
            return Err(StoreError::Forbidden("account disabled".to_owned()));
        }

        let role = Role::parse(&role_s)
            .ok_or_else(|| StoreError::Integrity(format!("corrupt user role '{role_s}'")))?;
        let (tok, sess) = Self::create_auth_session_in_tx(
            &tx,
            to_u64(uid)?,
            &cred_email,
            role,
            active_cid,
            &allowed_companies,
            Some(new_sign_count == 0),
        )?;
        tx.execute(
            "UPDATE passkey_credentials SET sign_count = ?1, last_used_at = ?2 WHERE id = ?3",
            params![to_i64(new_sign_count)?, now_s, cred_db_id],
        )?;
        tx.execute(
            "UPDATE webauthn_challenges SET consumed = 1 WHERE challenge_b64url = ?1",
            params![proof.challenge_b64url],
        )?;
        let audit = format!(
            "auth.passkey_login|email={cred_email}|role={role_s}|cred={}|sign_count={new_sign_count}",
            proof.credential_id.trim()
        );
        signer.append_tx(&tx, "auth.passkey_login", audit.as_bytes())?;
        tx.commit()?;
        Ok((tok, sess, new_sign_count))
    }

    /// Real cryptographic `Ed25519` `WebAuthn` login roundtrip strictly for `dev_sandbox`
    /// non-HTTPS preview browsers (where browsers disable `navigator.credentials`).
    pub fn sandbox_webauthn_login_for_email(
        &mut self,
        email: &str,
        company_id: Option<CompanyId>,
    ) -> Result<(String, AuthenticatedSession), StoreError> {
        use aws_lc_rs::digest::{SHA256, digest};
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

        let email_norm = email.trim().to_ascii_lowercase();
        let Some(user) = self.get_auth_user_by_email(&email_norm)? else {
            return Err(StoreError::NotFound(format!("user {email_norm}")));
        };
        if !user.active {
            return Err(StoreError::Forbidden("account disabled".to_owned()));
        }
        let kp = Ed25519KeyPair::generate()
            .map_err(|_| StoreError::Integrity("sandbox Ed25519 keygen failed".to_owned()))?;
        let id_digest = digest(
            &SHA256,
            format!("sandbox-passkey|{}|{email_norm}", user.default_company_id).as_bytes(),
        );
        let cred_id = format!(
            "sandbox-passkey-{}",
            hex::encode(&id_digest.as_ref()[..8])
        );
        // Reuse ONE deterministic synthetic credential per user (cleaning up any legacy duplicates).
        self.conn_ref().execute(
            "DELETE FROM passkey_credentials
             WHERE company_id = ?1 AND LOWER(user_email) = ?2 AND credential_id LIKE 'sandbox-passkey-%'",
            params![to_i64(user.default_company_id)?, email_norm],
        )?;
        self.enroll_webauthn_passkey(
            user.default_company_id,
            &email_norm,
            &cred_id,
            "Sandbox Preview Passkey (Ed25519)",
            user.role,
            WebAuthnAlg::EdDsa,
            &hex::encode(kp.public_key().as_ref()),
        )?;
        let (challenge, _) = self.begin_passkey_login(Some(&email_norm))?;
        let origin = "https://sandbox.statera.local";
        let rp_id = "sandbox.statera.local";
        let client_data = format!(
            "{{\"type\":\"webauthn.get\",\"challenge\":\"{challenge}\",\"origin\":\"{origin}\"}}"
        );
        let rp_hash = digest(&SHA256, rp_id.as_bytes());
        let mut auth_data = Vec::with_capacity(37);
        auth_data.extend_from_slice(rp_hash.as_ref());
        auth_data.push(0x05);
        auth_data.extend_from_slice(&1_u32.to_be_bytes());
        let mut signed_msg = auth_data.clone();
        signed_msg.extend_from_slice(digest(&SHA256, client_data.as_bytes()).as_ref());
        let sig = kp.sign(&signed_msg);

        let (tok, sess, _) = self.verify_passkey_login_and_create_session(
            &WebAuthnLoginProof {
                challenge_b64url: challenge,
                credential_id: cred_id,
                origin: origin.to_owned(),
                rp_id: rp_id.to_owned(),
                authenticator_data_hex: hex::encode(auth_data),
                client_data_json_utf8: client_data,
                signature_hex: hex::encode(sig.as_ref()),
                company_id,
            },
            Some(origin),
            Some(rp_id),
        )?;
        Ok((tok, sess))
    }
}

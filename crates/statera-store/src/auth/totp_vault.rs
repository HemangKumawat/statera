//! Encrypted vault helpers for `app_users.totp_secret_hex` and `totp_pending_secret_hex` (`SEC-05`).
//!
//! Seals TOTP shared secrets into the `0600` encrypted connector vault under
//! `user_totp:<email>` and `user_totp_pending:<email>` while writing `[VAULT]` in SQLite.
//! Transparently reads legacy non-sentinel SQLite rows for zero-downtime upgrades.

use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_pqc::verify_totp_sha1_step;

use crate::db::{StateraDb, StoreError, to_i64};

pub(crate) const VAULT_SENTINEL: &str = "[VAULT]";

pub(crate) fn totp_vault_key(email_norm: &str, pending: bool) -> String {
    if pending {
        format!("user_totp_pending:{email_norm}")
    } else {
        format!("user_totp:{email_norm}")
    }
}

/// Seal a TOTP secret into the encrypted vault (returning `"[VAULT]"` for SQLite),
/// or clear the vault slot when empty. Falls back to raw storage only for in-memory DBs (`vault_dir = None`).
pub(crate) fn seal_totp_for_sqlite(
    vault_dir: Option<&Path>,
    email_norm: &str,
    pending: bool,
    raw_secret_hex: &str,
) -> Result<String, StoreError> {
    let clean = raw_secret_hex.trim();
    let Some(vdir) = vault_dir else {
        return Ok(clean.to_owned());
    };
    let key = totp_vault_key(email_norm, pending);
    crate::vault_pq::save_connector_secret_pq(vdir, 0, &key, clean)?;
    Ok(if clean.is_empty() {
        String::new()
    } else {
        VAULT_SENTINEL.to_owned()
    })
}

/// Clear a vaulted TOTP secret slot if a disk vault exists.
pub(crate) fn clear_totp_vault_slot(
    vault_dir: Option<&Path>,
    email_norm: &str,
    pending: bool,
) -> Result<(), StoreError> {
    if let Some(vdir) = vault_dir {
        crate::vault_pq::save_connector_secret_pq(vdir, 0, &totp_vault_key(email_norm, pending), "")?;
    }
    Ok(())
}

/// Resolve a stored SQLite TOTP column (`"[VAULT]"` -> decrypt from vault; legacy hex -> pass through).
pub(crate) fn resolve_totp_from_sqlite(
    vault_dir: Option<&Path>,
    email_norm: &str,
    pending: bool,
    stored_col: &str,
) -> Result<Option<String>, StoreError> {
    let trimmed = stored_col.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed == VAULT_SENTINEL {
        let Some(vdir) = vault_dir else {
            return Ok(None);
        };
        let secret = crate::vault_pq::try_read_connector_secret_pq(
            vdir,
            0,
            &totp_vault_key(email_norm, pending),
        )?;
        return Ok(secret.filter(|s| !s.trim().is_empty()));
    }
    Ok(Some(trimmed.to_owned()))
}

impl StateraDb {
    /// Stage a pending TOTP secret without overwriting any active secret until verified via `confirm_pending_totp_secret`.
    pub fn stage_pending_totp_secret(&mut self, email: &str, secret_hex: &str) -> Result<(), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let exists: Option<i64> = self
            .conn_ref()
            .query_row("SELECT 1 FROM app_users WHERE email = ?1 AND active = 1", params![email_norm], |r| r.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(format!("user {email_norm}")));
        }
        let vault_dir = self.default_vault_dir();
        let stored = seal_totp_for_sqlite(vault_dir.as_deref(), &email_norm, true, secret_hex)?;
        self.conn_ref().execute(
            "UPDATE app_users SET totp_pending_secret_hex = ?1 WHERE email = ?2 AND active = 1",
            params![stored, email_norm],
        )?;
        Ok(())
    }

    /// Confirm a staged pending TOTP secret with a live 6-digit RFC 6238 code, promote it atomically,
    /// record `totp_last_step`, and seal `auth.totp_enrolled` into the audit chain.
    pub fn confirm_pending_totp_secret(&mut self, email: &str, totp_code: &str) -> Result<(), StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let signer = self.audit_signer()?;
        let vault_dir = self.default_vault_dir();
        let now = Utc::now();
        let unix_secs = u64::try_from(now.timestamp().max(0)).unwrap_or(0);
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let pending_col: Option<String> = tx
            .query_row(
                "SELECT totp_pending_secret_hex FROM app_users WHERE email = ?1 AND active = 1",
                params![email_norm],
                |r| r.get(0),
            )
            .optional()?;
        let ph = match pending_col {
            Some(col) => resolve_totp_from_sqlite(vault_dir.as_deref(), &email_norm, true, &col)?,
            None => None,
        };
        let Some(ph) = ph else {
            return Err(StoreError::Forbidden("no pending TOTP enrollment to confirm".to_owned()));
        };
        let secret_bytes = hex::decode(ph.trim()).map_err(statera_pqc::PqcError::from)?;
        let Some(matched_step) = verify_totp_sha1_step(&secret_bytes, totp_code, unix_secs, 1, None) else {
            return Err(StoreError::Forbidden("invalid 6-digit authenticator code".to_owned()));
        };
        let stored_active = seal_totp_for_sqlite(vault_dir.as_deref(), &email_norm, false, ph.trim())?;
        tx.execute(
            "UPDATE app_users
             SET totp_secret_hex = ?1, totp_pending_secret_hex = '', totp_last_step = ?2
             WHERE email = ?3 AND active = 1",
            params![stored_active, to_i64(matched_step)?, email_norm],
        )?;
        let audit_msg = format!("auth.totp_enrolled|user={email_norm}|step={matched_step}");
        signer.append_tx(&tx, "auth.totp_enrolled", audit_msg.as_bytes())?;
        tx.commit()?;
        let _ = clear_totp_vault_slot(vault_dir.as_deref(), &email_norm, true);
        Ok(())
    }
}

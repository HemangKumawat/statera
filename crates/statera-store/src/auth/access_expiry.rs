//! Temporary substitute / collaborator automatic access expiry (`app_users.access_expires_at`).

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{OptionalExtension, params};

use crate::db::{StateraDb, StoreError};

/// Returns `true` when `access_expires_at` is non-empty AND either unparseable (fail-closed)
/// or already at/past the current UTC timestamp (date-only `YYYY-MM-DD` expires at end of day UTC).
#[must_use]
pub(crate) fn is_access_expired(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let now = Utc::now();
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return now >= dt.with_timezone(&Utc);
    }
    if s.len() == 10
        && let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d")
        && let Some(end_of_day) = d.and_hms_opt(23, 59, 59)
    {
        return now >= end_of_day.and_utc();
    }
    // Fail closed on corrupted expiry strings.
    true
}

/// Validate an optional user expiry timestamp (`""`, `YYYY-MM-DD`, or RFC3339).
pub fn validate_access_expires_at(raw: &str) -> Result<String, StoreError> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(String::new());
    }
    if DateTime::parse_from_rfc3339(s).is_ok() {
        return Ok(s.to_owned());
    }
    if s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() {
        return Ok(s.to_owned());
    }
    Err(StoreError::Integrity(format!(
        "access_expires_at '{s}' must be empty, YYYY-MM-DD, or RFC3339 UTC timestamp"
    )))
}

impl StateraDb {
    /// Set or clear automatic access expiry (`access_expires_at`) on a user account (e.g. 2-month substitute).
    /// When the new expiry is already in the past, immediately revokes live sessions & bearer tokens.
    pub fn set_user_access_expires_at(
        &mut self,
        email: &str,
        access_expires_at: &str,
    ) -> Result<String, StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        let validated = validate_access_expires_at(access_expires_at)?;
        let exists: Option<i64> = self
            .conn_ref()
            .query_row("SELECT 1 FROM app_users WHERE LOWER(email) = ?1", params![email_norm], |r| r.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(format!("user '{email_norm}'")));
        }
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "UPDATE app_users SET access_expires_at = ?1 WHERE LOWER(email) = ?2",
            params![validated, email_norm],
        )?;
        if is_access_expired(&validated) {
            tx.execute("UPDATE auth_sessions SET revoked = 1 WHERE LOWER(user_email) = ?1", params![email_norm])?;
            tx.execute("UPDATE auth_tokens SET revoked = 1 WHERE LOWER(user_email) = ?1", params![email_norm])?;
        }
        tx.commit()?;
        Ok(validated)
    }
}

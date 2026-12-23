//! Persistent IMAP sync cursors (`UIDVALIDITY` + `last_uid` + error visibility) and
//! idempotent inbound email deduplication (`Phase 21`).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailSyncCursorRow {
    pub company_id: CompanyId,
    pub mailbox_key: String,
    pub folder: String,
    pub uid_validity: u64,
    pub last_uid: u64,
    pub last_sync_at: String,
    pub last_status: String,
    pub last_error: String,
    pub synced_messages: u64,
    pub synced_attachments: u64,
    pub poll_interval_secs: u64,
    pub backfill_days: u32,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpdateMailCursor<'a> {
    pub company_id: CompanyId,
    pub mailbox_key: &'a str,
    pub folder: &'a str,
    pub uid_validity: u64,
    pub last_uid: u64,
    pub last_status: &'a str,
    pub last_error: &'a str,
    pub added_messages: u64,
    pub added_attachments: u64,
    pub poll_interval_secs: u64,
    pub backfill_days: u32,
}

fn map_cursor_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MailSyncCursorRow> {
    Ok(MailSyncCursorRow {
        company_id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(1),
        mailbox_key: r.get(1)?,
        folder: r.get(2)?,
        uid_validity: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
        last_uid: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
        last_sync_at: r.get(5)?,
        last_status: r.get(6)?,
        last_error: r.get(7)?,
        synced_messages: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(0),
        synced_attachments: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(0),
        poll_interval_secs: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(180),
        backfill_days: u32::try_from(r.get::<_, i64>(11)?).unwrap_or(30),
        updated_at: r.get(12)?,
    })
}

impl StateraDb {
    pub fn list_mail_sync_cursors(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<MailSyncCursorRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT company_id, mailbox_key, folder, uid_validity, last_uid, last_sync_at,
                    last_status, last_error, synced_messages, synced_attachments,
                    poll_interval_secs, backfill_days, updated_at
             FROM mail_sync_cursors WHERE company_id = ?1 ORDER BY folder ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], map_cursor_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_mail_sync_cursor(
        &self,
        company_id: CompanyId,
        mailbox_key: &str,
        folder: &str,
    ) -> Result<Option<MailSyncCursorRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT company_id, mailbox_key, folder, uid_validity, last_uid, last_sync_at,
                        last_status, last_error, synced_messages, synced_attachments,
                        poll_interval_secs, backfill_days, updated_at
                 FROM mail_sync_cursors
                 WHERE company_id = ?1 AND mailbox_key = ?2 AND folder = ?3",
                params![to_i64(company_id)?, mailbox_key.trim(), folder.trim()],
                map_cursor_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn record_mail_sync_cursor(
        &mut self,
        upd: &UpdateMailCursor<'_>,
    ) -> Result<MailSyncCursorRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let existing = self.get_mail_sync_cursor(upd.company_id, upd.mailbox_key, upd.folder)?;
        let (prev_msgs, prev_atts) = existing
            .as_ref()
            .map_or((0, 0), |c| (c.synced_messages, c.synced_attachments));
        let total_msgs = prev_msgs.saturating_add(upd.added_messages);
        let total_atts = prev_atts.saturating_add(upd.added_attachments);
        let poll_secs = upd.poll_interval_secs.clamp(30, 86_400);
        let backfill = upd.backfill_days.clamp(1, 3650);
        self.conn_mut().execute(
            "INSERT INTO mail_sync_cursors
             (company_id, mailbox_key, folder, uid_validity, last_uid, last_sync_at, last_status,
              last_error, synced_messages, synced_attachments, poll_interval_secs, backfill_days, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?6)
             ON CONFLICT(company_id, mailbox_key, folder) DO UPDATE SET
               uid_validity = excluded.uid_validity,
               last_uid = CASE WHEN mail_sync_cursors.uid_validity = excluded.uid_validity THEN MAX(mail_sync_cursors.last_uid, excluded.last_uid) ELSE excluded.last_uid END,
               last_sync_at = excluded.last_sync_at,
               last_status = excluded.last_status,
               last_error = excluded.last_error,
               synced_messages = excluded.synced_messages,
               synced_attachments = excluded.synced_attachments,
               poll_interval_secs = excluded.poll_interval_secs,
               backfill_days = excluded.backfill_days,
               updated_at = excluded.updated_at",
            params![
                to_i64(upd.company_id)?,
                upd.mailbox_key.trim(),
                upd.folder.trim(),
                to_i64(upd.uid_validity)?,
                to_i64(upd.last_uid)?,
                now,
                upd.last_status.trim(),
                upd.last_error.trim(),
                to_i64(total_msgs)?,
                to_i64(total_atts)?,
                to_i64(poll_secs)?,
                i64::from(backfill),
            ],
        )?;
        self.get_mail_sync_cursor(upd.company_id, upd.mailbox_key, upd.folder)?
            .ok_or_else(|| StoreError::NotFound("mail_sync_cursor".to_owned()))
    }

    /// Check whether an inbound message with this `external_ref` already exists for this company.
    pub fn inbox_external_ref_exists(
        &self,
        company_id: CompanyId,
        external_ref: &str,
    ) -> Result<bool, StoreError> {
        let key = external_ref.trim();
        if key.is_empty() {
            return Ok(false);
        }
        let found: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM crm_inbox_messages
                 WHERE company_id = ?1 AND external_ref = ?2 LIMIT 1",
                params![to_i64(company_id)?, key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Attach a `GoBD` `doc_vault` record ID to an inbox message (e.g. extracted PDF invoice attachment).
    pub fn link_inbox_message_doc(
        &mut self,
        company_id: CompanyId,
        message_id: u64,
        doc_vault_id: u64,
    ) -> Result<(), StoreError> {
        self.conn_mut().execute(
            "UPDATE crm_inbox_messages SET doc_vault_id = ?1
             WHERE company_id = ?2 AND id = ?3",
            params![to_i64(doc_vault_id)?, to_i64(company_id)?, to_i64(message_id)?],
        )?;
        Ok(())
    }

    /// Return company IDs that have an active `imap` transport configured for background polling.
    pub fn list_active_imap_company_ids(&self) -> Result<Vec<CompanyId>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT DISTINCT company_id FROM transport_configs
             WHERE channel = 'imap' AND active = 1 AND endpoint != ''
             ORDER BY company_id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for cid in rows {
            out.push(to_u64(cid)?);
        }
        Ok(out)
    }

    /// Single source of truth for alias-aware live send gating (fails closed if any configured alias is inactive/non-live).
    pub fn is_channel_live_send_enabled(&self, company_id: CompanyId, ch_a: &str, ch_b: &str, env_var: &str) -> Result<bool, StoreError> {
        let a = self.get_transport_config(company_id, ch_a)?;
        let b = self.get_transport_config(company_id, ch_b)?;
        let mut any_explicit = false;
        for cfg in [a.as_ref(), b.as_ref()].into_iter().flatten() {
            any_explicit = true;
            if !cfg.active || !cfg.mode.eq_ignore_ascii_case("live") { return Ok(false); }
        }
        if any_explicit { return Ok(true); }
        Ok(std::env::var(env_var).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")))
    }

    /// Park ALL historical `pending`/`retrying` safe-mode outbox jobs for `channel` (and its alias)
    /// into non-dispatchable `safe_draft` before enabling Live Send so historical drafts never auto-flush.
    pub fn park_safe_channel_inbox_drafts(&mut self, company_id: CompanyId, channel: &str) -> Result<u64, StoreError> {
        let ch = channel.trim().to_ascii_lowercase();
        let (a, b) = match ch.as_str() {
            "email" | "smtp" => ("email", "smtp"),
            "whatsapp" | "openwa" => ("whatsapp", "openwa"),
            _ => (ch.as_str(), ch.as_str()),
        };
        let n = self.conn_mut().execute(
            "UPDATE outbox_jobs
             SET status = 'safe_draft', last_error = 'parked before Live Send activation'
             WHERE company_id = ?1 AND LOWER(channel) IN (?2, ?3)
               AND status IN ('pending', 'retrying')",
            params![to_i64(company_id)?, a, b],
        )?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    pub fn park_safe_email_inbox_drafts(&mut self, company_id: CompanyId) -> Result<u64, StoreError> {
        self.park_safe_channel_inbox_drafts(company_id, "email")
    }
}

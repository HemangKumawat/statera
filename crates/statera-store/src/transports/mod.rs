//! Wave 1.1 Persistence: Per-company live transport configuration (`SMTP`/`IMAP`/WhatsApp/SMS/
//! CAPI/Google Ads/GA4/Stripe/Mollie), durable transactional `outbox_jobs` queue with bounded
//! exponential backoff & `retire_answered` suppression, and signed Payment Webhooks.

pub mod mail_sync;
pub mod payments;
mod payments_reconcile;

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::transports::{
    OutboxDecision, compute_backoff_secs, decide_outbox_dispatch,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

pub use mail_sync::{MailSyncCursorRow, UpdateMailCursor};
pub use payments::{
    PaymentWebhookOutcome, PaymentWebhookRequest, PaymentWebhookRow, verify_mollie_signature,
    verify_stripe_signature,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportConfigRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub channel: String,
    pub mode: String,
    pub endpoint: String,
    pub username: String,
    pub secret_ref: String,
    pub from_address: String,
    pub extra_json: String,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertTransportConfig<'a> {
    pub company_id: CompanyId,
    pub channel: &'a str,
    pub mode: &'a str,
    pub endpoint: &'a str,
    pub username: &'a str,
    pub secret_ref: &'a str,
    pub from_address: &'a str,
    pub extra_json: &'a str,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxJobRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub channel: String,
    pub contact_id: Option<u64>,
    pub thread_key: String,
    pub destination: String,
    pub subject: String,
    pub payload_json: String,
    pub idempotency_key: String,
    pub status: String,
    pub attempts: u32,
    pub max_attempts: u32,
    pub next_attempt_at: String,
    pub last_error: String,
    pub external_id: String,
    pub sent_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewOutboxJob<'a> {
    pub company_id: CompanyId,
    pub channel: &'a str,
    pub contact_id: Option<u64>,
    pub thread_key: &'a str,
    pub destination: &'a str,
    pub subject: &'a str,
    pub payload_json: &'a str,
    pub idempotency_key: &'a str,
    pub max_attempts: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxMetrics {
    pub pending: u64,
    pub retrying: u64,
    pub sent: u64,
    pub dead_letter: u64,
    pub cancelled_answered: u64,
    pub blocked_dnd: u64,
}

fn map_outbox_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<OutboxJobRow> {
    let cid_opt: Option<i64> = r.get(3)?;
    Ok(OutboxJobRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
        channel: r.get(2)?,
        contact_id: cid_opt.and_then(|v| u64::try_from(v).ok()),
        thread_key: r.get(4)?,
        destination: r.get(5)?,
        subject: r.get(6)?,
        payload_json: r.get(7)?,
        idempotency_key: r.get(8)?,
        status: r.get(9)?,
        attempts: u32::try_from(r.get::<_, i64>(10)?).unwrap_or(0),
        max_attempts: u32::try_from(r.get::<_, i64>(11)?).unwrap_or(5),
        next_attempt_at: r.get(12)?,
        last_error: r.get(13)?,
        external_id: r.get(14)?,
        sent_at: r.get(15)?,
        created_at: r.get(16)?,
    })
}

impl StateraDb {
    pub fn upsert_transport_config(
        &mut self,
        cfg: &UpsertTransportConfig<'_>,
    ) -> Result<TransportConfigRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let ch = cfg.channel.trim().to_ascii_lowercase();
        let mode = if cfg.mode.eq_ignore_ascii_case("live") {
            "live"
        } else {
            "safe_outbox"
        };
        self.conn_ref().execute(
            "INSERT INTO transport_configs
             (company_id, channel, mode, endpoint, username, secret_ref, from_address, extra_json, active, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(company_id, channel) DO UPDATE SET
               mode = excluded.mode,
               endpoint = excluded.endpoint,
               username = excluded.username,
               secret_ref = excluded.secret_ref,
               from_address = excluded.from_address,
               extra_json = excluded.extra_json,
               active = excluded.active,
               updated_at = excluded.updated_at",
            params![
                to_i64(cfg.company_id)?,
                ch,
                mode,
                cfg.endpoint.trim(),
                cfg.username.trim(),
                cfg.secret_ref.trim(),
                cfg.from_address.trim(),
                cfg.extra_json,
                i64::from(cfg.active),
                now
            ],
        )?;
        self.get_transport_config(cfg.company_id, &ch)?
            .ok_or_else(|| StoreError::NotFound(format!("transport config {ch}")))
    }

    pub fn get_transport_config(
        &self,
        company_id: CompanyId,
        channel: &str,
    ) -> Result<Option<TransportConfigRow>, StoreError> {
        let ch = channel.trim().to_ascii_lowercase();
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, channel, mode, endpoint, username, secret_ref, from_address, extra_json, active, updated_at
                 FROM transport_configs WHERE company_id = ?1 AND channel = ?2",
                params![to_i64(company_id)?, ch],
                |r| {
                    Ok(TransportConfigRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                        channel: r.get(2)?,
                        mode: r.get(3)?,
                        endpoint: r.get(4)?,
                        username: r.get(5)?,
                        secret_ref: r.get(6)?,
                        from_address: r.get(7)?,
                        extra_json: r.get(8)?,
                        active: r.get::<_, i64>(9)? != 0,
                        updated_at: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_transport_configs(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<TransportConfigRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, channel, mode, endpoint, username, secret_ref, from_address, extra_json, active, updated_at
             FROM transport_configs WHERE company_id = ?1 ORDER BY channel ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(TransportConfigRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                    channel: r.get(2)?,
                    mode: r.get(3)?,
                    endpoint: r.get(4)?,
                    username: r.get(5)?,
                    secret_ref: r.get(6)?,
                    from_address: r.get(7)?,
                    extra_json: r.get(8)?,
                    active: r.get::<_, i64>(9)? != 0,
                    updated_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Idempotently enqueue a durable outbound job (`INSERT OR IGNORE` scoped per `(company_id, idempotency_key)`).
    pub fn enqueue_outbox_job(&mut self, job: &NewOutboxJob<'_>) -> Result<OutboxJobRow, StoreError> {
        self.enqueue_outbox_job_with_status(job, "pending", "")
    }

    /// Atomically enqueue a durable outbound job directly into `initial_status` (`"pending"` or `"safe_draft"`).
    pub fn enqueue_outbox_job_with_status(
        &mut self,
        job: &NewOutboxJob<'_>,
        initial_status: &str,
        initial_note: &str,
    ) -> Result<OutboxJobRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let scheduled_at = serde_json::from_str::<serde_json::Value>(job.payload_json)
            .ok()
            .and_then(|v| v.get("send_at_date").and_then(serde_json::Value::as_str).map(str::trim).map(ToOwned::to_owned))
            .filter(|d| d.len() == 10 && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok_and(|nd| nd > crate::slice9::berlin_now().date_naive()))
            .map_or_else(|| now.clone(), |d| format!("{d}T08:00:00+00:00"));
        let max_att = i64::from(job.max_attempts.max(1));
        let cid_opt = job.contact_id.map(to_i64).transpose()?;
        let raw_idem = job.idempotency_key.trim();
        let scoped_idem = if raw_idem.starts_with(&format!("c{}:", job.company_id)) { raw_idem.to_owned() } else { format!("c{}:{raw_idem}", job.company_id) };
        self.conn_ref().execute(
            "INSERT OR IGNORE INTO outbox_jobs
             (company_id, channel, contact_id, thread_key, destination, subject, payload_json,
              idempotency_key, status, attempts, max_attempts, next_attempt_at, last_error, external_id, sent_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11, ?12, '', NULL, ?13)",
            params![
                to_i64(job.company_id)?, job.channel.trim().to_ascii_lowercase(), cid_opt,
                job.thread_key.trim(), job.destination.trim(), job.subject.trim(), job.payload_json,
                scoped_idem, initial_status, max_att, scheduled_at, initial_note, now
            ],
        )?;
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, channel, contact_id, thread_key, destination, subject, payload_json,
                        idempotency_key, status, attempts, max_attempts, next_attempt_at, last_error, external_id, sent_at, created_at
                 FROM outbox_jobs WHERE company_id = ?1 AND idempotency_key = ?2",
                params![to_i64(job.company_id)?, scoped_idem],
                map_outbox_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::Conflict("outbox idempotency key conflict".to_owned()))
    }

    /// List up to `limit` due `pending`/`retrying` (or stale `sending` > 5m) outbox jobs.
    pub fn list_due_outbox_jobs(&self, limit: usize) -> Result<Vec<OutboxJobRow>, StoreError> {
        self.list_due_outbox_jobs_scoped(None, limit)
    }

    /// Tenant-scoped due outbox listing so one tenant's backlog never starves another tenant,
    /// and crash-stranded `sending` rows (> 5m old) are always re-selected for reclaim.
    pub fn list_due_outbox_jobs_scoped(
        &self,
        company_filter: Option<CompanyId>,
        limit: usize,
    ) -> Result<Vec<OutboxJobRow>, StoreError> {
        let now = Utc::now();
        let now_s = now.to_rfc3339();
        let stale_before = (now - Duration::seconds(300)).to_rfc3339();
        let lim = i64::try_from(limit.max(1)).unwrap_or(50);
        let cid_opt = company_filter.map(to_i64).transpose()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, channel, contact_id, thread_key, destination, subject, payload_json,
                    idempotency_key, status, attempts, max_attempts, next_attempt_at, last_error, external_id, sent_at, created_at
             FROM outbox_jobs
             WHERE (?1 IS NULL OR company_id = ?1)
               AND ((status IN ('pending', 'retrying') AND next_attempt_at <= ?2)
                    OR (status = 'sending' AND next_attempt_at <= ?3))
             ORDER BY id ASC LIMIT ?4",
        )?;
        let rows = stmt
            .query_map(params![cid_opt, now_s, stale_before, lim], map_outbox_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_outbox_jobs(
        &self,
        company_id: CompanyId,
        limit: usize,
    ) -> Result<Vec<OutboxJobRow>, StoreError> {
        let lim = i64::try_from(limit.max(1)).unwrap_or(100);
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, channel, contact_id, thread_key, destination, subject, payload_json,
                    idempotency_key, status, attempts, max_attempts, next_attempt_at, last_error, external_id, sent_at, created_at
             FROM outbox_jobs WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?, lim], map_outbox_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Check whether an inbound reply exists for this contact/thread after `since_iso` (`retire_answered`).
    pub fn is_thread_answered(
        &self,
        company_id: CompanyId,
        contact_id: Option<u64>,
        since_iso: &str,
    ) -> Result<bool, StoreError> {
        let Some(cid) = contact_id else {
            return Ok(false);
        };
        let cnt: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_inbox_messages
             WHERE company_id = ?1 AND contact_id = ?2 AND direction = 'inbound' AND created_at > ?3",
            params![to_i64(company_id)?, to_i64(cid)?, since_iso],
            |r| r.get(0),
        )?;
        Ok(cnt > 0)
    }

    /// Evaluate Lean-proved `decide_outbox_dispatch` guard before sending a job.
    /// Enforces tenant ownership, global + per-channel DND, and fresh UWG consent on promo threads.
    pub fn evaluate_outbox_job_guard(&self, job: &OutboxJobRow) -> Result<OutboxDecision, StoreError> {
        let answered = if job.thread_key.starts_with("doi:") {
            false
        } else {
            self.is_thread_answered(job.company_id, job.contact_id, &job.created_at)?
        };
        let dnd = match job.contact_id {
            Some(cid) => {
                let row: Option<(i64, String, String, String)> = self
                    .conn_ref()
                    .query_row(
                        "SELECT global_dnd, email_dnd, sms_dnd, whatsapp_dnd FROM crm_contacts WHERE id = ?1 AND company_id = ?2",
                        params![to_i64(cid)?, to_i64(job.company_id)?],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                // Fail-closed: if contact was DSGVO-erased or cross-tenant, block outbound delivery.
                let Some((gdnd, ednd, sdnd, wdnd)) = row else {
                    return Ok(OutboxDecision::BlockedDnd);
                };
                let ch_dnd = match job.channel.as_str() {
                    "email" | "smtp" => !ednd.eq_ignore_ascii_case("inactive"),
                    "sms" => !sdnd.eq_ignore_ascii_case("inactive"),
                    "whatsapp" | "openwa" => !wdnd.eq_ignore_ascii_case("inactive"),
                    _ => false,
                };
                let promo_revoked = if job.thread_key.starts_with("wf:")
                    || job.thread_key.starts_with("camp:")
                    || job.thread_key.starts_with("campaign:")
                    || job.thread_key.starts_with("review:")
                {
                    match job.channel.as_str() {
                        "email" | "smtp" => !self.has_explicit_consent(cid, statera_core::growth::Channel::Email)?,
                        "whatsapp" | "openwa" => !self.has_explicit_consent(cid, statera_core::growth::Channel::Whatsapp)?,
                        "sms" => !self.has_explicit_consent(cid, statera_core::growth::Channel::Sms)?,
                        _ => false,
                    }
                } else {
                    false
                };
                gdnd != 0 || ch_dnd || promo_revoked
            }
            None => false,
        };
        Ok(decide_outbox_dispatch(answered, dnd, job.attempts, job.max_attempts))
    }

    /// Atomically claim a due job (`pending`/`retrying` -> `sending`, or reclaim stale `sending` > 5m)
    /// so concurrent dispatchers cannot duplicate-send while crashes never strand jobs.
    pub fn claim_outbox_job(&mut self, job_id: u64) -> Result<bool, StoreError> {
        let now = Utc::now();
        let now_s = now.to_rfc3339();
        let stale_before = (now - Duration::seconds(300)).to_rfc3339();
        let n = self.conn_ref().execute(
            "UPDATE outbox_jobs SET status = 'sending', next_attempt_at = ?1
             WHERE id = ?2
               AND (status IN ('pending', 'retrying') OR (status = 'sending' AND next_attempt_at <= ?3))",
            params![now_s, to_i64(job_id)?, stale_before],
        )?;
        Ok(n == 1)
    }

    /// Push a skipped/deferred job forward by `secs` to prevent head-of-line queue stalls
    /// (also resets crash-stranded `'sending'` rows back to `'retrying'`).
    pub fn defer_outbox_job(&mut self, job_id: u64, secs: i64) -> Result<(), StoreError> {
        let next_at = (Utc::now() + Duration::seconds(secs.max(10))).to_rfc3339();
        self.conn_ref().execute(
            "UPDATE outbox_jobs
             SET status = CASE WHEN status = 'sending' THEN 'retrying' ELSE status END,
                 next_attempt_at = ?1
             WHERE id = ?2 AND status IN ('pending', 'retrying', 'sending')",
            params![next_at, to_i64(job_id)?],
        )?;
        Ok(())
    }

    /// Cancel all pending/retrying follow-up outbox jobs & active DAG enrollments when an inbound reply arrives.
    pub fn retire_answered_for_contact(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
    ) -> Result<u64, StoreError> {
        let n_jobs = self.conn_ref().execute(
            "UPDATE outbox_jobs SET status = 'cancelled_answered', last_error = 'retired: inbound reply received'
             WHERE company_id = ?1 AND contact_id = ?2 AND status IN ('pending', 'retrying')
               AND thread_key NOT LIKE 'doi:%'",
            params![to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        let now = Utc::now().to_rfc3339();
        let _ = self.conn_ref().execute(
            "UPDATE workflow_enrollments SET status = 'cancelled_answered', updated_at = ?3
             WHERE company_id = ?1 AND contact_id = ?2 AND status IN ('active', 'waiting')",
            params![to_i64(company_id)?, to_i64(contact_id)?, now],
        )?;
        Ok(u64::try_from(n_jobs).unwrap_or(0))
    }

    pub fn mark_outbox_status(
        &mut self,
        job_id: u64,
        status: &str,
        external_id: &str,
        last_error: &str,
    ) -> Result<(), StoreError> {
        let sent_at = if status == "sent" {
            Some(Utc::now().to_rfc3339())
        } else {
            None
        };
        self.conn_ref().execute(
            "UPDATE outbox_jobs
             SET status = ?1, external_id = ?2, last_error = ?3, sent_at = COALESCE(?4, sent_at)
             WHERE id = ?5 AND status IN ('pending', 'retrying', 'sending')",
            params![status, external_id, last_error, sent_at, to_i64(job_id)?],
        )?;
        Ok(())
    }

    /// Increment attempt counter and schedule exponential backoff (`compute_backoff_secs`) or dead-letter.
    pub fn record_outbox_failure(
        &mut self,
        job: &OutboxJobRow,
        err_msg: &str,
        base_backoff_secs: u64,
    ) -> Result<String, StoreError> {
        let next_attempts = job.attempts.saturating_add(1);
        let status = if next_attempts >= job.max_attempts { "dead_letter" } else { "retrying" };
        let delay_secs = compute_backoff_secs(base_backoff_secs.max(1), next_attempts, 3600);
        let next_at = (Utc::now() + Duration::seconds(i64::try_from(delay_secs).unwrap_or(60))).to_rfc3339();
        self.conn_ref().execute(
            "UPDATE outbox_jobs SET status = ?1, attempts = ?2, next_attempt_at = ?3, last_error = ?4
             WHERE id = ?5 AND status IN ('pending', 'retrying', 'sending')",
            params![status, i64::from(next_attempts), next_at, err_msg, to_i64(job.id)?],
        )?;
        Ok(status.to_owned())
    }

    pub fn outbox_metrics(&self, company_id: CompanyId) -> Result<OutboxMetrics, StoreError> {
        let count_status = |st: &str| -> Result<u64, StoreError> {
            let n: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM outbox_jobs WHERE company_id = ?1 AND status = ?2",
                params![to_i64(company_id)?, st],
                |r| r.get(0),
            )?;
            to_u64(n)
        };
        Ok(OutboxMetrics {
            pending: count_status("pending")?,
            retrying: count_status("retrying")?,
            sent: count_status("sent")?,
            dead_letter: count_status("dead_letter")?,
            cancelled_answered: count_status("cancelled_answered")?,
            blocked_dnd: count_status("blocked_dnd")?,
        })
    }
}

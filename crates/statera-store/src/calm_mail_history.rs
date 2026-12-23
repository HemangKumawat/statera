//! History-bootstrapped Calm Mail sender discovery, idempotent Screener re-triage,
//! inline `cid:` media storage, and per-sender remote-image privacy preferences (`Phase 29`).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::calm_mail::{
    CalmWorkflowFlag, MailBucket, SenderRule, detect_email_heuristic_signals, is_reply_thread_email,
    is_same_org_colleague, is_trusted_booking_platform, normalize_sender_key, route_incoming,
};

use crate::calm_mail_store::{CalmMailStateRow, bump_mail_rev_tx};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

const MAX_INLINE_MEDIA_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalmRetriageOutcome {
    pub bootstrapped_rules: u64,
    pub promoted_imbox: u64,
    pub filtered_probable_spam: u64,
    pub total_moved: u64,
    pub mail_rev: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineMediaRow {
    pub content_id: String,
    pub content_type: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

/// Extract the company's own configured mailbox address (for same-domain colleague bootstrapping).
pub fn company_own_mailbox_email(db: &StateraDb, company_id: CompanyId) -> String {
    if let Ok(Some(smtp)) = db.get_transport_config(company_id, "smtp") {
        if !smtp.from_address.trim().is_empty() {
            return smtp.from_address.trim().to_ascii_lowercase();
        }
        if !smtp.username.trim().is_empty() && smtp.username.contains('@') {
            return smtp.username.trim().to_ascii_lowercase();
        }
    }
    if let Ok(Some(imap)) = db.get_transport_config(company_id, "imap") {
        if !imap.from_address.trim().is_empty() {
            return imap.from_address.trim().to_ascii_lowercase();
        }
        if !imap.username.trim().is_empty() && imap.username.contains('@') {
            return imap.username.trim().to_ascii_lowercase();
        }
    }
    if let Ok(comp) = db.get_company(company_id)
        && !comp.email.trim().is_empty()
    {
        return comp.email.trim().to_ascii_lowercase();
    }
    String::new()
}

/// Returns `true` when an IMAP folder name represents a server-side Spam/Junk bucket.
#[must_use]
pub fn is_spam_folder_name(folder: &str) -> bool {
    let low = folder.trim().to_ascii_lowercase();
    low.contains("spam") || low.contains("junk") || low == "bulk" || low.ends_with("/bulk")
}

/// Extract `[Subject]` prefix from legacy stored body if `subject` column is empty.
pub(crate) fn effective_subject_and_body<'a>(subject: &'a str, body: &'a str) -> (&'a str, &'a str) {
    if !subject.trim().is_empty() {
        return (subject.trim(), body);
    }
    if let Some(rest) = body.strip_prefix('[')
        && let Some((subj, tail)) = rest.split_once("] ")
        && subj.len() <= 240
    {
        return (subj.trim(), tail);
    }
    ("", body)
}

impl StateraDb {
    /// Save an inline `cid:` image extracted from an inbound HTML email (`'self'` CSP safe).
    pub fn save_inbox_inline_media(
        &mut self,
        company_id: CompanyId,
        message_id: u64,
        content_id: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> Result<(), StoreError> {
        let cid_clean = content_id.trim().trim_matches(['<', '>']);
        let ct_clean = content_type.trim().to_ascii_lowercase();
        if cid_clean.is_empty() || bytes.is_empty() || bytes.len() > MAX_INLINE_MEDIA_BYTES
            || !ct_clean.starts_with("image/") || ct_clean.contains("svg")
        {
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        self.conn_mut().execute(
            "INSERT OR IGNORE INTO crm_inbox_inline_media
             (company_id, message_id, content_id, content_type, bytes, created_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6
             WHERE EXISTS(SELECT 1 FROM crm_inbox_messages WHERE id = ?2 AND company_id = ?1)",
            params![to_i64(company_id)?, to_i64(message_id)?, cid_clean, ct_clean, bytes, now],
        )?;
        Ok(())
    }

    /// Fetch a company-scoped inline `cid:` image for `GET /api/v3/inbox/messages/{id}/cid/{cid}`.
    pub fn get_inbox_inline_media(
        &self,
        company_id: CompanyId,
        message_id: u64,
        content_id: &str,
    ) -> Result<Option<InlineMediaRow>, StoreError> {
        let cid_clean = content_id.trim().trim_matches(['<', '>']);
        let row = self
            .conn_ref()
            .query_row(
                "SELECT content_id, content_type, bytes
                 FROM crm_inbox_inline_media
                 WHERE company_id = ?1 AND message_id = ?2 AND LOWER(content_id) = LOWER(?3)",
                params![to_i64(company_id)?, to_i64(message_id)?, cid_clean],
                |r| {
                    Ok(InlineMediaRow {
                        content_id: r.get(0)?,
                        content_type: r.get(1)?,
                        bytes: r.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Persist per-sender privacy preference for proxied remote images.
    pub fn set_calm_mail_image_pref(
        &mut self,
        company_id: CompanyId,
        sender_key: &str,
        allow_remote_images: bool,
    ) -> Result<(), StoreError> {
        let key = sender_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err(StoreError::Forbidden("sender_key cannot be empty".into()));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO calm_mail_image_prefs (company_id, sender_key, allow_remote_images, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, sender_key)
             DO UPDATE SET allow_remote_images = excluded.allow_remote_images, updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                key,
                i64::from(allow_remote_images),
                now
            ],
        )?;
        Ok(())
    }

    /// List senders allowed to auto-load proxied remote images for this company.
    pub fn list_calm_mail_image_allowed_senders(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<String>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT sender_key FROM calm_mail_image_prefs
             WHERE company_id = ?1 AND allow_remote_images = 1
             ORDER BY sender_key ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Bootstrap `AllowImbox` sender rules from real historical relationships (IMAP Sent recipients,
    /// local outbound replies, same-domain business colleagues, existing booked/dealt CRM contacts,
    /// and trusted booking platforms) — NEVER overriding explicit human rules — and re-triage
    /// messages currently stuck in `screener` into `imbox` or visible `probable_spam`.
    pub fn retriage_screener_from_history(
        &mut self,
        company_id: CompanyId,
        own_email: &str,
        extra_known_emails: &[String],
    ) -> Result<CalmRetriageOutcome, StoreError> {
        self.retriage_screener_from_history_with_vault(company_id, own_email, extra_known_emails, None)
    }

    pub fn retriage_screener_from_history_with_vault(
        &mut self,
        company_id: CompanyId,
        own_email: &str,
        extra_known_emails: &[String],
        vault_root: Option<&std::path::Path>,
    ) -> Result<CalmRetriageOutcome, StoreError> {
        struct ScreenerRow {
            mid: i64, ct: i64, key: String, subj: String, body: String,
            in_reply_to: String, imap_folder: String, spam_hdr: i64, created_at: String,
        }
        let cid = to_i64(company_id)?;
        let own = if own_email.trim().is_empty() {
            company_own_mailbox_email(self, company_id)
        } else {
            own_email.trim().to_ascii_lowercase()
        };

        // 1. Collect known correspondent emails from history (zero writes yet).
        let mut known_imbox: BTreeSet<String> = BTreeSet::new();
        for addr in extra_known_emails {
            let norm = addr.trim().to_ascii_lowercase();
            if norm.contains('@') && norm != own {
                known_imbox.insert(norm);
            }
        }
        {
            // Local outbound messages & contacts with real bookings or CRM deals
            let queries = [
                "SELECT DISTINCT LOWER(TRIM(c.email_lower)) FROM crm_inbox_messages m
                 JOIN crm_contacts c ON c.id = m.contact_id
                 WHERE m.company_id = ?1 AND m.direction = 'outbound'
                   AND m.message_type NOT IN ('email_forward', 'safe_draft_forward', 'safe_draft')
                   AND c.email_lower LIKE '%@%'",
                "SELECT DISTINCT LOWER(TRIM(c.email_lower)) FROM banquet_bookings b
                 JOIN crm_contacts c ON c.id = b.contact_id
                 WHERE b.company_id = ?1 AND c.email_lower LIKE '%@%'",
                "SELECT DISTINCT LOWER(TRIM(c.email_lower)) FROM crm_opportunities o
                 JOIN crm_contacts c ON c.id = o.contact_id
                 WHERE o.company_id = ?1 AND c.email_lower LIKE '%@%'",
                "SELECT DISTINCT LOWER(TRIM(email_lower)) FROM crm_contacts
                 WHERE company_id = ?1 AND email_lower LIKE '%@%'",
            ];
            for (idx, sql) in queries.iter().enumerate() {
                let mut stmt = self.conn_ref().prepare(sql)?;
                let rows = stmt
                    .query_map(params![cid], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                for email in rows {
                    if email.is_empty() || email == own {
                        continue;
                    }
                    if idx < 3
                        || is_same_org_colleague(&email, &own)
                        || is_trusted_booking_platform(&email)
                    {
                        known_imbox.insert(email);
                    }
                }
            }
        }

        // 2. Load messages currently sitting in `screener` for re-evaluation.
        let screener_rows: Vec<ScreenerRow> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT s.message_id, s.contact_id, s.sender_key,
                        COALESCE(m.subject, ''), COALESCE(m.body, ''),
                        COALESCE(m.in_reply_to, ''), COALESCE(m.imap_folder, 'INBOX'),
                        COALESCE(m.spam_headers_flagged, 0), COALESCE(m.created_at, '')
                 FROM calm_mail_message_state s
                 JOIN crm_inbox_messages m ON m.id = s.message_id
                 WHERE s.company_id = ?1 AND s.bucket = 'screener'",
            )?;
            stmt.query_map(params![cid], |r| {
                Ok(ScreenerRow {
                    mid: r.get(0)?, ct: r.get(1)?, key: r.get(2)?, subj: r.get(3)?,
                    body: r.get(4)?, in_reply_to: r.get(5)?, imap_folder: r.get(6)?,
                    spam_hdr: r.get(7)?, created_at: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
        };

        let now = Utc::now().to_rfc3339();
        self.run_atomic_tx("retriage_screener_from_history", |db| {
            let mut bootstrapped_rules = 0_u64;
            for email in &known_imbox {
                let n = db.conn_ref().execute(
                    "INSERT OR IGNORE INTO calm_mail_sender_rules
                     (company_id, sender_key, rule, decided_by, updated_at)
                     VALUES (?1, ?2, 'allow_imbox', 'history_bootstrap', ?3)",
                    params![cid, email, now],
                )?;
                bootstrapped_rules += u64::try_from(n).unwrap_or(0);
            }
            let (mut promoted_imbox, mut filtered_probable_spam, mut total_moved) = (0_u64, 0_u64, 0_u64);
            let mut paper_trail_archive: Vec<(u64, String, String, String)> = Vec::new();
            for row in screener_rows {
                let key = normalize_sender_key(&row.key, to_u64(row.ct)?);
                let existing_rule: Option<String> = db.conn_ref().query_row(
                    "SELECT rule FROM calm_mail_sender_rules WHERE company_id = ?1 AND sender_key = ?2",
                    params![cid, key], |r| r.get(0),
                ).optional()?;
                let mut rule = existing_rule.as_deref().map_or(SenderRule::Unscreened, SenderRule::parse);
                let (eff_subj, eff_body) = effective_subject_and_body(&row.subj, &row.body);
                let from_spam = is_spam_folder_name(&row.imap_folder);
                let signals = detect_email_heuristic_signals(&key, eff_subj, eff_body, row.spam_hdr != 0, from_spam);
                if rule == SenderRule::Unscreened && !signals.looks_like_cold_pitch && !from_spam
                    && is_reply_thread_email(eff_subj, &row.in_reply_to)
                    && has_verified_outbound_correspondence_tx(db.conn_ref(), cid, row.ct, &row.in_reply_to)
                {
                    let inserted = db.conn_ref().execute(
                        "INSERT OR IGNORE INTO calm_mail_sender_rules (company_id, sender_key, rule, decided_by, updated_at) VALUES (?1, ?2, 'allow_imbox', 'history_reply_thread', ?3)",
                        params![cid, key, now],
                    )?;
                    bootstrapped_rules += u64::try_from(inserted).unwrap_or(0);
                    rule = SenderRule::AllowImbox;
                }
                let target = if from_spam && rule == SenderRule::Unscreened { MailBucket::ProbableSpam } else { route_incoming(rule, signals) };
                if target != MailBucket::Screener {
                    let changed = db.conn_ref().execute(
                        "UPDATE calm_mail_message_state SET bucket = ?3, updated_at = ?4 WHERE company_id = ?1 AND message_id = ?2",
                        params![cid, row.mid, target.as_str(), now],
                    )?;
                    if changed > 0 {
                        total_moved += 1;
                        match target {
                            MailBucket::Imbox => promoted_imbox += 1,
                            MailBucket::ProbableSpam => filtered_probable_spam += 1,
                            MailBucket::PaperTrail => paper_trail_archive.push((to_u64(row.mid)?, key, row.body, row.created_at)),
                            _ => {}
                        }
                    }
                }
            }
            for (mid_u, skey, body, created_at) in paper_trail_archive {
                db.archive_single_paper_trail_msg(company_id, mid_u, &skey, &body, &created_at, vault_root)?;
            }
            let cur_rev = db.conn_ref()
                .query_row("SELECT COALESCE((SELECT rev FROM calm_mail_sync_rev WHERE company_id = ?1), 0)", params![cid], |r| r.get::<_, i64>(0))?
                .max(0);
            let cur_rev_u = to_u64(cur_rev)?;
            let mail_rev = if total_moved > 0 || bootstrapped_rules > 0 || cur_rev_u == 0 {
                bump_mail_rev_tx(db.conn_ref(), company_id, &now)?
            } else { cur_rev_u };
            Ok(CalmRetriageOutcome { bootstrapped_rules, promoted_imbox, filtered_probable_spam, total_moved, mail_rev })
        })
    }
}

/// True only when the company has actual prior outbound correspondence with `contact_id`
/// or an outbound message matching `in_reply_to`, preventing spoofed `Re:`/`In-Reply-To:`
/// headers from poisoning `allow_imbox`.
pub(crate) fn has_verified_outbound_correspondence_tx(
    tx: &Connection,
    cid: i64,
    contact_id: i64,
    in_reply_to: &str,
) -> bool {
    let has_outbound_contact: i64 = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM crm_inbox_messages
             WHERE company_id = ?1 AND contact_id = ?2 AND direction = 'outbound'
               AND message_type NOT IN ('email_forward', 'safe_draft_forward', 'safe_draft'))",
            params![cid, contact_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if has_outbound_contact != 0 {
        return true;
    }
    let clean_ref = in_reply_to.trim().trim_matches(['<', '>']);
    if clean_ref.is_empty() {
        return false;
    }
    let msg_prefixed = format!("msg:{clean_ref}");
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM crm_inbox_messages
         WHERE company_id = ?1 AND contact_id = ?4 AND direction = 'outbound'
           AND message_type NOT IN ('email_forward', 'safe_draft_forward', 'safe_draft')
           AND (external_ref = ?2 OR external_ref = ?3))",
        params![cid, clean_ref, msg_prefixed, contact_id],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0) != 0
}

impl StateraDb {
    /// Indexed O(1) lookup of Calm Mail state for a single message.
    pub fn get_calm_mail_state(
        &self,
        company_id: CompanyId,
        message_id: u64,
    ) -> Result<Option<CalmMailStateRow>, StoreError> {
        let row: Option<(i64, String, String, String, String, i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT contact_id, sender_key, bucket, workflow_flag, bubble_up_at, gobd_preserved, updated_at
                 FROM calm_mail_message_state WHERE company_id = ?1 AND message_id = ?2",
                params![to_i64(company_id)?, to_i64(message_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        match row {
            Some((ct, sender_key, b_raw, wf_raw, bubble_up_at, gobd, updated_at)) => Ok(Some(CalmMailStateRow {
                message_id, company_id, contact_id: to_u64(ct)?, sender_key,
                bucket: MailBucket::parse(&b_raw), workflow_flag: CalmWorkflowFlag::parse(&wf_raw),
                bubble_up_at, gobd_preserved: gobd != 0, updated_at,
            })),
            None => Ok(None),
        }
    }

    pub(crate) fn backfill_unclassified_inbox_messages_with_vault(
        &mut self,
        company_id: CompanyId,
        vault_root: Option<&std::path::Path>,
    ) -> Result<(), StoreError> {
        struct MissingMsg {
            mid: i64, ct: i64, email: String, subject: String, body: String,
            direction: String, in_reply_to: String, imap_folder: String, spam_hdr: i64, created_at: String,
        }
        let cid = to_i64(company_id)?;
        let own = company_own_mailbox_email(self, company_id);
        let missing: Vec<MissingMsg> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT m.id, m.contact_id, COALESCE(c.email_lower, ''),
                        COALESCE(m.subject, ''), m.body, m.direction,
                        COALESCE(m.in_reply_to, ''), COALESCE(m.imap_folder, 'INBOX'),
                        COALESCE(m.spam_headers_flagged, 0), COALESCE(m.created_at, '')
                 FROM crm_inbox_messages m
                 LEFT JOIN crm_contacts c ON c.id = m.contact_id
                 LEFT JOIN calm_mail_message_state s ON s.message_id = m.id
                 WHERE m.company_id = ?1 AND s.message_id IS NULL
                 ORDER BY m.id ASC",
            )?;
            let rows = stmt.query_map(params![cid], |r| {
                Ok(MissingMsg {
                    mid: r.get(0)?, ct: r.get(1)?, email: r.get(2)?, subject: r.get(3)?,
                    body: r.get(4)?, direction: r.get(5)?, in_reply_to: r.get(6)?,
                    imap_folder: r.get(7)?, spam_hdr: r.get(8)?, created_at: r.get(9)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if missing.is_empty() { return Ok(()); }
        let now = Utc::now().to_rfc3339();
        self.run_atomic_tx("backfill_unclassified_inbox", |db| {
            for m in missing {
                let (message_id, contact_id) = (to_u64(m.mid)?, to_u64(m.ct)?);
                if m.direction == "outbound" {
                    let sender_key = normalize_sender_key(&m.email, contact_id);
                    db.conn_ref().execute(
                        "INSERT OR IGNORE INTO calm_mail_message_state
                         (message_id, company_id, contact_id, sender_key, bucket, workflow_flag, bubble_up_at, gobd_preserved, updated_at)
                         VALUES (?1, ?2, ?3, ?4, 'imbox', 'none', '', 1, ?5)",
                        params![m.mid, cid, m.ct, sender_key, now],
                    )?;
                } else {
                    let (bucket, _) = crate::calm_mail_store::classify_inbound_rich_tx(
                        db.conn_ref(), company_id, contact_id, message_id, &m.email, &m.subject, &m.body,
                        &m.in_reply_to, m.spam_hdr != 0, is_spam_folder_name(&m.imap_folder), &own, &now,
                    )?;
                    if bucket == MailBucket::PaperTrail {
                        let skey = normalize_sender_key(&m.email, contact_id);
                        db.archive_single_paper_trail_msg(company_id, message_id, &skey, &m.body, &m.created_at, vault_root)?;
                    }
                }
            }
            Ok(())
        })
    }
}

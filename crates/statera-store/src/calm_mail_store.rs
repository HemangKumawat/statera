//! Persistent non-destructive HEY-style Calm Mail store & multi-machine sync revisioning.

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::calm_mail::{
    CalmWorkflowFlag, MailBucket, SenderRule, detect_email_heuristic_signals,
    is_reply_thread_email, is_same_org_colleague, is_trusted_booking_platform,
    normalize_sender_key, route_incoming,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

/// Per-message Calm Mail state returned to the UI and synced across machines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalmMailStateRow {
    pub message_id: u64,
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub sender_key: String,
    pub bucket: MailBucket,
    pub workflow_flag: CalmWorkflowFlag,
    pub bubble_up_at: String,
    pub gobd_preserved: bool,
    pub updated_at: String,
}

/// Persistent sender rule (Screener allow-list or explicit human Block -> Spam).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalmSenderRuleRow {
    pub company_id: CompanyId,
    pub sender_key: String,
    pub rule: SenderRule,
    pub decided_by: String,
    pub updated_at: String,
}

/// Per-bucket & workflow counts for instant badge rendering across machines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalmMailCounts {
    pub screener: u64,
    pub imbox: u64,
    pub the_feed: u64,
    pub paper_trail: u64,
    pub probable_spam: u64,
    pub spam: u64,
    pub reply_later: u64,
    pub set_aside: u64,
    pub bubble_up: u64,
}

/// Full company-scoped Calm Mail snapshot including monotonic `mail_rev`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalmMailSummary {
    pub mail_rev: u64,
    pub counts: CalmMailCounts,
    pub states: Vec<CalmMailStateRow>,
    pub sender_rules: Vec<CalmSenderRuleRow>,
}

/// Outcome of a human screen / block / unblock action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalmRuleUpdateResult {
    pub sender_key: String,
    pub rule: SenderRule,
    pub target_bucket: MailBucket,
    pub moved_existing_count: u64,
    pub mail_rev: u64,
}

pub(crate) fn bump_mail_rev_tx(
    tx: &Connection,
    company_id: CompanyId,
    now: &str,
) -> Result<u64, StoreError> {
    let cid = to_i64(company_id)?;
    tx.execute(
        "INSERT INTO calm_mail_sync_rev (company_id, rev, updated_at)
         VALUES (?1, 1, ?2)
         ON CONFLICT(company_id) DO UPDATE SET rev = rev + 1, updated_at = excluded.updated_at",
        params![cid, now],
    )?;
    let rev: i64 = tx.query_row(
        "SELECT rev FROM calm_mail_sync_rev WHERE company_id = ?1",
        params![cid],
        |r| r.get(0),
    )?;
    to_u64(rev)
}

/// Rich inbound classifier honoring existing sender rules, same-domain business colleagues,
/// trusted hospitality booking platforms, active `Re:`/`In-Reply-To` reply threads,
/// server spam headers, and IMAP Spam/Junk folders (`Phase 29`).
#[expect(clippy::too_many_arguments, reason = "transaction-scoped Calm Mail classifier")]
pub(crate) fn classify_inbound_rich_tx(
    tx: &Connection,
    company_id: CompanyId,
    contact_id: u64,
    message_id: u64,
    sender_email: &str,
    subject: &str,
    body: &str,
    in_reply_to: &str,
    spam_headers_flagged: bool,
    from_spam_folder: bool,
    own_mailbox_email: &str,
    now: &str,
) -> Result<(MailBucket, u64), StoreError> {
    let cid = to_i64(company_id)?;
    let sender_key = normalize_sender_key(sender_email, contact_id);
    let existing_rule: Option<String> = tx
        .query_row(
            "SELECT rule FROM calm_mail_sender_rules WHERE company_id = ?1 AND sender_key = ?2",
            params![cid, sender_key],
            |r| r.get(0),
        )
        .optional()?;
    let mut rule = existing_rule
        .as_deref()
        .map_or(SenderRule::Unscreened, SenderRule::parse);
    let (eff_subj, eff_body) = crate::calm_mail_history::effective_subject_and_body(subject, body);
    let signals = detect_email_heuristic_signals(
        sender_email,
        eff_subj,
        eff_body,
        spam_headers_flagged,
        from_spam_folder,
    );
    if rule == SenderRule::Unscreened && !signals.looks_like_cold_pitch && !from_spam_folder {
        let verified_reply = is_reply_thread_email(eff_subj, in_reply_to)
            && crate::calm_mail_history::has_verified_outbound_correspondence_tx(
                tx, cid, to_i64(contact_id)?, in_reply_to,
            );
        let auto_known = is_same_org_colleague(sender_email, own_mailbox_email)
            || is_trusted_booking_platform(sender_email)
            || verified_reply;
        if auto_known {
            tx.execute(
                "INSERT OR IGNORE INTO calm_mail_sender_rules
                 (company_id, sender_key, rule, decided_by, updated_at)
                 VALUES (?1, ?2, 'allow_imbox', 'history_bootstrap', ?3)",
                params![cid, sender_key, now],
            )?;
            rule = SenderRule::AllowImbox;
        }
    }
    let bucket = route_incoming(rule, signals);

    tx.execute(
        "INSERT OR REPLACE INTO calm_mail_message_state
         (message_id, company_id, contact_id, sender_key, bucket, workflow_flag, bubble_up_at, gobd_preserved, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'none', '', 1, ?6)",
        params![to_i64(message_id)?, cid, to_i64(contact_id)?, sender_key, bucket.as_str(), now],
    )?;
    let rev = bump_mail_rev_tx(tx, company_id, now)?;
    Ok((bucket, rev))
}

/// Records an outbound reply cleanly in `Imbox`, auto-allows future replies from the
/// recipient into `Imbox` (without overriding explicit blocks), and advances `mail_rev`.
pub(crate) fn record_outbound_tx(
    tx: &Connection,
    company_id: CompanyId,
    contact_id: u64,
    message_id: u64,
    sender_email: &str,
    now: &str,
) -> Result<u64, StoreError> {
    let cid = to_i64(company_id)?;
    let sender_key = normalize_sender_key(sender_email, contact_id);
    tx.execute(
        "INSERT OR IGNORE INTO calm_mail_sender_rules
         (company_id, sender_key, rule, decided_by, updated_at)
         VALUES (?1, ?2, 'allow_imbox', 'outbound_reply', ?3)",
        params![cid, sender_key, now],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO calm_mail_message_state
         (message_id, company_id, contact_id, sender_key, bucket, workflow_flag, bubble_up_at, gobd_preserved, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'imbox', 'none', '', 1, ?5)",
        params![to_i64(message_id)?, cid, to_i64(contact_id)?, sender_key, now],
    )?;
    bump_mail_rev_tx(tx, company_id, now)
}

impl StateraDb {
    /// Fast-path read-only summary when all inbox messages are already classified and history
    /// bootstrap isn't needed (zero write lock).
    pub fn calm_mail_summary_readonly(
        &self,
        company_id: CompanyId,
    ) -> Result<Option<CalmMailSummary>, StoreError> {
        let cid = to_i64(company_id)?;
        let missing: i64 = self.conn_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM crm_inbox_messages m LEFT JOIN calm_mail_message_state s
             ON s.message_id = m.id WHERE m.company_id = ?1 AND s.message_id IS NULL)",
            params![cid],
            |r| r.get(0),
        )?;
        if missing != 0 {
            return Ok(None);
        }
        let summary = self.read_calm_mail_summary(company_id)?;
        // Upgrade rescue: if an existing DB has messages stuck in Screener with 0 Imbox and zero
        // history_bootstrap rules yet, trigger the write path once to graduate known correspondents
        // & filter obvious DE/EN phishing into ProbableSpam automatically.
        let has_bootstrap = summary
            .sender_rules
            .iter()
            .any(|r| r.decided_by.starts_with("history_"));
        if summary.mail_rev == 0 && summary.counts.screener > 0 && summary.counts.imbox == 0 && !has_bootstrap {
            return Ok(None);
        }
        Ok(Some(summary))
    }

    /// Ensures any pre-existing `crm_inbox_messages` rows have non-destructive
    /// Calm Mail states populated (and runs one-time history rescue when upgrading an older DB),
    /// then returns the full company summary.
    pub fn calm_mail_summary(&mut self, company_id: CompanyId) -> Result<CalmMailSummary, StoreError> {
        self.calm_mail_summary_with_vault(company_id, None)
    }

    pub fn calm_mail_summary_with_vault(
        &mut self,
        company_id: CompanyId,
        vault_root: Option<&std::path::Path>,
    ) -> Result<CalmMailSummary, StoreError> {
        self.backfill_unclassified_inbox_messages_with_vault(company_id, vault_root)?;
        let pre = self.read_calm_mail_summary(company_id)?;
        let has_bootstrap = pre
            .sender_rules
            .iter()
            .any(|r| r.decided_by.starts_with("history_"));
        if pre.mail_rev == 0 && pre.counts.screener > 0 && pre.counts.imbox == 0 && !has_bootstrap {
            let _ = self.retriage_screener_from_history_with_vault(company_id, "", &[], vault_root)?;
            return self.read_calm_mail_summary(company_id);
        }
        Ok(pre)
    }

    fn read_calm_mail_summary(&self, company_id: CompanyId) -> Result<CalmMailSummary, StoreError> {
        let cid = to_i64(company_id)?;
        let rev_raw: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT rev FROM calm_mail_sync_rev WHERE company_id = ?1",
                params![cid],
                |r| r.get(0),
            )
            .optional()?;
        let mail_rev = rev_raw.map(to_u64).transpose()?.unwrap_or(0);

        let mut counts = CalmMailCounts::default();
        {
            let mut c_stmt = self.conn_ref().prepare(
                "SELECT bucket, workflow_flag, COUNT(*)
                 FROM calm_mail_message_state
                 WHERE company_id = ?1
                 GROUP BY bucket, workflow_flag",
            )?;
            for row in c_stmt.query_map(params![cid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
            })? {
                let (b_raw, wf_raw, n_i64) = row?;
                let n = to_u64(n_i64)?;
                match MailBucket::parse(&b_raw) {
                    MailBucket::Screener => counts.screener += n,
                    MailBucket::Imbox => counts.imbox += n,
                    MailBucket::TheFeed => counts.the_feed += n,
                    MailBucket::PaperTrail => counts.paper_trail += n,
                    MailBucket::ProbableSpam => counts.probable_spam += n,
                    MailBucket::Spam => counts.spam += n,
                }
                match CalmWorkflowFlag::parse(&wf_raw) {
                    CalmWorkflowFlag::ReplyLater => counts.reply_later += n,
                    CalmWorkflowFlag::SetAside => counts.set_aside += n,
                    CalmWorkflowFlag::BubbleUp => counts.bubble_up += n,
                    CalmWorkflowFlag::None => {}
                }
            }
        }
        let mut stmt = self.conn_ref().prepare(
            "SELECT message_id, contact_id, sender_key, bucket, workflow_flag, bubble_up_at, gobd_preserved, updated_at
             FROM calm_mail_message_state
             WHERE company_id = ?1
             ORDER BY message_id DESC
             LIMIT 500",
        )?;
        let rows = stmt.query_map(params![cid], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?, r.get::<_, String>(7)?))
        })?;
        let mut states = Vec::new();
        for item in rows {
            let (mid, ct, sender_key, b_raw, wf_raw, bubble_up_at, gobd, updated_at) = item?;
            states.push(CalmMailStateRow {
                message_id: to_u64(mid)?, company_id, contact_id: to_u64(ct)?, sender_key,
                bucket: MailBucket::parse(&b_raw), workflow_flag: CalmWorkflowFlag::parse(&wf_raw),
                bubble_up_at, gobd_preserved: gobd != 0, updated_at,
            });
        }
        let mut r_stmt = self.conn_ref().prepare(
            "SELECT sender_key, rule, decided_by, updated_at FROM calm_mail_sender_rules WHERE company_id = ?1 ORDER BY updated_at DESC",
        )?;
        let mut sender_rules = Vec::new();
        for item in r_stmt.query_map(params![cid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))? {
            let (sender_key, rule_raw, decided_by, updated_at) = item?;
            sender_rules.push(CalmSenderRuleRow { company_id, sender_key, rule: SenderRule::parse(&rule_raw), decided_by, updated_at });
        }
        Ok(CalmMailSummary { mail_rev, counts, states, sender_rules })
    }

    pub fn calm_mail_screen_sender(&mut self, company_id: CompanyId, sender_key: &str, target_bucket: MailBucket, actor_email: &str) -> Result<CalmRuleUpdateResult, StoreError> {
        self.calm_mail_screen_sender_with_vault(company_id, sender_key, target_bucket, actor_email, None)
    }

    pub fn calm_mail_screen_sender_with_vault(&mut self, company_id: CompanyId, sender_key: &str, target_bucket: MailBucket, actor_email: &str, vault_root: Option<&std::path::Path>) -> Result<CalmRuleUpdateResult, StoreError> {
        let key = sender_key.trim().to_ascii_lowercase();
        if key.is_empty() { return Err(StoreError::Forbidden("sender_key cannot be empty".into())); }
        let effective_bucket = match target_bucket { MailBucket::TheFeed => MailBucket::TheFeed, MailBucket::PaperTrail => MailBucket::PaperTrail, _ => MailBucket::Imbox };
        let rule = SenderRule::from_screen_bucket(effective_bucket);
        self.run_atomic_tx("calm_mail_screen_sender", |db| {
            let res = db.apply_sender_rule_transition(company_id, &key, rule, effective_bucket, actor_email, "screen")?;
            if effective_bucket == MailBucket::PaperTrail { db.archive_paper_trail_to_gobd_vault(company_id, &key, vault_root)?; }
            Ok(res)
        })
    }

    pub(crate) fn archive_single_paper_trail_msg(&mut self, company_id: CompanyId, mid: u64, sender_key: &str, body: &str, created_at: &str, vault_root: Option<&std::path::Path>) -> Result<(), StoreError> {
        let raw = format!("Calm Mail Paper Trail #{mid}\nFrom: {sender_key}\nDate: {created_at}\n\n{body}");
        let req = crate::slice8::DocIngestRequest { original_filename: format!("paper-trail-msg-{mid}.txt"), raw_bytes: raw.clone().into_bytes(), text_override: Some(raw), hint: None, classifier_source: "calm_mail_paper_trail".to_owned() };
        let _ = self.ingest_and_autosort_document(company_id, vault_root, &req)?;
        Ok(())
    }

    pub(crate) fn archive_paper_trail_to_gobd_vault(&mut self, company_id: CompanyId, sender_key: &str, vault_root: Option<&std::path::Path>) -> Result<usize, StoreError> {
        let cid = to_i64(company_id)?;
        let rows: Vec<(i64, String, String)> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT m.id, m.body, m.created_at FROM crm_inbox_messages m JOIN calm_mail_message_state s ON s.message_id = m.id WHERE s.company_id = ?1 AND s.sender_key = ?2 AND s.bucket = 'paper_trail'",
            )?;
            stmt.query_map(params![cid, sender_key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?
        };
        let mut filed = 0_usize;
        for (mid, body, created_at) in rows {
            self.archive_single_paper_trail_msg(company_id, to_u64(mid)?, sender_key, &body, &created_at, vault_root)?;
            filed += 1;
        }
        Ok(filed)
    }

    pub fn calm_mail_set_sender_block(&mut self, company_id: CompanyId, sender_key: &str, blocked: bool, unblock_bucket: MailBucket, actor_email: &str) -> Result<CalmRuleUpdateResult, StoreError> {
        self.calm_mail_set_sender_block_with_vault(company_id, sender_key, blocked, unblock_bucket, actor_email, None)
    }

    pub fn calm_mail_set_sender_block_with_vault(&mut self, company_id: CompanyId, sender_key: &str, blocked: bool, unblock_bucket: MailBucket, actor_email: &str, vault_root: Option<&std::path::Path>) -> Result<CalmRuleUpdateResult, StoreError> {
        let key = sender_key.trim().to_ascii_lowercase();
        if key.is_empty() { return Err(StoreError::Forbidden("sender_key cannot be empty".into())); }
        if actor_email.trim().is_empty() { return Err(StoreError::Forbidden("explicit authenticated human actor required to block/unblock sender".into())); }
        self.run_atomic_tx("calm_mail_set_sender_block", |db| {
            if blocked {
                db.apply_sender_rule_transition(company_id, &key, SenderRule::HumanBlockedSpam, MailBucket::Spam, actor_email, "human_block")
            } else {
                let dest = match unblock_bucket { MailBucket::TheFeed => MailBucket::TheFeed, MailBucket::PaperTrail => MailBucket::PaperTrail, _ => MailBucket::Imbox };
                let res = db.apply_sender_rule_transition(company_id, &key, SenderRule::from_screen_bucket(dest), dest, actor_email, "human_unblock")?;
                if dest == MailBucket::PaperTrail { db.archive_paper_trail_to_gobd_vault(company_id, &key, vault_root)?; }
                Ok(res)
            }
        })
    }

    /// Updates a HEY workflow stack flag (`reply_later`, `set_aside`, `bubble_up`, `none`)
    /// on a specific message and advances `mail_rev` for instant multi-machine sync.
    pub fn calm_mail_set_workflow(
        &mut self,
        company_id: CompanyId,
        message_id: u64,
        flag: CalmWorkflowFlag,
        bubble_up_at: &str,
        actor_email: &str,
    ) -> Result<u64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        let changed = tx.execute(
            "UPDATE calm_mail_message_state
             SET workflow_flag = ?3, bubble_up_at = ?4, updated_at = ?5
             WHERE company_id = ?1 AND message_id = ?2",
            params![
                to_i64(company_id)?,
                to_i64(message_id)?,
                flag.as_str(),
                bubble_up_at.trim(),
                now
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!(
                "calm_mail message #{message_id}"
            )));
        }
        let rev = bump_mail_rev_tx(&tx, company_id, &now)?;
        let audit = format!(
            "calm_mail.workflow|msg={message_id}|flag={}|actor={}|rev={rev}",
            flag.as_str(),
            actor_email.trim()
        );
        signer.append_tx_company(&tx, company_id, "calm_mail.workflow", audit.as_bytes())?;
        tx.commit()?;
        Ok(rev)
    }

    fn apply_sender_rule_transition(
        &mut self,
        company_id: CompanyId,
        sender_key: &str,
        rule: SenderRule,
        target_bucket: MailBucket,
        actor_email: &str,
        action_label: &str,
    ) -> Result<CalmRuleUpdateResult, StoreError> {
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let cid = to_i64(company_id)?;
        let tx = self.conn_mut().savepoint()?;

        tx.execute(
            "INSERT INTO calm_mail_sender_rules (company_id, sender_key, rule, decided_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(company_id, sender_key)
             DO UPDATE SET rule = excluded.rule, decided_by = excluded.decided_by, updated_at = excluded.updated_at",
            params![cid, sender_key, rule.as_str(), actor_email.trim(), now],
        )?;

        let moved = tx.execute(
            "UPDATE calm_mail_message_state
             SET bucket = ?3, updated_at = ?4
             WHERE company_id = ?1 AND sender_key = ?2",
            params![cid, sender_key, target_bucket.as_str(), now],
        )?;

        let mail_rev = bump_mail_rev_tx(&tx, company_id, &now)?;
        let audit = format!(
            "calm_mail.{action_label}|sender={sender_key}|rule={}|bucket={}|moved={moved}|actor={}|rev={mail_rev}",
            rule.as_str(),
            target_bucket.as_str(),
            actor_email.trim()
        );
        signer.append_tx_company(&tx, company_id, "calm_mail.rule", audit.as_bytes())?;
        tx.commit()?;

        Ok(CalmRuleUpdateResult {
            sender_key: sender_key.to_owned(),
            rule,
            target_bucket,
            moved_existing_count: u64::try_from(moved).unwrap_or(0),
            mail_rev,
        })
    }
}

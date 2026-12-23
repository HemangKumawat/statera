//! 6-channel omnichannel inbox and Meta Lead Ads / GBP Review ingestion.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::attribution::{AttributionTouch, SixChannel, can_send_inbox_reply};
use statera_core::growth::{Channel, ConsentBasis};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice6::NewOpportunity;
use crate::slice7::{
    InboundEmailMeta, InboxMessageRow, InboxReplyResult, MetaLeadFormPayload, MetaLeadIngestResult,
    OutboundReplyMeta,
};

impl StateraDb {
    /// Ingest an inbound omnichannel message (`Email`, `SMS`, `Call`, `WhatsApp`, `FB`/`IG`, `GMB`/`Review`).
    pub fn ingest_inbox_message(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
        external_ref: &str,
    ) -> Result<InboxMessageRow, StoreError> {
        self.ingest_inbox_email_rich(
            company_id,
            contact_id,
            channel,
            message_type,
            body,
            external_ref,
            &InboundEmailMeta::default(),
        )
    }

    /// Ingest an inbound message with full RFC 5322 email headers, sanitized HTML, thread key,
    /// IMAP source folder, and server spam-header hints (`Phase 29`).
    #[expect(clippy::too_many_arguments, reason = "rich inbound email persistence")]
    pub fn ingest_inbox_email_rich(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
        external_ref: &str,
        meta: &InboundEmailMeta,
    ) -> Result<InboxMessageRow, StoreError> {
        self.ingest_inbox_email_rich_with_vault(company_id, contact_id, channel, message_type, body, external_ref, meta, None)
    }

    #[expect(clippy::too_many_arguments, reason = "rich inbound email persistence with vault root")]
    pub fn ingest_inbox_email_rich_with_vault(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
        external_ref: &str,
        meta: &InboundEmailMeta,
        vault_root: Option<&std::path::Path>,
    ) -> Result<InboxMessageRow, StoreError> {
        self.run_atomic_tx("ingest_inbox_email_rich", |db| {
            db.ingest_inbox_email_rich_inner(company_id, contact_id, channel, message_type, body, external_ref, meta, vault_root)
        })
    }

    #[expect(clippy::too_many_arguments, reason = "internal tx body for rich inbound email")]
    fn ingest_inbox_email_rich_inner(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
        external_ref: &str,
        meta: &InboundEmailMeta,
        vault_root: Option<&std::path::Path>,
    ) -> Result<InboxMessageRow, StoreError> {
        let contact = self.get_crm_contact(contact_id)?;
        if contact.company_id != company_id {
            return Err(StoreError::NotFound(format!("contact {contact_id}")));
        }
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let own_email = if meta.own_mailbox_email.trim().is_empty() {
            crate::calm_mail_history::company_own_mailbox_email(self, company_id)
        } else {
            meta.own_mailbox_email.trim().to_ascii_lowercase()
        };
        let eff_subject = meta.subject.trim().to_owned();
        let eff_folder = if meta.imap_folder.trim().is_empty() {
            "INBOX".to_owned()
        } else {
            meta.imap_folder.trim().to_owned()
        };
        let thread_key = statera_core::mail_sanitize::compute_email_thread_key(
            contact_id,
            &eff_subject,
            &meta.in_reply_to,
        );
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "INSERT INTO crm_inbox_messages
             (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at,
              subject, body_html, cc_addresses, in_reply_to, thread_key, imap_folder, spam_headers_flagged)
             VALUES (?1, ?2, ?3, 'inbound', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                message_type.trim(),
                body.trim(),
                external_ref.trim(),
                now,
                eff_subject,
                meta.body_html,
                meta.cc_addresses.trim(),
                meta.in_reply_to.trim(),
                thread_key,
                eff_folder,
                i64::from(meta.spam_headers_flagged),
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let (calm_bucket, _) = crate::calm_mail_store::classify_inbound_rich_tx(
            &tx,
            company_id,
            contact_id,
            id,
            &contact.email_lower,
            &eff_subject,
            body.trim(),
            &meta.in_reply_to,
            meta.spam_headers_flagged,
            crate::calm_mail_history::is_spam_folder_name(&eff_folder),
            &own_email,
            &now,
        )?;
        let audit = format!(
            "crm.inbox.inbound|id={id}|contact={contact_id}|ch={}|type={}",
            channel.as_str(),
            message_type.trim()
        );
        signer.append_tx_company(&tx, company_id, "crm.inbox.inbound", audit.as_bytes())?;
        let _ = tx.execute(
            "UPDATE outbox_jobs SET status = 'cancelled_answered', last_error = 'retired: inbound reply received'
             WHERE company_id = ?1 AND contact_id = ?2 AND status IN ('pending', 'retrying')
               AND thread_key NOT LIKE 'doi:%'",
            params![to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        let _ = tx.execute(
            "UPDATE workflow_enrollments SET status = 'cancelled_answered', updated_at = ?3
             WHERE company_id = ?1 AND contact_id = ?2 AND status IN ('active', 'waiting')",
            params![to_i64(company_id)?, to_i64(contact_id)?, now],
        )?;
        tx.commit()?;
        if calm_bucket == statera_core::calm_mail::MailBucket::PaperTrail {
            let sender_key = statera_core::calm_mail::normalize_sender_key(&contact.email_lower, contact_id);
            self.archive_single_paper_trail_msg(company_id, id, &sender_key, body.trim(), &now, vault_root)?;
        }
        Ok(InboxMessageRow {
            id,
            company_id,
            contact_id,
            channel,
            direction: "inbound".to_owned(),
            message_type: message_type.trim().to_owned(),
            body: body.trim().to_owned(),
            external_ref: external_ref.trim().to_owned(),
            created_at: now,
            subject: eff_subject,
            has_html: !meta.body_html.trim().is_empty(),
            body_html: meta.body_html.clone(),
            cc_addresses: meta.cc_addresses.trim().to_owned(),
            in_reply_to: meta.in_reply_to.trim().to_owned(),
            thread_key,
            imap_folder: eff_folder,
            inline_cids: Vec::new(),
        })
    }

    /// Send an outbound omnichannel reply, strictly enforced by `AttributionAndCapi.lean` 6-channel DND.
    pub fn send_inbox_reply(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
    ) -> Result<InboxReplyResult, StoreError> {
        self.send_inbox_reply_rich(
            company_id,
            contact_id,
            channel,
            message_type,
            body,
            &OutboundReplyMeta::default(),
        )
    }

    /// Resolve a CRM contact ID by normalized email address within a company (`O(1)` indexed).
    pub fn find_crm_contact_id_by_email(
        &self,
        company_id: CompanyId,
        email: &str,
    ) -> Result<Option<u64>, StoreError> {
        let low = email.trim().to_ascii_lowercase();
        if low.is_empty() {
            return Ok(None);
        }
        let id: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM crm_contacts WHERE company_id = ?1 AND lower(email_lower) = ?2 LIMIT 1",
                params![to_i64(company_id)?, low],
                |r| r.get(0),
            )
            .optional()?;
        id.map(to_u64).transpose()
    }

    /// Send an outbound reply with optional email `Subject`, `Cc`, `In-Reply-To`, and `thread_key`.
    pub fn send_inbox_reply_rich(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
        meta: &OutboundReplyMeta,
    ) -> Result<InboxReplyResult, StoreError> {
        let contact = self.get_crm_contact(contact_id)?;
        if contact.company_id != company_id {
            return Err(StoreError::NotFound(format!("contact {contact_id}")));
        }
        if meta.is_forward {
            let fwd_email = meta.forward_to_override.trim().to_ascii_lowercase();
            if !fwd_email.is_empty()
                && let Some(fwd_cid) = self
                    .conn_ref()
                    .query_row(
                        "SELECT id FROM crm_contacts WHERE company_id = ?1 AND lower(email_lower) = ?2 LIMIT 1",
                        params![to_i64(company_id)?, fwd_email],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
            {
                let (gd, cd) = self.get_six_channel_dnd(to_u64(fwd_cid)?, channel)?;
                if !can_send_inbox_reply(gd, cd) {
                    return Ok(InboxReplyResult {
                        sent: false,
                        reason: format!("blocked_by_dnd(global={gd},ch={})", cd.as_str()),
                        message_id: None,
                    });
                }
            }
        } else {
            let (global_dnd, ch_dnd) = self.get_six_channel_dnd(contact_id, channel)?;
            if !can_send_inbox_reply(global_dnd, ch_dnd) {
                return Ok(InboxReplyResult {
                    sent: false,
                    reason: format!("blocked_by_dnd(global={global_dnd},ch={})", ch_dnd.as_str()),
                    message_id: None,
                });
            }
        }
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let eff_type = if meta.is_forward {
            if meta.is_safe_draft { "safe_draft_forward" } else { "email_forward" }
        } else if meta.is_safe_draft {
            "safe_draft"
        } else {
            message_type.trim()
        };
        let eff_folder = if meta.is_safe_draft { "Drafts" } else { "Sent" };
        let thread_key = if meta.thread_key.trim().is_empty() {
            statera_core::mail_sanitize::compute_email_thread_key(
                contact_id,
                &meta.subject,
                &meta.in_reply_to,
            )
        } else {
            meta.thread_key.trim().to_owned()
        };
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "INSERT INTO crm_inbox_messages
             (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at,
              subject, body_html, cc_addresses, in_reply_to, thread_key, imap_folder)
             VALUES (?1, ?2, ?3, 'outbound', ?4, ?5, '', ?6, ?7, '', ?8, ?9, ?10, ?11)",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                eff_type,
                body.trim(),
                now,
                meta.subject.trim(),
                meta.cc_addresses.trim(),
                meta.in_reply_to.trim(),
                thread_key,
                eff_folder,
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        // Forwarding OR saving an unsent Safe Draft MUST NOT auto-allow the original sender in Screener.
        if meta.is_forward || meta.is_safe_draft {
            let skey = if meta.is_forward {
                statera_core::calm_mail::normalize_sender_key(&meta.forward_to_override, contact_id)
            } else {
                statera_core::calm_mail::normalize_sender_key(&contact.email_lower, contact_id)
            };
            tx.execute(
                "INSERT OR IGNORE INTO calm_mail_message_state
                 (message_id, company_id, contact_id, sender_key, bucket, workflow_flag, bubble_up_at, gobd_preserved, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'imbox', 'none', '', 1, ?5)",
                params![to_i64(id)?, to_i64(company_id)?, to_i64(contact_id)?, skey, now],
            )?;
            let _ = crate::calm_mail_store::bump_mail_rev_tx(&tx, company_id, &now)?;
        } else {
            let _ = crate::calm_mail_store::record_outbound_tx(
                &tx,
                company_id,
                contact_id,
                id,
                &contact.email_lower,
                &now,
            )?;
        }
        let audit = format!(
            "crm.inbox.outbound|id={id}|contact={contact_id}|ch={}|draft={}",
            channel.as_str(),
            meta.is_safe_draft
        );
        signer.append_tx_company(&tx, company_id, "crm.inbox.outbound", audit.as_bytes())?;
        tx.commit()?;
        Ok(InboxReplyResult {
            sent: !meta.is_safe_draft,
            reason: if meta.is_safe_draft { "saved_as_draft".to_owned() } else { "sent".to_owned() },
            message_id: Some(id),
        })
    }

    pub fn list_inbox_messages(
        &self,
        company_id: CompanyId,
        limit: u64,
    ) -> Result<Vec<InboxMessageRow>, StoreError> {
        let cid_i64 = to_i64(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, contact_id, channel, direction, message_type, body, external_ref, created_at,
                    COALESCE(subject, ''), length(TRIM(COALESCE(body_html, ''))) > 0, COALESCE(cc_addresses, ''),
                    COALESCE(in_reply_to, ''), COALESCE(thread_key, ''), COALESCE(imap_folder, 'INBOX')
             FROM crm_inbox_messages WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![cid_i64, to_i64(limit.max(1))?], |r| {
            Ok((
                r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?,
                r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?,
                r.get::<_, String>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?,
                r.get::<_, i64>(9)?, r.get::<_, String>(10)?, r.get::<_, String>(11)?,
                r.get::<_, String>(12)?, r.get::<_, String>(13)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, ct, ch, dir, mtype, body, eref, created_at, subject, has_html, cc_addresses, in_reply_to, thread_key, imap_folder) = item?;
            out.push(InboxMessageRow {
                id: to_u64(id)?, company_id, contact_id: to_u64(ct)?, channel: SixChannel::parse(&ch),
                direction: dir, message_type: mtype, body, external_ref: eref, created_at,
                subject, has_html: has_html != 0, body_html: String::new(), cc_addresses,
                in_reply_to, thread_key, imap_folder, inline_cids: Vec::new(),
            });
        }
        if !out.is_empty() {
            let min_id = out.iter().map(|m| m.id).min().unwrap_or(0);
            let max_id = out.iter().map(|m| m.id).max().unwrap_or(0);
            let mut cid_map: std::collections::HashMap<u64, Vec<String>> = std::collections::HashMap::new();
            let mut mstmt = self.conn_ref().prepare(
                "SELECT message_id, content_id FROM crm_inbox_inline_media
                 WHERE company_id = ?1 AND message_id BETWEEN ?2 AND ?3",
            )?;
            let mrows = mstmt.query_map(params![cid_i64, to_i64(min_id)?, to_i64(max_id)?], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            for pair in mrows {
                let (mid_i, cid_s) = pair?;
                cid_map.entry(to_u64(mid_i)?).or_default().push(cid_s);
            }
            for m in &mut out {
                if let Some(cids) = cid_map.remove(&m.id) {
                    m.inline_cids = cids;
                }
            }
        }
        Ok(out)
    }

    /// Zero-Zapier Meta Lead Ads Instant Form webhook ingestion -> Contact + First-Touch + Deal + Inbox.
    pub fn ingest_meta_lead_form(
        &mut self,
        company_id: CompanyId,
        lead: &MetaLeadFormPayload,
    ) -> Result<MetaLeadIngestResult, StoreError> {
        let contact = self.upsert_crm_contact(
            company_id,
            &lead.full_name,
            &lead.email,
            &lead.phone,
            "meta_lead_ad",
            (!lead.lead_id.is_empty()).then_some(lead.lead_id.as_str()),
        )?;
        if lead.tracking_consent_granted {
            self.record_crm_consent(
                contact.id,
                Channel::Email,
                ConsentBasis::Consent,
                true,
                "meta_lead_form_opt_in",
            )?;
        }
        let touch = AttributionTouch {
            campaign: lead.campaign_name.clone(),
            utm_source: "facebook".to_owned(),
            utm_medium: "lead_ad".to_owned(),
            campaign_id: lead.campaign_id.clone(),
            fbclid: lead.fbclid.clone(),
            ..AttributionTouch::default()
        };
        let _ = self.record_attribution_touch(company_id, contact.id, &touch)?;
        let opp_title = if lead.campaign_name.trim().is_empty() {
            format!("Meta Lead: {}", lead.full_name)
        } else {
            format!("{} — {}", lead.campaign_name.trim(), lead.full_name)
        };
        let opp = self.create_crm_opportunity(&NewOpportunity {
            company_id,
            contact_id: contact.id,
            pipeline_name: "Marketing Pipeline",
            stage_name: "New Lead",
            title: &opp_title,
            monetary_value_minor: lead.estimated_value_minor,
            vendor_id: (!lead.lead_id.is_empty()).then_some(lead.lead_id.as_str()),
        })?;
        let msg = self.ingest_inbox_message(
            company_id,
            contact.id,
            SixChannel::Fb,
            "meta_lead_form",
            &format!("Submitted Meta Lead Ad ({})", lead.campaign_name),
            &lead.lead_id,
        )?;
        Ok(MetaLeadIngestResult {
            contact_id: contact.id,
            opportunity_id: opp.id,
            inbox_message_id: msg.id,
        })
    }

    /// Ingest a Google Business Profile (`GBP`) review directly into the unified inbox.
    pub fn ingest_gbp_review(
        &mut self,
        company_id: CompanyId,
        reviewer_name: &str,
        rating: u8,
        review_text: &str,
        external_ref: &str,
    ) -> Result<InboxMessageRow, StoreError> {
        let synthetic_email = format!(
            "gbp.{}@reviews.local",
            external_ref
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(24)
                .collect::<String>()
        );
        let contact = self.upsert_crm_contact(
            company_id,
            reviewer_name,
            &synthetic_email,
            "",
            "google_business_profile",
            (!external_ref.is_empty()).then_some(external_ref),
        )?;
        let body = format!("[{}/5 ★] {}", rating.min(5), review_text.trim());
        self.ingest_inbox_message(
            company_id,
            contact.id,
            SixChannel::Gmb,
            "gbp_review",
            &body,
            external_ref,
        )
    }
}

//! 6-channel omnichannel inbox and Meta Lead Ads / GBP Review ingestion.

use chrono::Utc;
use rusqlite::{TransactionBehavior, params};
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
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_inbox_messages
             (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at,
              subject, body_html, cc_addresses, in_reply_to, thread_key, imap_folder)
             VALUES (?1, ?2, ?3, 'inbound', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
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
        signer.append_tx(&tx, "crm.inbox.inbound", audit.as_bytes())?;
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
            let _ = self.archive_paper_trail_to_gobd_vault(company_id, &sender_key);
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
        let (global_dnd, ch_dnd) = self.get_six_channel_dnd(contact_id, channel)?;
        if !can_send_inbox_reply(global_dnd, ch_dnd) {
            return Ok(InboxReplyResult {
                sent: false,
                reason: format!("blocked_by_dnd(global={global_dnd},ch={})", ch_dnd.as_str()),
                message_id: None,
            });
        }
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let thread_key = if meta.thread_key.trim().is_empty() {
            statera_core::mail_sanitize::compute_email_thread_key(
                contact_id,
                &meta.subject,
                &meta.in_reply_to,
            )
        } else {
            meta.thread_key.trim().to_owned()
        };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_inbox_messages
             (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at,
              subject, body_html, cc_addresses, in_reply_to, thread_key, imap_folder)
             VALUES (?1, ?2, ?3, 'outbound', ?4, ?5, '', ?6, ?7, '', ?8, ?9, ?10, 'Sent')",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                message_type.trim(),
                body.trim(),
                now,
                meta.subject.trim(),
                meta.cc_addresses.trim(),
                meta.in_reply_to.trim(),
                thread_key,
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let _ = crate::calm_mail_store::record_outbound_tx(
            &tx,
            company_id,
            contact_id,
            id,
            &contact.email_lower,
            &now,
        )?;
        let audit = format!(
            "crm.inbox.outbound|id={id}|contact={contact_id}|ch={}",
            channel.as_str()
        );
        signer.append_tx(&tx, "crm.inbox.outbound", audit.as_bytes())?;
        tx.commit()?;
        Ok(InboxReplyResult {
            sent: true,
            reason: "sent".to_owned(),
            message_id: Some(id),
        })
    }

    pub fn list_inbox_messages(
        &self,
        company_id: CompanyId,
        limit: u64,
    ) -> Result<Vec<InboxMessageRow>, StoreError> {
        let mut cid_map: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
        {
            let mut mstmt = self.conn_ref().prepare(
                "SELECT message_id, content_id FROM crm_inbox_inline_media WHERE company_id = ?1",
            )?;
            let mrows = mstmt.query_map(params![to_i64(company_id)?], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            for pair in mrows.flatten() {
                cid_map.entry(pair.0).or_default().push(pair.1);
            }
        }
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, contact_id, channel, direction, message_type, body, external_ref, created_at,
                    COALESCE(subject, ''), COALESCE(body_html, ''), COALESCE(cc_addresses, ''),
                    COALESCE(in_reply_to, ''), COALESCE(thread_key, ''), COALESCE(imap_folder, 'INBOX')
             FROM crm_inbox_messages WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(limit.max(1))?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, cid, ch, dir, mtype, body, eref, created_at, subject, body_html, cc_addresses, in_reply_to, thread_key, imap_folder) = item?;
            let inline_cids = cid_map.remove(&id).unwrap_or_default();
            out.push(InboxMessageRow {
                id: to_u64(id)?,
                company_id,
                contact_id: to_u64(cid)?,
                channel: SixChannel::parse(&ch),
                direction: dir,
                message_type: mtype,
                body,
                external_ref: eref,
                created_at,
                subject,
                body_html,
                cc_addresses,
                in_reply_to,
                thread_key,
                imap_folder,
                inline_cids,
            });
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

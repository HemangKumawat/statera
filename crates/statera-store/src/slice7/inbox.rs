//! 6-channel omnichannel inbox and Meta Lead Ads / GBP Review ingestion.

use chrono::Utc;
use rusqlite::{TransactionBehavior, params};
use statera_core::attribution::{AttributionTouch, SixChannel, can_send_inbox_reply};
use statera_core::growth::{Channel, ConsentBasis};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice6::NewOpportunity;
use crate::slice7::{InboxMessageRow, InboxReplyResult, MetaLeadFormPayload, MetaLeadIngestResult};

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
        let contact = self.get_crm_contact(contact_id)?;
        if contact.company_id != company_id {
            return Err(StoreError::NotFound(format!("contact {contact_id}")));
        }
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_inbox_messages
             (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at)
             VALUES (?1, ?2, ?3, 'inbound', ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                message_type.trim(),
                body.trim(),
                external_ref.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let (calm_bucket, _) = crate::calm_mail_store::classify_inbound_tx(
            &tx,
            company_id,
            contact_id,
            id,
            &contact.email_lower,
            body.trim(),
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
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_inbox_messages
             (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at)
             VALUES (?1, ?2, ?3, 'outbound', ?4, ?5, '', ?6)",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                message_type.trim(),
                body.trim(),
                now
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
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, contact_id, channel, direction, message_type, body, external_ref, created_at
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
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, cid, ch, dir, mtype, body, eref, created_at) = item?;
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

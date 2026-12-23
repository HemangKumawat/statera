//! DSGVO consent-verified campaigns (`D9`), workflow step updates, event triggers, and custom forms.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::growth::{Channel, SendDecision, SendPolicyInput, SendPurpose, evaluate_send_intent};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::is_berlin_quiet_window;
use crate::slice10::{CustomFormRow, EmailCampaignRow};

impl StateraDb {
    pub fn update_workflow_rule_steps(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        description: &str,
        trigger_event: &str,
        condition_summary: &str,
        steps_json: &str,
    ) -> Result<crate::slice9::WorkflowRuleRow, StoreError> {
        self.conn_ref().execute(
            "UPDATE workflow_rules
             SET description = ?1, trigger_event = ?2, condition_summary = ?3, steps_json = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![
                description.trim(),
                trigger_event.trim(),
                condition_summary.trim(),
                steps_json,
                to_i64(company_id)?,
                to_i64(rule_id)?
            ],
        )?;
        self.list_workflow_rules(company_id)?
            .into_iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| StoreError::NotFound(format!("workflow rule {rule_id}")))
    }

    pub fn increment_form_submissions(&mut self, slug: &str) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "UPDATE custom_forms SET submissions_count = submissions_count + 1 WHERE slug = ?1",
            params![slug.trim()],
        )?;
        Ok(())
    }

    /// Dispatch a campaign using real `crm_consent` verification and `Europe/Berlin` quiet window (`D9`).
    pub fn create_and_send_campaign(
        &mut self,
        company_id: CompanyId,
        name: &str,
        channel: &str,
        segment: &str,
        subject: &str,
        body: &str,
    ) -> Result<EmailCampaignRow, StoreError> {
        self.create_and_send_campaign_with_quiet(company_id, name, channel, segment, subject, body, None)
    }

    #[expect(clippy::too_many_arguments, reason = "explicit campaign dispatch parameters")]
    pub fn create_and_send_campaign_with_quiet(
        &mut self,
        company_id: CompanyId,
        name: &str,
        channel: &str,
        segment: &str,
        subject: &str,
        body: &str,
        quiet_override: Option<bool>,
    ) -> Result<EmailCampaignRow, StoreError> {
        let contacts = self.list_crm_contacts(company_id)?;
        let metas = self.list_contact_metas_for_company(company_id)?;
        let mut sent = 0_u64;
        let mut blocked = 0_u64;
        let now_dt = Utc::now();
        let now = now_dt.to_rfc3339();
        let in_quiet_window = quiet_override.unwrap_or_else(|| is_berlin_quiet_window(now_dt));
        let ch_enum = match channel.to_ascii_lowercase().as_str() {
            "whatsapp" => Channel::Whatsapp,
            "sms" => Channel::Sms,
            _ => Channel::Email,
        };

        let mut queued_recipients: Vec<(u64, String)> = Vec::new();
        for c in &contacts {
            let meta_seg = metas
                .iter()
                .find(|m| m.contact_id == c.id)
                .map_or("Lead", |m| m.segment.as_str());
            if !segment.eq_ignore_ascii_case("all")
                && !meta_seg.to_ascii_lowercase().contains(&segment.to_ascii_lowercase())
            {
                continue;
            }
            let ch_dnd = match ch_enum {
                Channel::Whatsapp => c.whatsapp_dnd,
                Channel::Sms => c.sms_dnd,
                Channel::Email | Channel::Call | Channel::Webchat => c.email_dnd,
            };
            let has_consent = self.has_explicit_consent(c.id, ch_enum)?;
            let dec = evaluate_send_intent(SendPolicyInput {
                global_dnd: c.global_dnd,
                channel_dnd: ch_dnd,
                purpose: SendPurpose::Promo,
                has_explicit_consent: has_consent,
                in_quiet_window,
                has_known_carrier_price: true,
            });
            if dec == SendDecision::AllowSend {
                sent += 1;
                let recipient = if ch_enum == Channel::Email {
                    c.email_lower.clone()
                } else {
                    c.phone_e164.clone()
                };
                queued_recipients.push((c.id, recipient));
            } else {
                blocked += 1;
            }
        }

        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO email_campaigns
             (company_id, name, channel, segment, subject, body, status, sent_count, blocked_dnd_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'dispatched', ?7, ?8, ?9)",
            params![
                to_i64(company_id)?,
                name.trim(),
                channel.trim(),
                segment.trim(),
                subject.trim(),
                body.trim(),
                to_i64(sent)?,
                to_i64(blocked)?,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("campaign.send|id={id}|sent={sent}|blocked_dnd={blocked}");
        signer.append_tx_company(&tx, company_id, "campaign.send", audit.as_bytes())?;
        tx.commit()?;
        for (cid, recipient) in &queued_recipients {
            let payload = serde_json::json!({ "campaign_id": id, "subject": subject.trim(), "body": body.trim() });
            self.enqueue_outbox_job(&crate::transports::NewOutboxJob {
                company_id,
                channel: channel.trim(),
                contact_id: Some(*cid),
                thread_key: &format!("campaign:{id}:{cid}"),
                destination: recipient,
                subject: subject.trim(),
                payload_json: &payload.to_string(),
                idempotency_key: &format!("campaign:{id}:{cid}"),
                max_attempts: 4,
            })?;
        }
        Ok(EmailCampaignRow {
            id,
            company_id,
            name: name.to_owned(),
            channel: channel.to_owned(),
            segment: segment.to_owned(),
            subject: subject.to_owned(),
            body: body.to_owned(),
            status: "dispatched".to_owned(),
            sent_count: sent,
            blocked_dnd_count: blocked,
            created_at: now,
        })
    }

    pub fn list_campaigns(&self, company_id: CompanyId) -> Result<Vec<EmailCampaignRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, name, channel, segment, subject, body, status, sent_count, blocked_dnd_count, created_at
             FROM email_campaigns WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, name, ch, seg, sub, body, st, sent, blk, ca) = item?;
            out.push(EmailCampaignRow {
                id: to_u64(id)?,
                company_id,
                name,
                channel: ch,
                segment: seg,
                subject: sub,
                body,
                status: st,
                sent_count: to_u64(sent)?,
                blocked_dnd_count: to_u64(blk)?,
                created_at: ca,
            });
        }
        Ok(out)
    }

    pub fn upsert_custom_form(
        &mut self,
        company_id: CompanyId,
        slug: &str,
        title: &str,
        description: &str,
        fields_json: &str,
    ) -> Result<CustomFormRow, StoreError> {
        let clean = slug.trim();
        if let Some(existing) = self.get_custom_form_by_slug(clean)?
            && existing.company_id != company_id
        {
            return Err(StoreError::Conflict(format!("Form slug '{clean}' is already owned by another entity")));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO custom_forms (company_id, slug, title, description, fields_json, submissions_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT(slug) DO UPDATE SET title=excluded.title, description=excluded.description, fields_json=excluded.fields_json",
            params![to_i64(company_id)?, clean, title.trim(), description.trim(), fields_json, now],
        )?;
        self.list_custom_forms(company_id)?
            .into_iter()
            .find(|f| f.slug == clean)
            .ok_or_else(|| StoreError::NotFound(format!("form {clean}")))
    }

    /// Resolve a public custom form by unique `slug` across entities so submissions route to its owning `company_id`.
    pub fn get_custom_form_by_slug(&self, slug: &str) -> Result<Option<CustomFormRow>, StoreError> {
        let row = self
            .conn_ref()
            .query_row(
                "SELECT id, company_id, slug, title, description, fields_json, submissions_count, created_at
                 FROM custom_forms WHERE slug = ?1",
                params![slug.trim()],
                |r| {
                    Ok(CustomFormRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                        slug: r.get(2)?,
                        title: r.get(3)?,
                        description: r.get(4)?,
                        fields_json: r.get(5)?,
                        submissions_count: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                        created_at: r.get(7)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_custom_forms(&self, company_id: CompanyId) -> Result<Vec<CustomFormRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, slug, title, description, fields_json, submissions_count, created_at
             FROM custom_forms WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, slug, title, desc, fj, cnt, ca) = item?;
            out.push(CustomFormRow {
                id: to_u64(id)?,
                company_id,
                slug,
                title,
                description: desc,
                fields_json: fj,
                submissions_count: to_u64(cnt)?,
                created_at: ca,
            });
        }
        Ok(out)
    }

    /// Trigger all active workflows whose `trigger_event` matches `event_name` automatically.
    pub fn fire_event_workflows(
        &mut self,
        company_id: CompanyId,
        event_name: &str,
        contact_id: Option<u64>,
    ) -> Vec<crate::slice9::WorkflowRunRow> {
        if !self.is_module_enabled(company_id, "growth-automation").unwrap_or(false) {
            return Vec::new();
        }
        let Ok(rules) = self.list_workflow_rules(company_id) else {
            return Vec::new();
        };
        let mut runs = Vec::new();
        for r in rules {
            if r.active
                && r.trigger_event == event_name
                && let Ok(run) = self.execute_workflow_rule(company_id, r.id, contact_id)
            {
                runs.push(run);
            }
        }
        runs
    }
}

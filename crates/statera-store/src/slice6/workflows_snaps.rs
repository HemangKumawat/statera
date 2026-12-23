//! Unified `workflow_rules` budgeted step execution, anti-storm review requests,
//! and `ML-DSA-65`-signed vertical snapshots.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::growth::{
    Channel, EnrollStepOutcome, SendDecision, SendPolicyInput, SendPurpose, SnapshotOutcome,
    VerticalSnapshotSpec, admit_workflow_edge, check_snapshot_version, eval_goto_step,
    evaluate_send_intent,
};
use statera_pqc::sign_detached;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::{
    CrmWorkflowRow, ReviewRequestResult, SnapshotApplyResult, WorkflowRunResult, WorkflowStepInput,
};

impl StateraDb {
    pub fn create_crm_workflow(
        &mut self,
        company_id: CompanyId,
        name: &str,
        trigger_event: &str,
        allow_reentry: bool,
        is_goto: bool,
        max_visits: u64,
    ) -> Result<CrmWorkflowRow, StoreError> {
        if !admit_workflow_edge(is_goto, max_visits) || max_visits == 0 {
            return Err(StoreError::Integrity(
                "Workflow goto step requires a positive max_visits budget"
                    .to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO workflow_rules
             (company_id, name, trigger_event, allow_reentry, is_goto, max_visits, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                name,
                trigger_event,
                i64::from(allow_reentry),
                i64::from(is_goto),
                to_i64(max_visits)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(CrmWorkflowRow {
            id,
            company_id,
            name: name.to_owned(),
            trigger_event: trigger_event.to_owned(),
            allow_reentry,
            is_goto,
            max_visits,
        })
    }

    pub fn list_crm_workflows(&self, company_id: CompanyId) -> Result<Vec<CrmWorkflowRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, name, trigger_event, allow_reentry, is_goto, max_visits
             FROM workflow_rules WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, name, trig, re, gt, mv) = r?;
            out.push(CrmWorkflowRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                name,
                trigger_event: trig,
                allow_reentry: re != 0,
                is_goto: gt != 0,
                max_visits: to_u64(mv)?,
            });
        }
        Ok(out)
    }

    pub fn run_crm_workflow_step(
        &mut self,
        inp: &WorkflowStepInput<'_>,
    ) -> Result<WorkflowRunResult, StoreError> {
        let contact = self.get_crm_contact(inp.contact_id)?;
        let (max_visits_i64,): (i64,) = self
            .conn_ref()
            .query_row(
                "SELECT max_visits FROM workflow_rules WHERE id = ?1",
                params![to_i64(inp.workflow_id)?],
                |r| Ok((r.get(0)?,)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("crm workflow #{}", inp.workflow_id)))?;
        let max_visits = to_u64(max_visits_i64)?;

        let ch_dnd = match inp.channel {
            Channel::Email => contact.email_dnd,
            Channel::Sms | Channel::Call => contact.sms_dnd,
            Channel::Whatsapp | Channel::Webchat => contact.whatsapp_dnd,
        };
        let has_consent = self.has_explicit_consent(inp.contact_id, inp.channel)?;
        let send_decision = evaluate_send_intent(SendPolicyInput {
            global_dnd: contact.global_dnd,
            channel_dnd: ch_dnd,
            purpose: inp.purpose,
            has_explicit_consent: has_consent,
            in_quiet_window: inp.in_quiet_window,
            has_known_carrier_price: inp.carrier_cost_minor.is_some(),
        });

        let already: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT decision FROM crm_workflow_effects
                 WHERE company_id = ?1 AND workflow_id = ?2 AND contact_id = ?3 AND effect_key = ?4",
                params![
                    to_i64(contact.company_id)?,
                    to_i64(inp.workflow_id)?,
                    to_i64(inp.contact_id)?,
                    inp.effect_key
                ],
                |r| r.get(0),
            )
            .optional()?;
        let cur_visits: u64 = self
            .conn_ref()
            .query_row(
                "SELECT visits FROM crm_workflow_visits WHERE company_id = ?1 AND workflow_id = ?2 AND contact_id = ?3",
                params![
                    to_i64(contact.company_id)?,
                    to_i64(inp.workflow_id)?,
                    to_i64(inp.contact_id)?
                ],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64)
            .transpose()?
            .unwrap_or(0);

        if already.is_some() {
            return Ok(WorkflowRunResult {
                workflow_id: inp.workflow_id,
                contact_id: inp.contact_id,
                step_outcome: EnrollStepOutcome::DuplicateNoop,
                send_decision,
                visits_after: cur_visits,
            });
        }

        let (visits_after, step_outcome) = eval_goto_step(cur_visits, max_visits);
        if step_outcome == EnrollStepOutcome::StoppedBudget {
            return Ok(WorkflowRunResult {
                workflow_id: inp.workflow_id,
                contact_id: inp.contact_id,
                step_outcome,
                send_decision,
                visits_after,
            });
        }

        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let dec_str = format!("{send_decision:?}");
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_workflow_effects (company_id, workflow_id, contact_id, effect_key, decision, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(contact.company_id)?,
                to_i64(inp.workflow_id)?,
                to_i64(inp.contact_id)?,
                inp.effect_key,
                dec_str,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO crm_workflow_visits (company_id, workflow_id, contact_id, visits)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, workflow_id, contact_id) DO UPDATE SET visits = excluded.visits",
            params![
                to_i64(contact.company_id)?,
                to_i64(inp.workflow_id)?,
                to_i64(inp.contact_id)?,
                to_i64(visits_after)?
            ],
        )?;
        let payload = format!(
            "crm.workflow.step|wf={}|contact={}|dec={dec_str}|visits={visits_after}",
            inp.workflow_id, inp.contact_id
        );
        signer.append_tx(&tx, "crm.workflow.step", payload.as_bytes())?;
        tx.commit()?;
        Ok(WorkflowRunResult {
            workflow_id: inp.workflow_id,
            contact_id: inp.contact_id,
            step_outcome,
            send_decision,
            visits_after,
        })
    }

    pub fn request_review_for_source(
        &mut self,
        contact_id: u64,
        channel: Channel,
        source_doc: &str,
    ) -> Result<ReviewRequestResult, StoreError> {
        let contact = self.get_crm_contact(contact_id)?;
        let ch_dnd = match channel {
            Channel::Email => contact.email_dnd,
            Channel::Sms | Channel::Call => contact.sms_dnd,
            Channel::Whatsapp | Channel::Webchat => contact.whatsapp_dnd,
        };
        let has_consent = self.has_explicit_consent(contact_id, channel)?;
        let dec = evaluate_send_intent(SendPolicyInput {
            global_dnd: contact.global_dnd,
            channel_dnd: ch_dnd,
            purpose: SendPurpose::Review,
            has_explicit_consent: has_consent,
            in_quiet_window: false,
            has_known_carrier_price: true,
        });
        if dec != SendDecision::AllowSend {
            let reason = if contact.global_dnd || ch_dnd != statera_core::growth::DndStatus::Inactive {
                "blocked_by_dnd"
            } else if !has_consent {
                "missing_explicit_consent"
            } else {
                "blocked_by_policy"
            };
            return Ok(ReviewRequestResult {
                created: false,
                reason: reason.to_owned(),
            });
        }
        let ch_str = format!("{channel:?}").to_ascii_lowercase();
        let now = Utc::now().to_rfc3339();
        let inserted = self.conn_ref().execute(
            "INSERT OR IGNORE INTO crm_review_requests (company_id, contact_id, channel, source_doc, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                to_i64(contact.company_id)?,
                to_i64(contact_id)?,
                ch_str,
                source_doc,
                now
            ],
        )?;
        if inserted == 0 {
            return Ok(ReviewRequestResult {
                created: false,
                reason: "duplicate_source_blocked".to_owned(),
            });
        }
        let dest = match channel {
            Channel::Email => contact.email_lower.trim(),
            Channel::Whatsapp | Channel::Sms | Channel::Call => contact.phone_e164.trim(),
            Channel::Webchat => "",
        };
        if dest.is_empty() {
            return Ok(ReviewRequestResult {
                created: true,
                reason: "recorded_no_destination".to_owned(),
            });
        }
        let outbox_ch = if matches!(channel, Channel::Email) { "email" } else { ch_str.as_str() };
        let live_ok = match channel {
            Channel::Email => self.is_channel_live_send_enabled(contact.company_id, "email", "smtp", "STATERA_LIVE_SMTP")?,
            Channel::Whatsapp => self.is_channel_live_send_enabled(contact.company_id, "whatsapp", "openwa", "STATERA_LIVE_OPENWA")?,
            _ => false,
        };
        let status = if live_ok { "pending" } else { "safe_draft" };
        let payload = serde_json::json!({
            "kind": "review_request",
            "source_doc": source_doc,
            "contact_id": contact_id,
            "body": format!("Vielen Dank für Ihren Besuch, {}! Wir freuen uns über Ihre kurze Bewertung.", contact.name.trim()),
        })
        .to_string();
        let _ = self.enqueue_outbox_job_with_status(
            &crate::transports::NewOutboxJob {
                company_id: contact.company_id,
                idempotency_key: &format!("review:{contact_id}:{ch_str}:{}", source_doc.trim()),
                channel: outbox_ch,
                contact_id: Some(contact_id),
                thread_key: &format!("review:{contact_id}:{ch_str}"),
                destination: dest,
                subject: "Ihre Bewertung",
                payload_json: &payload,
                max_attempts: 3,
            },
            status,
            if live_ok { "" } else { "safe_draft (transport not live)" },
        )?;
        Ok(ReviewRequestResult {
            created: true,
            reason: if live_ok { "queued".to_owned() } else { "queued_safe_draft".to_owned() },
        })
    }

    /// Apply an `ML-DSA-65`-signed vertical Snapshot without deleting any operational rows.
    pub fn apply_vertical_snapshot(
        &mut self,
        company_id: CompanyId,
        spec: &VerticalSnapshotSpec,
        expected_version: u64,
        explicit_override: bool,
    ) -> Result<SnapshotApplyResult, StoreError> {
        let current_ver: u64 = self
            .conn_ref()
            .query_row(
                "SELECT version FROM crm_snapshots WHERE company_id = ?1 AND slug = ?2",
                params![to_i64(company_id)?, spec.slug],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64)
            .transpose()?
            .unwrap_or(0);

        let outcome = check_snapshot_version(current_ver, expected_version, explicit_override);
        if outcome != SnapshotOutcome::Applied {
            return Ok(SnapshotApplyResult {
                slug: spec.slug.clone(),
                version: current_ver,
                outcome,
                signature_hex_prefix: String::new(),
            });
        }

        let signer = self.audit_signer()?;
        let payload_json = serde_json::to_string(spec)?;
        let sig_hex = sign_detached(&signer.keypair, payload_json.as_bytes())?;
        let prefix = sig_hex.chars().take(24).collect::<String>();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_snapshots (company_id, slug, version, payload_json, signature_hex, applied_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, slug) DO UPDATE SET
               version = excluded.version,
               payload_json = excluded.payload_json,
               signature_hex = excluded.signature_hex,
               applied_at = excluded.applied_at",
            params![
                to_i64(company_id)?,
                spec.slug,
                to_i64(spec.version)?,
                payload_json,
                sig_hex,
                now
            ],
        )?;
        let audit_msg = format!("crm.snapshot.apply|slug={}|ver={}", spec.slug, spec.version);
        signer.append_tx_company(&tx, company_id, "crm.snapshot.apply", audit_msg.as_bytes())?;
        tx.commit()?;

        let wf_exists: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM workflow_rules WHERE company_id = ?1 AND name = ?2 LIMIT 1",
                params![to_i64(company_id)?, spec.default_workflow_name],
                |r| r.get(0),
            )
            .optional()?;
        if wf_exists.is_none() {
            let _ = self.create_crm_workflow(
                company_id,
                &spec.default_workflow_name,
                &spec.default_workflow_trigger,
                false,
                true,
                spec.default_workflow_max_visits.max(1),
            )?;
        }

        Ok(SnapshotApplyResult {
            slug: spec.slug.clone(),
            version: spec.version,
            outcome: SnapshotOutcome::Applied,
            signature_hex_prefix: prefix,
        })
    }
}

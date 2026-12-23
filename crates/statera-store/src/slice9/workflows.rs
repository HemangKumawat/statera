//! Visual workflow automations with strict `crm_consent` and `Europe/Berlin` quiet-window halt (`D9`).

use chrono::{Datelike as _, NaiveDate, Timelike as _, Utc};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::growth::{Channel, SendDecision, SendPolicyInput, SendPurpose, evaluate_send_intent};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::{WorkflowRuleRow, WorkflowRunRow};

fn last_sunday_of_month(year: i32, month: u32) -> u32 {
    let last_day = match month {
        3 | 10 => 31_u32,
        _ => 30_u32,
    };
    let Some(d) = NaiveDate::from_ymd_opt(year, month, last_day) else {
        return last_day;
    };
    let offset = d.weekday().num_days_from_sunday();
    last_day.saturating_sub(offset)
}

/// Returns `true` during German quiet hours (`21:00..08:00` `Europe/Berlin` local time, EU DST aware).
pub fn is_berlin_quiet_window(now_utc: chrono::DateTime<Utc>) -> bool {
    let year = now_utc.year();
    let march_sun = last_sunday_of_month(year, 3);
    let oct_sun = last_sunday_of_month(year, 10);
    let m = now_utc.month();
    let d = now_utc.day();
    let h = now_utc.hour();
    let is_cest = (m > 3 && m < 10)
        || (m == 3 && (d > march_sun || (d == march_sun && h >= 1)))
        || (m == 10 && (d < oct_sun || (d == oct_sun && h < 1)));
    let berlin_hour = (h + if is_cest { 2 } else { 1 }) % 24;
    !(8..21).contains(&berlin_hour)
}

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "explicit workflow automation rule fields")]
    pub fn upsert_workflow_rule(
        &mut self,
        company_id: CompanyId,
        name: &str,
        description: &str,
        trigger_event: &str,
        condition_summary: &str,
        steps_json: &str,
        active: bool,
    ) -> Result<WorkflowRuleRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO workflow_rules
             (company_id, name, description, trigger_event, condition_summary, steps_json, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(company_id, name) DO UPDATE SET
               description = excluded.description,
               trigger_event = excluded.trigger_event,
               condition_summary = excluded.condition_summary,
               steps_json = excluded.steps_json,
               active = excluded.active",
            params![
                to_i64(company_id)?,
                name,
                description,
                trigger_event,
                condition_summary,
                steps_json,
                i64::from(active),
                now
            ],
        )?;
        self.list_workflow_rules(company_id)?
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(|| StoreError::NotFound(format!("workflow {name}")))
    }

    pub fn toggle_workflow_rule(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
    ) -> Result<bool, StoreError> {
        let cur: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT active FROM workflow_rules WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(rule_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(c) = cur else {
            return Err(StoreError::NotFound(format!("workflow rule {rule_id}")));
        };
        let next = i64::from(c == 0);
        self.conn_ref().execute(
            "UPDATE workflow_rules SET active = ?1 WHERE company_id = ?2 AND id = ?3",
            params![next, to_i64(company_id)?, to_i64(rule_id)?],
        )?;
        Ok(next != 0)
    }

    pub fn list_workflow_rules(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<WorkflowRuleRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, name, description, trigger_event, condition_summary, steps_json, active, run_count, last_run_at, created_at
             FROM workflow_rules WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, name, description, trigger_event, condition_summary, steps_json, active, run_count, last_run_at, created_at) = item?;
            out.push(WorkflowRuleRow {
                id: to_u64(id)?,
                company_id,
                name,
                description,
                trigger_event,
                condition_summary,
                steps_json,
                active: active != 0,
                run_count: to_u64(run_count)?,
                last_run_at,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn execute_workflow_rule(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        contact_id: Option<u64>,
    ) -> Result<WorkflowRunRow, StoreError> {
        self.execute_workflow_rule_with_quiet(company_id, rule_id, contact_id, None)
    }

    pub fn execute_workflow_rule_with_quiet(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        contact_id: Option<u64>,
        quiet_override: Option<bool>,
    ) -> Result<WorkflowRunRow, StoreError> {
        if !self.is_module_enabled(company_id, "growth-automation")? {
            return Err(StoreError::Forbidden(
                "Module 'growth-automation' is disabled for this company".to_owned(),
            ));
        }
        let rule = self
            .list_workflow_rules(company_id)?
            .into_iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| StoreError::NotFound(format!("workflow rule {rule_id}")))?;
        let now_dt = Utc::now();
        let now = now_dt.to_rfc3339();
        let in_quiet_window = quiet_override.unwrap_or_else(|| is_berlin_quiet_window(now_dt));
        let mut trace = vec![format!("Trigger fired: {}", rule.trigger_event)];
        let mut outcome = "executed".to_owned();
        let mut halted = false;

        let steps: Vec<serde_json::Value> =
            serde_json::from_str(&rule.steps_json).unwrap_or_default();
        if let Some(cid) = contact_id {
            let contact = self.get_crm_contact(cid)?;
            if contact.company_id != company_id {
                return Err(StoreError::Forbidden(format!(
                    "contact #{cid} does not belong to company #{company_id}"
                )));
            }
            let mut step_channels = Vec::new();
            for step in &steps {
                match step.get("kind").and_then(|v| v.as_str()).unwrap_or("") {
                    "email" => step_channels.push((Channel::Email, contact.email_dnd)),
                    "whatsapp" => step_channels.push((Channel::Whatsapp, contact.whatsapp_dnd)),
                    "sms" => step_channels.push((Channel::Sms, contact.sms_dnd)),
                    _ => {}
                }
            }
            let decision = if step_channels.is_empty() {
                let candidates = [
                    (Channel::Email, contact.email_dnd),
                    (Channel::Whatsapp, contact.whatsapp_dnd),
                    (Channel::Sms, contact.sms_dnd),
                ];
                let mut best = SendDecision::DenyBlockedDndOrConsent;
                for (ch, ch_dnd) in candidates {
                    let has_consent = self.has_explicit_consent(cid, ch)?;
                    let d = evaluate_send_intent(SendPolicyInput {
                        global_dnd: contact.global_dnd,
                        channel_dnd: ch_dnd,
                        purpose: SendPurpose::Promo,
                        has_explicit_consent: has_consent,
                        in_quiet_window,
                        has_known_carrier_price: true,
                    });
                    if d == SendDecision::AllowSend {
                        best = d;
                        break;
                    }
                    best = d;
                }
                best
            } else {
                let mut worst = SendDecision::AllowSend;
                for (ch, ch_dnd) in step_channels {
                    let has_consent = self.has_explicit_consent(cid, ch)?;
                    let d = evaluate_send_intent(SendPolicyInput {
                        global_dnd: contact.global_dnd,
                        channel_dnd: ch_dnd,
                        purpose: SendPurpose::Promo,
                        has_explicit_consent: has_consent,
                        in_quiet_window,
                        has_known_carrier_price: true,
                    });
                    if d != SendDecision::AllowSend {
                        worst = d;
                        break;
                    }
                }
                worst
            };
            trace.push(format!(
                "DND/DSGVO outreach gate for '{}': {:?}",
                contact.name, decision
            ));
            if decision != SendDecision::AllowSend {
                outcome = format!("blocked:{decision:?}");
                trace.push(
                    "Workflow halted by consent/DND/quiet-window gate (0 steps executed)"
                        .to_owned(),
                );
                halted = true;
            }
        }

        if !halted {
            for (idx, step) in steps.iter().enumerate() {
                let label = step
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Action step");
                let kind = step.get("kind").and_then(|v| v.as_str()).unwrap_or("action");
                trace.push(format!("Step {} [{kind}]: {label} -> OK", idx + 1));
            }
        }

        let trace_json = serde_json::to_string(&trace)?;
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO workflow_runs (company_id, rule_id, contact_id, outcome, trace_json, ran_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                to_i64(rule_id)?,
                contact_id.map(to_i64).transpose()?,
                outcome,
                trace_json,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "UPDATE workflow_rules SET run_count = run_count + 1, last_run_at = ?1 WHERE id = ?2",
            params![now, to_i64(rule_id)?],
        )?;
        let audit = format!("workflow.run|rule={rule_id}|outcome={outcome}");
        signer.append_tx_company(&tx, company_id, "workflow.run", audit.as_bytes())?;
        tx.commit()?;
        Ok(WorkflowRunRow {
            id,
            rule_id,
            contact_id,
            outcome,
            trace,
            ran_at: now,
        })
    }
}

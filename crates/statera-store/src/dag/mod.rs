//! Wave 1.2 Persistent Workflow DAG Engine (`D13`):
//! Durable `workflow_enrollments` + `workflow_timers` state machine supporting Waits, If/Else
//! branches, deterministic A/B Splits, Drip intervals, Goals, and real CRM/Outbox/Task/Quote/
//! Sign/CAPI/Webhook actions — loop-bounded & DND/retire-answered enforced by Lean 4.

mod actions;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::transports::{DagStepDecision, decide_dag_step};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DagNode {
    #[serde(default)]
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub seconds: u64,
    #[serde(default)]
    pub field: String,
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub then_next: Option<String>,
    #[serde(default)]
    pub else_next: Option<String>,
    #[serde(default)]
    pub variant_a_pct: u8,
    #[serde(default)]
    pub a_next: Option<String>,
    #[serde(default)]
    pub b_next: Option<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub delta: i64,
    #[serde(default)]
    pub stage_name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub amount_minor: u64,
    #[serde(default)]
    pub template_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowEnrollmentRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub rule_id: u64,
    pub contact_id: u64,
    pub thread_key: String,
    pub current_node_id: String,
    pub status: String,
    pub step_count: u32,
    pub max_steps: u32,
    pub vars_json: String,
    pub trace_json: String,
    pub last_error: String,
    pub enrolled_at: String,
    pub updated_at: String,
}

pub(super) enum NodeStepOutcome {
    Advance(Option<String>),
    SuspendWaiting(String),
    StopWithStatus(&'static str),
}

fn map_enrollment(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkflowEnrollmentRow> {
    Ok(WorkflowEnrollmentRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
        rule_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
        contact_id: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
        thread_key: r.get(4)?,
        current_node_id: r.get(5)?,
        status: r.get(6)?,
        step_count: u32::try_from(r.get::<_, i64>(7)?).unwrap_or(0),
        max_steps: u32::try_from(r.get::<_, i64>(8)?).unwrap_or(64),
        vars_json: r.get(9)?,
        trace_json: r.get(10)?,
        last_error: r.get(11)?,
        enrolled_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

fn normalize_nodes(steps_json: &str) -> Vec<DagNode> {
    let mut nodes: Vec<DagNode> = serde_json::from_str(steps_json).unwrap_or_default();
    for (idx, n) in nodes.iter_mut().enumerate() {
        if n.id.trim().is_empty() {
            n.id = format!("n{idx}");
        }
    }
    let ids: Vec<String> = nodes.iter().map(|n| n.id.clone()).collect();
    for (idx, n) in nodes.iter_mut().enumerate() {
        if n.next.is_none()
            && !matches!(n.kind.as_str(), "if_else" | "branch" | "ab_split")
            && idx + 1 < ids.len()
        {
            n.next = Some(ids[idx + 1].clone());
        }
    }
    nodes
}

impl StateraDb {
    pub fn get_workflow_enrollment(
        &self,
        enrollment_id: u64,
    ) -> Result<WorkflowEnrollmentRow, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, rule_id, contact_id, thread_key, current_node_id, status,
                        step_count, max_steps, vars_json, trace_json, last_error, enrolled_at, updated_at
                 FROM workflow_enrollments WHERE id = ?1",
                params![to_i64(enrollment_id)?],
                map_enrollment,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("workflow enrollment #{enrollment_id}")))
    }

    pub fn list_workflow_enrollments(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<WorkflowEnrollmentRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, rule_id, contact_id, thread_key, current_node_id, status,
                    step_count, max_steps, vars_json, trace_json, last_error, enrolled_at, updated_at
             FROM workflow_enrollments WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], map_enrollment)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Enroll a contact into a persistent workflow DAG and run until completion or Wait timer.
    pub fn enroll_workflow_dag(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        contact_id: u64,
        vars_json: &str,
        quiet_override: Option<bool>,
    ) -> Result<WorkflowEnrollmentRow, StoreError> {
        if !self.is_module_enabled(company_id, "growth-automation")? {
            return Err(StoreError::Forbidden(
                "Module 'growth-automation' is disabled; cannot enroll workflow DAG".to_owned(),
            ));
        }
        let contact = self.get_crm_contact(contact_id)?;
        if contact.company_id != company_id {
            return Err(StoreError::Forbidden(format!(
                "contact #{contact_id} does not belong to company #{company_id}"
            )));
        }
        let rules = self.list_workflow_rules(company_id)?;
        let rule = rules
            .into_iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| StoreError::NotFound(format!("workflow rule #{rule_id}")))?;
        let nodes = normalize_nodes(&rule.steps_json);
        let first_id = nodes
            .first()
            .map_or_else(|| "done".to_owned(), |n| n.id.clone());
        let now = Utc::now().to_rfc3339();
        let thread_key = format!("wf:{rule_id}:c:{contact_id}");
        self.conn_ref().execute(
            "INSERT INTO workflow_enrollments
             (company_id, rule_id, contact_id, thread_key, current_node_id, status, step_count, max_steps, vars_json, trace_json, last_error, enrolled_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'active', 0, 64, ?6, '[]', '', ?7, ?7)",
            params![
                to_i64(company_id)?,
                to_i64(rule_id)?,
                to_i64(contact_id)?,
                thread_key,
                first_id,
                vars_json,
                now
            ],
        )?;
        let enr_id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.step_workflow_enrollment(enr_id, quiet_override)
    }

    /// Resume all due `workflow_timers` (`wake_at <= now`, `fired = 0`), surviving restarts.
    pub fn process_due_workflow_timers(
        &mut self,
        limit: usize,
        quiet_override: Option<bool>,
    ) -> Result<u64, StoreError> {
        self.process_due_workflow_timers_scoped(None, limit, quiet_override)
    }

    /// Resume due `workflow_timers` optionally scoped to one `company_id`, isolating per-enrollment errors.
    pub fn process_due_workflow_timers_scoped(
        &mut self,
        company_filter: Option<CompanyId>,
        limit: usize,
        quiet_override: Option<bool>,
    ) -> Result<u64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let lim = i64::try_from(limit.max(1)).unwrap_or(50);
        let due: Vec<(i64, i64)> = if let Some(cid) = company_filter {
            let mut stmt = self.conn_ref().prepare(
                "SELECT t.id, t.enrollment_id FROM workflow_timers t
                 WHERE t.company_id = ?1 AND t.fired = 0 AND t.wake_at <= ?2
                   AND EXISTS (SELECT 1 FROM company_modules cm WHERE cm.company_id = t.company_id AND cm.module_id = 'growth-automation' AND cm.enabled = 1)
                 ORDER BY t.id ASC LIMIT ?3",
            )?;
            stmt.query_map(params![to_i64(cid)?, now, lim], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            let mut stmt = self.conn_ref().prepare(
                "SELECT t.id, t.enrollment_id FROM workflow_timers t
                 WHERE t.fired = 0 AND t.wake_at <= ?1
                   AND EXISTS (SELECT 1 FROM company_modules cm WHERE cm.company_id = t.company_id AND cm.module_id = 'growth-automation' AND cm.enabled = 1)
                 ORDER BY t.id ASC LIMIT ?2",
            )?;
            stmt.query_map(params![now, lim], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut resumed = 0_u64;
        for (timer_id, enr_id_i) in due {
            let Ok(enr_id) = to_u64(enr_id_i) else { continue };
            let Ok(enr) = self.get_workflow_enrollment(enr_id) else { continue };
            if !self.is_module_enabled(enr.company_id, "growth-automation")? {
                continue;
            }
            self.conn_ref().execute(
                "UPDATE workflow_timers SET fired = 1 WHERE id = ?1",
                params![timer_id],
            )?;
            if enr.status == "waiting" {
                self.conn_ref().execute(
                    "UPDATE workflow_enrollments SET status = 'active', updated_at = ?1 WHERE id = ?2",
                    params![Utc::now().to_rfc3339(), enr_id_i],
                )?;
                match self.step_workflow_enrollment(enr_id, quiet_override) {
                    Ok(_) => resumed += 1,
                    Err(e) => {
                        let _ = self.conn_ref().execute(
                            "UPDATE workflow_enrollments SET status = 'error', last_error = ?1, updated_at = ?2 WHERE id = ?3",
                            params![e.to_string(), Utc::now().to_rfc3339(), enr_id_i],
                        );
                    }
                }
            }
        }
        Ok(resumed)
    }

    /// Advance an active enrollment across typed DAG nodes until completion, Wait, or Lean guard halt.
    pub fn step_workflow_enrollment(
        &mut self,
        enrollment_id: u64,
        quiet_override: Option<bool>,
    ) -> Result<WorkflowEnrollmentRow, StoreError> {
        let mut enr = self.get_workflow_enrollment(enrollment_id)?;
        if enr.status != "active" || !self.is_module_enabled(enr.company_id, "growth-automation")? {
            return Ok(enr);
        }
        let rules = self.list_workflow_rules(enr.company_id)?;
        let rule = rules
            .into_iter()
            .find(|r| r.id == enr.rule_id)
            .ok_or_else(|| StoreError::NotFound(format!("workflow rule #{}", enr.rule_id)))?;
        let nodes = normalize_nodes(&rule.steps_json);
        let mut trace: Vec<String> = serde_json::from_str(&enr.trace_json).unwrap_or_default();
        let vars: Value = serde_json::from_str(&enr.vars_json).unwrap_or_else(|_| json!({}));

        loop {
            let contact = self.get_crm_contact(enr.contact_id)?;
            if contact.company_id != enr.company_id {
                return Err(StoreError::Forbidden(format!(
                    "contact #{} does not belong to company #{}",
                    enr.contact_id, enr.company_id
                )));
            }
            let answered =
                self.is_thread_answered(enr.company_id, Some(enr.contact_id), &enr.enrolled_at)?;
            match decide_dag_step(contact.global_dnd, answered, enr.step_count, enr.max_steps) {
                DagStepDecision::CancelledDnd => {
                    "cancelled_dnd".clone_into(&mut enr.status);
                    trace.push("HALTED: contact global_dnd active".to_owned());
                    break;
                }
                DagStepDecision::CancelledAnswered => {
                    "cancelled_answered".clone_into(&mut enr.status);
                    trace.push("HALTED: inbound reply received (retire_answered)".to_owned());
                    break;
                }
                DagStepDecision::HaltedStepLimit => {
                    "halted_step_limit".clone_into(&mut enr.status);
                    trace.push(format!("HALTED: loop bound {} reached", enr.max_steps));
                    break;
                }
                DagStepDecision::ExecuteNode => {}
            }

            let Some(node) = nodes.iter().find(|n| n.id == enr.current_node_id).cloned() else {
                "completed".clone_into(&mut enr.status);
                break;
            };
            enr.step_count = enr.step_count.saturating_add(1);

            let step_res = match self.execute_dag_node(&enr, &contact, &node, &vars, quiet_override, &mut trace) {
                Ok(out) => out,
                Err(err) => {
                    "error".clone_into(&mut enr.status);
                    enr.last_error = err.to_string();
                    enr.trace_json = serde_json::to_string(&trace).unwrap_or_else(|_| "[]".to_owned());
                    enr.updated_at = Utc::now().to_rfc3339();
                    let _ = self.conn_ref().execute(
                        "UPDATE workflow_enrollments SET current_node_id = ?1, status = 'error', step_count = ?2, trace_json = ?3, last_error = ?4, updated_at = ?5 WHERE id = ?6",
                        params![enr.current_node_id, i64::from(enr.step_count), enr.trace_json, enr.last_error, enr.updated_at, to_i64(enr.id)?],
                    );
                    return Err(err);
                }
            };
            match step_res {
                NodeStepOutcome::Advance(Some(nid)) if !nid.is_empty() && nid != "done" => {
                    enr.current_node_id = nid;
                }
                NodeStepOutcome::Advance(_) => {
                    "completed".clone_into(&mut enr.status);
                    break;
                }
                NodeStepOutcome::SuspendWaiting(next_after) => {
                    enr.current_node_id = next_after;
                    "waiting".clone_into(&mut enr.status);
                    break;
                }
                NodeStepOutcome::StopWithStatus(st) => {
                    st.clone_into(&mut enr.status);
                    break;
                }
            }
        }

        enr.trace_json = serde_json::to_string(&trace)?;
        enr.updated_at = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE workflow_enrollments
             SET current_node_id = ?1, status = ?2, step_count = ?3, trace_json = ?4, last_error = ?5, updated_at = ?6
             WHERE id = ?7",
            params![
                enr.current_node_id,
                enr.status,
                i64::from(enr.step_count),
                enr.trace_json,
                enr.last_error,
                enr.updated_at,
                to_i64(enr.id)?
            ],
        )?;
        Ok(enr)
    }
}

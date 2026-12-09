//! Typed Wave 1.2 DAG node executor performing real SQLite mutations & durable outbox enqueues.

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use statera_core::attribution::AdDestination;
use statera_core::growth::OppStatus;
use statera_pqc::sha3_256_hex;

use crate::dag::{DagNode, NodeStepOutcome, WorkflowEnrollmentRow};
use crate::db::{StateraDb, StoreError, to_i64};
use crate::slice6::CrmContactRow;
use crate::slice34::NewSalesOrder;
use crate::slice7::CapiDispatchRequest;
use crate::slice9::is_berlin_quiet_window;
use crate::transports::NewOutboxJob;

fn eval_branch_condition(field: &str, op: &str, target: &str, actual: &str) -> bool {
    let a = actual.trim();
    let t = target.trim();
    match op.trim().to_ascii_lowercase().as_str() {
        "eq" | "==" | "" => a.eq_ignore_ascii_case(t),
        "neq" | "!=" => !a.eq_ignore_ascii_case(t),
        "contains" => a.to_ascii_lowercase().contains(&t.to_ascii_lowercase()),
        "gte" | ">=" => matches!((a.parse::<i64>(), t.parse::<i64>()), (Ok(av), Ok(tv)) if av >= tv),
        "gt" | ">" => matches!((a.parse::<i64>(), t.parse::<i64>()), (Ok(av), Ok(tv)) if av > tv),
        "lt" | "<" => matches!((a.parse::<i64>(), t.parse::<i64>()), (Ok(av), Ok(tv)) if av < tv),
        _ => field.eq_ignore_ascii_case(t),
    }
}

impl StateraDb {
    fn has_any_active_consent(&self, contact_id: u64) -> Result<bool, StoreError> {
        let cnt: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_consent WHERE contact_id = ?1 AND revoked_at IS NULL",
            params![to_i64(contact_id)?],
            |r| r.get(0),
        )?;
        Ok(cnt > 0)
    }

    fn load_contact_meta_fields(&self, contact_id: u64) -> Result<(u32, String, String), StoreError> {
        let row: Option<(i64, String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT lead_score, segment, preferred_venue FROM crm_contacts WHERE id = ?1",
                params![to_i64(contact_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(row.map_or_else(
            || (50, String::new(), String::new()),
            |(sc, seg, ven)| (u32::try_from(sc.max(0)).unwrap_or(50), seg, ven),
        ))
    }

    pub(super) fn execute_dag_node(
        &mut self,
        enr: &WorkflowEnrollmentRow,
        contact: &CrmContactRow,
        node: &DagNode,
        vars: &Value,
        quiet_override: Option<bool>,
        trace: &mut Vec<String>,
    ) -> Result<NodeStepOutcome, StoreError> {
        let (lead_score, segment, venue) = self.load_contact_meta_fields(enr.contact_id)?;
        match node.kind.as_str() {
            "guard" => {
                let quiet = quiet_override.unwrap_or_else(|| is_berlin_quiet_window(Utc::now()));
                let has_consent = self.has_any_active_consent(enr.contact_id)?;
                if quiet || !has_consent {
                    trace.push(format!(
                        "[{}] BLOCKED: consent={has_consent} quiet={quiet}",
                        node.id
                    ));
                    return Ok(NodeStepOutcome::StopWithStatus("cancelled_dnd"));
                }
                trace.push(format!("[{}] guard passed (DSGVO + Berlin TZ)", node.id));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "wait" | "drip" => {
                let secs = i64::try_from(node.seconds).unwrap_or(0);
                let wake = (Utc::now() + Duration::seconds(secs)).to_rfc3339();
                let next_after = node.next.clone().unwrap_or_else(|| "done".to_owned());
                self.conn_ref().execute(
                    "INSERT INTO workflow_timers (enrollment_id, company_id, wake_at, fired, created_at)
                     VALUES (?1, ?2, ?3, 0, ?4)",
                    params![
                        to_i64(enr.id)?,
                        to_i64(enr.company_id)?,
                        wake,
                        Utc::now().to_rfc3339()
                    ],
                )?;
                trace.push(format!("[{}] suspended for {secs}s (wake_at={wake})", node.id));
                Ok(NodeStepOutcome::SuspendWaiting(next_after))
            }
            "if_else" | "branch" => {
                let actual = match node.field.as_str() {
                    "lead_score" => lead_score.to_string(),
                    "segment" => segment,
                    "venue" | "preferred_venue" => venue,
                    "tags" => contact.tags.join(","),
                    "email" => contact.email_lower.clone(),
                    other => vars
                        .get(other)
                        .and_then(|v| v.as_str().map(str::to_owned).or_else(|| Some(v.to_string())))
                        .unwrap_or_default(),
                };
                let matched = eval_branch_condition(&node.field, &node.op, &node.value, &actual);
                trace.push(format!(
                    "[{}] branch {} {} {} (actual={actual}) -> {}",
                    node.id,
                    node.field,
                    node.op,
                    node.value,
                    if matched { "then" } else { "else" }
                ));
                Ok(NodeStepOutcome::Advance(if matched {
                    node.then_next.clone()
                } else {
                    node.else_next.clone()
                }))
            }
            "ab_split" => {
                let h = sha3_256_hex(format!("ab|{}|{}", enr.id, node.id).as_bytes());
                let bucket = u8::from_str_radix(&h[..2], 16).unwrap_or(0) % 100;
                let pct = if node.variant_a_pct == 0 {
                    50
                } else {
                    node.variant_a_pct.min(100)
                };
                let pick_a = bucket < pct;
                trace.push(format!(
                    "[{}] ab_split bucket={bucket} < {pct}% -> {}",
                    node.id,
                    if pick_a { "A" } else { "B" }
                ));
                Ok(NodeStepOutcome::Advance(if pick_a {
                    node.a_next.clone()
                } else {
                    node.b_next.clone()
                }))
            }
            "goal" => {
                if !node.tag.is_empty()
                    && contact.tags.iter().any(|t| t.eq_ignore_ascii_case(&node.tag))
                {
                    trace.push(format!("[{}] GOAL MET (tag={})", node.id, node.tag));
                    return Ok(NodeStepOutcome::StopWithStatus("goal_met"));
                }
                trace.push(format!("[{}] goal check continuing", node.id));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "email" | "whatsapp" | "sms" | "webhook" => {
                let dest = match node.kind.as_str() {
                    "email" => contact.email_lower.clone(),
                    "whatsapp" | "sms" => contact.phone_e164.clone(),
                    _ => node.url.clone(),
                };
                let body_txt = if node.body.is_empty() {
                    node.label.clone()
                } else {
                    node.body.clone()
                };
                let payload = json!({
                    "body": body_txt,
                    "contact_id": enr.contact_id,
                    "enrollment_id": enr.id,
                    "node_id": node.id
                })
                .to_string();
                let idem = format!("wf:{}:{}:{}", enr.id, node.id, enr.step_count);
                let job = self.enqueue_outbox_job(&NewOutboxJob {
                    company_id: enr.company_id,
                    channel: &node.kind,
                    contact_id: Some(enr.contact_id),
                    thread_key: &enr.thread_key,
                    destination: &dest,
                    subject: if node.subject.is_empty() {
                        &node.label
                    } else {
                        &node.subject
                    },
                    payload_json: &payload,
                    idempotency_key: &idem,
                    max_attempts: 5,
                })?;
                trace.push(format!(
                    "[{}] enqueued {} outbox job #{}",
                    node.id, node.kind, job.id
                ));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "tag" => {
                let t = if node.tag.is_empty() {
                    node.label.clone()
                } else {
                    node.tag.clone()
                };
                if !t.is_empty() {
                    let mut tags = contact.tags.clone();
                    if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                        tags.push(t.clone());
                        self.update_contact_tags(enr.company_id, enr.contact_id, &tags)?;
                    }
                }
                trace.push(format!("[{}] added tag '{t}'", node.id));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "score" => {
                let cur = i64::from(lead_score);
                let next_sc = (cur + node.delta).clamp(0, 100);
                self.conn_ref().execute(
                    "UPDATE crm_contacts SET lead_score = ?1 WHERE id = ?2",
                    params![next_sc, to_i64(enr.contact_id)?],
                )?;
                trace.push(format!("[{}] lead_score -> {next_sc}", node.id));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "task" => {
                let title = if node.label.is_empty() {
                    format!("Workflow follow-up for {}", contact.name)
                } else {
                    node.label.clone()
                };
                let _ = self.create_project_task(
                    enr.company_id,
                    "Workflow Actions",
                    &venue,
                    &title,
                    &format!("Auto-created by DAG enrollment #{}", enr.id),
                    "Team",
                    "high",
                    &Utc::now().format("%Y-%m-%d").to_string(),
                    None,
                )?;
                trace.push(format!("[{}] created task '{title}'", node.id));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "stage" => {
                if let Some(opp) = self
                    .list_crm_opportunities(enr.company_id)?
                    .into_iter()
                    .find(|o| o.contact_id == enr.contact_id && o.status == OppStatus::Open)
                {
                    let stg = if node.stage_name.is_empty() {
                        node.label.clone()
                    } else {
                        node.stage_name.clone()
                    };
                    self.conn_ref().execute(
                        "UPDATE crm_opportunities SET stage_name = ?1 WHERE id = ?2 AND company_id = ?3",
                        params![stg, to_i64(opp.id)?, to_i64(enr.company_id)?],
                    )?;
                    trace.push(format!("[{}] moved opp #{} -> '{stg}'", node.id, opp.id));
                }
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "quote" => {
                let amt = node.amount_minor.max(1000);
                let ord = self.create_sales_order(&NewSalesOrder {
                    company_id: enr.company_id,
                    reference: &format!("WF-QT-{}-{}", enr.id, enr.step_count),
                    buyer_name: &contact.name,
                    buyer_vat: "",
                    product_id: 1,
                    qty: 1,
                    unit_net_minor: amt,
                    vat_rate_bps: 1900,
                })?;
                trace.push(format!("[{}] created quote {}", node.id, ord.reference));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            "capi" => {
                let _ = self.queue_capi_conversion(&CapiDispatchRequest {
                    company_id: enr.company_id,
                    contact_id: enr.contact_id,
                    destination: AdDestination::MetaCapi,
                    event_name: if node.label.is_empty() {
                        "Lead".to_owned()
                    } else {
                        node.label.clone()
                    },
                    event_id: format!("wf-{}-{}", enr.id, enr.step_count),
                    source_doc: format!("wf-{}", enr.id),
                    requires_posted_revenue: node.amount_minor > 0,
                    source_posted: true,
                    revenue_minor: node.amount_minor,
                })?;
                trace.push(format!("[{}] queued DSGVO-gated CAPI event", node.id));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
            other => {
                trace.push(format!("[{}] action '{other}': {}", node.id, node.label));
                Ok(NodeStepOutcome::Advance(node.next.clone()))
            }
        }
    }
}

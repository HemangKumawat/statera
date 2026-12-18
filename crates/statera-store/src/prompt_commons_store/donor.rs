//! Donor capacity settings & deterministic T-24h reset-window auto-distributor.

#![forbid(unsafe_code)]

use rusqlite::{TransactionBehavior, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::prompt_commons::{
    DEFAULT_LEASE_SEC, DEFAULT_WINDOW_SEC, can_auto_assign,
};

use super::{
    DONOR_COLS, DonorRow, TASK_COLS, TaskRow, current_unix_sec, i64_to_u64, load_donor, now_rfc,
    read_donor, read_task,
};
use crate::db::{StateraDb, StoreError, to_i64};
use crate::decision_inbox_store::ProposeDecisionInput;

#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent user opt-in and routing schedule toggles"
)]
pub struct UpsertDonorInput<'a> {
    pub opted_in: bool,
    pub auto_distribute: bool,
    pub reset_at_sec: u64,
    pub window_sec: u64,
    pub max_per_cycle: u32,
    pub allow_internal: bool,
    pub tools_csv: &'a str,
    pub notes: &'a str,
    pub reset_cycle_counter: bool,
}

#[derive(Debug)]
struct AssignedRecord {
    task_id: i64,
    title: String,
    donor_id: u64,
    donor_email: String,
    lease_expires_sec: u64,
}

impl StateraDb {
    /// Save or update a volunteer's personal spare-AI-credit schedule (zero credentials stored).
    pub fn pc_upsert_donor(
        &mut self,
        company_id: CompanyId,
        user_id: u64,
        email: &str,
        input: &UpsertDonorInput<'_>,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let now_sec = current_unix_sec();
        let now = now_rfc();
        let window_sec = if input.window_sec == 0 {
            DEFAULT_WINDOW_SEC
        } else {
            input.window_sec.clamp(60, 604_800)
        };
        let max_per_cycle = input.max_per_cycle.clamp(1, 50);
        let existing = load_donor(&self.conn, cid, uid)?;
        let used_in_cycle = match existing {
            Some(prev) if !input.reset_cycle_counter && prev.reset_at_sec == input.reset_at_sec => {
                prev.used_in_cycle
            }
            _ => 0,
        };
        let reset_i = to_i64(input.reset_at_sec)?;
        let win_i = to_i64(window_sec)?;
        let used_i = i64::from(used_in_cycle);
        let max_i = i64::from(max_per_cycle);

        self.conn.execute(
            "INSERT INTO prompt_commons_donors (
                company_id, user_id, email, opted_in, auto_distribute, reset_at_sec, window_sec,
                used_in_cycle, max_per_cycle, allow_internal, tools_csv, notes, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(company_id, user_id) DO UPDATE SET
                email = excluded.email,
                opted_in = excluded.opted_in,
                auto_distribute = excluded.auto_distribute,
                reset_at_sec = excluded.reset_at_sec,
                window_sec = excluded.window_sec,
                used_in_cycle = excluded.used_in_cycle,
                max_per_cycle = excluded.max_per_cycle,
                allow_internal = excluded.allow_internal,
                tools_csv = excluded.tools_csv,
                notes = excluded.notes,
                updated_at = excluded.updated_at",
            params![
                cid,
                uid,
                email.trim(),
                i64::from(input.opted_in),
                i64::from(input.auto_distribute),
                reset_i,
                win_i,
                used_i,
                max_i,
                i64::from(input.allow_internal),
                input.tools_csv.trim(),
                input.notes.trim(),
                now,
            ],
        )?;

        let saved = load_donor(&self.conn, cid, uid)?
            .ok_or_else(|| StoreError::NotFound("donor config after upsert".to_owned()))?;
        Ok(json!({ "donor": saved.to_json(now_sec) }))
    }

    /// Requeue expired leases and auto-assign open heavy/mega prompts to opted-in donors
    /// currently inside their configured pre-reset window (default T-24h).
    pub fn pc_run_distribute(
        &mut self,
        company_id: CompanyId,
        now_sec_override: Option<u64>,
        max_assignments: usize,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let now_sec = now_sec_override.unwrap_or_else(current_unix_sec);
        let now_i = to_i64(now_sec)?;
        let now = now_rfc();
        let cap = max_assignments.clamp(1, 100);
        let lease_expires_sec = now_sec.saturating_add(DEFAULT_LEASE_SEC);
        let lease_exp_i = to_i64(lease_expires_sec)?;

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let expired_requeued = tx.execute(
            "UPDATE prompt_commons_tasks
             SET status = 'open', assigned_donor_id = 0, assigned_donor_email = '',
                 lease_expires_sec = 0, updated_at = ?1
             WHERE company_id = ?2 AND status = 'assigned'
               AND lease_expires_sec > 0 AND lease_expires_sec <= ?3",
            params![now, cid, now_i],
        )?;

        let mut donors: Vec<DonorRow> = {
            let sql = format!(
                "SELECT {DONOR_COLS} FROM prompt_commons_donors
                 WHERE company_id = ?1 AND opted_in = 1 AND auto_distribute = 1
                 ORDER BY used_in_cycle ASC, reset_at_sec ASC, user_id ASC"
            );
            let mut stmt = tx.prepare(&sql)?;
            stmt.query_map(params![cid], read_donor)?
                .collect::<Result<Vec<_>, _>>()?
        };

        let open_tasks: Vec<TaskRow> = {
            let sql = format!(
                "SELECT {TASK_COLS} FROM prompt_commons_tasks
                 WHERE company_id = ?1 AND status = 'open'
                 ORDER BY is_heavy DESC, id ASC"
            );
            let mut stmt = tx.prepare(&sql)?;
            stmt.query_map(params![cid], read_task)?
                .collect::<Result<Vec<_>, _>>()?
        };

        let mut assigned: Vec<AssignedRecord> = Vec::new();
        for task in &open_tasks {
            if assigned.len() >= cap {
                break;
            }
            let t_state = task.to_state();
            let chosen_idx = donors
                .iter()
                .position(|d| can_auto_assign(&d.to_policy(), &t_state, now_sec));
            let Some(idx) = chosen_idx else {
                continue;
            };
            let donor_uid = donors[idx].user_id;
            let donor_email = donors[idx].email.clone();
            tx.execute(
                "UPDATE prompt_commons_tasks
                 SET status = 'assigned', assigned_donor_id = ?1, assigned_donor_email = ?2,
                     lease_expires_sec = ?3, updated_at = ?4
                 WHERE company_id = ?5 AND id = ?6 AND status = 'open'",
                params![donor_uid, donor_email, lease_exp_i, now, cid, task.id],
            )?;
            donors[idx].used_in_cycle = donors[idx].used_in_cycle.saturating_add(1);
            let next_used = i64::from(donors[idx].used_in_cycle);
            tx.execute(
                "UPDATE prompt_commons_donors
                 SET used_in_cycle = ?1, updated_at = ?2
                 WHERE company_id = ?3 AND user_id = ?4",
                params![next_used, now, cid, donor_uid],
            )?;
            donors.sort_by_key(|d| (d.used_in_cycle, d.reset_at_sec, d.user_id));
            assigned.push(AssignedRecord {
                task_id: task.id,
                title: task.title.clone(),
                donor_id: i64_to_u64(donor_uid),
                donor_email,
                lease_expires_sec,
            });
        }
        tx.commit()?;

        let inbox_on = self
            .is_module_enabled(company_id, "decision-inbox")
            .unwrap_or(false);
        let mut results = Vec::with_capacity(assigned.len());
        for rec in &assigned {
            let mut inbox_notified = false;
            if inbox_on && rec.donor_id > 0 {
                let dedupe = format!("prompt-assign-{}-u{}", rec.task_id, rec.donor_id);
                let title = format!("Spare AI Credit Task: {}", rec.title);
                let mut prop = ProposeDecisionInput::new(
                    "agent_tool",
                    &dedupe,
                    &title,
                    "Your configured AI reset window is open and auto-distribution matched this mega-prompt.",
                    "Run locally on your own AI tool or CLI/MCP and paste the result back; release anytime to return to queue.",
                );
                prop.floor = "open";
                prop.undo_class = "local";
                prop.draft_verb = "keep_local";
                prop.has_inverse = true;
                prop.rollback_text = "Release the task in AI Commons to return it to the open queue.";
                inbox_notified = self.di_propose(company_id, rec.donor_id, &prop).is_ok();
            }
            results.push(json!({
                "task_id": rec.task_id,
                "title": rec.title,
                "donor_id": rec.donor_id,
                "donor_email": rec.donor_email,
                "lease_expires_sec": rec.lease_expires_sec,
                "inbox_notified": inbox_notified,
            }));
        }

        Ok(json!({
            "now_sec": now_sec,
            "expired_requeued": expired_requeued,
            "assigned_count": results.len(),
            "assignments": results,
        }))
    }
}

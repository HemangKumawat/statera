//! Verbatim mega-prompt submission, manual claim, release, and completion.
//!
//! Prompts are stored and delivered byte-for-byte verbatim — never rewritten or scrubbed.

#![forbid(unsafe_code)]

use rusqlite::params;
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::prompt_commons::{
    DEFAULT_LEASE_SEC, PromptSensitivity, can_manual_claim, sensitivity_admissible,
};

use super::{current_unix_sec, i64_to_u64, load_donor, load_task, now_rfc};
use crate::db::{StateraDb, StoreError, to_i64};
use crate::decision_inbox_store::ProposeDecisionInput;

#[derive(Debug, Clone)]
pub struct SubmitPromptInput<'a> {
    pub title: &'a str,
    pub prompt_body: &'a str,
    pub expected_output: &'a str,
    pub sensitivity: &'a str,
    pub is_heavy: bool,
    pub preferred_tools: &'a str,
    pub tags: &'a str,
}

impl StateraDb {
    /// Submit a mega-prompt request verbatim (zero alteration of `prompt_body`).
    pub fn pc_submit_task(
        &mut self,
        company_id: CompanyId,
        requester_id: u64,
        requester_email: &str,
        input: &SubmitPromptInput<'_>,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(requester_id)?;
        let title = input.title.trim();
        if title.is_empty() || title.chars().count() > 200 {
            return Err(StoreError::Integrity(
                "Prompt title must be 1..=200 characters".to_owned(),
            ));
        }
        if input.prompt_body.trim().is_empty() {
            return Err(StoreError::Integrity(
                "Prompt text cannot be empty".to_owned(),
            ));
        }
        if input.prompt_body.len() > 256_000 {
            return Err(StoreError::Integrity(
                "Prompt text exceeds 256 KB limit".to_owned(),
            ));
        }

        let sens_raw = if input.sensitivity.trim().is_empty() {
            "public_seva"
        } else {
            input.sensitivity
        };
        let sens = PromptSensitivity::parse_strict(sens_raw);
        if !sensitivity_admissible(sens) {
            return Err(StoreError::Forbidden(
                "Restricted sensitivity tag cannot be routed through external AI Commons (PromptCommonsSafety.lean)"
                    .to_owned(),
            ));
        }

        let now = now_rfc();
        self.conn.execute(
            "INSERT INTO prompt_commons_tasks (
                company_id, requester_id, requester_email, title, prompt_body, expected_output,
                sensitivity, is_heavy, preferred_tools, tags, status, created_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'open',?11,?11)",
            params![
                cid,
                uid,
                requester_email.trim(),
                title,
                input.prompt_body,
                input.expected_output.trim(),
                sens.as_str(),
                i64::from(input.is_heavy),
                input.preferred_tools.trim(),
                input.tags.trim(),
                now,
            ],
        )?;
        let task_id = self.conn.last_insert_rowid();
        let saved = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound("prompt task after insert".to_owned()))?;
        Ok(json!({ "task": saved.to_json() }))
    }

    /// Manually claim an open (or expired-lease) prompt task as an opted-in donor.
    pub fn pc_claim_task(
        &mut self,
        company_id: CompanyId,
        task_id: i64,
        user_id: u64,
        email: &str,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let now_sec = current_unix_sec();
        let donor = load_donor(&self.conn, cid, uid)?.ok_or_else(|| {
            StoreError::Forbidden(
                "Enable 'Share my spare AI capacity' in My Spare Capacity before claiming a prompt"
                    .to_owned(),
            )
        })?;
        let task = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound(format!("prompt task #{task_id}")))?;

        if !can_manual_claim(&donor.to_policy(), &task.to_state(), now_sec) {
            return Err(StoreError::Forbidden(
                "Task cannot be claimed (either already leased/completed, not opted in, or requires internal-team opt-in)"
                    .to_owned(),
            ));
        }

        let lease_exp = to_i64(now_sec.saturating_add(DEFAULT_LEASE_SEC))?;
        let now = now_rfc();
        self.conn.execute(
            "UPDATE prompt_commons_tasks
             SET status = 'assigned', assigned_donor_id = ?1, assigned_donor_email = ?2,
                 lease_expires_sec = ?3, updated_at = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![uid, email.trim(), lease_exp, now, cid, task_id],
        )?;
        let updated = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound(format!("prompt task #{task_id}")))?;
        Ok(json!({ "task": updated.to_json() }))
    }

    /// Release an assigned prompt back to the open queue.
    pub fn pc_release_task(
        &mut self,
        company_id: CompanyId,
        task_id: i64,
        user_id: u64,
        is_owner: bool,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let task = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound(format!("prompt task #{task_id}")))?;
        if task.status != "assigned" {
            return Err(StoreError::Conflict(
                "Only an assigned prompt can be released back to the queue".to_owned(),
            ));
        }
        if task.assigned_donor_id != uid && !is_owner {
            return Err(StoreError::Forbidden(
                "Only the assigned volunteer or a Workspace Admin can release this prompt"
                    .to_owned(),
            ));
        }
        let now = now_rfc();
        self.conn.execute(
            "UPDATE prompt_commons_tasks
             SET status = 'open', assigned_donor_id = 0, assigned_donor_email = '',
                 lease_expires_sec = 0, updated_at = ?1
             WHERE company_id = ?2 AND id = ?3",
            params![now, cid, task_id],
        )?;
        let updated = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound(format!("prompt task #{task_id}")))?;
        Ok(json!({ "task": updated.to_json() }))
    }

    /// Complete a prompt task with verbatim `result_md` and notify requester in Decision Inbox.
    pub fn pc_complete_task(
        &mut self,
        company_id: CompanyId,
        task_id: i64,
        user_id: u64,
        email: &str,
        is_owner: bool,
        result_md: &str,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        if result_md.trim().is_empty() {
            return Err(StoreError::Integrity(
                "Result cannot be empty when completing a prompt task".to_owned(),
            ));
        }
        let task = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound(format!("prompt task #{task_id}")))?;
        if task.status == "completed" {
            return Err(StoreError::Conflict(
                "Prompt task is already completed".to_owned(),
            ));
        }
        let now_sec = current_unix_sec();
        let allowed = match task.status.as_str() {
            "assigned" => task.assigned_donor_id == uid || is_owner,
            "open" => {
                is_owner
                    || load_donor(&self.conn, cid, uid)?
                        .is_some_and(|d| can_manual_claim(&d.to_policy(), &task.to_state(), now_sec))
            }
            _ => false,
        };
        if !allowed {
            return Err(StoreError::Forbidden(
                "Claim this prompt (or enable donor opt-in) before submitting a result".to_owned(),
            ));
        }

        let now = now_rfc();
        self.conn.execute(
            "UPDATE prompt_commons_tasks
             SET status = 'completed', result_md = ?1, completed_by_id = ?2,
                 completed_by_email = ?3, lease_expires_sec = 0,
                 updated_at = ?4, completed_at = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![result_md, uid, email.trim(), now, cid, task_id],
        )?;

        let requester_uid = i64_to_u64(task.requester_id);
        let mut requester_notified = false;
        if requester_uid > 0
            && self
                .is_module_enabled(company_id, "decision-inbox")
                .unwrap_or(false)
        {
            let dedupe = format!("prompt-done-{task_id}");
            let title = format!("Mega-Prompt Ready: {}", task.title);
            let why = format!(
                "{} completed your mega-prompt request in AI Commons.",
                email.trim()
            );
            let mut prop = ProposeDecisionInput::new(
                "agent_tool",
                &dedupe,
                &title,
                &why,
                "Open AI Commons to copy and use the finished result.",
            );
            prop.floor = "open";
            prop.undo_class = "local";
            prop.draft_verb = "keep_local";
            prop.has_inverse = true;
            requester_notified = self.di_propose(company_id, requester_uid, &prop).is_ok();
        }

        let updated = load_task(&self.conn, cid, task_id)?
            .ok_or_else(|| StoreError::NotFound(format!("prompt task #{task_id}")))?;
        Ok(json!({
            "task": updated.to_json(),
            "requester_notified": requester_notified,
        }))
    }
}

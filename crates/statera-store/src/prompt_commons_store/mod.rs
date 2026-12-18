//! Tenant-isolated SQLite store for the Ring-1 `prompt-commons` plugin.
//!
//! Prompts are stored and delivered byte-for-byte verbatim (never altered or rewritten).
//! Opt-in, T-24h reset-window timing, cycle caps, lease exclusivity, and zero credential
//! storage are enforced by `statera_core::prompt_commons` (`PromptCommonsSafety.lean`).

#![forbid(unsafe_code)]

mod donor;
mod tasks;

pub use donor::UpsertDonorInput;
pub use tasks::SubmitPromptInput;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::prompt_commons::{
    DEFAULT_WINDOW_SEC, DonorPolicy, PromptSensitivity, PromptTaskState, in_reset_window,
};

use crate::db::{StateraDb, StoreError, to_i64};

pub(super) const LEAN_THEOREMS: u32 = 17;

pub(super) const TASK_COLS: &str = "id, company_id, requester_id, requester_email, title, \
prompt_body, expected_output, sensitivity, is_heavy, preferred_tools, tags, status, \
assigned_donor_id, assigned_donor_email, lease_expires_sec, result_md, completed_by_id, \
completed_by_email, created_at, updated_at, completed_at";

pub(super) const DONOR_COLS: &str = "company_id, user_id, email, opted_in, auto_distribute, \
reset_at_sec, window_sec, used_in_cycle, max_per_cycle, allow_internal, tools_csv, notes, updated_at";

#[derive(Debug, Clone)]
pub(super) struct DonorRow {
    pub company_id: i64,
    pub user_id: i64,
    pub email: String,
    pub opted_in: bool,
    pub auto_distribute: bool,
    pub reset_at_sec: u64,
    pub window_sec: u64,
    pub used_in_cycle: u32,
    pub max_per_cycle: u32,
    pub allow_internal: bool,
    pub tools_csv: String,
    pub notes: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct TaskRow {
    pub id: i64,
    pub company_id: i64,
    pub requester_id: i64,
    pub requester_email: String,
    pub title: String,
    pub prompt_body: String,
    pub expected_output: String,
    pub sensitivity: String,
    pub is_heavy: bool,
    pub preferred_tools: String,
    pub tags: String,
    pub status: String,
    pub assigned_donor_id: i64,
    pub assigned_donor_email: String,
    pub lease_expires_sec: u64,
    pub result_md: String,
    pub completed_by_id: i64,
    pub completed_by_email: String,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: String,
}

pub(super) fn now_rfc() -> String {
    Utc::now().to_rfc3339()
}

pub(super) fn current_unix_sec() -> u64 {
    u64::try_from(Utc::now().timestamp()).unwrap_or(0)
}

pub(super) fn i64_to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

pub(super) fn i64_to_u32(v: i64) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

impl DonorRow {
    pub(super) fn default_for(company_id: i64, user_id: i64, email: &str) -> Self {
        Self {
            company_id,
            user_id,
            email: email.to_owned(),
            opted_in: false,
            auto_distribute: false,
            reset_at_sec: 0,
            window_sec: DEFAULT_WINDOW_SEC,
            used_in_cycle: 0,
            max_per_cycle: 3,
            allow_internal: false,
            tools_csv: String::new(),
            notes: String::new(),
            updated_at: String::new(),
        }
    }

    pub(super) fn to_policy(&self) -> DonorPolicy {
        DonorPolicy {
            donor_id: i64_to_u64(self.user_id),
            opted_in: self.opted_in,
            auto_distribute: self.auto_distribute,
            reset_at_sec: self.reset_at_sec,
            window_sec: self.window_sec,
            used_in_cycle: self.used_in_cycle,
            max_per_cycle: self.max_per_cycle,
            allow_internal: self.allow_internal,
            credentials_stored: false,
        }
    }

    pub(super) fn to_json(&self, now_sec: u64) -> Value {
        let policy = self.to_policy();
        let secs_left = self.reset_at_sec.saturating_sub(now_sec);
        json!({
            "company_id": self.company_id,
            "user_id": self.user_id,
            "email": self.email,
            "opted_in": self.opted_in,
            "auto_distribute": self.auto_distribute,
            "reset_at_sec": self.reset_at_sec,
            "window_sec": self.window_sec,
            "used_in_cycle": self.used_in_cycle,
            "max_per_cycle": self.max_per_cycle,
            "allow_internal": self.allow_internal,
            "tools_csv": self.tools_csv,
            "notes": self.notes,
            "in_reset_window": in_reset_window(&policy, now_sec),
            "seconds_until_reset": secs_left,
            "updated_at": self.updated_at,
        })
    }
}

impl TaskRow {
    pub(super) fn to_state(&self) -> PromptTaskState {
        PromptTaskState {
            requester_id: i64_to_u64(self.requester_id),
            sensitivity: PromptSensitivity::parse_strict(&self.sensitivity),
            is_heavy: self.is_heavy,
            lease_active: self.status == "assigned",
            lease_expires_sec: self.lease_expires_sec,
            completed: self.status == "completed",
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "company_id": self.company_id,
            "requester_id": self.requester_id,
            "requester_email": self.requester_email,
            "title": self.title,
            "prompt_body": self.prompt_body,
            "expected_output": self.expected_output,
            "sensitivity": self.sensitivity,
            "is_heavy": self.is_heavy,
            "preferred_tools": self.preferred_tools,
            "tags": self.tags,
            "status": self.status,
            "assigned_donor_id": self.assigned_donor_id,
            "assigned_donor_email": self.assigned_donor_email,
            "lease_expires_sec": self.lease_expires_sec,
            "result_md": self.result_md,
            "completed_by_id": self.completed_by_id,
            "completed_by_email": self.completed_by_email,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "completed_at": self.completed_at,
        })
    }
}

pub(super) fn read_donor(row: &Row<'_>) -> rusqlite::Result<DonorRow> {
    Ok(DonorRow {
        company_id: row.get(0)?,
        user_id: row.get(1)?,
        email: row.get(2)?,
        opted_in: row.get::<_, i64>(3)? != 0,
        auto_distribute: row.get::<_, i64>(4)? != 0,
        reset_at_sec: i64_to_u64(row.get(5)?),
        window_sec: i64_to_u64(row.get(6)?),
        used_in_cycle: i64_to_u32(row.get(7)?),
        max_per_cycle: i64_to_u32(row.get(8)?),
        allow_internal: row.get::<_, i64>(9)? != 0,
        tools_csv: row.get(10)?,
        notes: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

pub(super) fn read_task(row: &Row<'_>) -> rusqlite::Result<TaskRow> {
    Ok(TaskRow {
        id: row.get(0)?,
        company_id: row.get(1)?,
        requester_id: row.get(2)?,
        requester_email: row.get(3)?,
        title: row.get(4)?,
        prompt_body: row.get(5)?,
        expected_output: row.get(6)?,
        sensitivity: row.get(7)?,
        is_heavy: row.get::<_, i64>(8)? != 0,
        preferred_tools: row.get(9)?,
        tags: row.get(10)?,
        status: row.get(11)?,
        assigned_donor_id: row.get(12)?,
        assigned_donor_email: row.get(13)?,
        lease_expires_sec: i64_to_u64(row.get(14)?),
        result_md: row.get(15)?,
        completed_by_id: row.get(16)?,
        completed_by_email: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        completed_at: row.get(20)?,
    })
}

pub(super) fn load_donor(
    conn: &Connection,
    company_id: i64,
    user_id: i64,
) -> Result<Option<DonorRow>, StoreError> {
    let sql = format!(
        "SELECT {DONOR_COLS} FROM prompt_commons_donors WHERE company_id = ?1 AND user_id = ?2"
    );
    Ok(conn
        .query_row(&sql, params![company_id, user_id], read_donor)
        .optional()?)
}

pub(super) fn load_task(
    conn: &Connection,
    company_id: i64,
    task_id: i64,
) -> Result<Option<TaskRow>, StoreError> {
    let sql = format!(
        "SELECT {TASK_COLS} FROM prompt_commons_tasks WHERE company_id = ?1 AND id = ?2"
    );
    Ok(conn
        .query_row(&sql, params![company_id, task_id], read_task)
        .optional()?)
}

impl StateraDb {
    /// Return current user's donor schedule, live counts, and prompt queue for `prompt-commons`.
    pub fn pc_get_overview(
        &self,
        company_id: CompanyId,
        user_id: u64,
        user_email: &str,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let now_sec = current_unix_sec();
        let conn = &self.conn;

        let my_donor = load_donor(conn, cid, uid)?
            .unwrap_or_else(|| DonorRow::default_for(cid, uid, user_email));

        let donors_sql = format!(
            "SELECT {DONOR_COLS} FROM prompt_commons_donors WHERE company_id = ?1 AND opted_in = 1"
        );
        let mut d_stmt = conn.prepare(&donors_sql)?;
        let active_donors: Vec<DonorRow> = d_stmt
            .query_map(params![cid], read_donor)?
            .collect::<Result<Vec<_>, _>>()?;
        let active_donors_count = active_donors.len();
        let donors_in_window_count = active_donors
            .iter()
            .filter(|d| d.auto_distribute && in_reset_window(&d.to_policy(), now_sec))
            .count();

        let tasks_sql = format!(
            "SELECT {TASK_COLS} FROM prompt_commons_tasks \
             WHERE company_id = ?1 \
             ORDER BY CASE status WHEN 'assigned' THEN 0 WHEN 'open' THEN 1 ELSE 2 END, \
                      is_heavy DESC, id DESC LIMIT 200"
        );
        let mut t_stmt = conn.prepare(&tasks_sql)?;
        let tasks: Vec<TaskRow> = t_stmt
            .query_map(params![cid], read_task)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut open = 0usize;
        let mut assigned = 0usize;
        let mut completed = 0usize;
        let mut mine_requested = 0usize;
        let mut mine_assigned = 0usize;
        for t in &tasks {
            match t.status.as_str() {
                "open" => open += 1,
                "assigned" => assigned += 1,
                "completed" => completed += 1,
                _ => {}
            }
            if t.requester_id == uid {
                mine_requested += 1;
            }
            if t.status == "assigned" && t.assigned_donor_id == uid {
                mine_assigned += 1;
            }
        }

        let task_vals: Vec<Value> = tasks.iter().map(TaskRow::to_json).collect();
        Ok(json!({
            "lean_theorems": LEAN_THEOREMS,
            "now_sec": now_sec,
            "my_user_id": user_id,
            "my_email": user_email,
            "my_donor": my_donor.to_json(now_sec),
            "active_donors_count": active_donors_count,
            "donors_in_window_count": donors_in_window_count,
            "counts": {
                "open": open,
                "assigned": assigned,
                "completed": completed,
                "mine_requested": mine_requested,
                "mine_assigned": mine_assigned,
            },
            "tasks": task_vals,
        }))
    }
}

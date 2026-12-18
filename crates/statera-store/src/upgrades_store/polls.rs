//! Admin private-repo share/merge approvals and community Feature & Improvement Polls.

#![forbid(unsafe_code)]

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::consolidation_release::{
    ConsolidationRole, can_approve_private_share, can_create_feature_poll,
};

use super::{i64_to_u64, load_proposal, now_rfc};
use crate::db::{StateraDb, StoreError, to_i64};
use crate::decision_inbox_store::ProposeDecisionInput;

struct PollRow {
    id: i64,
    title: String,
    description: String,
    opts_raw: String,
    status: String,
    created_by: String,
    created_at: String,
    closed_at: String,
}

pub(super) fn load_polls_json(
    conn: &Connection,
    cid: i64,
    viewer_uid: i64,
) -> Result<(Vec<Value>, usize), StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, title, description, options_json, status, created_by_email, created_at, closed_at
         FROM upgrade_feature_polls WHERE company_id = ?1
         ORDER BY CASE status WHEN 'open' THEN 0 ELSE 1 END, id DESC LIMIT 50",
    )?;
    let rows: Vec<PollRow> = stmt
        .query_map(params![cid], |r| {
            Ok(PollRow {
                id: r.get(0)?,
                title: r.get(1)?,
                description: r.get(2)?,
                opts_raw: r.get(3)?,
                status: r.get(4)?,
                created_by: r.get(5)?,
                created_at: r.get(6)?,
                closed_at: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(rows.len());
    let mut open_count = 0usize;
    for row in rows {
        let PollRow {
            id: pid,
            title,
            description,
            opts_raw,
            status,
            created_by,
            created_at,
            closed_at,
        } = row;
        if status == "open" {
            open_count += 1;
        }
        let labels: Vec<String> = serde_json::from_str(&opts_raw).unwrap_or_default();
        let mut counts = vec![0usize; labels.len()];
        let mut v_stmt = conn.prepare(
            "SELECT user_id, option_idx FROM upgrade_poll_votes WHERE company_id = ?1 AND poll_id = ?2",
        )?;
        let votes: Vec<(i64, i64)> = v_stmt
            .query_map(params![cid, pid], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut my_vote: Option<usize> = None;
        let mut total_votes = 0usize;
        for (uid, idx_i) in votes {
            let Ok(idx) = usize::try_from(idx_i) else {
                continue;
            };
            if idx < counts.len() {
                counts[idx] += 1;
                total_votes += 1;
                if uid == viewer_uid {
                    my_vote = Some(idx);
                }
            }
        }
        let options_json: Vec<Value> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                json!({
                    "index": i,
                    "label": label,
                    "votes": counts[i],
                })
            })
            .collect();
        out.push(json!({
            "id": pid,
            "title": title,
            "description": description,
            "status": status,
            "created_by_email": created_by,
            "created_at": created_at,
            "closed_at": closed_at,
            "total_votes": total_votes,
            "my_vote": my_vote,
            "options": options_json,
        }));
    }
    Ok((out, open_count))
}

impl StateraDb {
    /// Admin-only: approve or reject private-repo sharing or merge readiness for an upgrade proposal.
    pub fn uc_approve_share(
        &mut self,
        company_id: CompanyId,
        proposal_id: i64,
        actor_email: &str,
        is_owner: bool,
        decision: &str,
        note: &str,
    ) -> Result<Value, StoreError> {
        let role = if is_owner {
            ConsolidationRole::Maintainer
        } else {
            ConsolidationRole::Volunteer
        };
        if !can_approve_private_share(role) {
            return Err(StoreError::Forbidden(
                "Only Workspace Admins can approve private-repo sharing or merge requests (ConsolidationReleaseSafety.lean)"
                    .to_owned(),
            ));
        }
        let status = match decision.trim().to_ascii_lowercase().as_str() {
            "approved_for_sharing" | "share" | "approve_share" => "approved_for_sharing",
            "approved_for_merge" | "merge" | "approve_merge" => "approved_for_merge",
            "rejected" | "reject" => "rejected",
            _ => {
                return Err(StoreError::Integrity(
                    "Decision must be approved_for_sharing, approved_for_merge, or rejected"
                        .to_owned(),
                ));
            }
        };
        let cid = to_i64(company_id)?;
        let existing = load_proposal(&self.conn, cid, proposal_id)?
            .ok_or_else(|| StoreError::NotFound(format!("upgrade proposal #{proposal_id}")))?;
        let now = now_rfc();
        let combined_note = if note.trim().is_empty() {
            existing.review_note.clone()
        } else {
            note.trim().to_owned()
        };
        self.conn.execute(
            "UPDATE upgrade_proposals
             SET share_approval_status = ?1, review_note = ?2, promoted_by_email = ?3, updated_at = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![status, combined_note, actor_email.trim(), now, cid, proposal_id],
        )?;

        let author_uid = i64_to_u64(existing.author_id);
        let mut author_notified = false;
        if author_uid > 0
            && self
                .is_module_enabled(company_id, "decision-inbox")
                .unwrap_or(false)
        {
            let dedupe = format!("upgrade-share-{proposal_id}-{status}");
            let title = format!("Upgrade #{proposal_id} ({status}): {}", existing.title);
            let why = format!(
                "Workspace Admin {} marked your private-repo upgrade as '{}'.",
                actor_email.trim(),
                status
            );
            let mut di = ProposeDecisionInput::new(
                "release_candidate",
                &dedupe,
                &title,
                &why,
                "Open Upgrades to view Admin feedback and sharing status.",
            );
            di.floor = "open";
            di.undo_class = "local";
            di.draft_verb = "keep_local";
            di.has_inverse = true;
            author_notified = self.di_propose(company_id, author_uid, &di).is_ok();
        }

        let updated = load_proposal(&self.conn, cid, proposal_id)?
            .ok_or_else(|| StoreError::NotFound(format!("upgrade proposal #{proposal_id}")))?;
        Ok(json!({
            "proposal": updated.to_json(),
            "share_approval_status": status,
            "author_notified": author_notified,
        }))
    }

    /// Admin-only: create a feature & improvement priority poll for volunteers to vote on.
    pub fn uc_create_poll(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        is_owner: bool,
        title: &str,
        description: &str,
        options: &[String],
    ) -> Result<Value, StoreError> {
        let role = if is_owner {
            ConsolidationRole::Maintainer
        } else {
            ConsolidationRole::Volunteer
        };
        if !can_create_feature_poll(role) {
            return Err(StoreError::Forbidden(
                "Only Workspace Admins can publish feature & improvement polls (ConsolidationReleaseSafety.lean)"
                    .to_owned(),
            ));
        }
        let clean_title = title.trim();
        if clean_title.is_empty() || clean_title.chars().count() > 160 {
            return Err(StoreError::Integrity(
                "Poll title must be 1..=160 characters".to_owned(),
            ));
        }
        let clean_opts: Vec<String> = options
            .iter()
            .map(|o| o.trim().to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        if clean_opts.len() < 2 || clean_opts.len() > 10 {
            return Err(StoreError::Integrity(
                "A feature poll must have between 2 and 10 options".to_owned(),
            ));
        }
        let cid = to_i64(company_id)?;
        let opts_json = serde_json::to_string(&clean_opts)?;
        let now = now_rfc();
        self.conn.execute(
            "INSERT INTO upgrade_feature_polls (
                company_id, title, description, options_json, status, created_by_email, created_at
             ) VALUES (?1,?2,?3,?4,'open',?5,?6)",
            params![cid, clean_title, description.trim(), opts_json, actor_email.trim(), now],
        )?;
        let poll_id = self.conn.last_insert_rowid();
        Ok(json!({
            "poll_id": poll_id,
            "title": clean_title,
            "options": clean_opts,
            "status": "open",
        }))
    }

    /// Any org volunteer: cast or switch their 1 vote on an open feature poll.
    pub fn uc_vote_poll(
        &mut self,
        company_id: CompanyId,
        poll_id: i64,
        user_id: u64,
        user_email: &str,
        option_idx: usize,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT options_json, status FROM upgrade_feature_polls WHERE company_id = ?1 AND id = ?2",
                params![cid, poll_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((opts_raw, status)) = row else {
            return Err(StoreError::NotFound(format!("feature poll #{poll_id}")));
        };
        if status != "open" {
            return Err(StoreError::Conflict(
                "This feature poll is already closed".to_owned(),
            ));
        }
        let labels: Vec<String> = serde_json::from_str(&opts_raw).unwrap_or_default();
        if option_idx >= labels.len() {
            return Err(StoreError::Integrity(
                "Selected poll option index is out of range".to_owned(),
            ));
        }
        let idx_i = i64::try_from(option_idx).map_err(|_| StoreError::IntConv)?;
        let now = now_rfc();
        self.conn.execute(
            "INSERT INTO upgrade_poll_votes (company_id, poll_id, user_id, user_email, option_idx, voted_at)
             VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(company_id, poll_id, user_id) DO UPDATE SET
                option_idx = excluded.option_idx,
                user_email = excluded.user_email,
                voted_at = excluded.voted_at",
            params![cid, poll_id, uid, user_email.trim(), idx_i, now],
        )?;
        Ok(json!({
            "poll_id": poll_id,
            "option_idx": option_idx,
            "option_label": labels[option_idx],
        }))
    }

    /// Admin-only: close an open feature poll once the next feature priority is chosen.
    pub fn uc_close_poll(
        &mut self,
        company_id: CompanyId,
        poll_id: i64,
        is_owner: bool,
    ) -> Result<Value, StoreError> {
        if !is_owner {
            return Err(StoreError::Forbidden(
                "Only Workspace Admins can close feature polls".to_owned(),
            ));
        }
        let cid = to_i64(company_id)?;
        let now = now_rfc();
        let changed = self.conn.execute(
            "UPDATE upgrade_feature_polls SET status = 'closed', closed_at = ?1
             WHERE company_id = ?2 AND id = ?3",
            params![now, cid, poll_id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("feature poll #{poll_id}")));
        }
        Ok(json!({ "poll_id": poll_id, "status": "closed" }))
    }
}

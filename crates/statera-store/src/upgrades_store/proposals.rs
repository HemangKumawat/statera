//! Volunteer GitHub linking, org reviewer policy, and upgrade proposal submission.

#![forbid(unsafe_code)]

use rusqlite::params;
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::consolidation_release::{
    ProposalCheck, RepoVisibility, can_submit_proposal,
};

use super::{load_github_link, load_org_policy, load_proposal, now_rfc};
use crate::db::{StateraDb, StoreError, to_i64};
use crate::decision_inbox_store::{ProposeDecisionInput, ProposeMarks};

#[derive(Debug, Clone)]
pub struct LinkGithubInput<'a> {
    pub github_handle: &'a str,
    pub default_repo_url: &'a str,
    pub default_visibility: &'a str,
    pub agent_lane: &'a str,
}

#[derive(Debug, Clone)]
pub struct OrgPolicyInput<'a> {
    pub reviewer_github_handle: &'a str,
    pub forgejo_base_url: &'a str,
    pub deploy_pubkey_hint: &'a str,
}

#[derive(Debug, Clone)]
pub struct ProposeUpgradeInput<'a> {
    pub title: &'a str,
    pub summary: &'a str,
    pub upgrade_kind: &'a str,
    pub repo_url: &'a str,
    pub branch_or_pr: &'a str,
    pub commit_sha: &'a str,
    pub visibility: &'a str,
    pub private_share_ready: bool,
    pub artifact_url: &'a str,
    pub migration_ts: u64,
    pub project_task_id: i64,
    pub share_scope: &'a str,
    pub changelog_md: &'a str,
}

fn sanitize_handle(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("https://github.com/")
        .trim_start_matches("github.com/")
        .trim_start_matches('@')
        .trim_end_matches('/')
        .to_owned()
}

fn valid_repo_url(raw: &str) -> bool {
    let u = raw.trim();
    if u.len() < 12 || u.len() > 400 || u.contains(' ') {
        return false;
    }
    u.starts_with("https://github.com/")
        || u.starts_with("https://gitlab.com/")
        || u.starts_with("https://codeberg.org/")
        || u.starts_with("https://")
}

fn normalize_kind(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "workflow_toml" | "workflow" => "workflow_toml",
        "mini_app" | "webapp" => "mini_app",
        "migration_script" | "migration" => "migration_script",
        "core_pr" | "core" => "core_pr",
        _ => "cartridge_plugin",
    }
}

impl StateraDb {
    /// Save a volunteer's linked GitHub handle and default sharing mode (zero secrets stored).
    pub fn uc_link_github(
        &mut self,
        company_id: CompanyId,
        user_id: u64,
        user_email: &str,
        input: &LinkGithubInput<'_>,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let handle = sanitize_handle(input.github_handle);
        if handle.is_empty()
            || handle.len() > 64
            || !handle
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(StoreError::Integrity(
                "GitHub handle must be 1..=64 alphanumeric, hyphen, or underscore characters"
                    .to_owned(),
            ));
        }
        let vis = RepoVisibility::parse_strict(input.default_visibility);
        let now = now_rfc();
        let lane = if input.agent_lane.trim().is_empty() {
            "Claude Code / Antigravity"
        } else {
            input.agent_lane.trim()
        };
        self.conn.execute(
            "INSERT INTO upgrade_github_links (
                company_id, user_id, user_email, github_handle, default_repo_url,
                default_visibility, agent_lane, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(company_id, user_id) DO UPDATE SET
                user_email = excluded.user_email,
                github_handle = excluded.github_handle,
                default_repo_url = excluded.default_repo_url,
                default_visibility = excluded.default_visibility,
                agent_lane = excluded.agent_lane,
                updated_at = excluded.updated_at",
            params![
                cid,
                uid,
                user_email.trim(),
                handle,
                input.default_repo_url.trim(),
                vis.as_str(),
                lane,
                now,
            ],
        )?;
        let saved = load_github_link(&self.conn, cid, uid)?
            .ok_or_else(|| StoreError::NotFound("github link after upsert".to_owned()))?;
        Ok(json!({ "link": saved.to_json() }))
    }

    /// Admin-only: configure the org's designated read-only GitHub reviewer handle & Forgejo URL.
    pub fn uc_set_org_policy(
        &mut self,
        company_id: CompanyId,
        is_owner: bool,
        input: &OrgPolicyInput<'_>,
    ) -> Result<Value, StoreError> {
        if !is_owner {
            return Err(StoreError::Forbidden(
                "Only Workspace Admins can change the org reviewer GitHub handle".to_owned(),
            ));
        }
        let cid = to_i64(company_id)?;
        let reviewer = sanitize_handle(input.reviewer_github_handle);
        if reviewer.is_empty() || reviewer.len() > 64 {
            return Err(StoreError::Integrity(
                "Reviewer GitHub handle cannot be empty".to_owned(),
            ));
        }
        let forgejo = input.forgejo_base_url.trim();
        let hint = input.deploy_pubkey_hint.trim();
        let now = now_rfc();
        self.conn.execute(
            "INSERT INTO upgrade_org_policy (
                company_id, reviewer_github_handle, forgejo_base_url, deploy_pubkey_hint, updated_at
             ) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(company_id) DO UPDATE SET
                reviewer_github_handle = excluded.reviewer_github_handle,
                forgejo_base_url = excluded.forgejo_base_url,
                deploy_pubkey_hint = excluded.deploy_pubkey_hint,
                updated_at = excluded.updated_at",
            params![cid, reviewer, forgejo, hint, now],
        )?;
        let saved = load_org_policy(&self.conn, cid)?;
        Ok(json!({ "org_policy": saved.to_json() }))
    }

    /// Push a new upgrade proposal into `proposal` stage and raise a card in Admin Decision Inbox.
    pub fn uc_propose_upgrade(
        &mut self,
        company_id: CompanyId,
        user_id: u64,
        user_email: &str,
        input: &ProposeUpgradeInput<'_>,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let title = input.title.trim();
        if title.is_empty() || title.chars().count() > 160 {
            return Err(StoreError::Integrity(
                "Upgrade title must be 1..=160 characters".to_owned(),
            ));
        }
        let summary = input.summary.trim();
        if summary.is_empty() {
            return Err(StoreError::Integrity(
                "Upgrade summary cannot be empty".to_owned(),
            ));
        }
        let vis = RepoVisibility::parse_strict(input.visibility);
        let link = load_github_link(&self.conn, cid, uid)?;
        let author_github = link
            .as_ref()
            .map(|l| l.github_handle.clone())
            .unwrap_or_default();
        let policy = load_org_policy(&self.conn, cid)?;

        let check = ProposalCheck {
            is_org_member: true,
            has_github_link: !author_github.is_empty(),
            repo_url_valid: valid_repo_url(input.repo_url),
            visibility: vis,
            private_share_ready: input.private_share_ready,
            stores_master_token: false,
        };
        if !can_submit_proposal(check) {
            if !check.repo_url_valid {
                return Err(StoreError::Integrity(
                    "Repository or PR URL must be a valid https:// URL".to_owned(),
                ));
            }
            if !check.has_github_link && vis != RepoVisibility::ForgejoInternal {
                return Err(StoreError::Forbidden(
                    "Link your GitHub handle first in 'My GitHub Link' before pushing a GitHub upgrade (ConsolidationReleaseSafety.lean)"
                        .to_owned(),
                ));
            }
            return Err(StoreError::Forbidden(
                "Private GitHub upgrades require confirming read-only sharing readiness (collaborator invite or deploy key)"
                    .to_owned(),
            ));
        }

        let kind = normalize_kind(input.upgrade_kind);
        let branch = if input.branch_or_pr.trim().is_empty() {
            "main"
        } else {
            input.branch_or_pr.trim()
        };
        let scope = match input.share_scope.trim().to_ascii_lowercase().as_str() {
            "share_with_volunteers" | "share" => "share_with_volunteers",
            _ => "merge_request",
        };
        let mig_ts = to_i64(input.migration_ts)?;
        let now = now_rfc();
        self.conn.execute(
            "INSERT INTO upgrade_proposals (
                company_id, author_id, author_email, author_github, title, summary, upgrade_kind,
                repo_url, branch_or_pr, commit_sha, visibility, private_share_ready,
                reviewer_handle, artifact_url, migration_ts, project_task_id, share_scope,
                share_approval_status, changelog_md, stage, created_at, updated_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,'pending_admin',?18,'proposal',?19,?19)",
            params![
                cid,
                uid,
                user_email.trim(),
                author_github,
                title,
                summary,
                kind,
                input.repo_url.trim(),
                branch,
                input.commit_sha.trim(),
                vis.as_str(),
                i64::from(input.private_share_ready),
                policy.reviewer_github_handle,
                input.artifact_url.trim(),
                mig_ts,
                input.project_task_id,
                scope,
                input.changelog_md,
                now,
            ],
        )?;
        let prop_id = self.conn.last_insert_rowid();

        let mut admin_inbox_notified = false;
        if self
            .is_module_enabled(company_id, "decision-inbox")
            .unwrap_or(false)
        {
            let dedupe = format!("upgrade-proposal-{prop_id}");
            let card_title = format!("Upgrade Proposal #{prop_id}: {title}");
            let why = format!(
                "Submitted by {} ({}) via {} [{}].",
                user_email.trim(),
                if author_github.is_empty() { "Forgejo" } else { &author_github },
                input.repo_url.trim(),
                vis.as_str()
            );
            let mut di = ProposeDecisionInput::new(
                "release_candidate",
                &dedupe,
                &card_title,
                &why,
                "Review in Upgrades & Consolidation before promoting through Proposal -> RC -> Stable.",
            );
            di.floor = "privilege";
            di.undo_class = "local";
            di.draft_verb = "apply_local";
            di.has_inverse = true;
            di.org_shared = true;
            di.marks = ProposeMarks {
                privilege: true,
                ..ProposeMarks::default()
            };
            admin_inbox_notified = self.di_propose(company_id, 0, &di).is_ok();
        }

        let saved = load_proposal(&self.conn, cid, prop_id)?
            .ok_or_else(|| StoreError::NotFound("upgrade proposal after insert".to_owned()))?;
        Ok(json!({
            "proposal": saved.to_json(),
            "admin_inbox_notified": admin_inbox_notified,
        }))
    }
}

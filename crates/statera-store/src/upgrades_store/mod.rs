//! Tenant-isolated SQLite store for the Ring-1 `upgrade-consolidation` plugin.
//!
//! Mirrors `proof/ConsolidationReleaseSafety.lean` (24 kernel-checked theorems, 0 `sorryAx`):
//! volunteer GitHub linking (zero master tokens), zero-secret private repo sharing commands
//! for AI agents, Admin-only `proposal -> rc -> stable -> retired` consolidation train,
//! and strictly monotonic timestamped Omarchy-style migrations.

#![forbid(unsafe_code)]

mod polls;
mod proposals;
mod train;

pub use proposals::{LinkGithubInput, OrgPolicyInput, ProposeUpgradeInput};
pub use train::ApplyMigrationInput;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::consolidation_release::{
    GateEvidence, RepoVisibility, private_share_agent_commands,
};

use crate::db::{StateraDb, StoreError, to_i64};

pub(super) const LEAN_THEOREMS: u32 = 24;

pub(super) const PROP_COLS: &str = "id, company_id, author_id, author_email, author_github, \
title, summary, upgrade_kind, repo_url, branch_or_pr, commit_sha, visibility, \
private_share_ready, reviewer_handle, artifact_url, migration_ts, project_task_id, share_scope, \
share_approval_status, changelog_md, stage, \
ci_passed, lean_passed, visual_passed, rc_soak_passed, pq_signature_valid, \
migration_idempotent, rollback_snapshot_ready, review_note, promoted_by_email, \
created_at, updated_at";

#[derive(Debug, Clone)]
pub(super) struct OrgPolicyRow {
    pub reviewer_github_handle: String,
    pub forgejo_base_url: String,
    pub deploy_pubkey_hint: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct GithubLinkRow {
    pub user_id: i64,
    pub user_email: String,
    pub github_handle: String,
    pub default_repo_url: String,
    pub default_visibility: String,
    pub agent_lane: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct ProposalRow {
    pub id: i64,
    pub company_id: i64,
    pub author_id: i64,
    pub author_email: String,
    pub author_github: String,
    pub title: String,
    pub summary: String,
    pub upgrade_kind: String,
    pub repo_url: String,
    pub branch_or_pr: String,
    pub commit_sha: String,
    pub visibility: String,
    pub private_share_ready: bool,
    pub reviewer_handle: String,
    pub artifact_url: String,
    pub migration_ts: u64,
    pub project_task_id: i64,
    pub share_scope: String,
    pub share_approval_status: String,
    pub changelog_md: String,
    pub stage: String,
    pub evidence: GateEvidence,
    pub review_note: String,
    pub promoted_by_email: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct AppliedMigrationRow {
    pub migration_ts: u64,
    pub proposal_id: i64,
    pub title: String,
    pub applied_by_email: String,
    pub snapshot_ref: String,
    pub applied_at: String,
}

pub(super) fn now_rfc() -> String {
    Utc::now().to_rfc3339()
}

pub(super) fn i64_to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

impl OrgPolicyRow {
    pub(super) fn default_policy() -> Self {
        Self {
            reviewer_github_handle: String::new(),
            forgejo_base_url: String::new(),
            deploy_pubkey_hint: "Ask a Workspace Admin for the hub read-only Ed25519 deploy public key.".to_owned(),
            updated_at: String::new(),
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "reviewer_github_handle": self.reviewer_github_handle,
            "forgejo_base_url": self.forgejo_base_url,
            "deploy_pubkey_hint": self.deploy_pubkey_hint,
            "updated_at": self.updated_at,
        })
    }
}

impl GithubLinkRow {
    pub(super) fn default_for(user_id: i64, email: &str) -> Self {
        Self {
            user_id,
            user_email: email.to_owned(),
            github_handle: String::new(),
            default_repo_url: String::new(),
            default_visibility: "private_collaborator".to_owned(),
            agent_lane: "Claude Code / Antigravity".to_owned(),
            updated_at: String::new(),
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "user_id": self.user_id,
            "user_email": self.user_email,
            "github_handle": self.github_handle,
            "default_repo_url": self.default_repo_url,
            "default_visibility": self.default_visibility,
            "agent_lane": self.agent_lane,
            "updated_at": self.updated_at,
        })
    }
}

impl ProposalRow {
    pub(super) fn to_json(&self) -> Value {
        let vis = RepoVisibility::parse_strict(&self.visibility);
        let (grant_cmd, revoke_cmd) =
            private_share_agent_commands(&self.repo_url, vis, &self.reviewer_handle);
        json!({
            "id": self.id,
            "company_id": self.company_id,
            "author_id": self.author_id,
            "author_email": self.author_email,
            "author_github": self.author_github,
            "title": self.title,
            "summary": self.summary,
            "upgrade_kind": self.upgrade_kind,
            "repo_url": self.repo_url,
            "branch_or_pr": self.branch_or_pr,
            "commit_sha": self.commit_sha,
            "visibility": self.visibility,
            "private_share_ready": self.private_share_ready,
            "reviewer_handle": self.reviewer_handle,
            "artifact_url": self.artifact_url,
            "migration_ts": self.migration_ts,
            "project_task_id": self.project_task_id,
            "share_scope": self.share_scope,
            "share_approval_status": self.share_approval_status,
            "changelog_md": self.changelog_md,
            "stage": self.stage,
            "gates": {
                "ci_passed": self.evidence.ci_passed,
                "lean_passed": self.evidence.lean_passed,
                "visual_passed": self.evidence.visual_passed,
                "rc_soak_passed": self.evidence.rc_soak_passed,
                "pq_signature_valid": self.evidence.pq_signature_valid,
                "migration_idempotent": self.evidence.migration_idempotent,
                "rollback_snapshot_ready": self.evidence.rollback_snapshot_ready,
            },
            "share_grant_cmd": grant_cmd,
            "share_revoke_cmd": revoke_cmd,
            "review_note": self.review_note,
            "promoted_by_email": self.promoted_by_email,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }
}

pub(super) fn load_org_policy(conn: &Connection, cid: i64) -> Result<OrgPolicyRow, StoreError> {
    let row = conn
        .query_row(
            "SELECT reviewer_github_handle, forgejo_base_url, deploy_pubkey_hint, updated_at
             FROM upgrade_org_policy WHERE company_id = ?1",
            params![cid],
            |r| {
                Ok(OrgPolicyRow {
                    reviewer_github_handle: r.get(0)?,
                    forgejo_base_url: r.get(1)?,
                    deploy_pubkey_hint: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            },
        )
        .optional()?;
    Ok(row.unwrap_or_else(OrgPolicyRow::default_policy))
}

pub(super) fn load_github_link(
    conn: &Connection,
    cid: i64,
    uid: i64,
) -> Result<Option<GithubLinkRow>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT user_id, user_email, github_handle, default_repo_url, default_visibility, agent_lane, updated_at
             FROM upgrade_github_links WHERE company_id = ?1 AND user_id = ?2",
            params![cid, uid],
            |r| {
                Ok(GithubLinkRow {
                    user_id: r.get(0)?,
                    user_email: r.get(1)?,
                    github_handle: r.get(2)?,
                    default_repo_url: r.get(3)?,
                    default_visibility: r.get(4)?,
                    agent_lane: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            },
        )
        .optional()?)
}

pub(super) fn read_proposal(r: &Row<'_>) -> rusqlite::Result<ProposalRow> {
    Ok(ProposalRow {
        id: r.get(0)?,
        company_id: r.get(1)?,
        author_id: r.get(2)?,
        author_email: r.get(3)?,
        author_github: r.get(4)?,
        title: r.get(5)?,
        summary: r.get(6)?,
        upgrade_kind: r.get(7)?,
        repo_url: r.get(8)?,
        branch_or_pr: r.get(9)?,
        commit_sha: r.get(10)?,
        visibility: r.get(11)?,
        private_share_ready: r.get::<_, i64>(12)? != 0,
        reviewer_handle: r.get(13)?,
        artifact_url: r.get(14)?,
        migration_ts: i64_to_u64(r.get(15)?),
        project_task_id: r.get(16)?,
        share_scope: r.get(17)?,
        share_approval_status: r.get(18)?,
        changelog_md: r.get(19)?,
        stage: r.get(20)?,
        evidence: GateEvidence {
            ci_passed: r.get::<_, i64>(21)? != 0,
            lean_passed: r.get::<_, i64>(22)? != 0,
            visual_passed: r.get::<_, i64>(23)? != 0,
            rc_soak_passed: r.get::<_, i64>(24)? != 0,
            pq_signature_valid: r.get::<_, i64>(25)? != 0,
            migration_idempotent: r.get::<_, i64>(26)? != 0,
            rollback_snapshot_ready: r.get::<_, i64>(27)? != 0,
        },
        review_note: r.get(28)?,
        promoted_by_email: r.get(29)?,
        created_at: r.get(30)?,
        updated_at: r.get(31)?,
    })
}

pub(super) fn load_proposal(
    conn: &Connection,
    cid: i64,
    id: i64,
) -> Result<Option<ProposalRow>, StoreError> {
    let sql = format!(
        "SELECT {PROP_COLS} FROM upgrade_proposals WHERE company_id = ?1 AND id = ?2"
    );
    Ok(conn
        .query_row(&sql, params![cid, id], read_proposal)
        .optional()?)
}

pub(super) fn last_migration_ts(conn: &Connection, cid: i64) -> Result<u64, StoreError> {
    let max_i: Option<i64> = conn.query_row(
        "SELECT MAX(migration_ts) FROM upgrade_migrations_applied WHERE company_id = ?1",
        params![cid],
        |r| r.get(0),
    )?;
    Ok(max_i.map_or(0, i64_to_u64))
}

impl StateraDb {
    /// Return caller's linked GitHub handle, org reviewer policy, upgrade release train, and migrations.
    pub fn uc_get_overview(
        &self,
        company_id: CompanyId,
        user_id: u64,
        user_email: &str,
        is_owner: bool,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let uid = to_i64(user_id)?;
        let conn = &self.conn;
        let org_policy = load_org_policy(conn, cid)?;
        let my_link = load_github_link(conn, cid, uid)?
            .unwrap_or_else(|| GithubLinkRow::default_for(uid, user_email));
        let watermark = last_migration_ts(conn, cid)?;

        let p_sql = format!(
            "SELECT {PROP_COLS} FROM upgrade_proposals WHERE company_id = ?1
             ORDER BY CASE stage WHEN 'proposal' THEN 0 WHEN 'rc' THEN 1 WHEN 'stable' THEN 2 ELSE 3 END, id DESC
             LIMIT 200"
        );
        let mut stmt = conn.prepare(&p_sql)?;
        let proposals: Vec<ProposalRow> = stmt
            .query_map(params![cid], read_proposal)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut c_prop = 0usize;
        let mut c_rc = 0usize;
        let mut c_stable = 0usize;
        let mut c_ret = 0usize;
        for p in &proposals {
            match p.stage.as_str() {
                "proposal" => c_prop += 1,
                "rc" => c_rc += 1,
                "stable" => c_stable += 1,
                "retired" => c_ret += 1,
                _ => {}
            }
        }

        let mut m_stmt = conn.prepare(
            "SELECT migration_ts, proposal_id, title, applied_by_email, snapshot_ref, applied_at
             FROM upgrade_migrations_applied WHERE company_id = ?1
             ORDER BY migration_ts DESC LIMIT 100",
        )?;
        let migrations: Vec<AppliedMigrationRow> = m_stmt
            .query_map(params![cid], |r| {
                Ok(AppliedMigrationRow {
                    migration_ts: i64_to_u64(r.get(0)?),
                    proposal_id: r.get(1)?,
                    title: r.get(2)?,
                    applied_by_email: r.get(3)?,
                    snapshot_ref: r.get(4)?,
                    applied_at: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mig_vals: Vec<Value> = migrations
            .iter()
            .map(|m| {
                json!({
                    "migration_ts": m.migration_ts,
                    "proposal_id": m.proposal_id,
                    "title": m.title,
                    "applied_by_email": m.applied_by_email,
                    "snapshot_ref": m.snapshot_ref,
                    "applied_at": m.applied_at,
                })
            })
            .collect();

        let (polls_vals, open_polls) = polls::load_polls_json(conn, cid, uid)?;
        Ok(json!({
            "lean_theorems": LEAN_THEOREMS,
            "is_admin": is_owner,
            "my_user_id": user_id,
            "my_email": user_email,
            "my_link": my_link.to_json(),
            "org_policy": org_policy.to_json(),
            "last_migration_ts": watermark,
            "counts": {
                "proposal": c_prop,
                "rc": c_rc,
                "stable": c_stable,
                "retired": c_ret,
                "migrations_applied": mig_vals.len(),
                "open_polls": open_polls,
            },
            "proposals": proposals.iter().map(ProposalRow::to_json).collect::<Vec<_>>(),
            "applied_migrations": mig_vals,
            "polls": polls_vals,
        }))
    }
}

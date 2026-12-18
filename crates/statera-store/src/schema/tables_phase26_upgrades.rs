//! Phase 26 tables for the optional Ring-1 `upgrade-consolidation` plugin.
//!
//! Stores volunteer GitHub profile links (zero passwords / zero OAuth tokens),
//! Omarchy-style release-train upgrade proposals (`proposal -> rc -> stable -> retired`),
//! and strictly monotonic applied migrations (`ConsolidationReleaseSafety.lean`).

#![forbid(unsafe_code)]

pub(super) const PHASE26_UPGRADES_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS upgrade_org_policy (
    company_id INTEGER PRIMARY KEY,
    reviewer_github_handle TEXT NOT NULL DEFAULT '',
    forgejo_base_url TEXT NOT NULL DEFAULT '',
    deploy_pubkey_hint TEXT NOT NULL DEFAULT 'Ask a Workspace Admin for the hub read-only Ed25519 deploy public key.',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS upgrade_github_links (
    company_id INTEGER NOT NULL,
    user_id INTEGER NOT NULL,
    user_email TEXT NOT NULL DEFAULT '',
    github_handle TEXT NOT NULL DEFAULT '',
    default_repo_url TEXT NOT NULL DEFAULT '',
    default_visibility TEXT NOT NULL DEFAULT 'private_collaborator',
    agent_lane TEXT NOT NULL DEFAULT 'Claude Code / Antigravity',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, user_id)
);

CREATE TABLE IF NOT EXISTS upgrade_proposals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    author_id INTEGER NOT NULL,
    author_email TEXT NOT NULL DEFAULT '',
    author_github TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    upgrade_kind TEXT NOT NULL DEFAULT 'cartridge_plugin',
    repo_url TEXT NOT NULL,
    branch_or_pr TEXT NOT NULL DEFAULT 'main',
    commit_sha TEXT NOT NULL DEFAULT '',
    visibility TEXT NOT NULL DEFAULT 'private_collaborator',
    private_share_ready INTEGER NOT NULL DEFAULT 1,
    reviewer_handle TEXT NOT NULL DEFAULT 'HemangKumawat',
    artifact_url TEXT NOT NULL DEFAULT '',
    migration_ts INTEGER NOT NULL DEFAULT 0,
    project_task_id INTEGER NOT NULL DEFAULT 0,
    share_scope TEXT NOT NULL DEFAULT 'merge_request',
    share_approval_status TEXT NOT NULL DEFAULT 'pending_admin',
    changelog_md TEXT NOT NULL DEFAULT '',
    stage TEXT NOT NULL DEFAULT 'proposal',
    ci_passed INTEGER NOT NULL DEFAULT 0,
    lean_passed INTEGER NOT NULL DEFAULT 0,
    visual_passed INTEGER NOT NULL DEFAULT 0,
    rc_soak_passed INTEGER NOT NULL DEFAULT 0,
    pq_signature_valid INTEGER NOT NULL DEFAULT 0,
    migration_idempotent INTEGER NOT NULL DEFAULT 1,
    rollback_snapshot_ready INTEGER NOT NULL DEFAULT 0,
    review_note TEXT NOT NULL DEFAULT '',
    promoted_by_email TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS upgrade_migrations_applied (
    company_id INTEGER NOT NULL,
    migration_ts INTEGER NOT NULL,
    proposal_id INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    applied_by_email TEXT NOT NULL DEFAULT '',
    snapshot_ref TEXT NOT NULL DEFAULT '',
    applied_at TEXT NOT NULL,
    PRIMARY KEY (company_id, migration_ts)
);

CREATE INDEX IF NOT EXISTS idx_upgrade_proposals_company_stage
    ON upgrade_proposals(company_id, stage, id DESC);

CREATE TABLE IF NOT EXISTS upgrade_feature_polls (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    options_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    created_by_email TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    closed_at TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS upgrade_poll_votes (
    company_id INTEGER NOT NULL,
    poll_id INTEGER NOT NULL,
    user_id INTEGER NOT NULL,
    user_email TEXT NOT NULL DEFAULT '',
    option_idx INTEGER NOT NULL,
    voted_at TEXT NOT NULL,
    PRIMARY KEY (company_id, poll_id, user_id)
);
";

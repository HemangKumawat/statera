//! Native `statera upgrades` CLI for GitHub-linked volunteer proposals & Omarchy consolidation.
//!
//! Works directly against local `--db` OR against any live Community Workspace / Statera server via
//! `--server <https://...> --token <bearer>` (over encrypted TLS 1.3).

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::Duration;

use clap::Subcommand;
use serde_json::{Value, json};
use statera_core::consolidation_release::GateEvidence;
use statera_store::db::StateraDb;
use statera_store::upgrades_store::{
    ApplyMigrationInput, LinkGithubInput, ProposeUpgradeInput,
};

use crate::egress::{EgressPolicy, pqc_client_for_url};

#[derive(Debug, Subcommand)]
pub enum UpgradesAction {
    /// List linked GitHub handle, upgrade release train, private-sharing commands, and migrations
    List {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
    },
    /// Link your GitHub handle & default private-sharing preference (zero secrets stored)
    LinkGithub {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long)]
        handle: String,
        #[arg(long, default_value = "")]
        default_repo: String,
        #[arg(long, default_value = "private_collaborator")]
        visibility: String,
        #[arg(long, default_value = "Claude Code / Antigravity")]
        agent_lane: String,
    },
    /// Push a volunteer upgrade proposal (public/private GitHub repo or internal Forgejo)
    Propose {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        summary: String,
        #[arg(long, default_value = "cartridge_plugin")]
        kind: String,
        #[arg(long)]
        repo_url: String,
        #[arg(long, default_value = "main")]
        branch: String,
        #[arg(long, default_value = "")]
        commit_sha: String,
        #[arg(long, default_value = "private_collaborator")]
        visibility: String,
        #[arg(long, default_value_t = true)]
        private_share_ready: bool,
        #[arg(long, default_value = "")]
        artifact_url: String,
        #[arg(long, default_value_t = 0)]
        migration_ts: u64,
        #[arg(long, default_value_t = 0)]
        project_task_id: i64,
        #[arg(long, default_value = "merge_request")]
        share_scope: String,
        #[arg(long, default_value = "")]
        changelog: String,
    },
    /// Admin-only: promote proposal along `proposal -> rc -> stable -> retired` (formally verified release gate)
    Promote {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value = "admin@local")]
        email: String,
        #[arg(long)]
        id: i64,
        #[arg(long)]
        target: String,
        #[arg(long, default_value_t = false)]
        ci_passed: bool,
        #[arg(long = "proofs-passed", default_value_t = false)]
        lean_passed: bool,
        #[arg(long, default_value_t = false)]
        visual_passed: bool,
        #[arg(long, default_value_t = false)]
        rc_soak_passed: bool,
        #[arg(long = "signature-valid", alias = "pq-signature-valid", default_value_t = false)]
        pq_signature_valid: bool,
        #[arg(long, default_value_t = false)]
        migration_idempotent: bool,
        #[arg(long, default_value_t = false)]
        rollback_snapshot_ready: bool,
        #[arg(long, default_value = "")]
        note: String,
    },
    /// Admin-only: apply a monotonic timestamped Omarchy migration (`timestamp > last_applied`)
    ApplyMigration {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value = "admin@local")]
        email: String,
        #[arg(long, default_value_t = 0)]
        proposal_id: i64,
        #[arg(long)]
        timestamp: u64,
        #[arg(long)]
        title: String,
        #[arg(long, default_value_t = false)]
        snapshot_ready: bool,
        #[arg(long, default_value_t = false)]
        idempotent: bool,
        #[arg(long, default_value = "")]
        snapshot_ref: String,
    },
}

async fn remote_call(
    server: &str,
    token: Option<&str>,
    path: &str,
    post_body: Option<&Value>,
) -> Result<Value, Box<dyn std::error::Error>> {
    let base = server.trim_end_matches('/');
    let url = format!("{base}{path}");
    let (client, parsed) = pqc_client_for_url(&url, EgressPolicy::ConnectorOrLocal, Duration::from_secs(30))
        .await
        .map_err(|e| format!("HTTP client/egress error: {e}"))?;
    let mut req = match post_body {
        Some(body) => client.post(parsed).json(body),
        None => client.get(parsed),
    };
    if let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await?;
    let status = resp.status();
    let text = crate::egress::read_response_text_capped(resp, 4 * 1024 * 1024, "upgrades CLI response")
        .await
        .map_err(|e| format!("Response read error: {e}"))?;
    if !status.is_success() {
        return Err(format!("Server returned {status}: {text}").into());
    }
    Ok(serde_json::from_str(&text)?)
}

pub async fn run_upgrades_cli(
    db_path: &Path,
    action: UpgradesAction,
) -> Result<Value, Box<dyn std::error::Error>> {
    match action {
        UpgradesAction::List {
            server,
            token,
            company_id,
            user_id,
            email,
        } => {
            if let Some(srv) = server {
                remote_call(&srv, token.as_deref(), "/api/v3/upgrades/overview", None).await
            } else {
                let db = StateraDb::open(db_path)?;
                Ok(db.uc_get_overview(company_id, user_id, &email, true)?)
            }
        }
        UpgradesAction::LinkGithub {
            server,
            token,
            company_id,
            user_id,
            email,
            handle,
            default_repo,
            visibility,
            agent_lane,
        } => {
            if let Some(srv) = server {
                let body = json!({
                    "github_handle": handle,
                    "default_repo_url": default_repo,
                    "default_visibility": visibility,
                    "agent_lane": agent_lane,
                });
                remote_call(&srv, token.as_deref(), "/api/v3/upgrades/github-link", Some(&body))
                    .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                let input = LinkGithubInput {
                    github_handle: &handle,
                    default_repo_url: &default_repo,
                    default_visibility: &visibility,
                    agent_lane: &agent_lane,
                };
                Ok(db.uc_link_github(company_id, user_id, &email, &input)?)
            }
        }
        UpgradesAction::Propose {
            server,
            token,
            company_id,
            user_id,
            email,
            title,
            summary,
            kind,
            repo_url,
            branch,
            commit_sha,
            visibility,
            private_share_ready,
            artifact_url,
            migration_ts,
            project_task_id,
            share_scope,
            changelog,
        } => {
            if let Some(srv) = server {
                let body = json!({
                    "title": title,
                    "summary": summary,
                    "upgrade_kind": kind,
                    "repo_url": repo_url,
                    "branch_or_pr": branch,
                    "commit_sha": commit_sha,
                    "visibility": visibility,
                    "private_share_ready": private_share_ready,
                    "artifact_url": artifact_url,
                    "migration_ts": migration_ts,
                    "project_task_id": project_task_id,
                    "share_scope": share_scope,
                    "changelog_md": changelog,
                });
                remote_call(&srv, token.as_deref(), "/api/v3/upgrades/propose", Some(&body)).await
            } else {
                let mut db = StateraDb::open(db_path)?;
                let input = ProposeUpgradeInput {
                    title: &title,
                    summary: &summary,
                    upgrade_kind: &kind,
                    repo_url: &repo_url,
                    branch_or_pr: &branch,
                    commit_sha: &commit_sha,
                    visibility: &visibility,
                    private_share_ready,
                    artifact_url: &artifact_url,
                    migration_ts,
                    project_task_id,
                    share_scope: &share_scope,
                    changelog_md: &changelog,
                };
                Ok(db.uc_propose_upgrade(company_id, user_id, &email, &input)?)
            }
        }
        UpgradesAction::Promote {
            server,
            token,
            company_id,
            email,
            id,
            target,
            ci_passed,
            lean_passed,
            visual_passed,
            rc_soak_passed,
            pq_signature_valid,
            migration_idempotent,
            rollback_snapshot_ready,
            note,
        } => {
            if let Some(srv) = server {
                let body = json!({
                    "target_stage": target,
                    "ci_passed": ci_passed,
                    "lean_passed": lean_passed,
                    "visual_passed": visual_passed,
                    "rc_soak_passed": rc_soak_passed,
                    "pq_signature_valid": pq_signature_valid,
                    "migration_idempotent": migration_idempotent,
                    "rollback_snapshot_ready": rollback_snapshot_ready,
                    "review_note": note,
                });
                remote_call(
                    &srv,
                    token.as_deref(),
                    &format!("/api/v3/upgrades/{id}/promote"),
                    Some(&body),
                )
                .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                let ev = GateEvidence {
                    ci_passed,
                    lean_passed,
                    visual_passed,
                    rc_soak_passed,
                    pq_signature_valid,
                    migration_idempotent,
                    rollback_snapshot_ready,
                };
                Ok(db.uc_promote_upgrade(company_id, id, &email, true, &target, ev, &note)?)
            }
        }
        UpgradesAction::ApplyMigration {
            server,
            token,
            company_id,
            email,
            proposal_id,
            timestamp,
            title,
            snapshot_ready,
            idempotent,
            snapshot_ref,
        } => {
            if let Some(srv) = server {
                let body = json!({
                    "proposal_id": proposal_id,
                    "migration_ts": timestamp,
                    "title": title,
                    "snapshot_ready": snapshot_ready,
                    "idempotent": idempotent,
                    "snapshot_ref": snapshot_ref,
                });
                remote_call(
                    &srv,
                    token.as_deref(),
                    "/api/v3/upgrades/migrations/apply",
                    Some(&body),
                )
                .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                let input = ApplyMigrationInput {
                    proposal_id,
                    migration_ts: timestamp,
                    title: &title,
                    snapshot_ready,
                    idempotent,
                    snapshot_ref: &snapshot_ref,
                };
                Ok(db.uc_apply_migration(company_id, &email, true, &input)?)
            }
        }
    }
}

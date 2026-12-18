//! Pure `#![forbid(unsafe_code)]` Omarchy-style Feature Consolidation, Release Train
//! (`proposal -> rc -> stable -> retired`), and Monotonic Idempotent Migration kernel.
//!
//! Mirrors `proof/ConsolidationReleaseSafety.lean` (16 kernel-checked theorems, 0 `sorryAx`) 1-to-1.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseStage {
    Proposal,
    Rc,
    Stable,
    Retired,
}

impl ReleaseStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposal => "proposal",
            Self::Rc => "rc",
            Self::Stable => "stable",
            Self::Retired => "retired",
        }
    }

    pub fn parse_strict(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "proposal" => Some(Self::Proposal),
            "rc" => Some(Self::Rc),
            "stable" => Some(Self::Stable),
            "retired" => Some(Self::Retired),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepoVisibility {
    PublicRepo,
    PrivateCollaborator,
    PrivateDeployKey,
    ForgejoInternal,
}

impl RepoVisibility {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PublicRepo => "public",
            Self::PrivateCollaborator => "private_collaborator",
            Self::PrivateDeployKey => "private_deploy_key",
            Self::ForgejoInternal => "forgejo_internal",
        }
    }

    pub fn parse_strict(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "public" | "public_repo" => Self::PublicRepo,
            "private_collaborator" | "private" | "collaborator" => Self::PrivateCollaborator,
            "private_deploy_key" | "deploy_key" => Self::PrivateDeployKey,
            _ => Self::ForgejoInternal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors ConsolidationReleaseSafety.ProposalCheck 1-to-1"
)]
pub struct ProposalCheck {
    pub is_org_member: bool,
    pub has_github_link: bool,
    pub repo_url_valid: bool,
    pub visibility: RepoVisibility,
    pub private_share_ready: bool,
    pub stores_master_token: bool,
}

pub const fn can_submit_proposal(p: ProposalCheck) -> bool {
    if !p.is_org_member || !p.repo_url_valid || p.stores_master_token {
        return false;
    }
    match p.visibility {
        RepoVisibility::PublicRepo => p.has_github_link,
        RepoVisibility::PrivateCollaborator | RepoVisibility::PrivateDeployKey => {
            p.has_github_link && p.private_share_ready
        }
        RepoVisibility::ForgejoInternal => true,
    }
}

/// Extract `owner/repo` from a GitHub HTTPS or shorthand URL for agent private-sharing commands.
#[must_use]
pub fn extract_github_slug(repo_url: &str) -> Option<String> {
    let trimmed = repo_url.trim().trim_end_matches('/').trim_end_matches(".git");
    let rest = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))?;
    let mut parts = rest.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty()
        || repo.is_empty()
        || !owner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || !repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

/// Generate zero-secret agent handoff commands so a volunteer's AI agent can grant read-only
/// access to a private repo cleanly (and revoke right after consolidation).
#[must_use]
pub fn private_share_agent_commands(
    repo_url: &str,
    visibility: RepoVisibility,
    reviewer_handle: &str,
) -> (String, String) {
    let reviewer = if reviewer_handle.trim().is_empty() {
        "<org-reviewer-github-handle>"
    } else {
        reviewer_handle.trim().trim_start_matches('@')
    };
    let slug = extract_github_slug(repo_url).unwrap_or_else(|| "OWNER/REPO".to_owned());
    match visibility {
        RepoVisibility::PrivateCollaborator => (
            format!(
                "gh api -X PUT repos/{slug}/collaborators/{reviewer} -f permission=pull"
            ),
            format!("gh api -X DELETE repos/{slug}/collaborators/{reviewer}"),
        ),
        RepoVisibility::PrivateDeployKey => (
            format!(
                "gh repo deploy-key add ./statera-reviewer-ed25519.pub -R {slug} --title \"statera-review-ro\""
            ),
            format!("gh repo deploy-key list -R {slug}"),
        ),
        RepoVisibility::ForgejoInternal => (
            "git remote add org-forge <forgejo-base-url>/<org>/<repo>.git && git push org-forge HEAD".to_owned(),
            "Internal Forgejo/Gitea repo stays private inside your organization's self-hosted infrastructure.".to_owned(),
        ),
        RepoVisibility::PublicRepo => (
            format!("gh repo view {slug}"),
            "Public repo — no private sharing invite required.".to_owned(),
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsolidationRole {
    Volunteer,
    Reviewer,
    Maintainer,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "mirrors ConsolidationReleaseSafety.GateEvidence 1-to-1")]
pub struct GateEvidence {
    pub ci_passed: bool,
    pub lean_passed: bool,
    pub visual_passed: bool,
    pub rc_soak_passed: bool,
    pub pq_signature_valid: bool,
    pub migration_idempotent: bool,
    pub rollback_snapshot_ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationStep {
    pub timestamp: u64,
    pub last_applied: u64,
    pub snapshot_ready: bool,
    pub idempotent: bool,
}

pub const fn rc_gates_ok(e: GateEvidence) -> bool {
    e.ci_passed && e.lean_passed && e.visual_passed && e.migration_idempotent
}

pub const fn stable_gates_ok(e: GateEvidence) -> bool {
    rc_gates_ok(e) && e.rc_soak_passed && e.pq_signature_valid && e.rollback_snapshot_ready
}

pub const fn promote_release(
    cur: ReleaseStage,
    target: ReleaseStage,
    actor: ConsolidationRole,
    e: GateEvidence,
) -> ReleaseStage {
    match (cur, target) {
        (ReleaseStage::Retired, _) => ReleaseStage::Retired,
        (ReleaseStage::Proposal, ReleaseStage::Rc) => {
            if matches!(actor, ConsolidationRole::Maintainer) && rc_gates_ok(e) {
                ReleaseStage::Rc
            } else {
                ReleaseStage::Proposal
            }
        }
        (ReleaseStage::Rc, ReleaseStage::Stable) => {
            if matches!(actor, ConsolidationRole::Maintainer) && stable_gates_ok(e) {
                ReleaseStage::Stable
            } else {
                ReleaseStage::Rc
            }
        }
        (ReleaseStage::Proposal | ReleaseStage::Rc | ReleaseStage::Stable, ReleaseStage::Retired) => {
            if matches!(actor, ConsolidationRole::Maintainer) {
                ReleaseStage::Retired
            } else {
                cur
            }
        }
        _ => cur,
    }
}

pub const fn can_apply_migration(m: MigrationStep) -> bool {
    m.timestamp > m.last_applied && m.snapshot_ready && m.idempotent
}

pub const fn can_approve_private_share(actor: ConsolidationRole) -> bool {
    matches!(actor, ConsolidationRole::Maintainer)
}

pub const fn can_create_feature_poll(actor: ConsolidationRole) -> bool {
    matches!(actor, ConsolidationRole::Maintainer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_ev() -> GateEvidence {
        GateEvidence {
            ci_passed: true,
            lean_passed: true,
            visual_passed: true,
            rc_soak_passed: true,
            pq_signature_valid: true,
            migration_idempotent: true,
            rollback_snapshot_ready: true,
        }
    }

    #[test]
    fn non_escalation_and_no_skip_to_stable() {
        let e = full_ev();
        assert_eq!(promote_release(ReleaseStage::Proposal, ReleaseStage::Rc, ConsolidationRole::Volunteer, e), ReleaseStage::Proposal);
        assert_eq!(promote_release(ReleaseStage::Proposal, ReleaseStage::Stable, ConsolidationRole::Maintainer, e), ReleaseStage::Proposal);
        let rc = promote_release(ReleaseStage::Proposal, ReleaseStage::Rc, ConsolidationRole::Maintainer, e);
        assert_eq!(rc, ReleaseStage::Rc);
        let st = promote_release(rc, ReleaseStage::Stable, ConsolidationRole::Maintainer, e);
        assert_eq!(st, ReleaseStage::Stable);
    }

    #[test]
    fn failed_lean_or_unsigned_blocked_and_migrations_monotonic() {
        let mut bad_lean = full_ev();
        bad_lean.lean_passed = false;
        assert_eq!(promote_release(ReleaseStage::Proposal, ReleaseStage::Rc, ConsolidationRole::Maintainer, bad_lean), ReleaseStage::Proposal);

        let mut unsigned = full_ev();
        unsigned.pq_signature_valid = false;
        assert_eq!(promote_release(ReleaseStage::Rc, ReleaseStage::Stable, ConsolidationRole::Maintainer, unsigned), ReleaseStage::Rc);

        assert!(!can_apply_migration(MigrationStep { timestamp: 100, last_applied: 100, snapshot_ready: true, idempotent: true }));
        assert!(!can_apply_migration(MigrationStep { timestamp: 200, last_applied: 100, snapshot_ready: false, idempotent: true }));
        assert!(can_apply_migration(MigrationStep { timestamp: 200, last_applied: 100, snapshot_ready: true, idempotent: true }));
    }
}

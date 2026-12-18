//! Admin-only Omarchy release-train promotion (`proposal -> rc -> stable -> retired`)
//! and monotonic timestamped migration execution (`ConsolidationReleaseSafety.lean`).

#![forbid(unsafe_code)]

use rusqlite::params;
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::consolidation_release::{
    ConsolidationRole, GateEvidence, MigrationStep, ReleaseStage, can_apply_migration,
    promote_release,
};

use super::{i64_to_u64, last_migration_ts, load_proposal, now_rfc};
use crate::db::{StateraDb, StoreError, to_i64};
use crate::decision_inbox_store::ProposeDecisionInput;

#[derive(Debug, Clone)]
pub struct ApplyMigrationInput<'a> {
    pub proposal_id: i64,
    pub migration_ts: u64,
    pub title: &'a str,
    pub snapshot_ready: bool,
    pub idempotent: bool,
    pub snapshot_ref: &'a str,
}

fn missing_gate_reason(cur: ReleaseStage, target: ReleaseStage, e: GateEvidence) -> String {
    if cur == ReleaseStage::Retired {
        return "Retired releases are terminal and cannot be revived (ConsolidationReleaseSafety.lean)".to_owned();
    }
    if cur == ReleaseStage::Proposal && target == ReleaseStage::Stable {
        return "Cannot skip Release Candidate (rc) soak — promote Proposal -> RC first (ConsolidationReleaseSafety.lean)".to_owned();
    }
    let mut missing: Vec<&str> = Vec::new();
    if !e.ci_passed {
        missing.push("ci_passed");
    }
    if !e.lean_passed {
        missing.push("lean_passed");
    }
    if !e.visual_passed {
        missing.push("visual_passed");
    }
    if !e.migration_idempotent {
        missing.push("migration_idempotent");
    }
    if target == ReleaseStage::Stable {
        if !e.rc_soak_passed {
            missing.push("rc_soak_passed");
        }
        if !e.pq_signature_valid {
            missing.push("pq_signature_valid");
        }
        if !e.rollback_snapshot_ready {
            missing.push("rollback_snapshot_ready");
        }
    }
    if missing.is_empty() {
        format!(
            "Invalid release-train transition {} -> {}",
            cur.as_str(),
            target.as_str()
        )
    } else {
        format!(
            "Promotion to {} blocked by missing Lean 4 gates: {}",
            target.as_str(),
            missing.join(", ")
        )
    }
}

impl StateraDb {
    /// Admin-only: promote a proposal along `proposal -> rc -> stable -> retired`,
    /// strictly enforced by `statera_core::consolidation_release::promote_release`.
    #[expect(
        clippy::too_many_arguments,
        reason = "promotion requires tenant, proposal id, actor email/admin flag, target stage, full gate evidence, and review note"
    )]
    pub fn uc_promote_upgrade(
        &mut self,
        company_id: CompanyId,
        proposal_id: i64,
        actor_email: &str,
        is_owner: bool,
        target_stage: &str,
        evidence: GateEvidence,
        review_note: &str,
    ) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        let target = ReleaseStage::parse_strict(target_stage).ok_or_else(|| {
            StoreError::Integrity(format!("Unknown target release stage '{target_stage}'"))
        })?;
        let existing = load_proposal(&self.conn, cid, proposal_id)?
            .ok_or_else(|| StoreError::NotFound(format!("upgrade proposal #{proposal_id}")))?;
        let cur = ReleaseStage::parse_strict(&existing.stage).unwrap_or(ReleaseStage::Proposal);
        let role = if is_owner {
            ConsolidationRole::Maintainer
        } else {
            ConsolidationRole::Volunteer
        };
        let next = promote_release(cur, target, role, evidence);
        if next != target {
            if !is_owner {
                return Err(StoreError::Forbidden(
                    "Only Workspace Admins (Maintainers) can promote or retire upgrades (ConsolidationReleaseSafety.lean)"
                        .to_owned(),
                ));
            }
            return Err(StoreError::Forbidden(missing_gate_reason(
                cur, target, evidence,
            )));
        }

        let now = now_rfc();
        self.conn.execute(
            "UPDATE upgrade_proposals SET
                stage = ?1,
                ci_passed = ?2,
                lean_passed = ?3,
                visual_passed = ?4,
                rc_soak_passed = ?5,
                pq_signature_valid = ?6,
                migration_idempotent = ?7,
                rollback_snapshot_ready = ?8,
                review_note = ?9,
                promoted_by_email = ?10,
                updated_at = ?11
             WHERE company_id = ?12 AND id = ?13",
            params![
                next.as_str(),
                i64::from(evidence.ci_passed),
                i64::from(evidence.lean_passed),
                i64::from(evidence.visual_passed),
                i64::from(evidence.rc_soak_passed),
                i64::from(evidence.pq_signature_valid),
                i64::from(evidence.migration_idempotent),
                i64::from(evidence.rollback_snapshot_ready),
                review_note.trim(),
                actor_email.trim(),
                now,
                cid,
                proposal_id,
            ],
        )?;

        let author_uid = i64_to_u64(existing.author_id);
        let mut author_notified = false;
        if author_uid > 0
            && self
                .is_module_enabled(company_id, "decision-inbox")
                .unwrap_or(false)
        {
            let dedupe = format!("upgrade-stage-{proposal_id}-{}", next.as_str());
            let title = format!("Upgrade #{proposal_id} -> {}: {}", next.as_str().to_uppercase(), existing.title);
            let why = format!(
                "Workspace Admin {} moved your upgrade from {} to {}.",
                actor_email.trim(),
                cur.as_str(),
                next.as_str()
            );
            let mut di = ProposeDecisionInput::new(
                "release_candidate",
                &dedupe,
                &title,
                &why,
                "Open Upgrades to view release notes and next steps.",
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
            "previous_stage": cur.as_str(),
            "stage": next.as_str(),
            "author_notified": author_notified,
        }))
    }

    /// Admin-only: record and apply a strictly monotonic Omarchy-style timestamped migration.
    pub fn uc_apply_migration(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        is_owner: bool,
        input: &ApplyMigrationInput<'_>,
    ) -> Result<Value, StoreError> {
        if !is_owner {
            return Err(StoreError::Forbidden(
                "Only Workspace Admins can apply consolidated migrations".to_owned(),
            ));
        }
        let cid = to_i64(company_id)?;
        let title = input.title.trim();
        if title.is_empty() {
            return Err(StoreError::Integrity(
                "Migration title cannot be empty".to_owned(),
            ));
        }
        let last_applied = last_migration_ts(&self.conn, cid)?;
        let step = MigrationStep {
            timestamp: input.migration_ts,
            last_applied,
            snapshot_ready: input.snapshot_ready,
            idempotent: input.idempotent,
        };
        if !can_apply_migration(step) {
            return Err(StoreError::Forbidden(format!(
                "Migration blocked by ConsolidationReleaseSafety.lean (timestamp {} must exceed last_applied {}, and both snapshot_ready & idempotent must be true)",
                input.migration_ts, last_applied
            )));
        }
        let ts_i = to_i64(input.migration_ts)?;
        let now = now_rfc();
        self.conn.execute(
            "INSERT INTO upgrade_migrations_applied (
                company_id, migration_ts, proposal_id, title, applied_by_email, snapshot_ref, applied_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                cid,
                ts_i,
                input.proposal_id,
                title,
                actor_email.trim(),
                input.snapshot_ref.trim(),
                now,
            ],
        )?;
        Ok(json!({
            "migration_ts": input.migration_ts,
            "previous_watermark": last_applied,
            "title": title,
            "applied_by_email": actor_email.trim(),
            "snapshot_ref": input.snapshot_ref.trim(),
            "applied_at": now,
        }))
    }
}

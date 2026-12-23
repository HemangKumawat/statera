//! `statera-forge` release staging, Ring 0 canary soak verification, and Lean-proved promotion gate.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::forge_control::{ForgeChannel, ForgeReleaseGate, eval_forge_promotion};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::{CURRENT_CORE_API_VERSION, ForgeReleaseRow, StageForgeReleaseInput, map_release_row};

impl StateraDb {
    pub fn list_forge_releases(&self, company_id: CompanyId) -> Result<Vec<ForgeReleaseRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, version, release_seq, channel, min_core_api,
                    signed_ml_dsa_65, lean_verified, canary_passed, notes, status, created_at, promoted_at
             FROM forge_releases WHERE company_id = ?1 ORDER BY release_seq DESC, id DESC LIMIT 100",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], map_release_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub(super) fn highest_promoted_forge_seq(&self, company_id: CompanyId) -> Result<u64, StoreError> {
        let v: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(MAX(release_seq), 0) FROM forge_releases
             WHERE company_id = ?1 AND status = 'promoted'",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        Ok(u64::try_from(v).unwrap_or(0))
    }

    pub fn stage_forge_release(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        inp: &StageForgeReleaseInput,
    ) -> Result<ForgeReleaseRow, StoreError> {
        let version = inp.version.trim();
        if version.is_empty() || inp.release_seq == 0 {
            return Err(StoreError::Integrity(
                "version and positive release_seq are required".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let min_api = inp.min_core_api.unwrap_or(CURRENT_CORE_API_VERSION).max(1);
        self.conn_ref().execute(
            "INSERT INTO forge_releases
                (company_id, version, release_seq, channel, min_core_api,
                 signed_ml_dsa_65, lean_verified, canary_passed, notes, status, created_at, promoted_at)
             VALUES (?1,?2,?3,'ring0_canary',?4,?5,?6,0,?7,'draft',?8,'')",
            params![
                to_i64(company_id)?,
                version,
                to_i64(inp.release_seq)?,
                to_i64(min_api)?,
                i64::from(inp.signed_ml_dsa_65),
                i64::from(inp.lean_verified),
                inp.notes.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.seal_forge_audit(
            "forge.release.stage",
            &format!("c={company_id}|id={id}|actor={actor_email}|version={version}|seq={}", inp.release_seq),
        )?;
        self.get_forge_release(company_id, id)
    }

    pub fn get_forge_release(&self, company_id: CompanyId, id: u64) -> Result<ForgeReleaseRow, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, version, release_seq, channel, min_core_api,
                        signed_ml_dsa_65, lean_verified, canary_passed, notes, status, created_at, promoted_at
                 FROM forge_releases WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(id)?],
                map_release_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("forge release #{id}")))
    }

    pub fn mark_forge_canary_passed(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        id: u64,
    ) -> Result<ForgeReleaseRow, StoreError> {
        let rel = self.get_forge_release(company_id, id)?;
        if !rel.signed_ml_dsa_65 || !rel.lean_verified {
            return Err(StoreError::Conflict(
                "Canary pass requires a cryptographically signed artifact and verified safety checks"
                    .to_owned(),
            ));
        }
        self.conn_ref().execute(
            "UPDATE forge_releases SET canary_passed = 1, status = 'canary_soaking' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(id)?],
        )?;
        self.seal_forge_audit(
            "forge.release.canary_pass",
            &format!("c={company_id}|id={id}|actor={actor_email}|version={}|seq={}", rel.version, rel.release_seq),
        )?;
        self.get_forge_release(company_id, id)
    }

    /// Evaluate and execute release promotion strictly through Lean-proved `eval_forge_promotion`.
    pub fn promote_forge_release(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        id: u64,
        target_channel: ForgeChannel,
    ) -> Result<(ForgeReleaseRow, ForgeReleaseGate), StoreError> {
        let rel = self.get_forge_release(company_id, id)?;
        let current_seq = self.highest_promoted_forge_seq(company_id)?;
        let decision = eval_forge_promotion(
            rel.signed_ml_dsa_65,
            rel.lean_verified,
            rel.canary_passed,
            current_seq,
            rel.release_seq,
            rel.min_core_api,
            CURRENT_CORE_API_VERSION,
            target_channel,
        );
        if decision != ForgeReleaseGate::AllowPromotion {
            return Ok((rel, decision));
        }
        let now = Utc::now().to_rfc3339();
        let next_status = if target_channel == ForgeChannel::Ring0Canary {
            "canary_soaking"
        } else {
            "promoted"
        };
        self.conn_ref().execute(
            "UPDATE forge_releases SET channel = ?1, status = ?2, promoted_at = ?3
             WHERE company_id = ?4 AND id = ?5",
            params![
                target_channel.as_str(),
                next_status,
                now,
                to_i64(company_id)?,
                to_i64(id)?
            ],
        )?;
        self.seal_forge_audit(
            "forge.release.promote",
            &format!(
                "c={company_id}|id={id}|actor={actor_email}|version={}|seq={}|channel={}",
                rel.version,
                rel.release_seq,
                target_channel.as_str()
            ),
        )?;
        let updated = self.get_forge_release(company_id, id)?;
        Ok((updated, decision))
    }
}

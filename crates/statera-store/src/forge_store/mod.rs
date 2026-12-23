//! Persistence & overview aggregator for the opt-in `statera-forge` maintainer control plane.
//!
//! Hidden from normal businesses (`default_enabled: false`). When enabled in App Store, turns
//! Statera into its own release, roadmap, module compatibility matrix, Regulatory & Upstream CVE
//! radar, Voice Blackbox intake triage, and Ring 0/1/2 fleet rollout dashboard.

mod releases;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::forge_control::{
    ForgeMatrixEntry, build_forge_compatibility_matrix,
};
use statera_core::{CompanyId, LEAN_PROOF_MODULES, LEAN_THEOREMS};

use crate::blackbox_store::BlackboxReportSummary;
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

pub(super) const CURRENT_CORE_API_VERSION: u64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeRoadmapItemRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub title: String,
    pub kind: String,
    pub module_id: String,
    pub priority: String,
    pub status: String,
    pub target_version: String,
    pub source_kind: String,
    pub source_ref: String,
    pub notes: String,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewForgeRoadmapInput {
    pub title: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub module_id: String,
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub target_version: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeReleaseRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub version: String,
    pub release_seq: u64,
    pub channel: String,
    pub min_core_api: u64,
    pub signed_ml_dsa_65: bool,
    pub lean_verified: bool,
    pub canary_passed: bool,
    pub notes: String,
    pub status: String,
    pub created_at: String,
    pub promoted_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StageForgeReleaseInput {
    pub version: String,
    pub release_seq: u64,
    #[serde(default)]
    pub min_core_api: Option<u64>,
    #[serde(default)]
    pub signed_ml_dsa_65: bool,
    #[serde(default)]
    pub lean_verified: bool,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeRegulatorySummary {
    pub rulepack_id: String,
    pub rulepack_seq: u64,
    pub rulepack_source: String,
    pub rulepack_expires_utc: String,
    pub active_mindestlohn_minor: u64,
    pub active_minijob_cap_minor: u64,
    pub active_gastro_food_vat_bps: u64,
    pub kassenmeldung_overdue_count: usize,
    pub kassenmeldung_pending_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeFleetSummary {
    pub active_ota_channel: String,
    pub current_ota_version: String,
    pub update_hold: bool,
    pub ring0_nodes: usize,
    pub ring1_nodes: usize,
    pub ring2_nodes: usize,
    pub total_fleet_nodes: usize,
    pub staged_ota_releases: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeOverview {
    pub core_version: String,
    pub core_api_version: u64,
    pub lean_proof_modules: usize,
    pub lean_theorems: usize,
    pub highest_promoted_seq: u64,
    pub module_matrix: Vec<ForgeMatrixEntry>,
    pub roadmap_items: Vec<ForgeRoadmapItemRow>,
    pub releases: Vec<ForgeReleaseRow>,
    pub open_blackbox_reports: Vec<BlackboxReportSummary>,
    pub regulatory: ForgeRegulatorySummary,
    pub fleet: ForgeFleetSummary,
}

fn map_roadmap_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ForgeRoadmapItemRow> {
    Ok(ForgeRoadmapItemRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        title: r.get(2)?,
        kind: r.get(3)?,
        module_id: r.get(4)?,
        priority: r.get(5)?,
        status: r.get(6)?,
        target_version: r.get(7)?,
        source_kind: r.get(8)?,
        source_ref: r.get(9)?,
        notes: r.get(10)?,
        created_by: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

pub(super) fn map_release_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ForgeReleaseRow> {
    Ok(ForgeReleaseRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        version: r.get(2)?,
        release_seq: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
        channel: r.get(4)?,
        min_core_api: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(1),
        signed_ml_dsa_65: r.get::<_, i64>(6)? != 0,
        lean_verified: r.get::<_, i64>(7)? != 0,
        canary_passed: r.get::<_, i64>(8)? != 0,
        notes: r.get(9)?,
        status: r.get(10)?,
        created_at: r.get(11)?,
        promoted_at: r.get(12)?,
    })
}

impl StateraDb {
    pub(super) fn seal_forge_audit(&mut self, event: &str, payload: &str) -> Result<(), StoreError> {
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        signer.append_tx(&tx, event, payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn forge_overview(&self, company_id: CompanyId) -> Result<ForgeOverview, StoreError> {
        let mod_ov = self.list_company_modules(company_id)?;
        let installed_cartridges: Vec<_> = mod_ov.cartridges.into_iter().filter(|c| c.installed).collect();
        let core_version = statera_core::ota_update::compiled_release_version().to_owned();
        let mut module_matrix = build_forge_compatibility_matrix(&core_version, &mod_ov.enabled_ids);
        let (core_maj, core_min) = statera_core::forge_control::parse_semver_major_minor(&core_version);
        for c in installed_cartridges {
            if let Some(existing) = module_matrix.iter_mut().find(|m| m.kind == "ring2_cartridge" && m.id == c.slug) {
                existing.enabled_in_workspace = true;
                existing.version = c.version;
            } else {
                module_matrix.push(ForgeMatrixEntry {
                    id: c.slug, name: c.name, kind: "ring2_cartridge".to_owned(),
                    category: format!("Cartridge ({})", c.provides_model), version: c.version,
                    min_core_version: "0.8.0".to_owned(),
                    compatible: statera_core::forge_control::eval_module_compat(core_maj, core_min, 0, 8),
                    default_enabled: false, enabled_in_workspace: true,
                    depends_on: vec![c.required_module],
                });
            }
        }
        let roadmap_items = self.list_forge_roadmap_items(company_id)?;
        let releases = self.list_forge_releases(company_id)?;
        let highest_promoted_seq = self.highest_promoted_forge_seq(company_id)?;

        let open_blackbox_reports = self
            .list_blackbox_reports(company_id, 25)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.status != "resolved" && r.status != "archived")
            .collect();

        let comp = self.build_compliance_2027_overview(company_id, None)?;
        let regulatory = ForgeRegulatorySummary {
            rulepack_id: comp.rulepack_id,
            rulepack_seq: comp.rulepack_seq,
            rulepack_source: comp.rulepack_source,
            rulepack_expires_utc: comp.rulepack_expires_utc,
            active_mindestlohn_minor: comp.active_mindestlohn_minor,
            active_minijob_cap_minor: comp.active_minijob_cap_minor,
            active_gastro_food_vat_bps: comp.active_gastro_food_vat_bps,
            kassenmeldung_overdue_count: comp.kassenmeldung_overdue_count,
            kassenmeldung_pending_count: comp.kassenmeldung_pending_count,
        };

        let ota = self.ota_overview(company_id)?;
        let ring0_nodes = ota.fleet_nodes.iter().filter(|n| n.rollout_ring == 0).count();
        let ring1_nodes = ota.fleet_nodes.iter().filter(|n| n.rollout_ring == 1).count();
        let ring2_nodes = ota.fleet_nodes.iter().filter(|n| n.rollout_ring >= 2).count();
        let fleet = ForgeFleetSummary {
            active_ota_channel: ota.policy.channel.as_str().to_owned(),
            current_ota_version: ota.policy.current_version,
            update_hold: ota.policy.update_hold,
            ring0_nodes,
            ring1_nodes,
            ring2_nodes,
            total_fleet_nodes: ota.fleet_nodes.len(),
            staged_ota_releases: ota.releases.len(),
        };

        Ok(ForgeOverview {
            core_version,
            core_api_version: CURRENT_CORE_API_VERSION,
            lean_proof_modules: LEAN_PROOF_MODULES,
            lean_theorems: LEAN_THEOREMS,
            highest_promoted_seq,
            module_matrix,
            roadmap_items,
            releases,
            open_blackbox_reports,
            regulatory,
            fleet,
        })
    }

    pub fn list_forge_roadmap_items(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ForgeRoadmapItemRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, title, kind, module_id, priority, status,
                    target_version, source_kind, source_ref, notes, created_by, created_at, updated_at
             FROM forge_roadmap_items WHERE company_id = ?1 ORDER BY id DESC LIMIT 200",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], map_roadmap_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn create_forge_roadmap_item(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        inp: &NewForgeRoadmapInput,
        source_kind: &str,
        source_ref: &str,
    ) -> Result<ForgeRoadmapItemRow, StoreError> {
        let title = inp.title.trim();
        if title.is_empty() {
            return Err(StoreError::Integrity("Roadmap title is required".to_owned()));
        }
        let kind = match inp.kind.trim().to_ascii_lowercase().as_str() {
            "bug" | "regulatory" | "security_cve" | "module" => inp.kind.trim().to_ascii_lowercase(),
            _ => "feature".to_owned(),
        };
        let priority = match inp.priority.trim().to_ascii_lowercase().as_str() {
            "p0" | "p1" | "p3" => inp.priority.trim().to_ascii_lowercase(),
            _ => "p2".to_owned(),
        };
        let module_id = if inp.module_id.trim().is_empty() {
            "core-ledger"
        } else {
            inp.module_id.trim()
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO forge_roadmap_items
                (company_id, title, kind, module_id, priority, status, target_version,
                 source_kind, source_ref, notes, created_by, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,'triage',?6,?7,?8,?9,?10,?11,?11)",
            params![
                to_i64(company_id)?,
                title,
                kind,
                module_id,
                priority,
                inp.target_version.trim(),
                source_kind,
                source_ref,
                inp.notes.trim(),
                actor_email.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.seal_forge_audit(
            "forge.roadmap.create",
            &format!("c={company_id}|id={id}|actor={actor_email}|kind={kind}|module={module_id}|src={source_kind}"),
        )?;
        self.get_forge_roadmap_item(company_id, id)
    }

    pub fn get_forge_roadmap_item(
        &self,
        company_id: CompanyId,
        id: u64,
    ) -> Result<ForgeRoadmapItemRow, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, title, kind, module_id, priority, status,
                        target_version, source_kind, source_ref, notes, created_by, created_at, updated_at
                 FROM forge_roadmap_items WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(id)?],
                map_roadmap_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("forge roadmap item #{id}")))
    }

    pub fn update_forge_roadmap_status(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        id: u64,
        status: &str,
    ) -> Result<ForgeRoadmapItemRow, StoreError> {
        let clean = match status.trim().to_ascii_lowercase().as_str() {
            "triage" | "planned" | "in_progress" | "canary" | "shipped" | "archived" => {
                status.trim().to_ascii_lowercase()
            }
            other => {
                return Err(StoreError::Integrity(format!(
                    "Invalid roadmap status '{other}'"
                )));
            }
        };
        let now = Utc::now().to_rfc3339();
        let n = self.conn_ref().execute(
            "UPDATE forge_roadmap_items SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
            params![clean, now, to_i64(company_id)?, to_i64(id)?],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("forge roadmap item #{id}")));
        }
        self.seal_forge_audit(
            "forge.roadmap.status",
            &format!("c={company_id}|id={id}|actor={actor_email}|status={clean}"),
        )?;
        self.get_forge_roadmap_item(company_id, id)
    }

    /// Idempotently promote a Voice Blackbox capture into a Forge Roadmap item and mark it triaged.
    pub fn promote_blackbox_to_forge_roadmap(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        report_id: u64,
    ) -> Result<(ForgeRoadmapItemRow, bool), StoreError> {
        let src_ref = format!("blackbox:{report_id}");
        if let Some(existing) = self
            .conn_ref()
            .query_row(
                "SELECT id, company_id, title, kind, module_id, priority, status,
                        target_version, source_kind, source_ref, notes, created_by, created_at, updated_at
                 FROM forge_roadmap_items WHERE company_id = ?1 AND source_ref = ?2",
                params![to_i64(company_id)?, src_ref],
                map_roadmap_row,
            )
            .optional()?
        {
            return Ok((existing, false));
        }
        let rep = self
            .get_blackbox_report(company_id, report_id)?
            .ok_or_else(|| StoreError::NotFound(format!("blackbox report #{report_id}")))?;
        let kind = if rep.category.eq_ignore_ascii_case("bug") {
            "bug"
        } else {
            "feature"
        };
        let item = self.create_forge_roadmap_item(
            company_id,
            actor_email,
            &NewForgeRoadmapInput {
                title: format!("[Blackbox #{}] {}", rep.id, rep.title),
                kind: kind.to_owned(),
                module_id: if rep.route.is_empty() {
                    "core-ledger".to_owned()
                } else {
                    rep.route.clone()
                },
                priority: if kind == "bug" { "p1" } else { "p2" }.to_owned(),
                target_version: String::new(),
                notes: rep.transcript,
            },
            "blackbox",
            &src_ref,
        )?;
        let _ = self.update_blackbox_status(company_id, report_id, "triaged");
        Ok((item, true))
    }

}

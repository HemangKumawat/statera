//! Read-side overview for the opt-in `science-lab-ops` module.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::science_autosort::check_trgs510_conflicts;

use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SciExperimentRow {
    pub id: i64,
    pub eln_code: String,
    pub title: String,
    pub project_ref: String,
    pub author_orcid: String,
    pub status: String,
    pub body_markdown: String,
    pub content_sha3_256: String,
    pub signed_at: String,
    pub witness_email: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SciBookingRow {
    pub id: i64,
    pub instrument_ref: String,
    pub place_name: String,
    pub user_email: String,
    pub grant_ref: String,
    pub safety_briefing_ok: bool,
    pub booking_mode: String,
    pub slot_start_utc: String,
    pub slot_end_utc: String,
    pub billable_minutes: i64,
    pub rate_cents_per_hr: i64,
    pub total_cents: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SciChemicalRow {
    pub id: i64,
    pub substance_name: String,
    pub cas_number: String,
    pub ghs_pictograms: Vec<String>,
    pub h_statements: Vec<String>,
    pub signal_word: String,
    pub cmr_category: String,
    pub wgk_class: String,
    pub trgs510_storage_class: String,
    pub quantity_value: String,
    pub quantity_unit: String,
    pub quantity_band: String,
    pub work_area: String,
    pub sds_document_ref: String,
    pub expires_at: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SciSampleRow {
    pub id: i64,
    pub sample_uid: String,
    pub sample_kind: String,
    pub project_ref: String,
    pub biosafety_level: String,
    pub freezer_id: String,
    pub box_id: String,
    pub grid_coord: String,
    pub storage_temp_c: i64,
    pub custodian_email: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SciDatasetRunRow {
    pub id: i64,
    pub run_uid: String,
    pub grant_ref: String,
    pub project_slug: String,
    pub instrument_ref: String,
    pub sample_uid: String,
    pub source_format: String,
    pub original_filename: String,
    pub canonical_rel_path: String,
    pub derived_zarr_path: String,
    pub size_bytes: i64,
    pub sha3_256_manifest: String,
    pub ingest_state: String,
    pub quarantine_reason: String,
    pub retention_until: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SciHookRow {
    pub id: i64,
    pub slug: String,
    pub display_name: String,
    pub place_scope: String,
    pub hook_point: String,
    pub cartridge_slug: String,
    pub enabled: bool,
    pub config_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScienceLabOverview {
    pub experiments: Vec<SciExperimentRow>,
    pub bookings: Vec<SciBookingRow>,
    pub chemicals: Vec<SciChemicalRow>,
    pub samples: Vec<SciSampleRow>,
    pub dataset_runs: Vec<SciDatasetRunRow>,
    pub extension_hooks: Vec<SciHookRow>,
    pub trgs510_warnings: Vec<String>,
    pub signed_eln_count: usize,
    pub quarantined_runs_count: usize,
    pub total_billable_cents: i64,
}

impl StateraDb {
    pub fn science_lab_overview(&self, company_id: u64) -> Result<ScienceLabOverview, StoreError> {
        let cid = to_i64(company_id)?;
        let mut es = self.conn.prepare(
            "SELECT id, eln_code, title, project_ref, author_orcid, status, body_markdown,
                    content_sha3_256, signed_at, witness_email, updated_at
             FROM sci_experiments WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let experiments: Vec<SciExperimentRow> = es
            .query_map(params![cid], |r| {
                Ok(SciExperimentRow {
                    id: r.get(0)?, eln_code: r.get(1)?, title: r.get(2)?, project_ref: r.get(3)?,
                    author_orcid: r.get(4)?, status: r.get(5)?, body_markdown: r.get(6)?,
                    content_sha3_256: r.get(7)?, signed_at: r.get(8)?, witness_email: r.get(9)?,
                    updated_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut bs = self.conn.prepare(
            "SELECT id, instrument_ref, place_name, user_email, grant_ref, safety_briefing_ok,
                    booking_mode, slot_start_utc, slot_end_utc, billable_minutes, rate_cents_per_hr,
                    total_cents, status
             FROM sci_booking_usage WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let bookings: Vec<SciBookingRow> = bs
            .query_map(params![cid], |r| {
                Ok(SciBookingRow {
                    id: r.get(0)?, instrument_ref: r.get(1)?, place_name: r.get(2)?,
                    user_email: r.get(3)?, grant_ref: r.get(4)?,
                    safety_briefing_ok: r.get::<_, i32>(5)? != 0, booking_mode: r.get(6)?,
                    slot_start_utc: r.get(7)?, slot_end_utc: r.get(8)?, billable_minutes: r.get(9)?,
                    rate_cents_per_hr: r.get(10)?, total_cents: r.get(11)?, status: r.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut cs = self.conn.prepare(
            "SELECT id, substance_name, cas_number, ghs_pictograms_json, h_statements_json,
                    signal_word, cmr_category, wgk_class, trgs510_storage_class, quantity_value,
                    quantity_unit, quantity_band, work_area, sds_document_ref, expires_at, status
             FROM sci_chemical_lots WHERE company_id = ?1 ORDER BY work_area ASC, substance_name ASC",
        )?;
        let chemicals: Vec<SciChemicalRow> = cs
            .query_map(params![cid], |r| {
                let ghs: String = r.get(3)?;
                let hs: String = r.get(4)?;
                Ok(SciChemicalRow {
                    id: r.get(0)?, substance_name: r.get(1)?, cas_number: r.get(2)?,
                    ghs_pictograms: serde_json::from_str(&ghs).unwrap_or_default(),
                    h_statements: serde_json::from_str(&hs).unwrap_or_default(),
                    signal_word: r.get(5)?, cmr_category: r.get(6)?, wgk_class: r.get(7)?,
                    trgs510_storage_class: r.get(8)?, quantity_value: r.get(9)?,
                    quantity_unit: r.get(10)?, quantity_band: r.get(11)?, work_area: r.get(12)?,
                    sds_document_ref: r.get(13)?, expires_at: r.get(14)?, status: r.get(15)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut ss = self.conn.prepare(
            "SELECT id, sample_uid, sample_kind, project_ref, biosafety_level, freezer_id,
                    box_id, grid_coord, storage_temp_c, custodian_email, status
             FROM sci_sample_aliquots WHERE company_id = ?1 ORDER BY freezer_id ASC, box_id ASC",
        )?;
        let samples: Vec<SciSampleRow> = ss
            .query_map(params![cid], |r| {
                Ok(SciSampleRow {
                    id: r.get(0)?, sample_uid: r.get(1)?, sample_kind: r.get(2)?,
                    project_ref: r.get(3)?, biosafety_level: r.get(4)?, freezer_id: r.get(5)?,
                    box_id: r.get(6)?, grid_coord: r.get(7)?, storage_temp_c: r.get(8)?,
                    custodian_email: r.get(9)?, status: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut ds = self.conn.prepare(
            "SELECT id, run_uid, grant_ref, project_slug, instrument_ref, sample_uid, source_format,
                    original_filename, canonical_rel_path, derived_zarr_path, size_bytes,
                    sha3_256_manifest, ingest_state, quarantine_reason, retention_until, created_at
             FROM sci_dataset_runs WHERE company_id = ?1 ORDER BY id DESC LIMIT 60",
        )?;
        let dataset_runs: Vec<SciDatasetRunRow> = ds
            .query_map(params![cid], map_dataset_run_row)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut hs = self.conn.prepare(
            "SELECT id, slug, display_name, place_scope, hook_point, cartridge_slug, enabled, config_json
             FROM sci_extension_hooks WHERE company_id = ?1 ORDER BY hook_point ASC, slug ASC",
        )?;
        let extension_hooks: Vec<SciHookRow> = hs
            .query_map(params![cid], |r| {
                Ok(SciHookRow {
                    id: r.get(0)?, slug: r.get(1)?, display_name: r.get(2)?, place_scope: r.get(3)?,
                    hook_point: r.get(4)?, cartridge_slug: r.get(5)?,
                    enabled: r.get::<_, i32>(6)? != 0, config_json: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        // Compute live TRGS 510 co-storage conflicts grouped by work_area (active in_stock lots only)
        let mut trgs510_warnings = Vec::new();
        let mut by_area: std::collections::BTreeMap<&str, Vec<String>> = std::collections::BTreeMap::new();
        for c in chemicals.iter().filter(|c| c.status == "in_stock") {
            let classes = by_area.entry(c.work_area.as_str()).or_default();
            for w in check_trgs510_conflicts(&c.trgs510_storage_class, classes) {
                let msg = format!("[{}] {w}", c.work_area);
                if !trgs510_warnings.contains(&msg) {
                    trgs510_warnings.push(msg);
                }
            }
            classes.push(c.trgs510_storage_class.clone());
        }

        let signed_eln_count = experiments.iter().filter(|e| e.status == "signed_locked").count();
        let quarantined_runs_count = dataset_runs.iter().filter(|d| d.ingest_state == "quarantined").count();
        let total_billable_cents = bookings.iter().map(|b| b.total_cents).fold(0_i64, i64::saturating_add);

        Ok(ScienceLabOverview {
            experiments,
            bookings,
            chemicals,
            samples,
            dataset_runs,
            extension_hooks,
            trgs510_warnings,
            signed_eln_count,
            quarantined_runs_count,
            total_billable_cents,
        })
    }

    pub fn get_sci_dataset_run(
        &self,
        company_id: u64,
        id: i64,
    ) -> Result<Option<SciDatasetRunRow>, StoreError> {
        let cid = to_i64(company_id)?;
        let row = self
            .conn
            .query_row(
                "SELECT id, run_uid, grant_ref, project_slug, instrument_ref, sample_uid, source_format,
                        original_filename, canonical_rel_path, derived_zarr_path, size_bytes,
                        sha3_256_manifest, ingest_state, quarantine_reason, retention_until, created_at
                 FROM sci_dataset_runs WHERE company_id = ?1 AND id = ?2",
                params![cid, id],
                map_dataset_run_row,
            )
            .optional()?;
        Ok(row)
    }
}

fn map_dataset_run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SciDatasetRunRow> {
    Ok(SciDatasetRunRow {
        id: r.get(0)?, run_uid: r.get(1)?, grant_ref: r.get(2)?, project_slug: r.get(3)?,
        instrument_ref: r.get(4)?, sample_uid: r.get(5)?, source_format: r.get(6)?,
        original_filename: r.get(7)?, canonical_rel_path: r.get(8)?,
        derived_zarr_path: r.get(9)?, size_bytes: r.get(10)?,
        sha3_256_manifest: r.get(11)?, ingest_state: r.get(12)?,
        quarantine_reason: r.get(13)?, retention_until: r.get(14)?, created_at: r.get(15)?,
    })
}

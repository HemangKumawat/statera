//! Opt-in `science-lab-ops` persistence (writes & legal/FAIR guards):
//! - Electronic Lab Notebook (ELN) with immutable `SHA3-256` witnessed locking
//! - `OpenIRIS`-style safety-gated core-facility instrument booking & `Drittmittel` billing
//! - German `GefStoffV` § 6 Abs. 12 *Gefahrstoffkataster* with `TRGS 510` co-storage conflict guard
//! - Cryo/LIMS sample aliquot grid tracking
//! - Deterministic raw instrument dataset auto-sorting (`.czi`/`.lif`/`.nd2`/`.ome.zarr`/`.h5`/`.nxs`)
//!   with DFG GWP 10-year retention lock
//! - Extensible `x_sci.*` lab add-on hook registry for future university/lab modules

mod overview;

pub use overview::{
    SciBookingRow, SciChemicalRow, SciDatasetRunRow, SciExperimentRow, SciHookRow,
    SciSampleRow, ScienceLabOverview,
};

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{TransactionBehavior, params};
use serde::Deserialize;
use statera_core::science_autosort::{
    AutoSortDecision, AutoSortRequest, check_trgs510_conflicts, classify_and_autosort_dataset,
};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertExperimentInput {
    #[serde(default)]
    pub eln_code: String,
    pub title: String,
    #[serde(default)]
    pub project_ref: String,
    #[serde(default)]
    pub author_orcid: String,
    #[serde(default)]
    pub author_email: String,
    #[serde(default)]
    pub body_markdown: String,
    #[serde(default)]
    pub linked_sample_ids: Vec<String>,
    #[serde(default)]
    pub linked_run_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSciBookingInput {
    pub instrument_ref: String,
    #[serde(default)]
    pub place_name: String,
    #[serde(default)]
    pub user_email: String,
    pub grant_ref: String,
    #[serde(default)]
    pub safety_briefing_ok: bool,
    #[serde(default = "def_unassisted")]
    pub booking_mode: String,
    #[serde(default)]
    pub slot_start_utc: String,
    #[serde(default)]
    pub slot_end_utc: String,
    #[serde(default = "def_60")]
    pub billable_minutes: i64,
    #[serde(default = "def_4500")]
    pub rate_cents_per_hr: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertChemicalInput {
    pub substance_name: String,
    #[serde(default)]
    pub cas_number: String,
    #[serde(default)]
    pub ghs_pictograms: Vec<String>,
    #[serde(default)]
    pub h_statements: Vec<String>,
    #[serde(default = "def_warn")]
    pub signal_word: String,
    #[serde(default = "def_none")]
    pub cmr_category: String,
    #[serde(default = "def_1")]
    pub wgk_class: String,
    #[serde(default = "def_10_13")]
    pub trgs510_storage_class: String,
    #[serde(default = "def_1")]
    pub quantity_value: String,
    #[serde(default = "def_l")]
    pub quantity_unit: String,
    #[serde(default = "def_band")]
    pub quantity_band: String,
    #[serde(default = "def_lab")]
    pub work_area: String,
    #[serde(default)]
    pub sds_document_ref: String,
    #[serde(default)]
    pub expires_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertSampleInput {
    pub sample_uid: String,
    #[serde(default = "def_tissue")]
    pub sample_kind: String,
    #[serde(default)]
    pub project_ref: String,
    #[serde(default = "def_s1")]
    pub biosafety_level: String,
    #[serde(default = "def_ult")]
    pub freezer_id: String,
    #[serde(default = "def_box")]
    pub box_id: String,
    #[serde(default = "def_coord")]
    pub grid_coord: String,
    #[serde(default = "def_m80")]
    pub storage_temp_c: i64,
    #[serde(default)]
    pub custodian_email: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AutoSortDatasetInput {
    #[serde(default = "def_uni")]
    pub company_slug: String,
    pub instrument_ref: String,
    pub original_filename: String,
    #[serde(default)]
    pub active_booking_grant: Option<String>,
    #[serde(default)]
    pub active_booking_project: Option<String>,
    #[serde(default)]
    pub active_booking_sample: Option<String>,
    #[serde(default = "def_op")]
    pub operator_short: String,
    #[serde(default)]
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegisterSciHookInput {
    pub slug: String,
    pub display_name: String,
    #[serde(default = "def_all")]
    pub place_scope: String,
    pub hook_point: String,
    #[serde(default)]
    pub cartridge_slug: String,
    #[serde(default = "def_true")]
    pub enabled: bool,
    #[serde(default = "def_obj")]
    pub config_json: String,
}

fn def_unassisted() -> String { "unassisted".to_owned() }
fn def_warn() -> String { "warning".to_owned() }
fn def_none() -> String { "none".to_owned() }
fn def_1() -> String { "1".to_owned() }
fn def_10_13() -> String { "10-13".to_owned() }
fn def_l() -> String { "L".to_owned() }
fn def_band() -> String { "<1kg".to_owned() }
fn def_lab() -> String { "Optics-Lab-101".to_owned() }
fn def_tissue() -> String { "tissue".to_owned() }
fn def_s1() -> String { "S1".to_owned() }
fn def_ult() -> String { "ULT-80A".to_owned() }
fn def_box() -> String { "BOX-01".to_owned() }
fn def_coord() -> String { "A01".to_owned() }
fn def_uni() -> String { "uni-research".to_owned() }
fn def_op() -> String { "researcher".to_owned() }
fn def_all() -> String { "all".to_owned() }
fn def_obj() -> String { "{}".to_owned() }
fn def_true() -> bool { true }
fn def_60() -> i64 { 60 }
fn def_4500() -> i64 { 4500 }
fn def_m80() -> i64 { -80 }

impl StateraDb {
    pub fn upsert_sci_experiment(
        &mut self,
        company_id: u64,
        inp: &UpsertExperimentInput,
    ) -> Result<i64, StoreError> {
        let code = inp.eln_code.trim();
        if code.is_empty() || inp.title.trim().is_empty() {
            return Err(StoreError::Integrity("ELN entry requires eln_code and title".to_owned()));
        }
        let existing_status: Option<String> = self
            .conn
            .query_row(
                "SELECT status FROM sci_experiments WHERE company_id = ?1 AND eln_code = ?2",
                params![to_i64(company_id)?, code],
                |r| r.get(0),
            )
            .ok();
        if existing_status.as_deref() == Some("signed_locked") {
            return Err(StoreError::Integrity(format!(
                "ELN entry '{code}' is signed_locked (DFG GWP immutability); create an addendum entry instead"
            )));
        }
        let now = Utc::now().to_rfc3339();
        let samples_json = serde_json::to_string(&inp.linked_sample_ids).unwrap_or_else(|_| "[]".to_owned());
        let runs_json = serde_json::to_string(&inp.linked_run_ids).unwrap_or_else(|_| "[]".to_owned());
        let digest = sha3_256_hex(
            format!("eln|{code}|{}|{}|{samples_json}|{runs_json}", inp.title.trim(), inp.body_markdown).as_bytes(),
        );
        self.conn.execute(
            "INSERT INTO sci_experiments
                (company_id, eln_code, title, project_ref, author_orcid, author_email, status, body_markdown,
                 linked_sample_ids_json, linked_run_ids_json, content_sha3_256, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,'in_progress',?7,?8,?9,?10,?11,?11)
             ON CONFLICT(company_id, eln_code) DO UPDATE SET
                title = excluded.title, project_ref = excluded.project_ref, author_orcid = excluded.author_orcid,
                author_email = CASE WHEN excluded.author_email != '' THEN excluded.author_email ELSE sci_experiments.author_email END,
                body_markdown = excluded.body_markdown, linked_sample_ids_json = excluded.linked_sample_ids_json,
                linked_run_ids_json = excluded.linked_run_ids_json, content_sha3_256 = excluded.content_sha3_256,
                updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?, code, inp.title.trim(), inp.project_ref.trim(),
                inp.author_orcid.trim(), inp.author_email.trim(), inp.body_markdown, samples_json, runs_json, digest, now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM sci_experiments WHERE company_id = ?1 AND eln_code = ?2",
            params![to_i64(company_id)?, code],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Seal an ELN entry immutably (`signed_locked`) with `SHA3-256` + witness email.
    pub fn sign_sci_experiment(
        &mut self,
        company_id: u64,
        experiment_id: i64,
        witness_email: &str,
    ) -> Result<String, StoreError> {
        let witness = witness_email.trim();
        if witness.is_empty() {
            return Err(StoreError::Integrity("ELN signing requires a non-empty witness_email".to_owned()));
        }
        let (code, title, body, status, author_orcid, author_email): (String, String, String, String, String, String) = self
            .conn
            .query_row(
                "SELECT eln_code, title, body_markdown, status, author_orcid, COALESCE(author_email, '')
                 FROM sci_experiments WHERE id = ?1 AND company_id = ?2",
                params![experiment_id, to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .map_err(|_| StoreError::NotFound(format!("ELN experiment #{experiment_id}")))?;
        if status == "signed_locked" {
            return Err(StoreError::Conflict(format!(
                "ELN entry '{code}' is already signed_locked (DFG GWP immutability)"
            )));
        }
        if (!author_orcid.trim().is_empty() && author_orcid.trim().eq_ignore_ascii_case(witness))
            || (!author_email.trim().is_empty() && author_email.trim().eq_ignore_ascii_case(witness))
        {
            return Err(StoreError::Forbidden(
                "ELN witness_email must be distinct from the entry author".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let seal = sha3_256_hex(format!("eln.signed|{code}|{title}|{body}|{witness}|{now}").as_bytes());
        let updated = self.conn.execute(
            "UPDATE sci_experiments
             SET status = 'signed_locked', content_sha3_256 = ?1, signed_at = ?2, witness_email = ?3, updated_at = ?2
             WHERE id = ?4 AND company_id = ?5 AND status != 'signed_locked'",
            params![seal, now, witness, experiment_id, to_i64(company_id)?],
        )?;
        if updated == 0 {
            return Err(StoreError::Conflict(format!(
                "ELN entry '{code}' is already signed_locked"
            )));
        }
        Ok(seal)
    }

    /// `OpenIRIS`-style fail-closed core-facility booking: blocks unbriefed users and computes `Drittmittel` cost.
    pub fn book_sci_instrument(
        &mut self,
        company_id: u64,
        inp: &CreateSciBookingInput,
    ) -> Result<(i64, i64), StoreError> {
        if !inp.safety_briefing_ok {
            return Err(StoreError::Integrity(format!(
                "Safety induction gate: booking '{}' requires verified safety_briefing_ok = true",
                inp.instrument_ref
            )));
        }
        let inst = inp.instrument_ref.trim();
        let start = inp.slot_start_utc.trim();
        let end = inp.slot_end_utc.trim();
        if inst.is_empty() || inp.grant_ref.trim().is_empty() || start.is_empty() || end.is_empty() {
            return Err(StoreError::Integrity(
                "Core-facility booking requires instrument_ref, grant_ref, slot_start_utc, and slot_end_utc".to_owned(),
            ));
        }
        let start_dt = DateTime::parse_from_rfc3339(start)
            .map_err(|_| StoreError::Integrity("slot_start_utc must be valid RFC3339 timestamp".to_owned()))?
            .with_timezone(&Utc);
        let end_dt = DateTime::parse_from_rfc3339(end)
            .map_err(|_| StoreError::Integrity("slot_end_utc must be valid RFC3339 timestamp".to_owned()))?
            .with_timezone(&Utc);
        if end_dt <= start_dt {
            return Err(StoreError::Integrity(
                "slot_end_utc must be strictly after slot_start_utc".to_owned(),
            ));
        }
        let start_utc = start_dt.to_rfc3339_opts(SecondsFormat::Secs, true);
        let end_utc = end_dt.to_rfc3339_opts(SecondsFormat::Secs, true);
        if inp.rate_cents_per_hr < 0 || inp.billable_minutes <= 0 {
            return Err(StoreError::Integrity(
                "billable_minutes must be positive and rate_cents_per_hr must be non-negative".to_owned(),
            ));
        }
        let mins = inp.billable_minutes.max(15);
        let total_cents = mins
            .checked_mul(inp.rate_cents_per_hr)
            .ok_or_else(|| StoreError::Integrity("booking fee overflow".to_owned()))?
            / 60;
        let now = Utc::now().to_rfc3339();
        let cid = to_i64(company_id)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let overlap: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sci_booking_usage
             WHERE company_id = ?1 AND instrument_ref = ?2 AND status != 'cancelled'
               AND slot_start_utc < ?4 AND slot_end_utc > ?3",
            params![cid, inst, start_utc, end_utc],
            |r| r.get(0),
        )?;
        if overlap > 0 {
            return Err(StoreError::Conflict(format!(
                "Instrument '{inst}' already has an overlapping booking between {start_utc} and {end_utc}"
            )));
        }
        tx.execute(
            "INSERT INTO sci_booking_usage
                (company_id, instrument_ref, place_name, user_email, grant_ref, safety_briefing_ok,
                 booking_mode, slot_start_utc, slot_end_utc, billable_minutes, rate_cents_per_hr,
                 total_cents, status, created_at)
             VALUES (?1,?2,?3,?4,?5,1,?6,?7,?8,?9,?10,?11,'booked',?12)",
            params![
                cid, inst, inp.place_name.trim(),
                inp.user_email.trim(), inp.grant_ref.trim(), inp.booking_mode.trim(),
                start_utc, end_utc, mins, inp.rate_cents_per_hr,
                total_cents, now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok((id, total_cents))
    }

    /// Add a chemical lot to the `GefStoffV` § 6 Abs. 12 *Gefahrstoffkataster* and return any `TRGS 510` conflicts.
    pub fn upsert_sci_chemical_lot(
        &mut self,
        company_id: u64,
        inp: &UpsertChemicalInput,
    ) -> Result<(i64, Vec<String>), StoreError> {
        if inp.substance_name.trim().is_empty() || inp.work_area.trim().is_empty() {
            return Err(StoreError::Integrity("GefStoffV § 6 Abs. 12 requires substance_name and work_area".to_owned()));
        }
        let mut stmt = self.conn.prepare(
            "SELECT trgs510_storage_class FROM sci_chemical_lots
             WHERE company_id = ?1 AND work_area = ?2 AND status = 'in_stock'",
        )?;
        let existing: Vec<String> = stmt
            .query_map(params![to_i64(company_id)?, inp.work_area.trim()], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let conflicts = check_trgs510_conflicts(&inp.trgs510_storage_class, &existing);
        let now = Utc::now().to_rfc3339();
        let ghs = serde_json::to_string(&inp.ghs_pictograms).unwrap_or_else(|_| "[]".to_owned());
        let h_st = serde_json::to_string(&inp.h_statements).unwrap_or_else(|_| "[]".to_owned());
        self.conn.execute(
            "INSERT INTO sci_chemical_lots
                (company_id, substance_name, cas_number, ghs_pictograms_json, h_statements_json,
                 signal_word, cmr_category, wgk_class, trgs510_storage_class, quantity_value,
                 quantity_unit, quantity_band, work_area, sds_document_ref, expires_at, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'in_stock',?16)",
            params![
                to_i64(company_id)?, inp.substance_name.trim(), inp.cas_number.trim(), ghs, h_st,
                inp.signal_word.trim(), inp.cmr_category.trim(), inp.wgk_class.trim(),
                inp.trgs510_storage_class.trim(), inp.quantity_value.trim(), inp.quantity_unit.trim(),
                inp.quantity_band.trim(), inp.work_area.trim(), inp.sds_document_ref.trim(),
                inp.expires_at.trim(), now,
            ],
        )?;
        Ok((self.conn.last_insert_rowid(), conflicts))
    }

    pub fn upsert_sci_sample_aliquot(
        &mut self,
        company_id: u64,
        inp: &UpsertSampleInput,
    ) -> Result<i64, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO sci_sample_aliquots
                (company_id, sample_uid, sample_kind, project_ref, biosafety_level, freezer_id,
                 box_id, grid_coord, storage_temp_c, custodian_email, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'stored',?11)
             ON CONFLICT(company_id, sample_uid) DO UPDATE SET
                sample_kind = excluded.sample_kind, project_ref = excluded.project_ref,
                biosafety_level = excluded.biosafety_level, freezer_id = excluded.freezer_id,
                box_id = excluded.box_id, grid_coord = excluded.grid_coord,
                storage_temp_c = excluded.storage_temp_c, custodian_email = excluded.custodian_email",
            params![
                to_i64(company_id)?, inp.sample_uid.trim(), inp.sample_kind.trim(), inp.project_ref.trim(),
                inp.biosafety_level.trim(), inp.freezer_id.trim(), inp.box_id.trim(), inp.grid_coord.trim(),
                inp.storage_temp_c, inp.custodian_email.trim(), now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM sci_sample_aliquots WHERE company_id = ?1 AND sample_uid = ?2",
            params![to_i64(company_id)?, inp.sample_uid.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Deterministically classify and auto-sort a raw instrument file into canonical FAIR paths
    /// (with DFG GWP 10-year retention) or `_quarantine/` for operator triage.
    pub fn autosort_sci_dataset(
        &mut self,
        company_id: u64,
        inp: &AutoSortDatasetInput,
    ) -> Result<(i64, AutoSortDecision), StoreError> {
        let now = Utc::now();
        let now_iso = now.to_rfc3339();
        let retention_until = format!("{}-12-31", now.format("%Y").to_string().parse::<i32>().unwrap_or(2026) + 10);
        let decision = classify_and_autosort_dataset(&AutoSortRequest {
            company_slug: inp.company_slug.clone(),
            instrument_code: inp.instrument_ref.clone(),
            original_filename: inp.original_filename.clone(),
            active_booking_grant: inp.active_booking_grant.clone(),
            active_booking_project: inp.active_booking_project.clone(),
            active_booking_sample: inp.active_booking_sample.clone(),
            operator_short: inp.operator_short.clone(),
            acq_utc_iso: now_iso.clone(),
        });
        let run_uid = format!("RUN-{}", &sha3_256_hex(format!("{}|{}|{now_iso}", inp.instrument_ref, inp.original_filename).as_bytes())[..12]);
        let manifest_sha = sha3_256_hex(
            format!("fair.run|{run_uid}|{}|{}|{}", decision.canonical_rel_path, decision.source_format, inp.size_bytes).as_bytes(),
        );
        self.conn.execute(
            "INSERT INTO sci_dataset_runs
                (company_id, run_uid, grant_ref, project_slug, instrument_ref, sample_uid, source_format,
                 original_filename, canonical_rel_path, derived_zarr_path, size_bytes, sha3_256_manifest,
                 ingest_state, quarantine_reason, retention_until, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![
                to_i64(company_id)?, run_uid, decision.resolved_grant, decision.resolved_project,
                inp.instrument_ref.trim(), decision.resolved_sample, decision.source_format,
                inp.original_filename.trim(), decision.canonical_rel_path, decision.derived_zarr_path,
                inp.size_bytes, manifest_sha, decision.ingest_state, decision.quarantine_reason,
                retention_until, now_iso,
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        let _ = self.fire_omarchy_workflows_for_event(
            company_id,
            "science.dataset.sorted",
            &serde_json::json!({ "run_id": id, "filename": inp.original_filename.trim(), "state": decision.ingest_state, "rel_path": decision.canonical_rel_path }),
        );
        Ok((id, decision))
    }

    pub fn register_sci_extension_hook(
        &mut self,
        company_id: u64,
        inp: &RegisterSciHookInput,
    ) -> Result<i64, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO sci_extension_hooks
                (company_id, slug, display_name, place_scope, hook_point, cartridge_slug, enabled, config_json, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(company_id, slug) DO UPDATE SET
                display_name = excluded.display_name, place_scope = excluded.place_scope,
                hook_point = excluded.hook_point, cartridge_slug = excluded.cartridge_slug,
                enabled = excluded.enabled, config_json = excluded.config_json",
            params![
                to_i64(company_id)?, inp.slug.trim(), inp.display_name.trim(), inp.place_scope.trim(),
                inp.hook_point.trim(), inp.cartridge_slug.trim(), i32::from(inp.enabled),
                inp.config_json.trim(), now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM sci_extension_hooks WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, inp.slug.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }
}

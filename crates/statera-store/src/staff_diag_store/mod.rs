//! Phase 19 (`v0.7.0`) persistence for granular real-world staff roles (Cleaner/Sweeper,
//! Technician, Lab Technician, Temp/Contractor), auto-expiring access leases, opt-in
//! break-glass diagnostic grants for external system outages, and facility tasks.
//!
//! Mirrors `proof/StaffAccessAndDiagnostics.lean` fail-closed invariants at SQLite WAL boundary.

mod overview;

pub use overview::{
    DiagnosticAuditRow, DiagnosticGrantRow, ExternalOutageRow, ExternalSystemHealthRow,
    FacilityTaskRow, StaffAccessLeaseRow, StaffDiagnosticsOverview,
};

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::staff_diagnostics::{
    DiagDecision, DiagnosticScope, LeaseDecision, diag_allows_financial_pii, diag_allows_secrets,
    diag_allows_video_frames, eval_diagnostic_grant, eval_temp_lease,
};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64};
use overview::{now_unix, parse_unix};

#[derive(Debug, Clone, Deserialize)]
pub struct CreateStaffLeaseInput {
    pub user_email: String,
    #[serde(default)] pub display_name: String,
    pub role: String,
    #[serde(default = "def_emp_kind")] pub employment_kind: String,
    #[serde(default)] pub allowed_venues: Vec<String>,
    #[serde(default)] pub zone_scope: String,
    #[serde(default = "def_24h")] pub duration_hours: i64,
    #[serde(default)] pub sponsored_by_email: String,
    #[serde(default)] pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateDiagnosticGrantInput {
    pub grantee_email: String,
    pub scopes: Vec<String>,
    pub outage_reason: String,
    #[serde(default = "def_ext_sys")] pub external_system: String,
    #[serde(default = "def_120m")] pub duration_minutes: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReportExternalOutageInput {
    pub system_key: String,
    #[serde(default = "def_all_venues")] pub venue_name: String,
    #[serde(default = "def_degraded")] pub severity: String,
    pub summary: String,
    #[serde(default = "def_true")] pub fallback_mode_active: bool,
    #[serde(default)] pub assigned_tech_email: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateFacilityTaskInput {
    #[serde(default = "def_main_venue")] pub venue_name: String,
    #[serde(default)] pub zone_name: String,
    #[serde(default = "def_cleaning")] pub task_kind: String,
    pub title: String,
    #[serde(default = "def_cleaner")] pub assigned_role: String,
    #[serde(default)] pub assigned_email: String,
}

fn def_emp_kind() -> String { "temp_agency".to_owned() }
fn def_ext_sys() -> String { "isp_wan".to_owned() }
fn def_all_venues() -> String { "All Venues".to_owned() }
fn def_main_venue() -> String { "Seeblick Pavillon".to_owned() }
fn def_degraded() -> String { "degraded".to_owned() }
fn def_cleaning() -> String { "cleaning".to_owned() }
fn def_cleaner() -> String { "cleaner".to_owned() }
const fn def_24h() -> i64 { 24 }
const fn def_120m() -> i64 { 120 }
const fn def_true() -> bool { true }

impl StateraDb {
    /// Fail-closed temp/contractor lease verification wired into session creation & verification.
    pub fn check_staff_lease_active(&self, user_email: &str, role: Role) -> Result<LeaseDecision, StoreError> {
        let email_norm = user_email.trim().to_ascii_lowercase();
        let is_temp = role == Role::TempWorker;
        let mut stmt = self.conn.prepare(
            "SELECT revoked, valid_from_utc, valid_until_utc
             FROM staff_access_leases WHERE user_email = ?1 ORDER BY id DESC",
        )?;
        let rows: Vec<(i32, String, String)> = stmt
            .query_map(params![email_norm], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        if rows.is_empty() {
            return Ok(eval_temp_lease(is_temp, false, false, now_unix(), 0, 0));
        }
        let now = now_unix();
        let mut last_dec = LeaseDecision::DenyExpired;
        for (rev, vf, vu) in rows {
            let dec = eval_temp_lease(is_temp, true, rev != 0, now, parse_unix(&vf), parse_unix(&vu));
            if dec == LeaseDecision::Allow {
                return Ok(LeaseDecision::Allow);
            }
            last_dec = dec;
        }
        Ok(last_dec)
    }

    pub fn create_staff_access_lease(
        &mut self,
        company_id: u64,
        actor_email: &str,
        inp: &CreateStaffLeaseInput,
    ) -> Result<i64, StoreError> {
        let email = inp.user_email.trim().to_ascii_lowercase();
        if email.is_empty() || !email.contains('@') {
            return Err(StoreError::Integrity("valid staff email required for access lease".to_owned()));
        }
        let role = Role::parse(&inp.role)
            .ok_or_else(|| StoreError::Integrity(format!("unknown staff role '{}'", inp.role)))?;
        if !matches!(
            role,
            Role::Cleaner
                | Role::Technician
                | Role::LabTechnician
                | Role::TempWorker
                | Role::WaiterPos
                | Role::OrderTaker
                | Role::KitchenKds
                | Role::HostDesk
        ) {
            return Err(StoreError::Forbidden(format!(
                "role '{}' cannot be provisioned via a staff access lease",
                role.as_str()
            )));
        }
        if !actor_email.is_empty() && email.eq_ignore_ascii_case(actor_email.trim()) {
            return Err(StoreError::Forbidden(
                "cannot modify your own account via staff access lease".to_owned(),
            ));
        }
        let existing: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT role, allowed_companies_json FROM app_users WHERE email = ?1",
                params![email],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((ex_role_s, ex_comps_json)) = existing {
            let ex_role = Role::parse(&ex_role_s);
            if matches!(
                ex_role,
                Some(
                    Role::Owner
                        | Role::Manager
                        | Role::TaxAdvisor
                        | Role::Betriebspruefer
                        | Role::AiAgent
                )
            ) {
                return Err(StoreError::Forbidden(format!(
                    "cannot overwrite privileged account '{email}' ({ex_role_s}) via staff lease"
                )));
            }
            let ex_comps: Vec<u64> = serde_json::from_str(&ex_comps_json)
                .map_err(|_| StoreError::Integrity("corrupt allowed_companies_json".to_owned()))?;
            if ex_comps.is_empty() || ex_comps.iter().any(|&c| c != company_id) {
                return Err(StoreError::Forbidden(format!(
                    "account '{email}' belongs to another legal entity"
                )));
            }
        }
        let now = Utc::now();
        let dur_hrs = inp.duration_hours.clamp(1, 24 * 365);
        let valid_from = now.to_rfc3339();
        let valid_until = (now + Duration::hours(dur_hrs)).to_rfc3339();
        let display = if inp.display_name.trim().is_empty() {
            email.split('@').next().unwrap_or("Staff").to_owned()
        } else {
            inp.display_name.trim().to_owned()
        };
        let sponsor = if inp.sponsored_by_email.trim().is_empty() {
            actor_email.to_owned()
        } else {
            inp.sponsored_by_email.trim().to_owned()
        };
        let comps_json = serde_json::to_string(&vec![company_id])?;
        let venues_json = serde_json::to_string(&inp.allowed_venues)?;
        self.conn.execute(
            "INSERT INTO app_users
                (email, display_name, role, password_hash, allowed_companies_json, allowed_venues_json,
                 default_company_id, passkey_enabled, active, created_at)
             VALUES (?1,?2,?3,'',?4,?5,?6,1,1,?7)
             ON CONFLICT(email) DO UPDATE SET
                display_name = excluded.display_name, role = excluded.role,
                allowed_venues_json = excluded.allowed_venues_json, active = 1",
            params![email, display, role.as_str(), comps_json, venues_json, to_i64(company_id)?, valid_from],
        )?;
        self.conn.execute(
            "INSERT INTO staff_access_leases
                (company_id, user_email, display_name, role, employment_kind, zone_scope,
                 valid_from_utc, valid_until_utc, sponsored_by_email, notes, revoked, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,?7)",
            params![
                to_i64(company_id)?, email, display, role.as_str(), inp.employment_kind.trim(),
                inp.zone_scope.trim(), valid_from, valid_until, sponsor, inp.notes.trim(),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn revoke_staff_access_lease(
        &mut self,
        company_id: u64,
        lease_id: i64,
        actor_email: &str,
    ) -> Result<String, StoreError> {
        let email: String = self
            .conn
            .query_row(
                "SELECT user_email FROM staff_access_leases WHERE id = ?1 AND company_id = ?2",
                params![lease_id, to_i64(company_id)?],
                |r| r.get(0),
            )
            .map_err(|_| StoreError::NotFound(format!("staff lease #{lease_id}")))?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE staff_access_leases SET revoked = 1, revoked_by = ?1, revoked_at = ?2 WHERE id = ?3 AND company_id = ?4",
            params![actor_email, now, lease_id, to_i64(company_id)?],
        )?;
        self.conn.execute(
            "UPDATE auth_sessions SET revoked = 1 WHERE user_email = ?1",
            params![email],
        )?;
        self.conn.execute(
            "UPDATE auth_tokens SET revoked = 1 WHERE user_email = ?1",
            params![email],
        )?;
        Ok(email)
    }

    pub fn get_staff_lease_target(
        &self,
        company_id: u64,
        lease_id: i64,
    ) -> Result<(String, Vec<String>), StoreError> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT l.user_email, COALESCE(u.allowed_venues_json, '[]')
                 FROM staff_access_leases l
                 LEFT JOIN app_users u ON LOWER(u.email) = LOWER(l.user_email)
                 WHERE l.id = ?1 AND l.company_id = ?2",
                params![lease_id, to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((email, v_json)) = row else {
            return Err(StoreError::NotFound(format!("staff lease #{lease_id}")));
        };
        let venues: Vec<String> = serde_json::from_str(&v_json).unwrap_or_default();
        Ok((email, venues))
    }

    pub fn grant_diagnostic_access(
        &mut self,
        company_id: u64,
        granted_by: &str,
        inp: &CreateDiagnosticGrantInput,
    ) -> Result<(i64, String), StoreError> {
        let grantee = inp.grantee_email.trim().to_ascii_lowercase();
        if grantee.is_empty() || !grantee.contains('@') {
            return Err(StoreError::Integrity("grantee_email required".to_owned()));
        }
        if inp.outage_reason.trim().is_empty() {
            return Err(StoreError::Integrity(
                "Break-glass diagnostic grant requires an explicit outage_reason".to_owned(),
            ));
        }
        let mut parsed_scopes = Vec::new();
        for s in &inp.scopes {
            let sc = DiagnosticScope::parse(s)
                .ok_or_else(|| StoreError::Integrity(format!("unknown diagnostic scope '{s}'")))?;
            if !parsed_scopes.contains(&sc.as_str().to_owned()) {
                parsed_scopes.push(sc.as_str().to_owned());
            }
        }
        if parsed_scopes.is_empty() {
            return Err(StoreError::Integrity("select at least one opt-in diagnostic scope".to_owned()));
        }
        let now = Utc::now();
        let mins = inp.duration_minutes.clamp(15, 72 * 60);
        let valid_from = now.to_rfc3339();
        let valid_until = (now + Duration::minutes(mins)).to_rfc3339();
        let scopes_json = serde_json::to_string(&parsed_scopes)?;
        let sha = sha3_256_hex(
            format!("diag.grant|{company_id}|{grantee}|{scopes_json}|{}|{valid_until}", inp.outage_reason.trim()).as_bytes(),
        );
        self.conn.execute(
            "INSERT INTO diagnostic_access_grants
                (company_id, grantee_email, granted_by_email, scopes_json, outage_reason,
                 external_system, valid_from_utc, valid_until_utc, grant_sha3_256, revoked, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,0,?7)",
            params![
                to_i64(company_id)?, grantee, granted_by, scopes_json, inp.outage_reason.trim(),
                inp.external_system.trim(), valid_from, valid_until, sha,
            ],
        )?;
        Ok((self.conn.last_insert_rowid(), sha))
    }

    pub fn revoke_diagnostic_grant(
        &mut self,
        company_id: u64,
        grant_id: i64,
        actor_email: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        let n = self.conn.execute(
            "UPDATE diagnostic_access_grants SET revoked = 1, revoked_by = ?1, revoked_at = ?2 WHERE id = ?3 AND company_id = ?4",
            params![actor_email, now, grant_id, to_i64(company_id)?],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("diagnostic grant #{grant_id}")));
        }
        Ok(())
    }

    /// Authorize a scoped break-glass diagnostic probe (fail-closed) and record immutable audit log.
    /// Strictly enforces zero CCTV video frames, zero passwords/secrets, and zero financial PII.
    pub fn run_scoped_diagnostic_probe(
        &mut self,
        company_id: u64,
        actor_email: &str,
        role: Role,
        scope: DiagnosticScope,
    ) -> Result<Value, StoreError> {
        let grant_id: i64 = if matches!(role, Role::Owner | Role::Manager) {
            0
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, scopes_json, valid_until_utc, revoked
                 FROM diagnostic_access_grants
                 WHERE company_id = ?1 AND grantee_email = ?2 ORDER BY id DESC LIMIT 20",
            )?;
            let rows: Vec<(i64, String, String, i32)> = stmt
                .query_map(params![to_i64(company_id)?, actor_email.trim().to_ascii_lowercase()], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let now = now_unix();
            let mut matched_grant = None;
            let mut deny_reason = DiagDecision::DenyNoGrant;
            for (gid, sj, vu, rev) in rows {
                let granted_list: Vec<String> = serde_json::from_str(&sj).unwrap_or_default();
                for gs in granted_list {
                    if let Some(gscope) = DiagnosticScope::parse(&gs) {
                        let d = eval_diagnostic_grant(true, rev != 0, now, parse_unix(&vu), gscope, scope);
                        if d == DiagDecision::Allow {
                            matched_grant = Some(gid);
                            break;
                        }
                        deny_reason = d;
                    }
                }
                if matched_grant.is_some() { break; }
            }
            let Some(gid) = matched_grant else {
                return Err(StoreError::Forbidden(format!(
                    "Break-glass diagnostic scope '{}' denied ({deny_reason:?}): active Owner/Manager grant required",
                    scope.as_str()
                )));
            };
            gid
        };

        let probe_data = self.build_sanitized_probe_payload(company_id, scope)?;
        let now = Utc::now().to_rfc3339();
        let summary = format!("Sanitized probe '{}' ok (video_frames=false, secrets=false, pii=false)", scope.as_str());
        self.conn.execute(
            "INSERT INTO diagnostic_access_audit
                (company_id, grant_id, actor_email, scope, target_probe, summary, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![to_i64(company_id)?, grant_id, actor_email, scope.as_str(), scope.label(), summary, now],
        )?;
        Ok(json!({
            "scope": scope.as_str(),
            "label": scope.label(),
            "grant_id": grant_id,
            "guarantees": {
                "video_frames_exposed": diag_allows_video_frames(scope),
                "secrets_exposed": diag_allows_secrets(scope),
                "financial_pii_exposed": diag_allows_financial_pii(scope),
            },
            "snapshot": probe_data,
            "audited_at": now,
        }))
    }

    fn build_sanitized_probe_payload(&self, company_id: u64, scope: DiagnosticScope) -> Result<Value, StoreError> {
        let cid = to_i64(company_id)?;
        match scope {
            DiagnosticScope::DiagNetworkWifi => {
                let nodes: i64 = self.conn.query_row("SELECT COUNT(*) FROM edge_wifi_nodes WHERE company_id = ?1", params![cid], |r| r.get(0))?;
                let online: i64 = self.conn.query_row("SELECT COUNT(*) FROM edge_wifi_nodes WHERE company_id = ?1 AND status = 'online'", params![cid], |r| r.get(0))?;
                Ok(json!({ "wifi_nodes_total": nodes, "wifi_nodes_online": online, "credentials_redacted": true }))
            }
            DiagnosticScope::DiagCctvHealth => {
                let cams: i64 = self.conn.query_row("SELECT COUNT(*) FROM edge_cameras WHERE company_id = ?1", params![cid], |r| r.get(0))?;
                let rules: i64 = self.conn.query_row("SELECT COUNT(*) FROM edge_camera_alert_rules WHERE company_id = ?1 AND enabled = 1", params![cid], |r| r.get(0))?;
                Ok(json!({ "cameras_registered": cams, "active_alert_rules": rules, "raw_video_frames": "FORBIDDEN_DSGVO_DSK_OH_5_3" }))
            }
            DiagnosticScope::DiagPosTsePrinters => {
                let open_out: i64 = self.conn.query_row("SELECT COUNT(*) FROM external_outage_incidents WHERE company_id = ?1 AND status = 'open' AND system_key IN ('tse_fiscal','pos_printer','ec_terminal')", params![cid], |r| r.get(0))?;
                Ok(json!({ "open_pos_hardware_outages": open_out, "sqlite_wal_local_queue": "operational", "revenue_and_guest_pii": "REDACTED" }))
            }
            DiagnosticScope::DiagLabInstruments => {
                let runs: i64 = self.conn.query_row("SELECT COUNT(*) FROM sci_dataset_runs WHERE company_id = ?1", params![cid], |r| r.get(0))?;
                let quar: i64 = self.conn.query_row("SELECT COUNT(*) FROM sci_dataset_runs WHERE company_id = ?1 AND ingest_state = 'quarantined'", params![cid], |r| r.get(0))?;
                Ok(json!({ "dataset_runs_tracked": runs, "quarantined_ingest_files": quar, "eln_and_raw_files": "REDACTED" }))
            }
            DiagnosticScope::DiagExternalBridges => {
                let open_ext: i64 = self.conn.query_row("SELECT COUNT(*) FROM external_outage_incidents WHERE company_id = ?1 AND status = 'open'", params![cid], |r| r.get(0))?;
                Ok(json!({ "open_external_outages": open_ext, "local_first_fallback_ready": true, "api_keys_redacted": true }))
            }
            DiagnosticScope::DiagBlackboxLogs => {
                let inc: i64 = self.conn.query_row("SELECT COUNT(*) FROM blackbox_reports WHERE company_id = ?1", params![cid], |r| r.get(0))?;
                Ok(json!({ "redacted_ram_blackbox_bundles": inc, "pii_stripped": true }))
            }
        }
    }

    pub fn report_external_outage(
        &mut self,
        company_id: u64,
        actor_email: &str,
        inp: &ReportExternalOutageInput,
    ) -> Result<i64, StoreError> {
        if inp.summary.trim().is_empty() {
            return Err(StoreError::Integrity("outage summary required".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO external_outage_incidents
                (company_id, system_key, venue_name, severity, status, summary, fallback_mode_active,
                 reported_by_email, assigned_tech_email, created_at)
             VALUES (?1,?2,?3,?4,'open',?5,?6,?7,?8,?9)",
            params![
                to_i64(company_id)?, inp.system_key.trim(), inp.venue_name.trim(), inp.severity.trim(),
                inp.summary.trim(), i32::from(inp.fallback_mode_active), actor_email,
                inp.assigned_tech_email.trim(), now,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn resolve_external_outage(&mut self, company_id: u64, id: i64) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        let n = self.conn.execute(
            "UPDATE external_outage_incidents SET status = 'resolved', fallback_mode_active = 0, resolved_at = ?1 WHERE id = ?2 AND company_id = ?3",
            params![now, id, to_i64(company_id)?],
        )?;
        if n == 0 { return Err(StoreError::NotFound(format!("outage incident #{id}"))); }
        Ok(())
    }

    pub fn create_facility_task(&mut self, company_id: u64, inp: &CreateFacilityTaskInput) -> Result<i64, StoreError> {
        if inp.title.trim().is_empty() {
            return Err(StoreError::Integrity("facility task title required".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO facility_tasks
                (company_id, venue_name, zone_name, task_kind, title, assigned_role, assigned_email, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,'open',?8)",
            params![
                to_i64(company_id)?, inp.venue_name.trim(), inp.zone_name.trim(), inp.task_kind.trim(),
                inp.title.trim(), inp.assigned_role.trim(), inp.assigned_email.trim(), now,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn complete_facility_task(&mut self, company_id: u64, id: i64, actor_email: &str) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        let n = self.conn.execute(
            "UPDATE facility_tasks SET status = 'completed', completed_by = ?1, completed_at = ?2 WHERE id = ?3 AND company_id = ?4",
            params![actor_email, now, id, to_i64(company_id)?],
        )?;
        if n == 0 { return Err(StoreError::NotFound(format!("facility task #{id}"))); }
        Ok(())
    }
}

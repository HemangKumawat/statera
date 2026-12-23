//! Read-side overview & row types for Phase 19 (`v0.7.0`) granular staff leases,
//! opt-in break-glass diagnostic grants, audit trail, external outages & facility tasks.

use chrono::{DateTime, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::staff_diagnostics::{EXTERNAL_SYSTEM_SPECS, LeaseDecision, eval_temp_lease};

use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffAccessLeaseRow {
    pub id: i64,
    pub user_email: String,
    pub display_name: String,
    pub role: String,
    pub employment_kind: String,
    pub zone_scope: String,
    pub valid_from_utc: String,
    pub valid_until_utc: String,
    pub sponsored_by_email: String,
    pub notes: String,
    pub revoked: bool,
    pub active_now: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticGrantRow {
    pub id: i64,
    pub grantee_email: String,
    pub granted_by_email: String,
    pub scopes: Vec<String>,
    pub outage_reason: String,
    pub external_system: String,
    pub valid_from_utc: String,
    pub valid_until_utc: String,
    pub grant_sha3_256: String,
    pub revoked: bool,
    pub active_now: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticAuditRow {
    pub id: i64,
    pub grant_id: i64,
    pub actor_email: String,
    pub scope: String,
    pub target_probe: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalOutageRow {
    pub id: i64,
    pub system_key: String,
    pub venue_name: String,
    pub severity: String,
    pub status: String,
    pub summary: String,
    pub fallback_mode_active: bool,
    pub reported_by_email: String,
    pub assigned_tech_email: String,
    pub resolved_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FacilityTaskRow {
    pub id: i64,
    pub venue_name: String,
    pub zone_name: String,
    pub task_kind: String,
    pub title: String,
    pub assigned_role: String,
    pub assigned_email: String,
    pub status: String,
    pub completed_by: String,
    pub completed_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalSystemHealthRow {
    pub key: String,
    pub label: String,
    pub diag_scope: String,
    pub status: String,
    pub open_outages: usize,
    pub offline_fallback: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffDiagnosticsOverview {
    pub leases: Vec<StaffAccessLeaseRow>,
    pub diagnostic_grants: Vec<DiagnosticGrantRow>,
    pub diagnostic_audit: Vec<DiagnosticAuditRow>,
    pub external_health: Vec<ExternalSystemHealthRow>,
    pub outage_incidents: Vec<ExternalOutageRow>,
    pub facility_tasks: Vec<FacilityTaskRow>,
}

pub(crate) fn parse_unix(raw: &str) -> u64 {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .and_then(|dt| u64::try_from(dt.timestamp().max(0)).ok())
        .unwrap_or(0)
}

pub(crate) fn now_unix() -> u64 {
    u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0)
}

impl StateraDb {
    pub fn staff_diagnostics_overview(&self, company_id: u64) -> Result<StaffDiagnosticsOverview, StoreError> {
        let cid = to_i64(company_id)?;
        let now = now_unix();
        let leases: Vec<StaffAccessLeaseRow> = self.conn.prepare(
            "SELECT id, user_email, display_name, role, employment_kind, zone_scope, valid_from_utc,
                    valid_until_utc, sponsored_by_email, notes, revoked, created_at
             FROM staff_access_leases WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?.query_map(params![cid], |r| {
            let rev = r.get::<_, i32>(10)? != 0;
            let vf: String = r.get(6)?;
            let vu: String = r.get(7)?;
            let active_now = eval_temp_lease(true, true, rev, now, parse_unix(&vf), parse_unix(&vu)) == LeaseDecision::Allow;
            Ok(StaffAccessLeaseRow {
                id: r.get(0)?, user_email: r.get(1)?, display_name: r.get(2)?, role: r.get(3)?,
                employment_kind: r.get(4)?, zone_scope: r.get(5)?, valid_from_utc: vf, valid_until_utc: vu,
                sponsored_by_email: r.get(8)?, notes: r.get(9)?, revoked: rev, active_now, created_at: r.get(11)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let diagnostic_grants: Vec<DiagnosticGrantRow> = self.conn.prepare(
            "SELECT id, grantee_email, granted_by_email, scopes_json, outage_reason, external_system,
                    valid_from_utc, valid_until_utc, grant_sha3_256, revoked, created_at
             FROM diagnostic_access_grants WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?.query_map(params![cid], |r| {
            let sj: String = r.get(3)?;
            let vu: String = r.get(7)?;
            let rev = r.get::<_, i32>(9)? != 0;
            let active_now = !rev && now < parse_unix(&vu);
            Ok(DiagnosticGrantRow {
                id: r.get(0)?, grantee_email: r.get(1)?, granted_by_email: r.get(2)?,
                scopes: serde_json::from_str(&sj).unwrap_or_default(), outage_reason: r.get(4)?,
                external_system: r.get(5)?, valid_from_utc: r.get(6)?, valid_until_utc: vu,
                grant_sha3_256: r.get(8)?, revoked: rev, active_now, created_at: r.get(10)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let diagnostic_audit: Vec<DiagnosticAuditRow> = self.conn.prepare(
            "SELECT id, grant_id, actor_email, scope, target_probe, summary, created_at
             FROM diagnostic_access_audit WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?.query_map(params![cid], |r| {
            Ok(DiagnosticAuditRow {
                id: r.get(0)?, grant_id: r.get(1)?, actor_email: r.get(2)?, scope: r.get(3)?,
                target_probe: r.get(4)?, summary: r.get(5)?, created_at: r.get(6)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let outage_incidents: Vec<ExternalOutageRow> = self.conn.prepare(
            "SELECT id, system_key, venue_name, severity, status, summary, fallback_mode_active,
                    reported_by_email, assigned_tech_email, resolved_at, created_at
             FROM external_outage_incidents WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?.query_map(params![cid], |r| {
            Ok(ExternalOutageRow {
                id: r.get(0)?, system_key: r.get(1)?, venue_name: r.get(2)?, severity: r.get(3)?,
                status: r.get(4)?, summary: r.get(5)?, fallback_mode_active: r.get::<_, i32>(6)? != 0,
                reported_by_email: r.get(7)?, assigned_tech_email: r.get(8)?,
                resolved_at: r.get(9)?, created_at: r.get(10)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let facility_tasks: Vec<FacilityTaskRow> = self.conn.prepare(
            "SELECT id, venue_name, zone_name, task_kind, title, assigned_role, assigned_email,
                    status, completed_by, completed_at, created_at
             FROM facility_tasks WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?.query_map(params![cid], |r| {
            Ok(FacilityTaskRow {
                id: r.get(0)?, venue_name: r.get(1)?, zone_name: r.get(2)?, task_kind: r.get(3)?,
                title: r.get(4)?, assigned_role: r.get(5)?, assigned_email: r.get(6)?,
                status: r.get(7)?, completed_by: r.get(8)?, completed_at: r.get(9)?, created_at: r.get(10)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let external_health: Vec<ExternalSystemHealthRow> = EXTERNAL_SYSTEM_SPECS
            .iter()
            .map(|spec| {
                let open_outages = outage_incidents
                    .iter()
                    .filter(|o| o.status == "open" && o.system_key == spec.key)
                    .count();
                ExternalSystemHealthRow {
                    key: spec.key.to_owned(),
                    label: spec.label.to_owned(),
                    diag_scope: spec.diag_scope.to_owned(),
                    status: if open_outages > 0 { "outage_fallback_active" } else { "healthy" }.to_owned(),
                    open_outages,
                    offline_fallback: spec.offline_fallback.to_owned(),
                }
            })
            .collect();

        Ok(StaffDiagnosticsOverview {
            leases,
            diagnostic_grants,
            diagnostic_audit,
            external_health,
            outage_incidents,
            facility_tasks,
        })
    }

    /// Direct SQL lookup for an external outage incident's venue (never capped by overview `LIMIT`).
    /// Direct SQL lookup for an outage incident's `(venue_name, system_key)` (never capped by overview `LIMIT`).
    pub fn get_external_outage_meta(&self, company_id: u64, id: i64) -> Result<(String, String), StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn
            .query_row(
                "SELECT venue_name, system_key FROM external_outage_incidents WHERE id = ?1 AND company_id = ?2",
                params![id, to_i64(company_id)?],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("outage incident #{id}")))
    }

    pub fn get_external_outage_venue(&self, company_id: u64, id: i64) -> Result<String, StoreError> {
        Ok(self.get_external_outage_meta(company_id, id)?.0)
    }

    /// Module-filtered staff diagnostics overview shared identically by HTTP and MCP entrypoints.
    pub fn filtered_staff_diagnostics_overview(&self, company_id: u64) -> Result<StaffDiagnosticsOverview, StoreError> {
        let mut ov = self.staff_diagnostics_overview(company_id)?;
        let has_hr = self.is_module_enabled(company_id, "team-hr-de").unwrap_or(false);
        let has_pos = self.is_module_enabled(company_id, "hospitality-pos").unwrap_or(false);
        let has_delivery = self.is_module_enabled(company_id, "delivery-aggregators").unwrap_or(false);
        let has_edge = self.is_module_enabled(company_id, "venue-edge-ops").unwrap_or(false);
        let has_lab = self.is_module_enabled(company_id, "science-lab-ops").unwrap_or(false);
        if !has_hr { ov.leases.clear(); }
        if !has_edge { ov.facility_tasks.clear(); }
        let sys_allowed = |k: &str| {
            let Some((_, req_mod)) = statera_core::staff_diagnostics::normalize_external_system_key(k) else { return false; };
            match req_mod {
                None => true,
                Some("hospitality-pos") => has_pos,
                Some("delivery-aggregators") => has_delivery,
                Some("venue-edge-ops") => has_edge,
                Some("science-lab-ops") => has_lab,
                Some(_) => false,
            }
        };
        ov.external_health.retain(|h| sys_allowed(&h.key));
        ov.outage_incidents.retain(|o| sys_allowed(&o.system_key));
        Ok(ov)
    }

    /// Direct SQL lookup for a facility task's venue (never capped by overview `LIMIT`).
    pub fn get_facility_task_venue(&self, company_id: u64, id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn
            .query_row(
                "SELECT venue_name FROM facility_tasks WHERE id = ?1 AND company_id = ?2",
                params![id, to_i64(company_id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("facility task #{id}")))
    }

    /// Direct SQL lookup for a diagnostic grant's grantee email (for manager/venue scope enforcement).
    pub fn get_diagnostic_grant_grantee(&self, company_id: u64, id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn
            .query_row(
                "SELECT grantee_email FROM diagnostic_access_grants WHERE id = ?1 AND company_id = ?2",
                params![id, to_i64(company_id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("diagnostic grant #{id}")))
    }
}

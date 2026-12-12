//! Phase 19 (`v0.7.0`) SQLite schema (Migration 17):
//! - Granular real-world staff roles & auto-expiring temporary/contractor access leases (`staff_access_leases`)
//! - Optional break-glass scoped diagnostic grants (`diagnostic_access_grants`) + immutable audit trail
//! - External system outage incidents (`external_outage_incidents`) & offline fallback tracking
//! - Facility sweeper/cleaner & technician turnaround tasks (`facility_tasks`)

pub(super) const PHASE19_STAFF_DIAG_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS staff_access_leases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    user_email TEXT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL,
    employment_kind TEXT NOT NULL DEFAULT 'temp_agency',
    zone_scope TEXT NOT NULL DEFAULT '',
    valid_from_utc TEXT NOT NULL,
    valid_until_utc TEXT NOT NULL,
    sponsored_by_email TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    revoked INTEGER NOT NULL DEFAULT 0,
    revoked_by TEXT NOT NULL DEFAULT '',
    revoked_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_staff_leases_email ON staff_access_leases(user_email, revoked);
CREATE INDEX IF NOT EXISTS idx_staff_leases_co ON staff_access_leases(company_id, id DESC);

CREATE TABLE IF NOT EXISTS diagnostic_access_grants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    grantee_email TEXT NOT NULL,
    granted_by_email TEXT NOT NULL,
    scopes_json TEXT NOT NULL DEFAULT '[]',
    outage_reason TEXT NOT NULL,
    external_system TEXT NOT NULL DEFAULT 'general',
    valid_from_utc TEXT NOT NULL,
    valid_until_utc TEXT NOT NULL,
    grant_sha3_256 TEXT NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0,
    revoked_by TEXT NOT NULL DEFAULT '',
    revoked_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_diag_grants_co ON diagnostic_access_grants(company_id, grantee_email, revoked);

CREATE TABLE IF NOT EXISTS diagnostic_access_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    grant_id INTEGER NOT NULL DEFAULT 0,
    actor_email TEXT NOT NULL,
    scope TEXT NOT NULL,
    target_probe TEXT NOT NULL DEFAULT '',
    summary TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_diag_audit_co ON diagnostic_access_audit(company_id, id DESC);

CREATE TABLE IF NOT EXISTS external_outage_incidents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    system_key TEXT NOT NULL,
    venue_name TEXT NOT NULL DEFAULT 'All Venues',
    severity TEXT NOT NULL DEFAULT 'degraded',
    status TEXT NOT NULL DEFAULT 'open',
    summary TEXT NOT NULL,
    fallback_mode_active INTEGER NOT NULL DEFAULT 1,
    reported_by_email TEXT NOT NULL DEFAULT '',
    assigned_tech_email TEXT NOT NULL DEFAULT '',
    resolved_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ext_outages_co ON external_outage_incidents(company_id, status, id DESC);

CREATE TABLE IF NOT EXISTS facility_tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    venue_name TEXT NOT NULL DEFAULT 'Main Venue',
    zone_name TEXT NOT NULL DEFAULT '',
    task_kind TEXT NOT NULL DEFAULT 'cleaning',
    title TEXT NOT NULL,
    assigned_role TEXT NOT NULL DEFAULT 'cleaner',
    assigned_email TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    completed_by TEXT NOT NULL DEFAULT '',
    completed_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_facility_tasks_co ON facility_tasks(company_id, status, id DESC);
";

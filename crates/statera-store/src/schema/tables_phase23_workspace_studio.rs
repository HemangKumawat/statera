//! Phase 23 canonical SQLite tables for the optional Ring-1 `workspace-studio` plugin:
//! - `ws_baseline_state` — per-company reactions to the 6-pillar best-practice baseline
//! - `ws_tool_stewards` — steward roster, pending volunteers, and status overrides for 28 tools
//! - `ws_snapshot_cache` — admin-synced directory snapshot (`quiet_hygiene` is admin-only)

pub(super) const PHASE23_WORKSPACE_STUDIO_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS ws_baseline_state (
    company_id INTEGER NOT NULL,
    pillar_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    custom_practice TEXT NOT NULL DEFAULT '',
    agreed_by_json TEXT NOT NULL DEFAULT '[]',
    endorsed_by_json TEXT NOT NULL DEFAULT '[]',
    notes_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, pillar_id)
);

CREATE TABLE IF NOT EXISTS ws_tool_stewards (
    company_id INTEGER NOT NULL,
    tool_id TEXT NOT NULL,
    status_override TEXT NOT NULL DEFAULT '',
    stewards_json TEXT NOT NULL DEFAULT '[]',
    pending_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, tool_id)
);

CREATE TABLE IF NOT EXISTS ws_snapshot_cache (
    company_id INTEGER PRIMARY KEY,
    snapshot_json TEXT NOT NULL DEFAULT '{}',
    synced_at TEXT NOT NULL,
    synced_by TEXT NOT NULL DEFAULT ''
);
";

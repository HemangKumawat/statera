//! Canonical schema v10: Omarchy-Style Custom Workflows & User Overlays (`workflow.toml`).

pub(crate) const OMARCHY_WORKFLOWS_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS omarchy_workflows (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL DEFAULT '1.0.0',
    author TEXT NOT NULL DEFAULT 'Custom',
    category TEXT NOT NULL DEFAULT 'custom',
    trigger_event TEXT NOT NULL,
    required_module TEXT NOT NULL DEFAULT 'core-ledger',
    enabled INTEGER NOT NULL DEFAULT 1,
    description TEXT NOT NULL DEFAULT '',
    source_origin TEXT NOT NULL DEFAULT 'studio',
    toml_source TEXT NOT NULL,
    spec_json TEXT NOT NULL,
    spec_sha3_hex TEXT NOT NULL,
    run_count INTEGER NOT NULL DEFAULT 0,
    last_run_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS omarchy_workflow_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    workflow_id INTEGER NOT NULL,
    workflow_slug TEXT NOT NULL,
    trigger_event TEXT NOT NULL,
    dry_run INTEGER NOT NULL DEFAULT 0,
    outcome TEXT NOT NULL,
    conditions_matched INTEGER NOT NULL DEFAULT 0,
    actions_executed_json TEXT NOT NULL DEFAULT '[]',
    event_payload_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_omarchy_wf_company_trigger
    ON omarchy_workflows (company_id, trigger_event, enabled);
CREATE INDEX IF NOT EXISTS idx_omarchy_wf_runs_company
    ON omarchy_workflow_runs (company_id, id DESC);
";

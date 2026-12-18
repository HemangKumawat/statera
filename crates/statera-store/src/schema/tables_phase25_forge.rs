//! Phase 25 schema: `statera-forge` opt-in maintainer control plane tables
//! (`forge_roadmap_items`, `forge_releases`).

pub(super) const PHASE25_FORGE_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS forge_roadmap_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    title TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'feature',
    module_id TEXT NOT NULL DEFAULT 'core-ledger',
    priority TEXT NOT NULL DEFAULT 'p2',
    status TEXT NOT NULL DEFAULT 'triage',
    target_version TEXT NOT NULL DEFAULT '',
    source_kind TEXT NOT NULL DEFAULT 'manual',
    source_ref TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    created_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_forge_roadmap_company
    ON forge_roadmap_items(company_id, status, id DESC);

CREATE TABLE IF NOT EXISTS forge_releases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    version TEXT NOT NULL,
    release_seq INTEGER NOT NULL,
    channel TEXT NOT NULL DEFAULT 'ring0_canary',
    min_core_api INTEGER NOT NULL DEFAULT 1,
    signed_ml_dsa_65 INTEGER NOT NULL DEFAULT 0,
    lean_verified INTEGER NOT NULL DEFAULT 0,
    canary_passed INTEGER NOT NULL DEFAULT 0,
    notes TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'draft',
    created_at TEXT NOT NULL,
    promoted_at TEXT NOT NULL DEFAULT '',
    UNIQUE(company_id, version)
);

CREATE INDEX IF NOT EXISTS idx_forge_releases_company
    ON forge_releases(company_id, release_seq DESC);
";

//! Canonical schema for the opt-in `voice-blackbox` module (`blackbox_reports`) and
//! cross-computer synced draggable Bento / LLM Adaptive Surface layouts (`adaptive_surfaces`).
//!
//! Zero rows are written during normal 24/7 operation: all pre/post rolling logs and 30s
//! pre-roll screen captures live purely in RAM until a user explicitly submits a report or
//! saves a rearranged workspace layout.

pub(crate) const BLACKBOX_AND_SURFACES_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS blackbox_reports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    user_email TEXT NOT NULL,
    user_role TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'bug',
    title TEXT NOT NULL,
    transcript TEXT NOT NULL DEFAULT '',
    route TEXT NOT NULL DEFAULT 'overview',
    viewport_json TEXT NOT NULL DEFAULT '{}',
    replay_mode TEXT NOT NULL DEFAULT 'rrweb',
    replay_json TEXT NOT NULL DEFAULT '[]',
    audio_data_url TEXT NOT NULL DEFAULT '',
    pre_client_logs_json TEXT NOT NULL DEFAULT '[]',
    post_client_logs_json TEXT NOT NULL DEFAULT '[]',
    pre_server_logs_json TEXT NOT NULL DEFAULT '[]',
    post_server_logs_json TEXT NOT NULL DEFAULT '[]',
    post_window_until_epoch INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'open',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_blackbox_reports_company
    ON blackbox_reports(company_id, created_at DESC);

CREATE TABLE IF NOT EXISTS adaptive_surfaces (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    owner_email TEXT NOT NULL DEFAULT '',
    route TEXT NOT NULL,
    surface_json TEXT NOT NULL,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, owner_email, route)
);

CREATE INDEX IF NOT EXISTS idx_adaptive_surfaces_lookup
    ON adaptive_surfaces(company_id, route, owner_email);
";

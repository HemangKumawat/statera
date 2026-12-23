//! Phase 25 tables for the optional Ring-1 `prompt-commons` plugin.
//!
//! Stores opt-in volunteer capacity schedules and verbatim mega-prompt requests.
//! Zero API keys, login tokens, or session cookies ever exist in these tables.

#![forbid(unsafe_code)]

pub(super) const PHASE25_PROMPT_COMMONS_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS prompt_commons_donors (
    company_id INTEGER NOT NULL,
    user_id INTEGER NOT NULL,
    email TEXT NOT NULL DEFAULT '',
    opted_in INTEGER NOT NULL DEFAULT 0,
    auto_distribute INTEGER NOT NULL DEFAULT 0,
    reset_at_sec INTEGER NOT NULL DEFAULT 0,
    window_sec INTEGER NOT NULL DEFAULT 86400,
    used_in_cycle INTEGER NOT NULL DEFAULT 0,
    max_per_cycle INTEGER NOT NULL DEFAULT 3,
    allow_internal INTEGER NOT NULL DEFAULT 0,
    tools_csv TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, user_id)
);

CREATE TABLE IF NOT EXISTS prompt_commons_tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    requester_id INTEGER NOT NULL,
    requester_email TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    prompt_body TEXT NOT NULL,
    expected_output TEXT NOT NULL DEFAULT '',
    sensitivity TEXT NOT NULL DEFAULT 'public_community',
    is_heavy INTEGER NOT NULL DEFAULT 1,
    preferred_tools TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    assigned_donor_id INTEGER NOT NULL DEFAULT 0,
    assigned_donor_email TEXT NOT NULL DEFAULT '',
    lease_expires_sec INTEGER NOT NULL DEFAULT 0,
    result_md TEXT NOT NULL DEFAULT '',
    completed_by_id INTEGER NOT NULL DEFAULT 0,
    completed_by_email TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_pc_tasks_company_status
    ON prompt_commons_tasks(company_id, status, is_heavy DESC, id ASC);
";

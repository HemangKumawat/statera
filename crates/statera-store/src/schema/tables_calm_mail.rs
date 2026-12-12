//! Non-destructive HEY-style Calm Mail tables & per-company monotonic sync revision.

pub(crate) const CALM_MAIL_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS calm_mail_sender_rules (
    company_id INTEGER NOT NULL,
    sender_key TEXT NOT NULL,
    rule TEXT NOT NULL,
    decided_by TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, sender_key)
);
CREATE INDEX IF NOT EXISTS idx_calm_mail_rules_company
    ON calm_mail_sender_rules (company_id, rule);

CREATE TABLE IF NOT EXISTS calm_mail_message_state (
    message_id INTEGER PRIMARY KEY,
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    sender_key TEXT NOT NULL,
    bucket TEXT NOT NULL,
    workflow_flag TEXT NOT NULL DEFAULT 'none',
    bubble_up_at TEXT NOT NULL DEFAULT '',
    gobd_preserved INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_calm_mail_state_company_bucket
    ON calm_mail_message_state (company_id, bucket);
CREATE INDEX IF NOT EXISTS idx_calm_mail_state_company_sender
    ON calm_mail_message_state (company_id, sender_key);

CREATE TABLE IF NOT EXISTS calm_mail_sync_rev (
    company_id INTEGER PRIMARY KEY,
    rev INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
";

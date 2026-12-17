//! Phase 21 schema: Real IMAP Sync Cursors (`mail_sync_cursors`) + Universal LLM Raw-Data Intake
//! Staging & Human-Review Queue (`intake_items`).

pub(super) const PHASE21_MAIL_INTAKE_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS mail_sync_cursors (
    company_id INTEGER NOT NULL,
    mailbox_key TEXT NOT NULL,
    folder TEXT NOT NULL DEFAULT 'INBOX',
    uid_validity INTEGER NOT NULL DEFAULT 0,
    last_uid INTEGER NOT NULL DEFAULT 0,
    last_sync_at TEXT NOT NULL DEFAULT '',
    last_status TEXT NOT NULL DEFAULT 'idle',
    last_error TEXT NOT NULL DEFAULT '',
    synced_messages INTEGER NOT NULL DEFAULT 0,
    synced_attachments INTEGER NOT NULL DEFAULT 0,
    poll_interval_secs INTEGER NOT NULL DEFAULT 180,
    backfill_days INTEGER NOT NULL DEFAULT 30,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, mailbox_key, folder)
);

CREATE TABLE IF NOT EXISTS intake_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    batch_key TEXT NOT NULL DEFAULT '',
    source_kind TEXT NOT NULL DEFAULT 'file',
    source_path TEXT NOT NULL DEFAULT '',
    source_sha3_256 TEXT NOT NULL,
    target_domain TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    confidence_bps INTEGER NOT NULL DEFAULT 8000,
    reasoning TEXT NOT NULL DEFAULT '',
    proposed_payload_json TEXT NOT NULL DEFAULT '{}',
    raw_excerpt TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'staged',
    committed_entity_type TEXT NOT NULL DEFAULT '',
    committed_entity_id INTEGER,
    created_by TEXT NOT NULL DEFAULT 'agent',
    reviewed_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_intake_items_dedup
    ON intake_items(company_id, source_sha3_256, target_domain);
CREATE INDEX IF NOT EXISTS idx_intake_items_company_status
    ON intake_items(company_id, status, id DESC);
";

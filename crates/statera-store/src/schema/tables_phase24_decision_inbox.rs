//! Phase 24 tables for the optional Ring-1 `decision-inbox` plugin.
//!
//! `inbox_verdicts` is append-only. Taste rules fail closed to `prompt`.
//! The migration demotes any legacy auto band before this plugin reads it.

#![forbid(unsafe_code)]

pub(super) const PHASE24_DECISION_INBOX_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS inbox_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    actor_id INTEGER NOT NULL DEFAULT 0,
    source_kind TEXT NOT NULL,
    dedupe_key TEXT NOT NULL,
    floor TEXT NOT NULL,
    undo_class TEXT NOT NULL,
    draft_verb TEXT NOT NULL,
    urgency_bp INTEGER NOT NULL DEFAULT 5000,
    impact_bp INTEGER NOT NULL DEFAULT 5000,
    confidence_bp INTEGER NOT NULL DEFAULT 7500,
    requester_key TEXT NOT NULL DEFAULT '',
    requester_rank INTEGER NOT NULL DEFAULT 50,
    topic_key TEXT NOT NULL DEFAULT '',
    topic_rank INTEGER NOT NULL DEFAULT 50,
    payload_hash TEXT NOT NULL,
    key_hash TEXT NOT NULL DEFAULT '0',
    specificity INTEGER NOT NULL DEFAULT 0,
    has_inverse INTEGER NOT NULL DEFAULT 0,
    t1_marked INTEGER NOT NULL DEFAULT 0,
    art9_marked INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    why TEXT NOT NULL,
    consequence TEXT NOT NULL,
    draft_json TEXT NOT NULL DEFAULT '{}',
    rollback_text TEXT NOT NULL DEFAULT 'This action cannot be undone from here.',
    pack TEXT NOT NULL DEFAULT 'personal',
    status TEXT NOT NULL DEFAULT 'open',
    due_at TEXT NOT NULL DEFAULT '',
    deferred_until TEXT NOT NULL DEFAULT '',
    expires_at TEXT NOT NULL DEFAULT '',
    quiet_reason TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, actor_id, dedupe_key)
);

CREATE TABLE IF NOT EXISTS inbox_verdicts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    actor_id INTEGER NOT NULL,
    actor_email TEXT NOT NULL,
    verdict TEXT NOT NULL,
    edited_json TEXT NOT NULL DEFAULT '{}',
    note TEXT NOT NULL DEFAULT '',
    payload_hash TEXT NOT NULL,
    dwell_ms INTEGER NOT NULL DEFAULT 0,
    was_auto INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS inbox_taste_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    actor_id INTEGER NOT NULL,
    source_kind TEXT NOT NULL,
    draft_verb TEXT NOT NULL,
    requester_key TEXT NOT NULL DEFAULT '',
    topic_key TEXT NOT NULL DEFAULT '',
    match_hash TEXT NOT NULL,
    specificity INTEGER NOT NULL DEFAULT 0,
    floor_at_learn TEXT NOT NULL,
    band TEXT NOT NULL DEFAULT 'prompt' CHECK (band IN ('prompt','auto')),
    action TEXT NOT NULL,
    rule_sentence TEXT NOT NULL,
    support INTEGER NOT NULL DEFAULT 0,
    contradict INTEGER NOT NULL DEFAULT 0,
    applies INTEGER NOT NULL DEFAULT 0,
    max_applies INTEGER NOT NULL DEFAULT 20,
    born_from_auto INTEGER NOT NULL DEFAULT 0,
    quarantined INTEGER NOT NULL DEFAULT 0,
    quarantine_reason TEXT NOT NULL DEFAULT '',
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS inbox_owner_switches (
    company_id INTEGER NOT NULL,
    actor_id INTEGER NOT NULL,
    external_send_until INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (company_id, actor_id)
);

CREATE INDEX IF NOT EXISTS idx_inbox_items_company_actor_status
    ON inbox_items (company_id, actor_id, status);

CREATE INDEX IF NOT EXISTS idx_inbox_taste_rules_company_actor_hash
    ON inbox_taste_rules (company_id, actor_id, match_hash);
";

/// Fail-closed repair for rules learned before bands defaulted to `prompt`.
pub(super) const PHASE24_FAIL_CLOSED_RULE_MIGRATION_SQL: &str =
    "UPDATE tenant_learned_rules SET assurance_band = 'prompt' WHERE assurance_band = 'auto';";

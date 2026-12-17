//! Phase 22 canonical SQLite tables for the optional Ring-1 `meeting-crm` plugin:
//! - `meetings` (transcripts, summaries, decisions, topics, privacy lock)
//! - `meeting_participants` (speaker attribution + `crm_contacts` links)
//! - `meeting_promises` (two-way `i_owe` / `they_owe` promise ledger + snooze wake)
//! - `meeting_scorecards` (1-10 call scorecards, talk ratio, hesitations & coaching)
//! - `meeting_recap_settings` (Review Mode ON & Client Sending OFF by default)
//! - `meeting_chunks` + `meeting_chunks_fts` (SQLite FTS5 over non-private meetings only)

pub(super) const PHASE22_MEETINGS_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS meetings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    occurred_at TEXT NOT NULL,
    duration_mins INTEGER NOT NULL DEFAULT 30,
    external_source TEXT NOT NULL DEFAULT 'manual',
    external_id TEXT NOT NULL DEFAULT '',
    content_sha3_256 TEXT NOT NULL DEFAULT '',
    transcript TEXT NOT NULL DEFAULT '',
    summary TEXT NOT NULL DEFAULT '',
    decisions_json TEXT NOT NULL DEFAULT '[]',
    topics_json TEXT NOT NULL DEFAULT '[]',
    tags_json TEXT NOT NULL DEFAULT '[]',
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    recap_sent_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meetings_co_date
    ON meetings(company_id, archived, occurred_at DESC);
CREATE INDEX IF NOT EXISTS idx_meetings_co_sha
    ON meetings(company_id, content_sha3_256);
CREATE UNIQUE INDEX IF NOT EXISTS idx_meetings_co_ext
    ON meetings(company_id, external_source, external_id)
    WHERE external_id != '';

CREATE TABLE IF NOT EXISTS meeting_participants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    contact_id INTEGER REFERENCES crm_contacts(id) ON DELETE SET NULL,
    display_name TEXT NOT NULL,
    email_lower TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL DEFAULT 'attendee',
    talk_pct INTEGER NOT NULL DEFAULT 0,
    utterances INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meeting_parts_co_meeting
    ON meeting_participants(company_id, meeting_id);
CREATE INDEX IF NOT EXISTS idx_meeting_parts_co_contact
    ON meeting_participants(company_id, contact_id);

CREATE TABLE IF NOT EXISTS meeting_promises (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    meeting_id INTEGER REFERENCES meetings(id) ON DELETE SET NULL,
    contact_id INTEGER REFERENCES crm_contacts(id) ON DELETE SET NULL,
    direction TEXT NOT NULL CHECK (direction IN ('i_owe', 'they_owe')),
    owner_name TEXT NOT NULL DEFAULT '',
    text TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'snoozed', 'done', 'dropped')),
    due_date TEXT NOT NULL DEFAULT '',
    snooze_until TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_meeting_promises_co_status
    ON meeting_promises(company_id, status, direction, due_date);
CREATE INDEX IF NOT EXISTS idx_meeting_promises_co_meeting
    ON meeting_promises(company_id, meeting_id);

CREATE TABLE IF NOT EXISTS meeting_scorecards (
    meeting_id INTEGER PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
    company_id INTEGER NOT NULL,
    overall INTEGER NOT NULL DEFAULT 6 CHECK (overall BETWEEN 1 AND 10),
    price_discussed INTEGER NOT NULL DEFAULT 0,
    next_step_locked INTEGER NOT NULL DEFAULT 0,
    next_step_date TEXT NOT NULL DEFAULT '',
    talk_ratio_self_pct INTEGER NOT NULL DEFAULT 0,
    hesitations_json TEXT NOT NULL DEFAULT '[]',
    coaching TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS meeting_recap_settings (
    company_id INTEGER PRIMARY KEY,
    review_mode INTEGER NOT NULL DEFAULT 1 CHECK (review_mode IN (0, 1)),
    client_sending INTEGER NOT NULL DEFAULT 0 CHECK (client_sending IN (0, 1)),
    sender_name TEXT NOT NULL DEFAULT '',
    template_text TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS meeting_chunks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    meeting_id INTEGER NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL,
    chunk_text TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meeting_chunks_co_meeting
    ON meeting_chunks(company_id, meeting_id);

CREATE VIRTUAL TABLE IF NOT EXISTS meeting_chunks_fts USING fts5(
    title,
    chunk_text
);
";

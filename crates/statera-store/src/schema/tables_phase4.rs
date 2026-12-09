//! Schema Migration v5: Phase 4 `GoHighLevel` Complete Growth & Agency Parity (`#1–#36` + `O8`).

pub(crate) const PHASE4_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS smart_lists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    domain_ast_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS recruitment_applicants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    full_name TEXT NOT NULL,
    email_lower TEXT NOT NULL,
    role_applied TEXT NOT NULL,
    stage TEXT NOT NULL DEFAULT 'applied',
    applied_at TEXT NOT NULL,
    purge_after_date TEXT NOT NULL,
    shredded INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS sip_calls (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    provider TEXT NOT NULL,
    call_sid TEXT NOT NULL,
    from_e164 TEXT NOT NULL,
    to_e164 TEXT NOT NULL,
    direction TEXT NOT NULL,
    status TEXT NOT NULL,
    ivr_digit TEXT NOT NULL DEFAULT '',
    ring_group TEXT NOT NULL DEFAULT '',
    recording_url TEXT NOT NULL DEFAULT '',
    textback_sent INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, call_sid)
);

CREATE TABLE IF NOT EXISTS sip_dni_pools (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    pool_name TEXT NOT NULL,
    utm_source TEXT NOT NULL,
    tracking_number_e164 TEXT NOT NULL,
    forward_to_e164 TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, tracking_number_e164)
);

CREATE TABLE IF NOT EXISTS caldav_calendars (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    calendar_mode TEXT NOT NULL DEFAULT 'round_robin',
    members_json TEXT NOT NULL DEFAULT '[]',
    rr_cursor INTEGER NOT NULL DEFAULT 0,
    remote_caldav_url TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS caldav_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    calendar_id INTEGER NOT NULL,
    external_uid TEXT NOT NULL,
    assigned_member TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    start_ms INTEGER NOT NULL,
    end_ms INTEGER NOT NULL,
    attendee_email TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT 'local',
    created_at TEXT NOT NULL,
    UNIQUE(calendar_id, external_uid)
);

CREATE TABLE IF NOT EXISTS surveys_quizzes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'survey',
    steps_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS survey_responses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    survey_id INTEGER NOT NULL,
    contact_email TEXT NOT NULL,
    answers_json TEXT NOT NULL,
    score INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ab_landing_pages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    variant_a_html TEXT NOT NULL,
    variant_b_html TEXT NOT NULL,
    order_bump_json TEXT NOT NULL DEFAULT '{}',
    redirect_to TEXT NOT NULL DEFAULT '',
    views_a INTEGER NOT NULL DEFAULT 0,
    views_b INTEGER NOT NULL DEFAULT 0,
    conv_a INTEGER NOT NULL DEFAULT 0,
    conv_b INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS review_widgets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    min_rating INTEGER NOT NULL DEFAULT 4,
    theme_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS ai_kb_docs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    source_url TEXT NOT NULL,
    title TEXT NOT NULL,
    body_text TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, source_url)
);

CREATE VIRTUAL TABLE IF NOT EXISTS ai_kb_fts USING fts5(
    title,
    body_text,
    content='ai_kb_docs',
    content_rowid='id'
);

CREATE TABLE IF NOT EXISTS agency_subaccounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agency_company_id INTEGER NOT NULL,
    tenant_company_id INTEGER NOT NULL UNIQUE,
    slug TEXT NOT NULL UNIQUE,
    config_version INTEGER NOT NULL DEFAULT 1,
    config_hash TEXT NOT NULL DEFAULT '',
    prior_config_hash TEXT NOT NULL DEFAULT '',
    templates_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS agency_snapshot_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_tenant_id INTEGER NOT NULL,
    dest_tenant_id INTEGER NOT NULL,
    target_version INTEGER NOT NULL,
    prior_config_hash TEXT NOT NULL,
    new_config_hash TEXT NOT NULL,
    signature_hex TEXT NOT NULL,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS chat_widget_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    visitor_uid TEXT NOT NULL,
    visitor_name TEXT NOT NULL DEFAULT '',
    visitor_email TEXT NOT NULL DEFAULT '',
    messages_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, visitor_uid)
);

CREATE TABLE IF NOT EXISTS affiliates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    code TEXT NOT NULL,
    partner_name TEXT NOT NULL,
    commission_bps INTEGER NOT NULL DEFAULT 1000,
    total_earned_minor INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, code)
);

CREATE TABLE IF NOT EXISTS ghl_contact_click_ids (
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    msclikid TEXT NOT NULL DEFAULT '',
    gclid TEXT NOT NULL DEFAULT '',
    fbclid TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    PRIMARY KEY(company_id, contact_id)
);
";

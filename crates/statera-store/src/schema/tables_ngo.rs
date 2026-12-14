//! Phase 18 canonical schema (migration 15): Deep NGO Operating System (`ngo_*`).
//!
//! All tables are strictly company-scoped (`company_id INTEGER NOT NULL`), Ring-1/2 isolated
//! (never modifying Ring-0 ledger/audit tables), and include an `SQLite` `FTS5` virtual table
//! (`ngo_quotes_fts`) for deterministic quote verification.

#![forbid(unsafe_code)]

pub(crate) const NGO_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS ngo_donations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    donor_name TEXT NOT NULL,
    donor_email TEXT NOT NULL DEFAULT '',
    sphere TEXT NOT NULL,
    amount_cents INTEGER NOT NULL,
    receipt_kind TEXT NOT NULL,
    receipt_number TEXT NOT NULL DEFAULT '',
    purpose TEXT NOT NULL DEFAULT '',
    paid_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_grants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    funder TEXT NOT NULL,
    sphere TEXT NOT NULL,
    restricted INTEGER NOT NULL DEFAULT 1,
    budget_cents INTEGER NOT NULL,
    spent_cents INTEGER NOT NULL DEFAULT 0,
    cofunding_cents INTEGER NOT NULL DEFAULT 0,
    deadline_date TEXT NOT NULL DEFAULT '',
    prerequisites TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_grant_spends (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    grant_id INTEGER NOT NULL,
    spend_sphere TEXT NOT NULL,
    amount_cents INTEGER NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_members (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    full_name TEXT NOT NULL,
    normalized_name TEXT NOT NULL,
    email TEXT NOT NULL DEFAULT '',
    tier TEXT NOT NULL DEFAULT 'standard',
    annual_dues_cents INTEGER NOT NULL DEFAULT 0,
    included_course_credits INTEGER NOT NULL DEFAULT 0,
    used_course_credits INTEGER NOT NULL DEFAULT 0,
    sepa_mandate_ref TEXT NOT NULL DEFAULT '',
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_stipends (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    volunteer_name TEXT NOT NULL,
    normalized_volunteer TEXT NOT NULL,
    kind TEXT NOT NULL,
    tax_year INTEGER NOT NULL,
    amount_cents INTEGER NOT NULL,
    ytd_after_cents INTEGER NOT NULL,
    annual_cap_cents INTEGER NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_courses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    track_level TEXT NOT NULL DEFAULT '',
    zpp_course_id TEXT NOT NULL DEFAULT '',
    zpp_certified INTEGER NOT NULL DEFAULT 0,
    primary_teacher TEXT NOT NULL DEFAULT '',
    fallback_teacher TEXT NOT NULL DEFAULT '',
    total_units INTEGER NOT NULL DEFAULT 0,
    fee_cents INTEGER NOT NULL DEFAULT 0,
    starts_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_zpp_packets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    course_id INTEGER NOT NULL,
    zpp_course_id TEXT NOT NULL,
    participant_name TEXT NOT NULL,
    participant_dob TEXT NOT NULL,
    participant_address TEXT NOT NULL,
    insurer_name TEXT NOT NULL,
    paid_fee_cents INTEGER NOT NULL,
    paid_receipt_ref TEXT NOT NULL,
    attended_units INTEGER NOT NULL,
    total_units INTEGER NOT NULL,
    packet_number TEXT NOT NULL DEFAULT '',
    issued_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_partner_checkins (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    course_id INTEGER NOT NULL,
    partner_network TEXT NOT NULL,
    member_external_id TEXT NOT NULL,
    member_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'checked_in',
    payout_cents INTEGER NOT NULL DEFAULT 0,
    checked_in_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_chapters (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    city TEXT NOT NULL,
    chapter_kind TEXT NOT NULL DEFAULT 'local',
    lead_name TEXT NOT NULL DEFAULT '',
    lead_email TEXT NOT NULL DEFAULT '',
    active_volunteers INTEGER NOT NULL DEFAULT 0,
    last_touched_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name, city)
);

CREATE TABLE IF NOT EXISTS ngo_outreach_orgs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT '',
    city TEXT NOT NULL DEFAULT '',
    contact_name TEXT NOT NULL DEFAULT '',
    normalized_contact TEXT NOT NULL DEFAULT '',
    contact_email TEXT NOT NULL DEFAULT '',
    dsgvo_opt_in INTEGER NOT NULL DEFAULT 0,
    stage TEXT NOT NULL DEFAULT 'prospect',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_social_channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    handle TEXT NOT NULL,
    owner_name TEXT NOT NULL DEFAULT '',
    owner_contact TEXT NOT NULL DEFAULT '',
    api_supported INTEGER NOT NULL DEFAULT 0,
    auto_approved INTEGER NOT NULL DEFAULT 0,
    require_bilingual_de_en INTEGER NOT NULL DEFAULT 1,
    active_banner_label TEXT NOT NULL DEFAULT '',
    banner_event_end_day INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, platform, handle)
);

CREATE TABLE IF NOT EXISTS ngo_promo_drops (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    event_title TEXT NOT NULL,
    event_date TEXT NOT NULL DEFAULT '',
    visual_url TEXT NOT NULL DEFAULT '',
    registration_url TEXT NOT NULL DEFAULT '',
    copy_de TEXT NOT NULL DEFAULT '',
    copy_en TEXT NOT NULL DEFAULT '',
    created_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_social_dispatches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    drop_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    handle TEXT NOT NULL,
    owner_name TEXT NOT NULL DEFAULT '',
    owner_contact TEXT NOT NULL DEFAULT '',
    outcome TEXT NOT NULL,
    action_message TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_target_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    city TEXT NOT NULL DEFAULT '',
    language TEXT NOT NULL DEFAULT 'de',
    url TEXT NOT NULL DEFAULT '',
    min_cooldown_days INTEGER NOT NULL DEFAULT 7,
    posting_permitted INTEGER NOT NULL DEFAULT 1,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, platform, name)
);

CREATE TABLE IF NOT EXISTS ngo_group_shares (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    drop_id INTEGER NOT NULL,
    group_id INTEGER NOT NULL,
    group_name TEXT NOT NULL,
    platform TEXT NOT NULL,
    relay_mode TEXT NOT NULL,
    shared_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_ad_grants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    tier TEXT NOT NULL DEFAULT 'standard_10k',
    monthly_budget_cents INTEGER NOT NULL,
    spent_cents INTEGER NOT NULL DEFAULT 0,
    day_of_month INTEGER NOT NULL DEFAULT 1,
    days_in_month INTEGER NOT NULL DEFAULT 30,
    campaign_age_days INTEGER NOT NULL DEFAULT 0,
    dsgvo_consent_ok INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS ngo_media_approvals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel TEXT NOT NULL,
    title TEXT NOT NULL,
    payload_text TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    approved_hash TEXT NOT NULL DEFAULT '',
    human_approved INTEGER NOT NULL DEFAULT 0,
    approved_by TEXT NOT NULL DEFAULT '',
    quoted_cost_cents INTEGER NOT NULL DEFAULT 0,
    budget_cap_cents INTEGER NOT NULL DEFAULT 0,
    language TEXT NOT NULL DEFAULT 'de',
    status TEXT NOT NULL DEFAULT 'pending',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_verified_quotes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    author TEXT NOT NULL,
    source_title TEXT NOT NULL,
    source_ref TEXT NOT NULL DEFAULT '',
    quote_text TEXT NOT NULL,
    language TEXT NOT NULL DEFAULT 'en',
    created_at TEXT NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS ngo_quotes_fts USING fts5(
    author,
    source_title,
    quote_text,
    content='ngo_verified_quotes',
    content_rowid='id'
);

CREATE TABLE IF NOT EXISTS ngo_aeo_articles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    language TEXT NOT NULL DEFAULT 'de',
    body_markdown TEXT NOT NULL,
    touches_clinical INTEGER NOT NULL DEFAULT 0,
    human_reviewed INTEGER NOT NULL DEFAULT 0,
    has_helpline_box INTEGER NOT NULL DEFAULT 0,
    publish_outcome TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS ngo_watch_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    source TEXT NOT NULL,
    title TEXT NOT NULL,
    url TEXT NOT NULL DEFAULT '',
    sentiment_side TEXT NOT NULL DEFAULT 'neutral',
    urgent_votes INTEGER NOT NULL DEFAULT 0,
    alert_kind TEXT NOT NULL DEFAULT 'daily_brief',
    alert_outcome TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_legal_reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    jurisdiction TEXT NOT NULL DEFAULT 'DE',
    risk_findings TEXT NOT NULL DEFAULT '',
    compliance_status TEXT NOT NULL DEFAULT 'open',
    specialist_notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ngo_field_devices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    device_name TEXT NOT NULL,
    device_kind TEXT NOT NULL DEFAULT 'sensor',
    location TEXT NOT NULL DEFAULT '',
    last_heartbeat_epoch_secs INTEGER NOT NULL DEFAULT 0,
    stale_threshold_secs INTEGER NOT NULL DEFAULT 900,
    health TEXT NOT NULL DEFAULT 'healthy',
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, device_name)
);

CREATE INDEX IF NOT EXISTS idx_ngo_donations_company ON ngo_donations(company_id, sphere, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_grants_company ON ngo_grants(company_id, sphere, status);
CREATE INDEX IF NOT EXISTS idx_ngo_grant_spends_grant ON ngo_grant_spends(company_id, grant_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_members_norm ON ngo_members(company_id, normalized_name);
CREATE INDEX IF NOT EXISTS idx_ngo_members_email ON ngo_members(company_id, email);
CREATE INDEX IF NOT EXISTS idx_ngo_stipends_ytd ON ngo_stipends(company_id, normalized_volunteer, kind, tax_year);
CREATE INDEX IF NOT EXISTS idx_ngo_courses_company ON ngo_courses(company_id, zpp_certified, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_zpp_packets_company ON ngo_zpp_packets(company_id, course_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_partner_checkins_company ON ngo_partner_checkins(company_id, course_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_outreach_norm ON ngo_outreach_orgs(company_id, normalized_contact);
CREATE INDEX IF NOT EXISTS idx_ngo_dispatches_drop ON ngo_social_dispatches(company_id, drop_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_group_shares_pair ON ngo_group_shares(company_id, drop_id, group_id);
CREATE INDEX IF NOT EXISTS idx_ngo_media_approvals_status ON ngo_media_approvals(company_id, status, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_quotes_company ON ngo_verified_quotes(company_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_watch_company ON ngo_watch_items(company_id, alert_outcome, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_legal_company ON ngo_legal_reviews(company_id, compliance_status, id DESC);
CREATE INDEX IF NOT EXISTS idx_ngo_devices_health ON ngo_field_devices(company_id, health);
";

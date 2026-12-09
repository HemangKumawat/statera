//! Phase 2 canonical SQLite tables (Migration v3):
//! - Wave 2.1: Server-persisted `ink.js` canvas annotations (`ink_annotations`).
//! - Wave 2.2: Decision Cards (`decision_cards`), SOP Checklists (`sop_checklists`),
//!   Non-Zeroing Mail Triage (`mail_triage_items`), Venue CMS & Atomic Static Releases
//!   (`venue_cms_sites`, `venue_cms_releases`, `signage_screens`), Native Social Planner &
//!   Media/Photo Vault (`social_posts`, `media_assets`), 0%-Fee Event Ticketing (`events`, `event_tickets`).
//! - Wave 2.3: Contract Register (`contract_register`, `L12`), Property/Lease Register
//!   (`property_leases`, `L13`), Multi-Mode Quote Templates (`quote_templates`), and
//!   Batch Legacy Scan OCR Parity Batches (`ocr_import_batches`).

pub(super) const PHASE2_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS ink_annotations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    scope_key TEXT NOT NULL,
    author_email TEXT NOT NULL DEFAULT '',
    strokes_json TEXT NOT NULL DEFAULT '[]',
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, scope_key)
);

CREATE TABLE IF NOT EXISTS decision_cards (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    project_name TEXT NOT NULL DEFAULT 'General',
    title TEXT NOT NULL,
    context_md TEXT NOT NULL DEFAULT '',
    options_json TEXT NOT NULL DEFAULT '[]',
    decision_text TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'proposed',
    owner_email TEXT NOT NULL DEFAULT '',
    decided_at TEXT,
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sop_checklists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'ops',
    items_json TEXT NOT NULL DEFAULT '[]',
    completed_count INTEGER NOT NULL DEFAULT 0,
    total_count INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS mail_triage_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    thread_ref TEXT NOT NULL,
    sender_email TEXT NOT NULL DEFAULT '',
    subject TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    facts_json TEXT NOT NULL DEFAULT '{}',
    summary TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, thread_ref)
);

CREATE TABLE IF NOT EXISTS venue_cms_sites (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    venue_name TEXT NOT NULL,
    locale TEXT NOT NULL DEFAULT 'de',
    html_body TEXT NOT NULL,
    impressum_html TEXT NOT NULL DEFAULT '',
    menu_json TEXT NOT NULL DEFAULT '[]',
    events_json TEXT NOT NULL DEFAULT '[]',
    published_release_id INTEGER,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS venue_cms_releases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    site_id INTEGER NOT NULL,
    version INTEGER NOT NULL,
    bundle_sha3_hex TEXT NOT NULL,
    rendered_html TEXT NOT NULL,
    json_ld TEXT NOT NULL DEFAULT '{}',
    ics_feed TEXT NOT NULL DEFAULT '',
    lint_passed INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS signage_screens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_slug TEXT NOT NULL,
    screen_slug TEXT NOT NULL,
    title TEXT NOT NULL,
    items_json TEXT NOT NULL DEFAULT '[]',
    allergen_legend TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, venue_slug, screen_slug)
);

CREATE TABLE IF NOT EXISTS media_assets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    filename TEXT NOT NULL,
    mime_type TEXT NOT NULL DEFAULT 'image/jpeg',
    sha3_hex TEXT NOT NULL,
    byte_len INTEGER NOT NULL DEFAULT 0,
    venue_name TEXT NOT NULL DEFAULT '',
    tags_json TEXT NOT NULL DEFAULT '[]',
    clip_embedding_json TEXT NOT NULL DEFAULT '[]',
    published_approved INTEGER NOT NULL DEFAULT 0,
    approved_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, sha3_hex)
);

CREATE TABLE IF NOT EXISTS social_posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel TEXT NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    caption TEXT NOT NULL,
    media_asset_id INTEGER,
    scheduled_at TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'draft',
    approved_by TEXT NOT NULL DEFAULT '',
    published_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    venue_name TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    starts_at TEXT NOT NULL,
    ends_at TEXT NOT NULL,
    capacity INTEGER NOT NULL DEFAULT 100,
    sold_count INTEGER NOT NULL DEFAULT 0,
    price_minor INTEGER NOT NULL,
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    currency TEXT NOT NULL DEFAULT 'EUR',
    published INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS event_tickets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    event_id INTEGER NOT NULL,
    ticket_code TEXT NOT NULL UNIQUE,
    buyer_name TEXT NOT NULL,
    buyer_email TEXT NOT NULL,
    qty INTEGER NOT NULL DEFAULT 1,
    gross_minor INTEGER NOT NULL,
    payment_method TEXT NOT NULL DEFAULT 'stripe',
    payment_ref TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'reserved',
    gl_move_id INTEGER,
    checked_in_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS contract_register (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    vendor_name TEXT NOT NULL,
    contract_title TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'saas',
    monthly_fee_minor INTEGER NOT NULL DEFAULT 0,
    auto_renew INTEGER NOT NULL DEFAULT 0,
    notice_days INTEGER NOT NULL DEFAULT 30,
    renewal_date TEXT NOT NULL DEFAULT '',
    has_avv INTEGER NOT NULL DEFAULT 0,
    clauses_text TEXT NOT NULL DEFAULT '',
    trap_flags_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS property_leases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    owner_scope TEXT NOT NULL DEFAULT 'entity',
    property_name TEXT NOT NULL,
    landlord_name TEXT NOT NULL,
    monthly_rent_minor INTEGER NOT NULL DEFAULT 0,
    grundsteuer_minor INTEGER NOT NULL DEFAULT 0,
    bank_guarantee_minor INTEGER NOT NULL DEFAULT 0,
    lease_end_date TEXT NOT NULL DEFAULT '',
    notice_notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS quote_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    display_mode TEXT NOT NULL DEFAULT 'itemized',
    lines_json TEXT NOT NULL DEFAULT '[]',
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS ocr_import_batches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    batch_name TEXT NOT NULL,
    files_total INTEGER NOT NULL DEFAULT 0,
    files_verified INTEGER NOT NULL DEFAULT 0,
    parity_verified INTEGER NOT NULL DEFAULT 0,
    offsite_backup_verified INTEGER NOT NULL DEFAULT 0,
    report_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
";

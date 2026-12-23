//! CRM, workflows, attribution, `GoBD` document vault, e-signature, HR/planning,
//! and unified transport outbox tables.

pub(super) const CRM_OPS_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS crm_contacts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    email_lower TEXT NOT NULL DEFAULT '',
    phone_e164 TEXT NOT NULL DEFAULT '',
    vat_id TEXT NOT NULL DEFAULT '',
    tax_number TEXT NOT NULL DEFAULT '',
    peppol_id TEXT NOT NULL DEFAULT '',
    global_dnd INTEGER NOT NULL DEFAULT 0,
    email_dnd TEXT NOT NULL DEFAULT 'inactive',
    sms_dnd TEXT NOT NULL DEFAULT 'inactive',
    whatsapp_dnd TEXT NOT NULL DEFAULT 'inactive',
    tags_json TEXT NOT NULL DEFAULT '[]',
    source_utm TEXT NOT NULL DEFAULT '',
    vendor_id TEXT,
    lead_score INTEGER NOT NULL DEFAULT 50,
    segment TEXT NOT NULL DEFAULT 'Lead',
    company_name TEXT NOT NULL DEFAULT '',
    preferred_venue TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    custom_fields_json TEXT NOT NULL DEFAULT '{}',
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS crm_consent (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
    channel TEXT NOT NULL,
    basis TEXT NOT NULL,
    granted INTEGER NOT NULL CHECK (granted IN (0, 1)),
    evidence TEXT NOT NULL DEFAULT '',
    recorded_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS crm_opportunities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
    pipeline_name TEXT NOT NULL,
    stage_name TEXT NOT NULL,
    title TEXT NOT NULL,
    monetary_value_minor INTEGER NOT NULL CHECK (monetary_value_minor >= 0),
    status TEXT NOT NULL DEFAULT 'open',
    converted_order_id INTEGER,
    lost_reason TEXT NOT NULL DEFAULT '',
    expected_close TEXT NOT NULL DEFAULT '',
    archived INTEGER NOT NULL DEFAULT 0,
    vendor_id TEXT,
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS workflow_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    trigger_event TEXT NOT NULL,
    condition_summary TEXT NOT NULL DEFAULT '',
    steps_json TEXT NOT NULL DEFAULT '[]',
    allow_reentry INTEGER NOT NULL DEFAULT 0,
    is_goto INTEGER NOT NULL DEFAULT 0,
    max_visits INTEGER NOT NULL DEFAULT 3 CHECK (max_visits > 0),
    active INTEGER NOT NULL DEFAULT 1,
    run_count INTEGER NOT NULL DEFAULT 0,
    last_run_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS workflow_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    rule_id INTEGER NOT NULL REFERENCES workflow_rules(id),
    contact_id INTEGER,
    outcome TEXT NOT NULL,
    trace_json TEXT NOT NULL DEFAULT '[]',
    ran_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS crm_workflow_effects (
    company_id INTEGER NOT NULL,
    workflow_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    effect_key TEXT NOT NULL,
    decision TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (company_id, workflow_id, contact_id, effect_key)
);

CREATE TABLE IF NOT EXISTS crm_workflow_visits (
    company_id INTEGER NOT NULL,
    workflow_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    visits INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (company_id, workflow_id, contact_id)
);

CREATE TABLE IF NOT EXISTS crm_review_requests (
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    channel TEXT NOT NULL,
    source_doc TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (company_id, contact_id, channel, source_doc)
);

CREATE TABLE IF NOT EXISTS crm_snapshots (
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    version INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    signature_hex TEXT NOT NULL,
    applied_at TEXT NOT NULL,
    PRIMARY KEY (company_id, slug)
);

CREATE TABLE IF NOT EXISTS crm_attribution (
    contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
    company_id INTEGER NOT NULL,
    first_touch_json TEXT NOT NULL,
    last_touch_json TEXT NOT NULL,
    touch_count INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS crm_channel_dnd_ext (
    contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
    fb_dnd TEXT NOT NULL DEFAULT 'inactive',
    gmb_dnd TEXT NOT NULL DEFAULT 'inactive'
);

CREATE TABLE IF NOT EXISTS crm_trigger_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    target_url TEXT NOT NULL,
    click_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE TABLE IF NOT EXISTS crm_link_clicks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    link_id INTEGER NOT NULL REFERENCES crm_trigger_links(id),
    contact_id INTEGER,
    attribution_json TEXT NOT NULL,
    clicked_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS crm_inbox_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
    channel TEXT NOT NULL,
    direction TEXT NOT NULL CHECK (direction IN ('inbound', 'outbound')),
    message_type TEXT NOT NULL,
    body TEXT NOT NULL,
    external_ref TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS transport_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    contact_id INTEGER,
    channel TEXT NOT NULL,
    destination TEXT NOT NULL DEFAULT '',
    recipient TEXT NOT NULL DEFAULT '',
    subject TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL DEFAULT '',
    event_name TEXT NOT NULL DEFAULT '',
    event_id TEXT NOT NULL DEFAULT '',
    source_doc TEXT NOT NULL DEFAULT '',
    revenue_minor INTEGER NOT NULL DEFAULT 0 CHECK (revenue_minor >= 0),
    email_sha256 TEXT NOT NULL DEFAULT '',
    phone_sha256 TEXT NOT NULL DEFAULT '',
    click_id TEXT NOT NULL DEFAULT '',
    decision TEXT NOT NULL DEFAULT 'queued',
    payload_json TEXT NOT NULL DEFAULT '{}',
    ml_dsa_sig_hex TEXT NOT NULL DEFAULT '',
    mode TEXT NOT NULL DEFAULT 'safe_outbox',
    status TEXT NOT NULL DEFAULT 'queued',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS crm_ad_spend (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    campaign TEXT NOT NULL,
    spend_minor INTEGER NOT NULL CHECK (spend_minor >= 0),
    period_ym TEXT NOT NULL,
    recorded_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS loyalty_accounts (
    contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
    company_id INTEGER NOT NULL,
    stamps INTEGER NOT NULL DEFAULT 0,
    points INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS doc_vault (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    sha3_256 TEXT NOT NULL,
    original_name TEXT NOT NULL,
    canonical_filename TEXT NOT NULL,
    canonical_rel_path TEXT NOT NULL,
    category TEXT NOT NULL,
    folder TEXT NOT NULL,
    venue TEXT NOT NULL,
    counterparty TEXT NOT NULL,
    doc_date TEXT NOT NULL,
    doc_ref TEXT NOT NULL DEFAULT '',
    amount_minor INTEGER NOT NULL DEFAULT 0,
    retention_years INTEGER NOT NULL,
    gobd_locked INTEGER NOT NULL DEFAULT 1,
    superseded_by_id INTEGER,
    summary TEXT NOT NULL,
    extracted_text TEXT NOT NULL,
    classifier_source TEXT NOT NULL DEFAULT 'builtin',
    ml_dsa_sig_hex TEXT NOT NULL,
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, sha3_256)
);

CREATE VIRTUAL TABLE IF NOT EXISTS doc_vault_fts USING fts5(
    doc_id UNINDEXED,
    company_id UNINDEXED,
    original_name,
    canonical_rel_path,
    category,
    venue,
    counterparty,
    doc_ref,
    summary,
    extracted_text
);

CREATE TABLE IF NOT EXISTS record_chatter (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    record_type TEXT NOT NULL,
    record_id INTEGER NOT NULL,
    kind TEXT NOT NULL DEFAULT 'note',
    author TEXT NOT NULL DEFAULT 'Team',
    body TEXT NOT NULL,
    due_date TEXT NOT NULL DEFAULT '',
    done INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_chatter_rec ON record_chatter(company_id, record_type, record_id);

CREATE TABLE IF NOT EXISTS banquet_bookings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    asset_id INTEGER NOT NULL DEFAULT 0,
    shared_space_key TEXT NOT NULL DEFAULT '',
    venue_name TEXT NOT NULL DEFAULT '',
    room_name TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL DEFAULT '',
    contact_id INTEGER,
    opportunity_id INTEGER,
    contact_name TEXT NOT NULL DEFAULT '',
    event_type TEXT NOT NULL DEFAULT 'Event',
    guests INTEGER NOT NULL DEFAULT 0,
    start_ms INTEGER NOT NULL DEFAULT 0,
    end_ms INTEGER NOT NULL DEFAULT 0,
    occ_from TEXT NOT NULL DEFAULT '',
    occ_until TEXT NOT NULL DEFAULT '',
    event_start TEXT NOT NULL DEFAULT '',
    event_end TEXT NOT NULL DEFAULT '',
    state TEXT NOT NULL DEFAULT 'anfrage',
    option_expires_at TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_banquet_shared_space
    ON banquet_bookings(shared_space_key, state, occ_from, occ_until);
CREATE INDEX IF NOT EXISTS idx_banquet_asset
    ON banquet_bookings(company_id, asset_id, start_ms, end_ms);

CREATE TABLE IF NOT EXISTS inbox_snippets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    channel TEXT NOT NULL DEFAULT 'All',
    body TEXT NOT NULL,
    UNIQUE(company_id, title)
);

CREATE TABLE IF NOT EXISTS sign_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'Banquet',
    body_markdown TEXT NOT NULL,
    fields_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, title)
);

CREATE TABLE IF NOT EXISTS sign_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    template_id INTEGER NOT NULL REFERENCES sign_templates(id),
    title TEXT NOT NULL,
    signer_name TEXT NOT NULL,
    signer_email TEXT NOT NULL,
    opportunity_id INTEGER,
    token TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'sent',
    signature_text TEXT NOT NULL DEFAULT '',
    signed_at TEXT,
    audit_hash_hex TEXT NOT NULL DEFAULT '',
    vault_doc_id INTEGER,
    signed_body_markdown TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sign_countersign (
    request_id INTEGER PRIMARY KEY REFERENCES sign_requests(id),
    signature_image_b64 TEXT NOT NULL DEFAULT '',
    countersigner_name TEXT NOT NULL DEFAULT '',
    countersigned_at TEXT
);

CREATE TABLE IF NOT EXISTS dsgvo_erasure_pending_links (
    company_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    table_name TEXT NOT NULL,
    row_id INTEGER NOT NULL,
    PRIMARY KEY (company_id, contact_id, table_name, row_id)
);

CREATE TABLE IF NOT EXISTS staff_employees (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    role TEXT NOT NULL,
    venue_name TEXT NOT NULL,
    email TEXT NOT NULL DEFAULT '',
    hourly_rate_minor INTEGER NOT NULL DEFAULT 1800,
    active INTEGER NOT NULL DEFAULT 1,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS staff_shifts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    employee_id INTEGER REFERENCES staff_employees(id),
    venue_name TEXT NOT NULL,
    role TEXT NOT NULL,
    shift_date TEXT NOT NULL,
    start_time TEXT NOT NULL,
    end_time TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    published INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS staff_attendance (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    employee_id INTEGER NOT NULL REFERENCES staff_employees(id),
    check_in TEXT NOT NULL,
    check_out TEXT,
    notes TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS project_tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    project_name TEXT NOT NULL DEFAULT 'Operations',
    venue_name TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    assignee TEXT NOT NULL DEFAULT 'Team',
    priority TEXT NOT NULL DEFAULT 'normal',
    stage TEXT NOT NULL DEFAULT 'todo',
    due_date TEXT NOT NULL DEFAULT '',
    linked_booking_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS email_campaigns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    channel TEXT NOT NULL DEFAULT 'email',
    segment TEXT NOT NULL DEFAULT 'All',
    subject TEXT NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft',
    sent_count INTEGER NOT NULL DEFAULT 0,
    blocked_dnd_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS custom_forms (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    fields_json TEXT NOT NULL DEFAULT '[]',
    submissions_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
";

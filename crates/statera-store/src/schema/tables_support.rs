//! Schema Migration v7: Ring-1 `SupportDesk` (Embeddable `/w.js` Widget, SQLite FTS5 +
//! Optional Embedding KB Metadata, Unanswered Question Queue, 6-Digit OTP Gate,
//! AI-to-Human Escalation Sessions, and Host-Locked Custom-Domain Tickets Portal).

pub(crate) const SUPPORT_DESK_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS support_widget_configs (
    company_id INTEGER PRIMARY KEY,
    public_key TEXT NOT NULL UNIQUE,
    brand_title TEXT NOT NULL DEFAULT 'Support & Concierge',
    welcome_message TEXT NOT NULL DEFAULT 'Hello! How can we help you today? Ask us about our services, hours, or your account.',
    accent_color TEXT NOT NULL DEFAULT '#0f766e',
    theme_mode TEXT NOT NULL DEFAULT 'chalk',
    position TEXT NOT NULL DEFAULT 'bottom-right',
    logo_url TEXT NOT NULL DEFAULT '',
    include_paths_json TEXT NOT NULL DEFAULT '[]',
    exclude_paths_json TEXT NOT NULL DEFAULT '[\"/admin*\",\"/checkout*\"]',
    ai_auto_reply INTEGER NOT NULL DEFAULT 1,
    booking_actions_enabled INTEGER NOT NULL DEFAULT 1,
    support_portal_slug TEXT NOT NULL UNIQUE,
    custom_domain TEXT NOT NULL DEFAULT '',
    dns_challenge_token TEXT NOT NULL DEFAULT '',
    dns_verified INTEGER NOT NULL DEFAULT 0,
    portal_enabled INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_support_widget_custom_domain_verified
    ON support_widget_configs(LOWER(TRIM(custom_domain)))
    WHERE TRIM(custom_domain) != '' AND dns_verified = 1;

CREATE TABLE IF NOT EXISTS support_kb_meta (
    doc_id INTEGER PRIMARY KEY,
    company_id INTEGER NOT NULL,
    category TEXT NOT NULL DEFAULT 'FAQ',
    source_kind TEXT NOT NULL DEFAULT 'faq',
    model_name TEXT NOT NULL DEFAULT '',
    vector_f32_blob BLOB,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_support_kb_meta_company
    ON support_kb_meta(company_id, source_kind);

CREATE TABLE IF NOT EXISTS support_unanswered (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    question_text TEXT NOT NULL,
    question_norm TEXT NOT NULL,
    session_id INTEGER,
    hit_count INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'open',
    promoted_doc_id INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, question_norm)
);

CREATE TABLE IF NOT EXISTS support_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    session_token TEXT NOT NULL UNIQUE,
    contact_id INTEGER,
    visitor_name TEXT NOT NULL DEFAULT 'Website Visitor',
    visitor_email TEXT NOT NULL DEFAULT '',
    visitor_phone TEXT NOT NULL DEFAULT '',
    page_url TEXT NOT NULL DEFAULT '/',
    page_title TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'ai_active',
    escalated_to_human INTEGER NOT NULL DEFAULT 0,
    escalation_reason TEXT NOT NULL DEFAULT '',
    ai_resolved INTEGER NOT NULL DEFAULT 0,
    otp_verified_email TEXT NOT NULL DEFAULT '',
    otp_verified_until INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_support_sessions_company
    ON support_sessions(company_id, status, id DESC);

CREATE TABLE IF NOT EXISTS support_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    session_id INTEGER NOT NULL,
    sender_role TEXT NOT NULL,
    body TEXT NOT NULL,
    citations_json TEXT NOT NULL DEFAULT '[]',
    action_taken TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_support_messages_session
    ON support_messages(company_id, session_id, id ASC);

CREATE TABLE IF NOT EXISTS support_otp_challenges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    session_id INTEGER NOT NULL,
    email_lower TEXT NOT NULL,
    channel TEXT NOT NULL DEFAULT 'email',
    code_hash_hex TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    expires_at_secs INTEGER NOT NULL,
    verified INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_support_otp_lookup
    ON support_otp_challenges(company_id, session_id, id DESC);

CREATE TABLE IF NOT EXISTS support_tickets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    ticket_number TEXT NOT NULL,
    session_id INTEGER,
    contact_id INTEGER,
    requester_email TEXT NOT NULL DEFAULT '',
    requester_name TEXT NOT NULL DEFAULT 'Guest',
    subject TEXT NOT NULL,
    body TEXT NOT NULL,
    visibility TEXT NOT NULL DEFAULT 'private',
    status TEXT NOT NULL DEFAULT 'open',
    priority TEXT NOT NULL DEFAULT 'normal',
    assignee TEXT NOT NULL DEFAULT '',
    resolved_by_ai INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, ticket_number)
);

CREATE INDEX IF NOT EXISTS idx_support_tickets_company
    ON support_tickets(company_id, status, id DESC);

CREATE TABLE IF NOT EXISTS support_ticket_replies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    ticket_id INTEGER NOT NULL,
    author_role TEXT NOT NULL,
    author_name TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TEXT NOT NULL
);
";

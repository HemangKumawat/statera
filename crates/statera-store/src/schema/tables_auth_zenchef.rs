//! Schema Migration v8: Passkey-Only Policy, Single-Use QR Staff Enrollment Invites,
//! and Full Zenchef-Replacement Dining Services, Pacing, Waitlist & Verified Reviews.

pub(super) const AUTH_ZENCHEF_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS company_auth_policy (
    company_id INTEGER PRIMARY KEY,
    passkey_only INTEGER NOT NULL DEFAULT 1,
    allow_synced_passkeys INTEGER NOT NULL DEFAULT 1,
    rp_name TEXT NOT NULL DEFAULT 'Statera',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS passkey_invites (
    token_sha3_hex TEXT PRIMARY KEY,
    company_id INTEGER NOT NULL,
    user_email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    role TEXT NOT NULL,
    allowed_companies_json TEXT NOT NULL DEFAULT '[1]',
    allowed_venues_json TEXT NOT NULL DEFAULT '[]',
    created_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed INTEGER NOT NULL DEFAULT 0,
    consumed_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_passkey_invites_email
    ON passkey_invites(user_email, consumed);

CREATE TABLE IF NOT EXISTS dining_service_shifts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    name TEXT NOT NULL,
    days_mask TEXT NOT NULL DEFAULT 'Mon-Sun',
    start_time TEXT NOT NULL,
    end_time TEXT NOT NULL,
    slot_interval_mins INTEGER NOT NULL DEFAULT 30,
    turn_duration_mins INTEGER NOT NULL DEFAULT 120,
    max_covers_per_slot INTEGER NOT NULL DEFAULT 24,
    min_party_size INTEGER NOT NULL DEFAULT 1,
    max_party_size INTEGER NOT NULL DEFAULT 12,
    no_show_fee_minor INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1,
    UNIQUE(company_id, venue_name, name)
);

CREATE TABLE IF NOT EXISTS dining_waitlist (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    res_date TEXT NOT NULL,
    desired_time TEXT NOT NULL,
    guest_name TEXT NOT NULL,
    guest_email TEXT NOT NULL DEFAULT '',
    guest_phone TEXT NOT NULL DEFAULT '',
    party_size INTEGER NOT NULL DEFAULT 2,
    notes TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'waiting',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_dining_waitlist_lookup
    ON dining_waitlist(company_id, res_date, status);

CREATE TABLE IF NOT EXISTS dining_reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    reservation_id INTEGER,
    guest_name TEXT NOT NULL,
    guest_email TEXT NOT NULL DEFAULT '',
    rating INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 5),
    food_rating INTEGER NOT NULL DEFAULT 5,
    service_rating INTEGER NOT NULL DEFAULT 5,
    ambiance_rating INTEGER NOT NULL DEFAULT 5,
    comment TEXT NOT NULL DEFAULT '',
    owner_reply TEXT NOT NULL DEFAULT '',
    public_visible INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_dining_reviews_company
    ON dining_reviews(company_id, venue_name, created_at DESC);
";

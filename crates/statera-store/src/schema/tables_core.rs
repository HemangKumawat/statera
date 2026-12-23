//! Core ledger, multi-entity governance, external-key audit chain, auth/WebAuthn/step-up,
//! inventory, commerce, POS, banking, and compliance tables.

pub(super) const CORE_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS system_fiscal_latch (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    mode TEXT NOT NULL,
    latched_at TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_fiscal_latch
BEFORE DELETE ON system_fiscal_latch
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability: system_fiscal_latch cannot be deleted');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_downgrade_fiscal_latch
BEFORE UPDATE ON system_fiscal_latch
WHEN OLD.mode = 'de_prod' AND NEW.mode != 'de_prod'
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability: system_fiscal_latch cannot downgrade from de_prod');
END;

CREATE TABLE IF NOT EXISTS companies (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    country TEXT NOT NULL DEFAULT 'DE',
    preset TEXT NOT NULL DEFAULT 'de_skr03',
    legal_form TEXT NOT NULL DEFAULT 'GmbH',
    vat_id TEXT NOT NULL DEFAULT '',
    iban TEXT NOT NULL DEFAULT '',
    city TEXT NOT NULL DEFAULT '',
    consolidation_mode TEXT NOT NULL DEFAULT 'controlled_full',
    ownership_bps INTEGER NOT NULL DEFAULT 10000,
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    code INTEGER,
    parent_code INTEGER,
    name_en TEXT NOT NULL,
    name_de TEXT NOT NULL,
    kind TEXT NOT NULL,
    source_model TEXT,
    source_id TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_accounts_company_code
    ON accounts(company_id, code) WHERE code IS NOT NULL;

CREATE TABLE IF NOT EXISTS company_lock_dates (
    company_id INTEGER PRIMARY KEY,
    fiscalyear_lock INTEGER NOT NULL DEFAULT 0,
    tax_lock INTEGER NOT NULL DEFAULT 0,
    sale_lock INTEGER NOT NULL DEFAULT 0,
    purchase_lock INTEGER NOT NULL DEFAULT 0,
    hard_lock INTEGER NOT NULL DEFAULT 0,
    closed_periods_json TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE IF NOT EXISTS journal_moves (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    period_id INTEGER NOT NULL,
    state TEXT NOT NULL,
    reference TEXT NOT NULL,
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_journal_moves_ext
    ON journal_moves(company_id, source_model, source_id) WHERE source_id IS NOT NULL;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_journal_moves
BEFORE UPDATE ON journal_moves
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability (§ 146 Abs. 4 AO): posted journal_moves cannot be modified; post a reversal instead');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_journal_moves
BEFORE DELETE ON journal_moves
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability (§ 146 Abs. 4 AO): journal_moves cannot be deleted');
END;

CREATE TABLE IF NOT EXISTS journal_lines (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    move_id INTEGER NOT NULL REFERENCES journal_moves(id),
    company_id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    debit_minor INTEGER NOT NULL CHECK (debit_minor >= 0),
    credit_minor INTEGER NOT NULL CHECK (credit_minor >= 0),
    label TEXT NOT NULL,
    CHECK (debit_minor = 0 OR credit_minor = 0)
);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_journal_lines
BEFORE UPDATE ON journal_lines
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability (§ 146 Abs. 4 AO): journal_lines cannot be modified');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_journal_lines
BEFORE DELETE ON journal_lines
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability (§ 146 Abs. 4 AO): journal_lines cannot be deleted');
END;

CREATE TABLE IF NOT EXISTS stock_quants (
    company_id INTEGER NOT NULL,
    product_id INTEGER NOT NULL,
    location_id INTEGER NOT NULL,
    qty INTEGER NOT NULL CHECK (qty >= 0),
    PRIMARY KEY (company_id, product_id, location_id)
);

CREATE TABLE IF NOT EXISTS stock_moves (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    product_id INTEGER NOT NULL,
    src_loc INTEGER NOT NULL,
    dest_loc INTEGER NOT NULL,
    qty INTEGER NOT NULL CHECK (qty > 0),
    state TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS stock_valuation_layers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    product_id INTEGER NOT NULL,
    rem_qty INTEGER NOT NULL CHECK (rem_qty >= 0),
    rem_val_minor INTEGER NOT NULL CHECK (rem_val_minor >= 0),
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS seen_commands (
    company_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    result_id INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (company_id, kind, idempotency_key)
);

CREATE TABLE IF NOT EXISTS audit_keys (
    key_id TEXT PRIMARY KEY,
    alg TEXT NOT NULL,
    public_key_hex TEXT NOT NULL,
    created_at TEXT NOT NULL,
    prev_key_id TEXT
);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_audit_keys
BEFORE UPDATE ON audit_keys
BEGIN
    SELECT RAISE(ABORT, 'GoBD violation: audit_keys rows are immutable');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_audit_keys
BEFORE DELETE ON audit_keys
BEGIN
    SELECT RAISE(ABORT, 'GoBD violation: audit_keys rows cannot be deleted');
END;

CREATE TABLE IF NOT EXISTS audit_chain (
    seq INTEGER PRIMARY KEY,
    key_id TEXT NOT NULL,
    prev_hash_hex TEXT NOT NULL,
    payload_hash_hex TEXT NOT NULL,
    entry_hash_hex TEXT NOT NULL,
    sig_alg TEXT NOT NULL,
    signature_hex TEXT NOT NULL,
    event_type TEXT NOT NULL,
    company_id INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_audit_chain
BEFORE UPDATE ON audit_chain
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability: audit_chain entries cannot be modified');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_audit_chain
BEFORE DELETE ON audit_chain
BEGIN
    SELECT RAISE(ABORT, 'GoBD immutability: audit_chain entries cannot be deleted');
END;

CREATE TABLE IF NOT EXISTS app_users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    email TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'owner',
    password_hash TEXT NOT NULL DEFAULT '',
    totp_secret_hex TEXT NOT NULL DEFAULT '',
    totp_pending_secret_hex TEXT NOT NULL DEFAULT '',
    totp_last_step INTEGER NOT NULL DEFAULT 0,
    allowed_companies_json TEXT NOT NULL DEFAULT '[1]',
    default_company_id INTEGER NOT NULL DEFAULT 1,
    passkey_enabled INTEGER NOT NULL DEFAULT 1,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS passkey_credentials (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    credential_id TEXT NOT NULL UNIQUE,
    user_email TEXT NOT NULL DEFAULT '',
    label TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL DEFAULT 'owner',
    public_key_hex TEXT NOT NULL,
    alg TEXT NOT NULL DEFAULT 'ed_dsa',
    sign_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS auth_tokens (
    token_sha3_hex TEXT PRIMARY KEY,
    user_email TEXT NOT NULL,
    role TEXT NOT NULL,
    company_id INTEGER NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS auth_sessions (
    session_sha3_hex TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES app_users(id),
    user_email TEXT NOT NULL,
    role TEXT NOT NULL,
    active_company_id INTEGER NOT NULL,
    allowed_companies_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0,
    auth_synced_passkey INTEGER NOT NULL DEFAULT 0,
    auth_via_passkey INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS webauthn_challenges (
    challenge_b64url TEXT PRIMARY KEY,
    user_email TEXT NOT NULL,
    purpose TEXT NOT NULL,
    action TEXT NOT NULL DEFAULT '',
    payload_hash TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS stepup_tokens (
    token_sha3_hex TEXT PRIMARY KEY,
    user_email TEXT NOT NULL,
    action TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    verified_method TEXT NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS policy_audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    role TEXT NOT NULL,
    action TEXT NOT NULL,
    passkey_verified INTEGER NOT NULL,
    decision TEXT NOT NULL,
    evaluated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS thread_events (
    event_id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    event_type TEXT NOT NULL,
    actor_email TEXT NOT NULL,
    model TEXT NOT NULL,
    record_id TEXT NOT NULL,
    url TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    audit_seq INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS approval_proposals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    source_event_id TEXT NOT NULL UNIQUE,
    summary TEXT NOT NULL,
    status TEXT NOT NULL,
    draft_move_json TEXT NOT NULL,
    posted_move_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS fixed_assets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    acquisition_minor INTEGER NOT NULL CHECK (acquisition_minor >= 0),
    salvage_minor INTEGER NOT NULL DEFAULT 0,
    periods_total INTEGER NOT NULL CHECK (periods_total > 0),
    periods_posted INTEGER NOT NULL DEFAULT 0,
    schedule_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS bank_transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    bank_account TEXT NOT NULL,
    bank_tx_id TEXT NOT NULL,
    tx_hash_sha3 TEXT NOT NULL,
    booking_date TEXT NOT NULL,
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    is_credit INTEGER NOT NULL,
    remittance_info TEXT NOT NULL DEFAULT '',
    matched_ref TEXT NOT NULL DEFAULT '',
    move_id INTEGER,
    imported_at TEXT NOT NULL,
    UNIQUE(company_id, bank_account, tx_hash_sha3)
);

CREATE TABLE IF NOT EXISTS sepa_batches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    msg_id TEXT NOT NULL,
    creditor_name TEXT NOT NULL,
    creditor_iban TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    outcome TEXT NOT NULL,
    passkey_cosigned INTEGER NOT NULL,
    pain001_xml TEXT NOT NULL,
    ml_dsa_sig_hex TEXT NOT NULL,
    created_at TEXT NOT NULL
);
";

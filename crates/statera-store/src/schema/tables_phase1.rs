//! Phase 1 canonical SQLite tables:
//! - Wave 1.1: Live Transports (`transport_configs`), Durable Outbox (`outbox_jobs`),
//!   Signed Payment Webhooks (`payment_webhook_events`).
//! - Wave 1.2: Persistent Workflow DAG (`workflow_enrollments`, `workflow_timers`).
//! - Wave 1.3a: SEPA Direct Debit Mandates (`sepa_mandates`), Standing Orders (`standing_orders`),
//!   and Organschaft / Chart-of-Accounts metadata.
//! - Wave 1.3b: Multi-Rail Bank Accounts (`bank_rail_configs`) and Per-Kasse Physical Fiscal
//!   Registers & TSE Transactions (`fiscal_registers`, `tse_transactions`).

pub(super) const PHASE1_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS transport_configs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel TEXT NOT NULL,
    mode TEXT NOT NULL DEFAULT 'safe_outbox',
    endpoint TEXT NOT NULL DEFAULT '',
    username TEXT NOT NULL DEFAULT '',
    secret_ref TEXT NOT NULL DEFAULT '',
    from_address TEXT NOT NULL DEFAULT '',
    extra_json TEXT NOT NULL DEFAULT '{}',
    active INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, channel)
);

CREATE TABLE IF NOT EXISTS outbox_jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel TEXT NOT NULL,
    contact_id INTEGER,
    thread_key TEXT NOT NULL DEFAULT '',
    destination TEXT NOT NULL,
    subject TEXT NOT NULL DEFAULT '',
    payload_json TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    next_attempt_at TEXT NOT NULL,
    last_error TEXT NOT NULL DEFAULT '',
    external_id TEXT NOT NULL DEFAULT '',
    sent_at TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_outbox_jobs_due
    ON outbox_jobs(status, next_attempt_at);
CREATE INDEX IF NOT EXISTS idx_outbox_jobs_thread
    ON outbox_jobs(company_id, thread_key, status);

CREATE TABLE IF NOT EXISTS payment_webhook_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    provider TEXT NOT NULL,
    external_event_id TEXT NOT NULL UNIQUE,
    event_kind TEXT NOT NULL,
    order_id INTEGER,
    reference TEXT NOT NULL DEFAULT '',
    gross_minor INTEGER NOT NULL,
    fee_minor INTEGER NOT NULL DEFAULT 0,
    currency TEXT NOT NULL DEFAULT 'EUR',
    gl_move_id INTEGER,
    raw_sha3_hex TEXT NOT NULL,
    processed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS workflow_enrollments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    rule_id INTEGER NOT NULL,
    contact_id INTEGER NOT NULL,
    thread_key TEXT NOT NULL DEFAULT '',
    current_node_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    step_count INTEGER NOT NULL DEFAULT 0,
    max_steps INTEGER NOT NULL DEFAULT 64,
    vars_json TEXT NOT NULL DEFAULT '{}',
    trace_json TEXT NOT NULL DEFAULT '[]',
    last_error TEXT NOT NULL DEFAULT '',
    enrolled_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_wf_enrollments_status
    ON workflow_enrollments(company_id, status);

CREATE TABLE IF NOT EXISTS workflow_timers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    enrollment_id INTEGER NOT NULL,
    company_id INTEGER NOT NULL,
    wake_at TEXT NOT NULL,
    fired INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_wf_timers_due
    ON workflow_timers(fired, wake_at);

CREATE TABLE IF NOT EXISTS sepa_mandates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    mandate_ref TEXT NOT NULL,
    debtor_name TEXT NOT NULL,
    debtor_iban TEXT NOT NULL,
    debtor_bic TEXT NOT NULL DEFAULT '',
    scheme TEXT NOT NULL DEFAULT 'CORE',
    sequence_type TEXT NOT NULL DEFAULT 'FRST',
    signed_date TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, mandate_ref)
);

CREATE TABLE IF NOT EXISTS standing_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    creditor_name TEXT NOT NULL,
    creditor_iban TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    remittance TEXT NOT NULL,
    day_of_month INTEGER NOT NULL DEFAULT 1,
    next_exec_date TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS bank_rail_configs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    account_label TEXT NOT NULL,
    iban TEXT NOT NULL,
    bic TEXT NOT NULL DEFAULT '',
    rail_kind TEXT NOT NULL,
    endpoint TEXT NOT NULL DEFAULT '',
    bank_code TEXT NOT NULL DEFAULT '',
    user_id TEXT NOT NULL DEFAULT '',
    customer_id TEXT NOT NULL DEFAULT '',
    config_json TEXT NOT NULL DEFAULT '{}',
    last_sync_at TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, iban)
);

CREATE TABLE IF NOT EXISTS fiscal_registers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    register_code TEXT NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    adapter_kind TEXT NOT NULL,
    tss_id TEXT NOT NULL DEFAULT '',
    client_id TEXT NOT NULL,
    endpoint TEXT NOT NULL DEFAULT '',
    config_json TEXT NOT NULL DEFAULT '{}',
    registered_elster INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, client_id)
);

CREATE TABLE IF NOT EXISTS tse_transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    register_id INTEGER NOT NULL,
    client_id TEXT NOT NULL,
    tx_id TEXT NOT NULL UNIQUE,
    tx_number INTEGER NOT NULL,
    adapter_kind TEXT NOT NULL,
    certified_bsi INTEGER NOT NULL DEFAULT 0,
    process_type TEXT NOT NULL,
    process_data TEXT NOT NULL,
    gross_minor INTEGER NOT NULL,
    vat19_minor INTEGER NOT NULL DEFAULT 0,
    vat7_minor INTEGER NOT NULL DEFAULT 0,
    vat0_minor INTEGER NOT NULL DEFAULT 0,
    signature_b64 TEXT NOT NULL,
    signature_counter INTEGER NOT NULL,
    log_time_start TEXT NOT NULL,
    log_time_end TEXT NOT NULL,
    serial_number TEXT NOT NULL,
    consumed INTEGER NOT NULL DEFAULT 0
);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_tse_transactions
BEFORE DELETE ON tse_transactions
BEGIN
    SELECT RAISE(ABORT, 'GoBD/KassenSichV violation: tse_transactions rows cannot be deleted');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_immutable_tse_transactions
BEFORE UPDATE ON tse_transactions
WHEN OLD.consumed != 0 OR NEW.consumed != 1
  OR NEW.company_id != OLD.company_id OR NEW.register_id != OLD.register_id
  OR NEW.client_id != OLD.client_id OR NEW.tx_id != OLD.tx_id
  OR NEW.tx_number != OLD.tx_number OR NEW.adapter_kind != OLD.adapter_kind
  OR NEW.certified_bsi != OLD.certified_bsi OR NEW.process_type != OLD.process_type
  OR NEW.process_data != OLD.process_data OR NEW.gross_minor != OLD.gross_minor
  OR NEW.vat19_minor != OLD.vat19_minor OR NEW.vat7_minor != OLD.vat7_minor
  OR NEW.vat0_minor != OLD.vat0_minor OR NEW.signature_b64 != OLD.signature_b64
  OR NEW.signature_counter != OLD.signature_counter OR NEW.log_time_start != OLD.log_time_start
  OR NEW.log_time_end != OLD.log_time_end OR NEW.serial_number != OLD.serial_number
BEGIN
    SELECT RAISE(ABORT, 'GoBD/KassenSichV violation: tse_transactions fields are immutable except consumed 0 -> 1');
END;
";

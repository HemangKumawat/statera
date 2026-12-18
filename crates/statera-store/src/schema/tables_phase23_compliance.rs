//! Phase 23: Germany & EU 2026–2027 Compliance Pack Schema:
//! - `kassenmeldung_filings` (`§ 146a Abs. 4 AO` ELSTER Bruttomethode reporting log)
//! - `electronic_withdrawals` (June 19, 2026 mandatory 2-step electronic `Widerrufsbutton`)
//! - `company_legal_profiles` (`§ 5 DDG` Impressum, DSGVO Datenschutz, `BFSG` Barrierefreiheit,
//!   prior-year turnover for 2027 `€800k` E-Rechnung gate, `§ 19 UStG` Kleinunternehmer flag,
//!   and signed OTA statutory rulepack override).

pub(super) const PHASE23_COMPLIANCE_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS kassenmeldung_filings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    register_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    elster_ticket TEXT NOT NULL,
    reported_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_kassenmeldung_comp_reg
    ON kassenmeldung_filings(company_id, register_id);

CREATE TABLE IF NOT EXISTS electronic_withdrawals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    order_ref TEXT NOT NULL,
    contract_kind TEXT NOT NULL DEFAULT 'online_order',
    consumer_name TEXT NOT NULL,
    consumer_email TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    confirmed INTEGER NOT NULL DEFAULT 1,
    receipt_outbox_id INTEGER,
    status TEXT NOT NULL DEFAULT 'recorded',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_withdrawals_company
    ON electronic_withdrawals(company_id, id DESC);

CREATE TABLE IF NOT EXISTS company_legal_profiles (
    company_id INTEGER PRIMARY KEY,
    impressum_url TEXT NOT NULL DEFAULT '',
    datenschutz_url TEXT NOT NULL DEFAULT '',
    bfsg_statement_url TEXT NOT NULL DEFAULT '',
    legal_entity_line TEXT NOT NULL DEFAULT '',
    prior_year_turnover_minor INTEGER NOT NULL DEFAULT 0,
    kleinunternehmer_active INTEGER NOT NULL DEFAULT 0,
    rulepack_override_seq INTEGER NOT NULL DEFAULT 0,
    rulepack_override_toml TEXT NOT NULL DEFAULT '',
    rulepack_override_sig_hex TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);
";

//! Phase 32 (`v0.15.0`) SQLite schema (Migration 32):
//! - `mahnung_log`: 3-stage German `Mahnung` (Zahlungserinnerung / 1. Mahnung / Letzte Mahnung)
//!   audit log with `GoBD` immutability triggers (`BEFORE UPDATE` / `BEFORE DELETE`).
//! - Additive columns on `vendor_bills` (`supplier_iban`, `einvoice_format`, `vat19_minor`,
//!   `vat7_minor`) for zero-touch inbound `E-Rechnung` (`XRechnung`/`ZUGFeRD`) auto-drafting,
//!   exact mixed 7%/19% Vorsteuer posting, and 1-click SEPA pre-fill.
//! - Additive columns on `companies` (`brand_color`, `brand_logo_url`, `setup_completed_at`)
//!   for custom organization branding & 4-step guided Day-1 Setup Wizard state.

use rusqlite::{Connection, OptionalExtension, params};

use crate::db::StoreError;

pub(super) const PHASE32_V015_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS mahnung_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    order_id INTEGER NOT NULL,
    stage INTEGER NOT NULL CHECK (stage BETWEEN 1 AND 3),
    principal_minor INTEGER NOT NULL CHECK (principal_minor >= 0),
    fee_minor INTEGER NOT NULL DEFAULT 0 CHECK (fee_minor >= 0),
    interest_minor INTEGER NOT NULL DEFAULT 0 CHECK (interest_minor >= 0),
    total_due_minor INTEGER NOT NULL CHECK (total_due_minor >= 0),
    due_date TEXT NOT NULL,
    doc_vault_id INTEGER,
    outbox_id INTEGER,
    actor_email TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_mahnung_log_co_order ON mahnung_log(company_id, order_id, stage);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_mahnung_log
BEFORE UPDATE ON mahnung_log
BEGIN
    SELECT RAISE(ABORT, 'GoBD violation: mahnung_log rows are immutable');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_mahnung_log
BEFORE DELETE ON mahnung_log
BEGIN
    SELECT RAISE(ABORT, 'GoBD violation: mahnung_log rows cannot be deleted');
END;
";

fn has_column_v32(conn: &Connection, table: &str, col: &str) -> Result<bool, StoreError> {
    let found: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
            params![table],
            |r| r.get(0),
        )
        .optional()?;
    if found.is_none() {
        return Ok(false);
    }
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(cols.iter().any(|c| c == col))
}

fn add_col_v32(conn: &Connection, table: &str, col: &str, decl: &str) -> Result<(), StoreError> {
    if !has_column_v32(conn, table, col)? {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl};"))?;
    }
    Ok(())
}

pub(super) fn ensure_v015_columns(conn: &Connection) -> Result<(), StoreError> {
    add_col_v32(conn, "vendor_bills", "supplier_iban", "TEXT NOT NULL DEFAULT ''")?;
    add_col_v32(conn, "vendor_bills", "einvoice_format", "TEXT NOT NULL DEFAULT ''")?;
    add_col_v32(conn, "vendor_bills", "vat19_minor", "INTEGER NOT NULL DEFAULT 0")?;
    add_col_v32(conn, "vendor_bills", "vat7_minor", "INTEGER NOT NULL DEFAULT 0")?;
    add_col_v32(conn, "companies", "brand_color", "TEXT NOT NULL DEFAULT ''")?;
    add_col_v32(conn, "companies", "brand_logo_url", "TEXT NOT NULL DEFAULT ''")?;
    add_col_v32(conn, "companies", "setup_completed_at", "TEXT NOT NULL DEFAULT ''")?;
    Ok(())
}

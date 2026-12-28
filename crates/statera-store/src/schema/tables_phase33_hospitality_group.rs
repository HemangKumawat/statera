//! Phase 33 (`v0.17.0`) Hospitality Group & Banquet Parity Schema Migration (`v33`):
//! - Multi-room / multi-day banquet sub-functions (`va_number`, `parent_event_id`),
//!   idempotent legacy PMS migration keys (`source_model`, `source_id`),
//!   structured Function-Sheet (BEO) fields (`seating_style`, `run_of_show_json`,
//!   `menu_spec_json`, `av_equipment_json`), contract lifecycle & finance FKs
//!   (`sales_order_id`, `invoice_id`, `deposit_*`, `cancel_free_until`, `headcount_deadline`,
//!   `logistics_json`, `lead_portal_source`, `portal_clawback_warning`).
//! - Room dimensions & seating capacity matrix + explicit combo-blocking (`hospitality_venues`).
//! - Direct `GoBD` Document Vault linking to bookings & contacts (`doc_vault`).
//! - B2G `leitweg_id` (`BT-10`) on `crm_contacts` & `sales_orders`, plus `venue_name` scoping
//!   on `sales_orders` and recurring catering series + monthly `Sammelrechnung` tables.
//! - Temporary substitute / collaborator automatic access expiry (`app_users.access_expires_at`).
//! - Single-source bilingual menu (`DE`/`EN`) with 14 EU allergens (`A`–`N`) & German LMZDV
//!   additives (`1`–`15`) on `hospitality_menu_items`.

use rusqlite::Connection;

use crate::db::StoreError;

use super::migrations::add_column_if_missing;

pub(crate) const PHASE33_HOSPITALITY_GROUP_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS catering_series (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    contact_id INTEGER REFERENCES crm_contacts(id),
    buyer_name TEXT NOT NULL,
    buyer_vat TEXT NOT NULL DEFAULT '',
    leitweg_id TEXT NOT NULL DEFAULT '',
    venue_name TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    cadence TEXT NOT NULL DEFAULT 'monthly',
    default_unit_net_minor INTEGER NOT NULL DEFAULT 0,
    vat_rate_bps INTEGER NOT NULL DEFAULT 700,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_catering_series_co
    ON catering_series(company_id, active);

CREATE TABLE IF NOT EXISTS catering_deliveries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    series_id INTEGER NOT NULL REFERENCES catering_series(id),
    delivery_date TEXT NOT NULL,
    headcount INTEGER NOT NULL DEFAULT 1,
    unit_net_minor INTEGER NOT NULL DEFAULT 0,
    vat_rate_bps INTEGER NOT NULL DEFAULT 700,
    notes TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'scheduled',
    sammelrechnung_order_id INTEGER REFERENCES sales_orders(id),
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_catering_deliveries_series
    ON catering_deliveries(company_id, series_id, delivery_date, status);
";

pub(crate) fn ensure_v017_columns(conn: &Connection) -> Result<(), StoreError> {
    for (col, decl) in [
        ("va_number", "TEXT NOT NULL DEFAULT ''"),
        ("parent_event_id", "INTEGER"),
        ("source_model", "TEXT NOT NULL DEFAULT ''"),
        ("source_id", "TEXT NOT NULL DEFAULT ''"),
        ("seating_style", "TEXT NOT NULL DEFAULT ''"),
        ("run_of_show_json", "TEXT NOT NULL DEFAULT '[]'"),
        ("menu_spec_json", "TEXT NOT NULL DEFAULT '{}'"),
        ("av_equipment_json", "TEXT NOT NULL DEFAULT '[]'"),
        ("sales_order_id", "INTEGER"),
        ("invoice_id", "INTEGER"),
        ("deposit_pct_bps", "INTEGER NOT NULL DEFAULT 1500"),
        ("deposit_minor", "INTEGER NOT NULL DEFAULT 0"),
        ("deposit_due_date", "TEXT NOT NULL DEFAULT ''"),
        ("deposit_paid_at", "TEXT NOT NULL DEFAULT ''"),
        ("deposit_payment_method", "TEXT NOT NULL DEFAULT ''"),
        ("cancel_free_until", "TEXT NOT NULL DEFAULT ''"),
        ("headcount_deadline", "TEXT NOT NULL DEFAULT ''"),
        ("logistics_json", "TEXT NOT NULL DEFAULT '{}'"),
        ("lead_portal_source", "TEXT NOT NULL DEFAULT ''"),
        ("portal_clawback_warning", "TEXT NOT NULL DEFAULT ''"),
    ] {
        add_column_if_missing(conn, "banquet_bookings", col, decl)?;
    }

    for (col, decl) in [
        ("area_sqm", "REAL NOT NULL DEFAULT 0.0"),
        ("capacity_by_seating_json", "TEXT NOT NULL DEFAULT '{}'"),
        ("blocks_rooms_json", "TEXT NOT NULL DEFAULT '[]'"),
    ] {
        add_column_if_missing(conn, "hospitality_venues", col, decl)?;
    }

    add_column_if_missing(conn, "doc_vault", "linked_booking_id", "INTEGER")?;
    add_column_if_missing(conn, "doc_vault", "linked_contact_id", "INTEGER")?;

    add_column_if_missing(conn, "crm_contacts", "leitweg_id", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "sales_orders", "leitweg_id", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "sales_orders", "venue_name", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "sales_orders", "catering_series_id", "INTEGER")?;

    add_column_if_missing(conn, "app_users", "access_expires_at", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "passkey_invites", "access_expires_at", "TEXT NOT NULL DEFAULT ''")?;

    for (col, decl) in [
        ("name_de", "TEXT NOT NULL DEFAULT ''"),
        ("name_en", "TEXT NOT NULL DEFAULT ''"),
        ("desc_de", "TEXT NOT NULL DEFAULT ''"),
        ("desc_en", "TEXT NOT NULL DEFAULT ''"),
        ("allergen_codes_json", "TEXT NOT NULL DEFAULT '[]'"),
        ("additive_codes_json", "TEXT NOT NULL DEFAULT '[]'"),
        ("dietary_tags_json", "TEXT NOT NULL DEFAULT '[]'"),
    ] {
        add_column_if_missing(conn, "hospitality_menu_items", col, decl)?;
    }

    // Legacy module slug compatibility on upgraded older databases (v0.8..v0.11 -> v0.17).
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_banquet_source_idem
            ON banquet_bookings(company_id, source_model, source_id)
            WHERE source_model != '' AND source_id != '';
         CREATE INDEX IF NOT EXISTS idx_banquet_parent_event
            ON banquet_bookings(company_id, parent_event_id);
         CREATE INDEX IF NOT EXISTS idx_banquet_va_number
            ON banquet_bookings(company_id, va_number)
            WHERE va_number != '';
         CREATE INDEX IF NOT EXISTS idx_doc_vault_booking
            ON doc_vault(company_id, linked_booking_id)
            WHERE linked_booking_id IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_doc_vault_contact
            ON doc_vault(company_id, linked_contact_id)
            WHERE linked_contact_id IS NOT NULL;",
    )?;

    Ok(())
}

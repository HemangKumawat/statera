//! Lossless schema migration helpers retiring all 8 legacy shadow table pairs
//! and externalizing any legacy plaintext `audit_keys.secret_key_hex` into a `0600` keyfile.

use std::path::Path;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use statera_pqc::{AuditKeypair, save_audit_keypair_0600};

use crate::db::StoreError;

fn table_exists(conn: &Connection, table: &str) -> Result<bool, StoreError> {
    let found: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
            params![table],
            |r| r.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn has_column(conn: &Connection, table: &str, col: &str) -> Result<bool, StoreError> {
    if !table_exists(conn, table)? {
        return Ok(false);
    }
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(cols.iter().any(|c| c == col))
}

pub(super) fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    col: &str,
    decl: &str,
) -> Result<(), StoreError> {
    if table_exists(conn, table)? && !has_column(conn, table, col)? {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl};"))?;
    }
    Ok(())
}

/// Migrate pre-Phase-0 tables & externalize any legacy plaintext audit private key.
pub(super) fn migrate_legacy_tables_if_present(
    conn: &Connection,
    key_path: Option<&Path>,
) -> Result<(), StoreError> {
    // 1. Externalize legacy audit_keys.secret_key_hex out of SQLite (D4)
    if has_column(conn, "audit_keys", "secret_key_hex")? {
        let row: Option<(String, String, String)> = conn
            .query_row(
                "SELECT key_id, public_key_hex, secret_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((kid, pk, sk)) = row
            && !sk.is_empty()
        {
            let Some(kp_path) = key_path else {
                return Err(StoreError::Integrity(
                    "refusing to drop legacy audit_keys.secret_key_hex without an external key_path target".to_owned(),
                ));
            };
            if !kp_path.exists() {
                save_audit_keypair_0600(
                    kp_path,
                    &kid,
                    &AuditKeypair { public_key_hex: pk, secret_key_hex: sk },
                )?;
            }
        }
        conn.execute_batch(
            "CREATE TABLE audit_keys_new (
                key_id TEXT PRIMARY KEY,
                alg TEXT NOT NULL,
                public_key_hex TEXT NOT NULL,
                created_at TEXT NOT NULL,
                prev_key_id TEXT
            );
            INSERT INTO audit_keys_new (key_id, alg, public_key_hex, created_at, prev_key_id)
                SELECT key_id, alg, public_key_hex, created_at, prev_key_id FROM audit_keys;
            DROP TABLE audit_keys;
            ALTER TABLE audit_keys_new RENAME TO audit_keys;
            CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_audit_keys BEFORE UPDATE ON audit_keys BEGIN SELECT RAISE(ABORT, 'GoBD violation: audit_keys rows are immutable'); END;
            CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_audit_keys BEFORE DELETE ON audit_keys BEGIN SELECT RAISE(ABORT, 'GoBD violation: audit_keys rows cannot be deleted'); END;",
        )?;
    }

    // 2. Migrate legacy accounts (composite PK -> surrogate id PK with optional code)
    if table_exists(conn, "accounts")? && !has_column(conn, "accounts", "id")? {
        conn.execute_batch(
            "CREATE TABLE accounts_new (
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
            INSERT INTO accounts_new (company_id, code, parent_code, name_en, name_de, kind)
                SELECT company_id, code, parent_code, name_en, name_de, kind FROM accounts;
            DROP TABLE accounts;
            ALTER TABLE accounts_new RENAME TO accounts;
            CREATE UNIQUE INDEX IF NOT EXISTS idx_accounts_company_code
                ON accounts(company_id, code) WHERE code IS NOT NULL;",
        )?;
    }

    Ok(())
}

/// Ensure new canonical columns exist on upgraded DBs and merge+drop all 8 shadow tables.
pub(super) fn ensure_canonical_columns(conn: &Connection) -> Result<(), StoreError> {
    // Companies (absorbs company_entities)
    for (col, decl) in [
        ("legal_form", "TEXT NOT NULL DEFAULT 'GmbH'"),
        ("iban", "TEXT NOT NULL DEFAULT ''"),
        ("city", "TEXT NOT NULL DEFAULT ''"),
        ("consolidation_mode", "TEXT NOT NULL DEFAULT 'controlled_full'"),
        ("ownership_bps", "INTEGER NOT NULL DEFAULT 10000"),
        ("tax_group_parent_id", "INTEGER"),
        ("street", "TEXT NOT NULL DEFAULT ''"),
        ("postal_code", "TEXT NOT NULL DEFAULT ''"),
        ("email", "TEXT NOT NULL DEFAULT ''"),
        ("phone", "TEXT NOT NULL DEFAULT ''"),
        ("source_model", "TEXT"),
        ("source_id", "TEXT"),
    ] {
        add_column_if_missing(conn, "companies", col, decl)?;
    }
    if table_exists(conn, "company_entities")? {
        conn.execute_batch(
            "INSERT OR IGNORE INTO companies (name, country, preset, legal_form, vat_id, iban, city, created_at)
             SELECT name, 'DE', 'de_skr03', legal_form, vat_id, iban, city, datetime('now')
             FROM company_entities;
             DROP TABLE company_entities;",
        )?;
    }

    // Passkeys & sessions (absorbs auth_passkeys)
    add_column_if_missing(conn, "auth_sessions", "auth_synced_passkey", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "auth_sessions", "auth_via_passkey", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "passkey_credentials", "user_email", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "passkey_credentials", "alg", "TEXT NOT NULL DEFAULT 'ed_dsa'")?;
    if table_exists(conn, "auth_passkeys")? {
        conn.execute_batch(
            "INSERT OR IGNORE INTO passkey_credentials
                (company_id, credential_id, user_email, label, role, public_key_hex, sign_count, created_at)
             SELECT 1, credential_id, LOWER(TRIM(user_email)), LOWER(TRIM(user_email)), role, public_key_hex, sign_count, created_at
             FROM auth_passkeys;
             DROP TABLE auth_passkeys;",
        )?;
    }

    // Contacts (absorbs partners + crm_contact_meta)
    for (col, decl) in [
        ("vat_id", "TEXT NOT NULL DEFAULT ''"),
        ("tax_number", "TEXT NOT NULL DEFAULT ''"),
        ("peppol_id", "TEXT NOT NULL DEFAULT ''"),
        ("lead_score", "INTEGER NOT NULL DEFAULT 50"),
        ("segment", "TEXT NOT NULL DEFAULT 'Lead'"),
        ("company_name", "TEXT NOT NULL DEFAULT ''"),
        ("preferred_venue", "TEXT NOT NULL DEFAULT ''"),
        ("notes", "TEXT NOT NULL DEFAULT ''"),
        ("custom_fields_json", "TEXT NOT NULL DEFAULT '{}'"),
        ("source_model", "TEXT"),
        ("source_id", "TEXT"),
    ] {
        add_column_if_missing(conn, "crm_contacts", col, decl)?;
    }
    if table_exists(conn, "crm_contact_meta")? {
        conn.execute_batch(
            "UPDATE crm_contacts SET
                lead_score = COALESCE((SELECT lead_score FROM crm_contact_meta m WHERE m.contact_id = crm_contacts.id), lead_score),
                segment = COALESCE((SELECT segment FROM crm_contact_meta m WHERE m.contact_id = crm_contacts.id), segment),
                company_name = COALESCE((SELECT company_name FROM crm_contact_meta m WHERE m.contact_id = crm_contacts.id), company_name),
                preferred_venue = COALESCE((SELECT preferred_venue FROM crm_contact_meta m WHERE m.contact_id = crm_contacts.id), preferred_venue),
                notes = COALESCE((SELECT notes FROM crm_contact_meta m WHERE m.contact_id = crm_contacts.id), notes),
                custom_fields_json = COALESCE((SELECT custom_fields_json FROM crm_contact_meta m WHERE m.contact_id = crm_contacts.id), custom_fields_json);
             DROP TABLE crm_contact_meta;",
        )?;
    }
    if table_exists(conn, "partners")? {
        conn.execute_batch(
            "INSERT INTO crm_contacts (company_id, name, email_lower, vat_id, tax_number, peppol_id, created_at)
             SELECT company_id, name, LOWER(email), vat_id, tax_number, peppol_id, datetime('now')
             FROM partners
             WHERE NOT EXISTS (
                 SELECT 1 FROM crm_contacts c WHERE c.company_id = partners.company_id AND c.name = partners.name
             );
             DROP TABLE partners;",
        )?;
    }

    // Workflows (absorbs crm_workflows)
    for (col, decl) in [
        ("allow_reentry", "INTEGER NOT NULL DEFAULT 0"),
        ("is_goto", "INTEGER NOT NULL DEFAULT 0"),
        ("max_visits", "INTEGER NOT NULL DEFAULT 3"),
    ] {
        add_column_if_missing(conn, "workflow_rules", col, decl)?;
    }
    if table_exists(conn, "crm_workflows")? {
        conn.execute_batch(
            "INSERT OR IGNORE INTO workflow_rules
                (company_id, name, trigger_event, allow_reentry, is_goto, max_visits, created_at)
             SELECT company_id, name, trigger_event, allow_reentry, is_goto, max_visits, created_at
             FROM crm_workflows;
             DROP TABLE crm_workflows;",
        )?;
    }

    // Transport outbox (absorbs crm_capi_outbox)
    for (col, decl) in [
        ("contact_id", "INTEGER"),
        ("destination", "TEXT NOT NULL DEFAULT ''"),
        ("event_name", "TEXT NOT NULL DEFAULT ''"),
        ("event_id", "TEXT NOT NULL DEFAULT ''"),
        ("source_doc", "TEXT NOT NULL DEFAULT ''"),
        ("revenue_minor", "INTEGER NOT NULL DEFAULT 0"),
        ("email_sha256", "TEXT NOT NULL DEFAULT ''"),
        ("phone_sha256", "TEXT NOT NULL DEFAULT ''"),
        ("click_id", "TEXT NOT NULL DEFAULT ''"),
        ("decision", "TEXT NOT NULL DEFAULT 'queued'"),
        ("payload_json", "TEXT NOT NULL DEFAULT '{}'"),
        ("ml_dsa_sig_hex", "TEXT NOT NULL DEFAULT ''"),
    ] {
        add_column_if_missing(conn, "transport_outbox", col, decl)?;
    }
    if table_exists(conn, "crm_capi_outbox")? {
        conn.execute_batch(
            "INSERT INTO transport_outbox
                (company_id, contact_id, channel, destination, event_name, event_id, source_doc,
                 revenue_minor, email_sha256, phone_sha256, click_id, decision, payload_json,
                 ml_dsa_sig_hex, mode, status, created_at)
             SELECT company_id, contact_id, 'capi', destination, event_name, event_id, source_doc,
                    revenue_minor, email_sha256, phone_sha256, click_id, decision, payload_json,
                    ml_dsa_sig_hex, 'capi_outbox', decision, created_at
             FROM crm_capi_outbox;
             DROP TABLE crm_capi_outbox;",
        )?;
    }

    // Lock dates (absorbs locked_periods)
    add_column_if_missing(
        conn,
        "company_lock_dates",
        "closed_periods_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    if table_exists(conn, "locked_periods")? {
        let mut stmt = conn.prepare("SELECT company_id, period_id FROM locked_periods")?;
        let pairs: Vec<(i64, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        for (cid, pid) in pairs {
            conn.execute(
                "INSERT OR IGNORE INTO company_lock_dates (company_id) VALUES (?1)",
                params![cid],
            )?;
            let existing: String = conn.query_row(
                "SELECT closed_periods_json FROM company_lock_dates WHERE company_id = ?1",
                params![cid],
                |r| r.get(0),
            )?;
            let mut list: Vec<i64> = serde_json::from_str(&existing).unwrap_or_default();
            if !list.contains(&pid) {
                list.push(pid);
                list.sort_unstable();
                let updated = serde_json::to_string(&list)?;
                conn.execute(
                    "UPDATE company_lock_dates SET closed_periods_json = ?1 WHERE company_id = ?2",
                    params![updated, cid],
                )?;
            }
        }
        conn.execute_batch("DROP TABLE locked_periods;")?;
    }

    // Banquet bookings (absorbs reservations)
    for (col, decl) in [
        ("asset_id", "INTEGER NOT NULL DEFAULT 0"),
        ("shared_space_key", "TEXT NOT NULL DEFAULT ''"),
        ("start_ms", "INTEGER NOT NULL DEFAULT 0"),
        ("end_ms", "INTEGER NOT NULL DEFAULT 0"),
        ("source_model", "TEXT"),
        ("source_id", "TEXT"),
    ] {
        add_column_if_missing(conn, "banquet_bookings", col, decl)?;
    }
    if table_exists(conn, "reservations")? {
        conn.execute_batch(
            "INSERT INTO banquet_bookings
                (company_id, asset_id, room_name, title, contact_name, start_ms, end_ms, state, created_at)
             SELECT company_id, asset_id, asset_name, asset_name, guest_or_customer, start_ms, end_ms, state, created_at
             FROM reservations;
             DROP TABLE reservations;",
        )?;
    }

    // Opportunities (absorbs crm_opp_extra)
    for (col, decl) in [
        ("lost_reason", "TEXT NOT NULL DEFAULT ''"),
        ("expected_close", "TEXT NOT NULL DEFAULT ''"),
        ("archived", "INTEGER NOT NULL DEFAULT 0"),
        ("source_model", "TEXT"),
        ("source_id", "TEXT"),
    ] {
        add_column_if_missing(conn, "crm_opportunities", col, decl)?;
    }
    if table_exists(conn, "crm_opp_extra")? {
        conn.execute_batch(
            "UPDATE crm_opportunities SET
                lost_reason = COALESCE((SELECT lost_reason FROM crm_opp_extra e WHERE e.opp_id = crm_opportunities.id), lost_reason),
                expected_close = COALESCE((SELECT expected_close FROM crm_opp_extra e WHERE e.opp_id = crm_opportunities.id), expected_close),
                archived = COALESCE((SELECT archived FROM crm_opp_extra e WHERE e.opp_id = crm_opportunities.id), archived);
             DROP TABLE crm_opp_extra;",
        )?;
    }

    // App users auth columns
    for (col, decl) in [
        ("password_hash", "TEXT NOT NULL DEFAULT ''"),
        ("totp_secret_hex", "TEXT NOT NULL DEFAULT ''"),
        ("allowed_companies_json", "TEXT NOT NULL DEFAULT '[1]'"),
        ("default_company_id", "INTEGER NOT NULL DEFAULT 1"),
        ("created_at", "TEXT NOT NULL DEFAULT ''"),
    ] {
        add_column_if_missing(conn, "app_users", col, decl)?;
    }

    // External ID columns on remaining core tables
    for tbl in ["journal_moves", "products", "sales_orders", "doc_vault"] {
        add_column_if_missing(conn, tbl, "source_model", "TEXT")?;
        add_column_if_missing(conn, tbl, "source_id", "TEXT")?;
    }

    // Live guest count on KDS tickets + Auto-86 sold-out / portions_left on menu items
    add_column_if_missing(conn, "pos_kitchen_tickets", "guest_count", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "hospitality_menu_items", "sold_out", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "hospitality_menu_items", "portions_left", "INTEGER")?;

    // Migration v8 columns: staff venue scopes, passkey lifecycle, reservation stages & guestbook
    add_column_if_missing(conn, "app_users", "allowed_venues_json", "TEXT NOT NULL DEFAULT '[]'")?;
    add_column_if_missing(conn, "passkey_credentials", "revoked", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "passkey_credentials", "last_used_at", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "passkey_credentials", "device_hint", "TEXT NOT NULL DEFAULT ''")?;
    for (col, decl) in [
        ("manage_token", "TEXT NOT NULL DEFAULT ''"),
        ("dining_stage", "TEXT NOT NULL DEFAULT 'booked'"),
        ("dietary_tags", "TEXT NOT NULL DEFAULT ''"),
        ("source", "TEXT NOT NULL DEFAULT 'online'"),
        ("reminder_sent", "INTEGER NOT NULL DEFAULT 0"),
        ("deposit_minor", "INTEGER NOT NULL DEFAULT 0"),
        ("combined_table_ids_json", "TEXT NOT NULL DEFAULT '[]'"),
    ] {
        add_column_if_missing(conn, "pos_table_reservations", col, decl)?;
    }
    for (col, decl) in [
        ("no_show_count", "INTEGER NOT NULL DEFAULT 0"),
        ("visit_count", "INTEGER NOT NULL DEFAULT 0"),
        ("dietary_notes", "TEXT NOT NULL DEFAULT ''"),
        ("vip_flag", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column_if_missing(conn, "crm_contacts", col, decl)?;
    }
    add_column_if_missing(conn, "banquet_bookings", "option_expires_at", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "sci_experiments", "author_email", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "sales_orders", "buyer_email", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "ngo_watch_items", "alert_kind", "TEXT NOT NULL DEFAULT 'daily_brief'")?;
    add_column_if_missing(conn, "tse_transactions", "consumed", "INTEGER NOT NULL DEFAULT 0")?;

    // Migration v19: tenant-scope seen_commands by (company_id, kind, idempotency_key)
    if table_exists(conn, "seen_commands")? && !has_column(conn, "seen_commands", "company_id")? {
        conn.execute_batch(
            "CREATE TABLE seen_commands_v19 (
                company_id INTEGER NOT NULL,
                kind TEXT NOT NULL,
                idempotency_key TEXT NOT NULL,
                result_id INTEGER NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (company_id, kind, idempotency_key)
            );
            INSERT OR IGNORE INTO seen_commands_v19 (company_id, kind, idempotency_key, result_id, created_at)
            SELECT
                CASE
                    WHEN sc.kind = 'ledger.post' THEN COALESCE((SELECT company_id FROM journal_moves WHERE id = sc.result_id), 0)
                    WHEN sc.kind = 'stock.move' THEN COALESCE((SELECT company_id FROM stock_moves WHERE id = sc.result_id), 0)
                    ELSE 0
                END,
                sc.kind, sc.idempotency_key, sc.result_id, sc.created_at
            FROM seen_commands sc;
            DROP TABLE seen_commands;
            ALTER TABLE seen_commands_v19 RENAME TO seen_commands;",
        )?;
    }

    // Migration v20: track § 3 Nr. 51 EStG employee tips separately from 0%-VAT revenue on pos_receipts
    add_column_if_missing(conn, "pos_receipts", "is_tip", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "pos_receipts", "is_pfand", "INTEGER NOT NULL DEFAULT 0")?;

    // Migration v21: German § 35a GmbHG letterhead columns on companies, template link on banquet_bookings,
    // and doc_vault link + idempotent external_ref lookup on crm_inbox_messages.
    for (col, decl) in [
        ("street", "TEXT NOT NULL DEFAULT ''"),
        ("postal_code", "TEXT NOT NULL DEFAULT ''"),
        ("phone", "TEXT NOT NULL DEFAULT ''"),
        ("email", "TEXT NOT NULL DEFAULT ''"),
        ("hrb_ref", "TEXT NOT NULL DEFAULT ''"),
        ("managing_director", "TEXT NOT NULL DEFAULT ''"),
        ("registry_court", "TEXT NOT NULL DEFAULT ''"),
    ] {
        add_column_if_missing(conn, "companies", col, decl)?;
    }
    add_column_if_missing(conn, "banquet_bookings", "quote_template_id", "INTEGER")?;
    add_column_if_missing(conn, "crm_inbox_messages", "doc_vault_id", "INTEGER")?;
    for (col, decl) in [
        ("subject", "TEXT NOT NULL DEFAULT ''"),
        ("body_html", "TEXT NOT NULL DEFAULT ''"),
        ("cc_addresses", "TEXT NOT NULL DEFAULT ''"),
        ("in_reply_to", "TEXT NOT NULL DEFAULT ''"),
        ("thread_key", "TEXT NOT NULL DEFAULT ''"),
        ("imap_folder", "TEXT NOT NULL DEFAULT 'INBOX'"),
        ("spam_headers_flagged", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column_if_missing(conn, "crm_inbox_messages", col, decl)?;
    }
    add_column_if_missing(conn, "delivery_orders", "packaging_mode", "TEXT NOT NULL DEFAULT 'disposable'")?;
    add_column_if_missing(conn, "meetings", "recording_consent_confirmed", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "meetings", "recording_consent_at", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "upgrade_proposals", "project_task_id", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "upgrade_proposals", "share_scope", "TEXT NOT NULL DEFAULT 'merge_request'")?;
    add_column_if_missing(conn, "upgrade_proposals", "share_approval_status", "TEXT NOT NULL DEFAULT 'pending_admin'")?;
    // Migration v30: German Steuerberater tax identifiers & real booking dates for DATEV/GoBD/ELSTER
    for (col, decl) in [
        ("beraternummer", "TEXT NOT NULL DEFAULT ''"),
        ("mandantennummer", "TEXT NOT NULL DEFAULT ''"),
        ("steuernummer", "TEXT NOT NULL DEFAULT ''"),
        ("voucher_liability_account", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column_if_missing(conn, "companies", col, decl)?;
    }
    add_column_if_missing(conn, "journal_moves", "booking_date", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "app_users", "totp_pending_secret_hex", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "app_users", "totp_last_step", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "voucher_orders", "stripe_payment_intent_id", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "voucher_orders", "stripe_charge_id", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "gift_vouchers", "voucher_kind", "TEXT NOT NULL DEFAULT 'multi_purpose'")?;
    add_column_if_missing(conn, "gift_vouchers", "vat_rate_bps", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "sign_requests", "signed_body_markdown", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "crm_contacts", "legal_hold", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "crm_contacts", "fiscal_retention_until_year", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "crm_contacts", "erased_at", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "down_payments", "cleared_move_id", "INTEGER")?;
    add_column_if_missing(conn, "journal_moves", "move_kind", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "audit_chain", "company_id", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "sales_orders", "kleinunternehmer_exempt", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "pos_table_checks", "paid_minor", "INTEGER NOT NULL DEFAULT 0")?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_crm_inbox_company_extref
         ON crm_inbox_messages(company_id, external_ref) WHERE external_ref != '';
         DROP INDEX IF EXISTS idx_support_widget_custom_domain;
         CREATE UNIQUE INDEX IF NOT EXISTS idx_support_widget_custom_domain_verified
         ON support_widget_configs(LOWER(TRIM(custom_domain)))
         WHERE TRIM(custom_domain) != '' AND dns_verified = 1;",
    )?;

    Ok(())
}

pub(super) fn record_migration(
    conn: &Connection,
    version: i64,
    name: &str,
) -> Result<(), StoreError> {
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
        params![version, name, now],
    )?;
    Ok(())
}

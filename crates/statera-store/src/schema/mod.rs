//! Canonical unified `SQLite` schema and versioned `schema_migrations` runner.
//!
//! Runs ONCE per `StateraDb::open` / `open_in_memory` call (eliminating per-request DDL
//! and retiring all 8 legacy shadow table pairs losslessly).

mod migrations;
mod tables_auth_zenchef;
mod tables_blackbox;
mod tables_calm_mail;
mod tables_commerce;
mod tables_core;
mod tables_crm_ops;
mod tables_delivery;
mod tables_ngo;
mod tables_omarchy_workflows;
mod tables_phase1;
mod tables_phase2;
mod tables_phase3;
mod tables_phase4;
mod tables_phase5;
mod tables_phase17;
mod tables_phase18;
mod tables_phase19_staff_diag;
mod tables_phase20_ota;
mod tables_phase21_mail_intake;
mod tables_phase22_meetings;
mod tables_phase23_compliance;
mod tables_phase24_gutschein;
mod tables_phase25_forge;
mod tables_phase26_remote_kvm;
mod tables_phase23_workspace_studio;
mod tables_phase24_decision_inbox;
mod tables_phase25_prompt_commons;
mod tables_phase26_upgrades;
mod tables_phase29_email_ux;
mod tables_reputation;
mod tables_support;

use std::path::Path;

use rusqlite::Connection;

use crate::db::StoreError;

/// Initialize canonical schema and run any pending versioned migrations once.
pub(crate) fn migrate_all(conn: &Connection, key_path: Option<&Path>) -> Result<(), StoreError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;
    migrations::migrate_legacy_tables_if_present(conn, key_path)?;
    conn.execute_batch(tables_core::CORE_SCHEMA_SQL)?;
    conn.execute_batch(tables_commerce::COMMERCE_SCHEMA_SQL)?;
    conn.execute_batch(tables_crm_ops::CRM_OPS_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase1::PHASE1_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase2::PHASE2_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase3::PHASE3_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase4::PHASE4_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase5::PHASE5_SCHEMA_SQL)?;
    conn.execute_batch(tables_support::SUPPORT_DESK_SCHEMA_SQL)?;
    conn.execute_batch(tables_auth_zenchef::AUTH_ZENCHEF_SCHEMA_SQL)?;
    conn.execute_batch(tables_delivery::DELIVERY_SCHEMA_SQL)?;
    conn.execute_batch(tables_omarchy_workflows::OMARCHY_WORKFLOWS_SCHEMA_SQL)?;
    conn.execute_batch(tables_calm_mail::CALM_MAIL_SCHEMA_SQL)?;
    conn.execute_batch(tables_blackbox::BLACKBOX_AND_SURFACES_SCHEMA_SQL)?;
    conn.execute_batch(tables_reputation::REPUTATION_AND_PRESENCE_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase17::PHASE17_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase18::PHASE18_SCHEMA_SQL)?;
    conn.execute_batch(tables_ngo::NGO_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase19_staff_diag::PHASE19_STAFF_DIAG_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase20_ota::PHASE20_OTA_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase21_mail_intake::PHASE21_MAIL_INTAKE_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase22_meetings::PHASE22_MEETINGS_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase23_compliance::PHASE23_COMPLIANCE_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase24_gutschein::PHASE24_GUTSCHEIN_REVENUE_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase25_forge::PHASE25_FORGE_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase26_remote_kvm::PHASE26_REMOTE_KVM_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase23_workspace_studio::PHASE23_WORKSPACE_STUDIO_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase24_decision_inbox::PHASE24_DECISION_INBOX_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase24_decision_inbox::PHASE24_FAIL_CLOSED_RULE_MIGRATION_SQL)?;
    conn.execute_batch(tables_phase25_prompt_commons::PHASE25_PROMPT_COMMONS_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase26_upgrades::PHASE26_UPGRADES_SCHEMA_SQL)?;
    conn.execute_batch(tables_phase29_email_ux::PHASE29_EMAIL_UX_SCHEMA_SQL)?;
    migrations::ensure_canonical_columns(conn)?;
    migrations::record_migration(conn, 1, "canonical_unified_schema_phase0")?;
    migrations::record_migration(conn, 2, "phase1_transports_dag_fiscal_rails")?;
    migrations::record_migration(conn, 3, "phase2_ops_cms_ticketing_compliance")?;
    migrations::record_migration(conn, 4, "phase3_odoo_enterprise_parity")?;
    migrations::record_migration(conn, 5, "phase4_ghl_growth_and_agency_parity")?;
    migrations::record_migration(conn, 6, "phase5_extensibility_wasm_pons_cartridges")?;
    migrations::record_migration(conn, 7, "support_desk_widget_kb_otp_portal")?;
    migrations::record_migration(conn, 8, "passkey_only_staff_tiers_and_zenchef")?;
    migrations::record_migration(conn, 9, "delivery_aggregators_lieferando_wolt_ubereats")?;
    migrations::record_migration(conn, 10, "omarchy_custom_workflows_and_modular_split")?;
    migrations::record_migration(conn, 11, "calm_mail_hey_non_destructive_sync")?;
    migrations::record_migration(conn, 12, "voice_blackbox_and_adaptive_surfaces")?;
    migrations::record_migration(conn, 13, "sentiment_radar_and_web_presence_reach")?;
    migrations::record_migration(conn, 14, "postiz_social_autopilot_and_venue_edge_ops")?;
    migrations::record_migration(conn, 15, "science_lab_os_cctv_alert_toggles_and_wifi_tuning")?;
    migrations::record_migration(conn, 16, "deep_ngo_operating_system_and_krishi_moats")?;
    migrations::record_migration(conn, 17, "granular_staff_leases_and_breakglass_diagnostics")?;
    migrations::record_migration(conn, 18, "iwinter_pqc_signed_ota_and_ab_rollback_engine")?;
    migrations::record_migration(conn, 19, "real_imap_sync_and_llm_raw_data_intake")?;
    migrations::record_migration(conn, 20, "meeting_crm_plugin_fts5_promises_scorecards")?;
    migrations::record_migration(conn, 21, "de_eu_2027_compliance_rulepack_kassenmeldung_widerruf")?;
    migrations::record_migration(conn, 22, "online_gutschein_shop_card_guarantee_lifecycle")?;
    migrations::record_migration(conn, 23, "statera_forge_control_plane_plugin")?;
    migrations::record_migration(conn, 24, "edge_remote_desk_and_ipkvm")?;
    migrations::record_migration(conn, 25, "workspace_studio_baseline_stewards_snapshot")?;
    migrations::record_migration(conn, 26, "decision_inbox_lean_safety_and_taste_rules")?;
    migrations::record_migration(conn, 27, "prompt_commons_spare_ai_credit_queue")?;
    migrations::record_migration(conn, 28, "upgrade_consolidation_github_release_train")?;
    migrations::record_migration(conn, 29, "email_html_inline_cid_threads_and_history_calm_mail")?;
    Ok(())
}

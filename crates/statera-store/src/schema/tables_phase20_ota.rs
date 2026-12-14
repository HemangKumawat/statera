//! Phase 20 (`v0.8.0`) SQLite schema (Migration 18):
//! Internet Winter (`IWinter`) PQC-Signed, Anti-Rollback, Active-Service-Safe,
//! Canary-Ring Atomic A/B OTA Patch & Update Engine.

pub(super) const PHASE20_OTA_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS ota_policy (
    company_id INTEGER PRIMARY KEY,
    channel TEXT NOT NULL DEFAULT 'security_only',
    auto_apply_security INTEGER NOT NULL DEFAULT 1,
    auto_apply_kev_immediately INTEGER NOT NULL DEFAULT 0,
    maintenance_window_start TEXT NOT NULL DEFAULT '03:00',
    maintenance_window_end TEXT NOT NULL DEFAULT '05:00',
    update_hold INTEGER NOT NULL DEFAULT 0,
    hold_reason TEXT NOT NULL DEFAULT '',
    rollout_ring INTEGER NOT NULL DEFAULT 1,
    health_watchdog_sec INTEGER NOT NULL DEFAULT 60,
    release_feed_url TEXT NOT NULL DEFAULT 'https://github.com/HemangKumawat/statera/releases/latest/download/ota-manifest.json',
    pinned_pubkey_hex TEXT NOT NULL DEFAULT '',
    current_version TEXT NOT NULL DEFAULT '0.8.2',
    current_seq INTEGER NOT NULL DEFAULT 8,
    active_slot TEXT NOT NULL DEFAULT 'slot_a',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ota_releases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    version TEXT NOT NULL,
    release_seq INTEGER NOT NULL,
    channel TEXT NOT NULL DEFAULT 'security_only',
    severity TEXT NOT NULL DEFAULT 'security_patch',
    cves_fixed_json TEXT NOT NULL DEFAULT '[]',
    upstream_patches_json TEXT NOT NULL DEFAULT '[]',
    amd64_sha3_256 TEXT NOT NULL DEFAULT '',
    arm64_sha3_256 TEXT NOT NULL DEFAULT '',
    container_digest TEXT NOT NULL DEFAULT '',
    schema_reversible INTEGER NOT NULL DEFAULT 1,
    expires_utc TEXT NOT NULL,
    ml_dsa_65_sig_hex TEXT NOT NULL DEFAULT '',
    sig_verified INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'staged',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, version)
);
CREATE INDEX IF NOT EXISTS idx_ota_releases_co ON ota_releases(company_id, release_seq DESC);

CREATE TABLE IF NOT EXISTS ota_fleet_nodes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    node_name TEXT NOT NULL,
    place_kind TEXT NOT NULL DEFAULT 'restaurant',
    rollout_ring INTEGER NOT NULL DEFAULT 2,
    current_version TEXT NOT NULL DEFAULT '0.8.2',
    current_seq INTEGER NOT NULL DEFAULT 8,
    active_slot TEXT NOT NULL DEFAULT 'slot_a',
    health_status TEXT NOT NULL DEFAULT 'healthy',
    canary_soak_hours INTEGER NOT NULL DEFAULT 0,
    canary_soak_passed INTEGER NOT NULL DEFAULT 0,
    last_heartbeat_at TEXT NOT NULL,
    UNIQUE(company_id, node_name)
);
CREATE INDEX IF NOT EXISTS idx_ota_fleet_co ON ota_fleet_nodes(company_id, rollout_ring ASC);

CREATE TABLE IF NOT EXISTS ota_rollout_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL DEFAULT 1,
    release_id INTEGER NOT NULL DEFAULT 0,
    version TEXT NOT NULL,
    action TEXT NOT NULL,
    decision TEXT NOT NULL,
    from_slot TEXT NOT NULL DEFAULT 'slot_a',
    to_slot TEXT NOT NULL DEFAULT 'slot_b',
    backup_snapshot_path TEXT NOT NULL DEFAULT '',
    actor_email TEXT NOT NULL DEFAULT '',
    entry_sha3_256 TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ota_hist_co ON ota_rollout_history(company_id, id DESC);
";

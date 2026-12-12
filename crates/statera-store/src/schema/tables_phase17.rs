//! Phase 17 canonical schema:
//! - `postiz-social-autopilot`: multi-channel scheduler, SHA3-256 fingerprint approval lock,
//!   48h staleness watchdog, strict no-invented-numbers provenance, 9-field guest complaint register.
//! - `venue-edge-ops`: DSGVO-enforced local-only CCTV governance (Reolink/Axis/Frigate `OpenVINO`,
//!   zero dining/kitchen/audio/cloud, 48–72h retention, viewing audit log) & multi-venue Wi-Fi
//!   monitoring (MikroTik/FRITZ!Box/OpenWrt/LANCOM/UniFi quotas, VLAN isolation & Abmahnung packs).

pub(crate) const PHASE17_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS social_autopilot_channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    platform TEXT NOT NULL,
    handle TEXT NOT NULL,
    provider TEXT NOT NULL DEFAULT 'native',
    external_integration_id TEXT NOT NULL DEFAULT '',
    auto_publish_enabled INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'connected',
    missing_reason TEXT NOT NULL DEFAULT '',
    followers_count INTEGER,
    last_posted_at TEXT NOT NULL DEFAULT '',
    last_synced_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, platform, handle)
);

CREATE TABLE IF NOT EXISTS social_autopilot_posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    platform TEXT NOT NULL,
    copy_text TEXT NOT NULL,
    media_ref TEXT NOT NULL DEFAULT '',
    image_alt TEXT NOT NULL DEFAULT '',
    first_comment TEXT NOT NULL DEFAULT '',
    scheduled_at TEXT NOT NULL DEFAULT '',
    content_fingerprint TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'draft',
    approved_by TEXT NOT NULL DEFAULT '',
    approved_at TEXT NOT NULL DEFAULT '',
    external_post_url TEXT NOT NULL DEFAULT '',
    reach_count INTEGER,
    likes_count INTEGER,
    comments_count INTEGER,
    missing_metrics_reason TEXT NOT NULL DEFAULT 'awaiting_publish',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS guest_complaint_register (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    channel TEXT NOT NULL,
    date_reported TEXT NOT NULL,
    subject TEXT NOT NULL,
    theme_tag TEXT NOT NULL DEFAULT 'general',
    first_answer_date TEXT NOT NULL DEFAULT '',
    action_taken TEXT NOT NULL DEFAULT '',
    gesture_offered TEXT NOT NULL DEFAULT '',
    follow_up TEXT NOT NULL DEFAULT '',
    guest_satisfied TEXT NOT NULL DEFAULT 'pending',
    linked_review_id INTEGER,
    sla_tier TEXT NOT NULL DEFAULT 'negative_24h',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS edge_cameras (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    name TEXT NOT NULL,
    zone_role TEXT NOT NULL,
    stream_protocol TEXT NOT NULL DEFAULT 'http_flv',
    model_backend TEXT NOT NULL DEFAULT 'frigate_openvino_igpu',
    camera_model TEXT NOT NULL DEFAULT 'Reolink RLC-520A',
    vlan_ip TEXT NOT NULL DEFAULT '',
    has_hardware_mic INTEGER NOT NULL DEFAULT 1,
    mic_disabled_verified INTEGER NOT NULL DEFAULT 0,
    audio_enabled INTEGER NOT NULL DEFAULT 0,
    p2p_uid_disabled INTEGER NOT NULL DEFAULT 1,
    firmware_privacy_masks_verified INTEGER NOT NULL DEFAULT 0,
    local_only_enforced INTEGER NOT NULL DEFAULT 1,
    retention_hours INTEGER NOT NULL DEFAULT 48,
    schedule_mode TEXT NOT NULL DEFAULT 'closed_hours',
    incident_ref TEXT NOT NULL DEFAULT '',
    dsgvo_signage_l1_ok INTEGER NOT NULL DEFAULT 0,
    dsgvo_vvt_ok INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'idle_open_hours',
    last_heartbeat_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, venue_name, name)
);

CREATE TABLE IF NOT EXISTS edge_camera_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    camera_id INTEGER NOT NULL,
    event_type TEXT NOT NULL,
    summary TEXT NOT NULL,
    confidence_pct INTEGER NOT NULL DEFAULT 0,
    local_model_name TEXT NOT NULL DEFAULT 'frigate-openvino-yolov9t',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS edge_camera_viewing_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    camera_id INTEGER NOT NULL,
    viewer_email TEXT NOT NULL,
    purpose TEXT NOT NULL,
    incident_ref TEXT NOT NULL DEFAULT '',
    footage_window TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS edge_wifi_nodes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    name TEXT NOT NULL,
    vendor TEXT NOT NULL DEFAULT 'mikrotik',
    mgmt_ip TEXT NOT NULL DEFAULT '',
    guest_ssid TEXT NOT NULL DEFAULT '',
    pos_vlan_id INTEGER NOT NULL DEFAULT 20,
    pos_vlan_isolated INTEGER NOT NULL DEFAULT 1,
    camera_vlan_isolated INTEGER NOT NULL DEFAULT 1,
    ap_client_isolation INTEGER NOT NULL DEFAULT 1,
    guest_ipv6_disabled INTEGER NOT NULL DEFAULT 1,
    dns_piracy_shield INTEGER NOT NULL DEFAULT 1,
    captive_portal_kind TEXT NOT NULL DEFAULT 'opennds_v11',
    exit_shield TEXT NOT NULL DEFAULT 'none',
    daily_quota_mb INTEGER NOT NULL DEFAULT 1024,
    fup_throttle_kbps INTEGER NOT NULL DEFAULT 1000,
    midnight_hmac_anon_rollup INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'online',
    latency_ms INTEGER NOT NULL DEFAULT 8,
    packet_loss_pct INTEGER NOT NULL DEFAULT 0,
    active_clients INTEGER NOT NULL DEFAULT 0,
    throttled_clients INTEGER NOT NULL DEFAULT 0,
    new_mac_arrivals_1h INTEGER NOT NULL DEFAULT 0,
    dns_piracy_blocks_24h INTEGER NOT NULL DEFAULT 0,
    uplink_mbps INTEGER NOT NULL DEFAULT 300,
    wan_saturation_mins INTEGER NOT NULL DEFAULT 0,
    config_hash TEXT NOT NULL DEFAULT '',
    nft_ruleset_hash TEXT NOT NULL DEFAULT '',
    last_checked_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, venue_name, name)
);

CREATE TABLE IF NOT EXISTS edge_wifi_alerts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    node_id INTEGER NOT NULL,
    alert_kind TEXT NOT NULL,
    severity TEXT NOT NULL DEFAULT 'warning',
    summary TEXT NOT NULL,
    resolved INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_social_posts_company ON social_autopilot_posts(company_id, status, scheduled_at);
CREATE INDEX IF NOT EXISTS idx_complaints_company ON guest_complaint_register(company_id, venue_name, theme_tag);
CREATE INDEX IF NOT EXISTS idx_edge_cameras_company ON edge_cameras(company_id, venue_name);
CREATE INDEX IF NOT EXISTS idx_edge_wifi_company ON edge_wifi_nodes(company_id, venue_name);
";

//! Phase 18 canonical schema:
//! - Pro Local CCTV Alert Engine Toggles (`edge_camera_alert_rules`) & Legal Holds (`edge_camera_legal_holds`)
//! - Unified Multi-Venue & University Campus Wi-Fi RF/QoS Tuning (`edge_wifi_tuning_profiles`)
//! - Scientific & Research Lab OS (`science-lab-ops`): ELN (`sci_experiments`), `OpenIRIS` core-facility
//!   booking & Drittmittel billing (`sci_booking_usage`), German `GefStoffV` § 6 Abs. 12 Gefahrstoffkataster
//!   (`sci_chemical_lots`), Cryo/LIMS aliquots (`sci_sample_aliquots`), auto-sorted raw datasets
//!   (`sci_dataset_runs`), and extensible future lab add-on hook slots (`sci_extension_hooks`).

pub(crate) const PHASE18_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS edge_camera_alert_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    camera_id INTEGER NOT NULL,
    zone_name TEXT NOT NULL DEFAULT 'entry_perimeter',
    loitering_time_sec INTEGER NOT NULL DEFAULT 6,
    zone_inertia_frames INTEGER NOT NULL DEFAULT 3,
    tripwire_direction TEXT NOT NULL DEFAULT 'a_to_b',
    min_score_pct INTEGER NOT NULL DEFAULT 55,
    median_threshold_pct INTEGER NOT NULL DEFAULT 72,
    min_area_px INTEGER NOT NULL DEFAULT 900,
    max_area_px INTEGER NOT NULL DEFAULT 180000,
    vlm_verify_enabled INTEGER NOT NULL DEFAULT 0,
    vlm_endpoint_local TEXT NOT NULL DEFAULT 'http://127.0.0.1:11434/api/generate',
    vlm_fail_open_alert INTEGER NOT NULL DEFAULT 1,
    alert_cooldown_sec INTEGER NOT NULL DEFAULT 120,
    burst_group_window_sec INTEGER NOT NULL DEFAULT 45,
    stationary_suppress_sec INTEGER NOT NULL DEFAULT 180,
    arm_schedule_mode TEXT NOT NULL DEFAULT 'closed_hours',
    arm_grace_after_close_min INTEGER NOT NULL DEFAULT 30,
    disarm_grace_before_open_min INTEGER NOT NULL DEFAULT 20,
    fail_closed_arm_utc_hhmm TEXT NOT NULL DEFAULT '01:30',
    stream_loss_timeout_sec INTEGER NOT NULL DEFAULT 30,
    tamper_detect_enabled INTEGER NOT NULL DEFAULT 1,
    storage_wear_warn_pct INTEGER NOT NULL DEFAULT 80,
    dsgvo_purge_watchdog_enabled INTEGER NOT NULL DEFAULT 1,
    pre_capture_sec INTEGER NOT NULL DEFAULT 10,
    post_capture_sec INTEGER NOT NULL DEFAULT 20,
    severity TEXT NOT NULL DEFAULT 'suspicious',
    notify_channels_json TEXT NOT NULL DEFAULT '[]',
    enabled INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, camera_id, zone_name)
);

CREATE TABLE IF NOT EXISTS edge_camera_legal_holds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    camera_id INTEGER NOT NULL,
    incident_ref TEXT NOT NULL,
    legal_basis TEXT NOT NULL DEFAULT 'art6_1f_beweissicherung',
    clip_rel_path TEXT NOT NULL DEFAULT '',
    clip_start_utc TEXT NOT NULL DEFAULT '',
    clip_end_utc TEXT NOT NULL DEFAULT '',
    clip_sha3_256 TEXT NOT NULL,
    locked_by_email TEXT NOT NULL,
    max_hold_until TEXT NOT NULL,
    released_at TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS edge_wifi_tuning_profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    node_id INTEGER NOT NULL,
    place_kind TEXT NOT NULL DEFAULT 'restaurant',
    preset_slug TEXT NOT NULL DEFAULT 'restaurant_pos_guest',
    country_code TEXT NOT NULL DEFAULT 'DE',
    band_2g_enabled INTEGER NOT NULL DEFAULT 1,
    bw_2g_mhz INTEGER NOT NULL DEFAULT 20,
    tx_power_2g_dbm INTEGER NOT NULL DEFAULT 11,
    band_5g_enabled INTEGER NOT NULL DEFAULT 1,
    bw_5g_mhz INTEGER NOT NULL DEFAULT 40,
    dfs_enabled INTEGER NOT NULL DEFAULT 1,
    dfs_avoid_weather_ch INTEGER NOT NULL DEFAULT 1,
    tx_power_5g_dbm INTEGER NOT NULL DEFAULT 17,
    band_6g_enabled INTEGER NOT NULL DEFAULT 0,
    bw_6g_mhz INTEGER NOT NULL DEFAULT 80,
    min_rssi_assoc_dbm INTEGER NOT NULL DEFAULT -74,
    min_rssi_kick_dbm INTEGER NOT NULL DEFAULT -78,
    dot11r_ft_enabled INTEGER NOT NULL DEFAULT 1,
    dot11k_rrm_enabled INTEGER NOT NULL DEFAULT 1,
    dot11v_btm_enabled INTEGER NOT NULL DEFAULT 1,
    band_steering_mode TEXT NOT NULL DEFAULT 'prefer_5g',
    max_clients_per_radio INTEGER NOT NULL DEFAULT 50,
    sqm_enabled INTEGER NOT NULL DEFAULT 1,
    sqm_qdisc TEXT NOT NULL DEFAULT 'cake',
    sqm_diffserv TEXT NOT NULL DEFAULT 'diffserv4',
    pos_or_lab_dscp TEXT NOT NULL DEFAULT 'EF',
    instrument_vlan_id INTEGER NOT NULL DEFAULT 20,
    instrument_vlan_airgapped INTEGER NOT NULL DEFAULT 0,
    mdns_reflector_enabled INTEGER NOT NULL DEFAULT 1,
    eduroam_enabled INTEGER NOT NULL DEFAULT 0,
    eduroam_wpa3_mode TEXT NOT NULL DEFAULT 'off',
    eduroam_radsec_host TEXT NOT NULL DEFAULT '',
    desired_config_sha3 TEXT NOT NULL DEFAULT '',
    degraded_knobs_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, node_id)
);

CREATE TABLE IF NOT EXISTS sci_experiments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    eln_code TEXT NOT NULL,
    title TEXT NOT NULL,
    project_ref TEXT NOT NULL DEFAULT '',
    author_orcid TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'draft',
    body_markdown TEXT NOT NULL DEFAULT '',
    linked_sample_ids_json TEXT NOT NULL DEFAULT '[]',
    linked_run_ids_json TEXT NOT NULL DEFAULT '[]',
    content_sha3_256 TEXT NOT NULL DEFAULT '',
    signed_at TEXT NOT NULL DEFAULT '',
    witness_email TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, eln_code)
);

CREATE TABLE IF NOT EXISTS sci_booking_usage (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    instrument_ref TEXT NOT NULL,
    place_name TEXT NOT NULL DEFAULT '',
    user_email TEXT NOT NULL,
    grant_ref TEXT NOT NULL,
    safety_briefing_ok INTEGER NOT NULL DEFAULT 0,
    booking_mode TEXT NOT NULL DEFAULT 'unassisted',
    slot_start_utc TEXT NOT NULL,
    slot_end_utc TEXT NOT NULL,
    billable_minutes INTEGER NOT NULL DEFAULT 60,
    rate_cents_per_hr INTEGER NOT NULL DEFAULT 4500,
    total_cents INTEGER NOT NULL DEFAULT 4500,
    status TEXT NOT NULL DEFAULT 'booked',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sci_chemical_lots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    substance_name TEXT NOT NULL,
    cas_number TEXT NOT NULL DEFAULT '',
    ghs_pictograms_json TEXT NOT NULL DEFAULT '[]',
    h_statements_json TEXT NOT NULL DEFAULT '[]',
    signal_word TEXT NOT NULL DEFAULT 'warning',
    cmr_category TEXT NOT NULL DEFAULT 'none',
    wgk_class TEXT NOT NULL DEFAULT '1',
    trgs510_storage_class TEXT NOT NULL DEFAULT '10-13',
    quantity_value TEXT NOT NULL DEFAULT '1',
    quantity_unit TEXT NOT NULL DEFAULT 'L',
    quantity_band TEXT NOT NULL DEFAULT '<1kg',
    work_area TEXT NOT NULL DEFAULT 'Lab-101',
    sds_document_ref TEXT NOT NULL DEFAULT '',
    expires_at TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'in_stock',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sci_sample_aliquots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    sample_uid TEXT NOT NULL,
    sample_kind TEXT NOT NULL DEFAULT 'tissue',
    project_ref TEXT NOT NULL DEFAULT '',
    biosafety_level TEXT NOT NULL DEFAULT 'S1',
    freezer_id TEXT NOT NULL DEFAULT 'ULT-80A',
    box_id TEXT NOT NULL DEFAULT 'BOX-01',
    grid_coord TEXT NOT NULL DEFAULT 'A01',
    storage_temp_c INTEGER NOT NULL DEFAULT -80,
    custodian_email TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'stored',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, sample_uid)
);

CREATE TABLE IF NOT EXISTS sci_dataset_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    run_uid TEXT NOT NULL,
    grant_ref TEXT NOT NULL DEFAULT '',
    project_slug TEXT NOT NULL DEFAULT '',
    instrument_ref TEXT NOT NULL,
    sample_uid TEXT NOT NULL DEFAULT 'UNASSIGNED',
    source_format TEXT NOT NULL,
    original_filename TEXT NOT NULL,
    canonical_rel_path TEXT NOT NULL,
    derived_zarr_path TEXT NOT NULL DEFAULT '',
    size_bytes INTEGER NOT NULL DEFAULT 0,
    sha3_256_manifest TEXT NOT NULL,
    dims_tczyx_json TEXT NOT NULL DEFAULT '{}',
    voxel_size_um_json TEXT NOT NULL DEFAULT '{}',
    ingest_state TEXT NOT NULL DEFAULT 'sorted',
    quarantine_reason TEXT NOT NULL DEFAULT '',
    retention_until TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, run_uid)
);

CREATE TABLE IF NOT EXISTS sci_extension_hooks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    display_name TEXT NOT NULL,
    place_scope TEXT NOT NULL DEFAULT 'all',
    hook_point TEXT NOT NULL,
    cartridge_slug TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    config_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);

CREATE INDEX IF NOT EXISTS idx_sci_runs_company ON sci_dataset_runs(company_id, ingest_state, created_at);
CREATE INDEX IF NOT EXISTS idx_sci_chem_area ON sci_chemical_lots(company_id, work_area);
CREATE INDEX IF NOT EXISTS idx_edge_alerts_cam ON edge_camera_alert_rules(company_id, camera_id);
";

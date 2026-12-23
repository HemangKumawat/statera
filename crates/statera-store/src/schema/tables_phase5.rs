//! Schema Migration v6: Phase 5 Extensibility (`statera.extension/1`), Declarative Views,
//! Ring-2 `fleet` & `repairs` Cartridges, `Pons` Tier-2/3 Sidecar Registry, & WASM Plugins.

pub(crate) const PHASE5_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS custom_objects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    namespace_prefix TEXT NOT NULL,
    model_name TEXT NOT NULL,
    label TEXT NOT NULL,
    fields_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, model_name)
);

CREATE TABLE IF NOT EXISTS custom_object_records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    model_name TEXT NOT NULL,
    data_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS declarative_views (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    model_name TEXT NOT NULL,
    view_kind TEXT NOT NULL,
    spec_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, model_name, view_kind)
);

CREATE TABLE IF NOT EXISTS wasm_plugins (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    plugin_id TEXT NOT NULL,
    namespace_prefix TEXT NOT NULL,
    caps_json TEXT NOT NULL,
    fuel_limit INTEGER NOT NULL,
    wasm_sha3_hex TEXT NOT NULL,
    signature_hex TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'admitted',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, plugin_id)
);

CREATE TABLE IF NOT EXISTS fleet_vehicles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    plate TEXT NOT NULL,
    model_name TEXT NOT NULL,
    odometer_km INTEGER NOT NULL DEFAULT 0,
    driver_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, plate)
);

CREATE TABLE IF NOT EXISTS repair_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    order_ref TEXT NOT NULL,
    asset_name TEXT NOT NULL,
    issue_summary TEXT NOT NULL,
    parts_cost_minor INTEGER NOT NULL DEFAULT 0,
    labor_cost_minor INTEGER NOT NULL DEFAULT 0,
    under_warranty INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'draft',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, order_ref)
);

CREATE TABLE IF NOT EXISTS pons_sidecars (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    addon_name TEXT NOT NULL,
    tier TEXT NOT NULL,
    json2_token_prefix TEXT NOT NULL,
    webhook_source TEXT NOT NULL,
    allowed_models_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, addon_name)
);

CREATE TABLE IF NOT EXISTS company_modules (
    company_id INTEGER NOT NULL,
    module_id TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(company_id, module_id)
);

CREATE TABLE IF NOT EXISTS installed_cartridges (
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    provides_model TEXT NOT NULL DEFAULT '',
    manifest_sha3_hex TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'installed',
    installed_at TEXT NOT NULL,
    PRIMARY KEY(company_id, slug)
);

CREATE TABLE IF NOT EXISTS installed_cartridge_models (
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    model_name TEXT NOT NULL,
    PRIMARY KEY(company_id, slug, model_name)
);

CREATE TABLE IF NOT EXISTS pos_void_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    table_id INTEGER NOT NULL,
    table_label TEXT NOT NULL,
    item_name TEXT NOT NULL,
    qty INTEGER NOT NULL,
    amount_minor INTEGER NOT NULL,
    seat_no INTEGER,
    reason_code TEXT NOT NULL,
    reason_text TEXT NOT NULL,
    actor_email TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS installed_bank_drivers (
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    source_kind TEXT NOT NULL DEFAULT 'bundled',
    source_url TEXT NOT NULL DEFAULT '',
    manifest_json TEXT NOT NULL,
    manifest_sha3_hex TEXT NOT NULL,
    sig_verified INTEGER NOT NULL DEFAULT 0,
    installed_at TEXT NOT NULL,
    PRIMARY KEY(company_id, slug)
);

CREATE TABLE IF NOT EXISTS installed_service_connectors (
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    category TEXT NOT NULL,
    source_kind TEXT NOT NULL DEFAULT 'bundled',
    source_url TEXT NOT NULL DEFAULT '',
    manifest_json TEXT NOT NULL,
    config_public_json TEXT NOT NULL DEFAULT '{}',
    has_secret INTEGER NOT NULL DEFAULT 0,
    is_active_default INTEGER NOT NULL DEFAULT 0,
    sig_verified INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(company_id, slug)
);

CREATE TABLE IF NOT EXISTS agent_notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    kind TEXT NOT NULL DEFAULT 'fix',
    area TEXT NOT NULL DEFAULT 'general',
    title TEXT NOT NULL,
    body_md TEXT NOT NULL,
    severity TEXT NOT NULL DEFAULT 'normal',
    status TEXT NOT NULL DEFAULT 'open',
    author TEXT NOT NULL DEFAULT 'owner',
    resolved_commit TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tenant_learned_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    rule_kind TEXT NOT NULL,
    match_pattern TEXT NOT NULL,
    target_value TEXT NOT NULL,
    niche_note TEXT NOT NULL DEFAULT '',
    assurance_band TEXT NOT NULL DEFAULT 'prompt',
    times_applied INTEGER NOT NULL DEFAULT 0,
    quarantined INTEGER NOT NULL DEFAULT 0,
    quarantine_reason TEXT NOT NULL DEFAULT '',
    created_by TEXT NOT NULL DEFAULT 'owner',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tax_filings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    filing_kind TEXT NOT NULL,
    period_label TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'awaiting_confirm',
    tax_due_minor INTEGER NOT NULL DEFAULT 0,
    xml_payload TEXT NOT NULL,
    xml_sha3_hex TEXT NOT NULL,
    transfer_ticket TEXT NOT NULL DEFAULT '',
    eric_mode TEXT NOT NULL DEFAULT 'mein_elster_xml',
    prepared_by TEXT NOT NULL DEFAULT 'owner',
    created_at TEXT NOT NULL,
    submitted_at TEXT NOT NULL DEFAULT ''
);
";

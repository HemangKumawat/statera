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
";

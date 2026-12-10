//! Canonical schema v9: Native Delivery Aggregators (`Lieferando`, `Wolt`, `Uber Eats`,
//! `Glovo`, `Bolt Food`, `Deliveroo`, `DoorDash`, and `Direct €0 Webshop`).

pub(crate) const DELIVERY_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS delivery_channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    display_name TEXT NOT NULL,
    venue_name TEXT NOT NULL,
    external_store_id TEXT NOT NULL,
    webhook_secret TEXT NOT NULL,
    api_base_url TEXT NOT NULL DEFAULT '',
    api_key_ref TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    auto_accept INTEGER NOT NULL DEFAULT 0,
    default_prep_mins INTEGER NOT NULL DEFAULT 25,
    commission_bps INTEGER NOT NULL DEFAULT 0,
    commission_tax_regime TEXT NOT NULL DEFAULT 'direct_zero',
    menu_markup_bps INTEGER NOT NULL DEFAULT 0,
    clearing_account_code TEXT NOT NULL DEFAULT '1360',
    paused_until_unix INTEGER NOT NULL DEFAULT 0,
    pause_reason TEXT NOT NULL DEFAULT '',
    last_menu_sync_at TEXT NOT NULL DEFAULT '',
    last_webhook_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, platform, venue_name)
);

CREATE TABLE IF NOT EXISTS delivery_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    venue_name TEXT NOT NULL,
    external_order_id TEXT NOT NULL,
    display_code TEXT NOT NULL,
    fulfillment_type TEXT NOT NULL DEFAULT 'platform_courier',
    status TEXT NOT NULL DEFAULT 'incoming',
    customer_name TEXT NOT NULL,
    customer_phone TEXT NOT NULL DEFAULT '',
    delivery_address TEXT NOT NULL DEFAULT '',
    courier_pin TEXT NOT NULL DEFAULT '',
    cutlery_requested INTEGER NOT NULL DEFAULT 0,
    allergy_note TEXT NOT NULL DEFAULT '',
    items_json TEXT NOT NULL,
    food_7pct_minor INTEGER NOT NULL DEFAULT 0,
    drinks_19pct_minor INTEGER NOT NULL DEFAULT 0,
    delivery_fee_minor INTEGER NOT NULL DEFAULT 0,
    tip_minor INTEGER NOT NULL DEFAULT 0,
    deposit_pfand_minor INTEGER NOT NULL DEFAULT 0,
    gross_total_minor INTEGER NOT NULL DEFAULT 0,
    commission_minor INTEGER NOT NULL DEFAULT 0,
    commission_vat_minor INTEGER NOT NULL DEFAULT 0,
    reverse_charge_13b INTEGER NOT NULL DEFAULT 0,
    net_payout_minor INTEGER NOT NULL DEFAULT 0,
    payment_status TEXT NOT NULL DEFAULT 'prepaid_platform',
    prep_mins INTEGER NOT NULL DEFAULT 25,
    promised_at TEXT NOT NULL DEFAULT '',
    kds_ticket_id INTEGER,
    tse_receipt_id INTEGER,
    settlement_batch_id INTEGER,
    raw_payload_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, platform, external_order_id)
);

CREATE TABLE IF NOT EXISTS delivery_sync_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    action TEXT NOT NULL,
    target_url TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS delivery_settlements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    platform TEXT NOT NULL,
    clearing_account_code TEXT NOT NULL,
    period_from TEXT NOT NULL,
    period_to TEXT NOT NULL,
    order_count INTEGER NOT NULL,
    gross_total_minor INTEGER NOT NULL,
    commission_total_minor INTEGER NOT NULL,
    commission_vat_minor INTEGER NOT NULL,
    adjustments_minor INTEGER NOT NULL DEFAULT 0,
    expected_net_minor INTEGER NOT NULL,
    bank_payout_minor INTEGER NOT NULL,
    reconciled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_delivery_orders_company_status
    ON delivery_orders (company_id, status, id DESC);
CREATE INDEX IF NOT EXISTS idx_delivery_outbox_company
    ON delivery_sync_outbox (company_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_delivery_channels_lookup
    ON delivery_channels (platform, external_store_id);
";

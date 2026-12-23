//! Phase 24: Online Gutschein Shop, Branded PDF Vouchers, Hospitality No-Show Card Guarantees,
//! and Automatic Reservation Lifecycle Messages Schema.

pub(super) const PHASE24_GUTSCHEIN_REVENUE_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS voucher_products (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    venue_name TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT 'value_mehrzweck',
    price_minor INTEGER NOT NULL DEFAULT 5000,
    min_custom_minor INTEGER NOT NULL DEFAULT 1500,
    max_custom_minor INTEGER NOT NULL DEFAULT 50000,
    allow_custom_amount INTEGER NOT NULL DEFAULT 0,
    featured INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, slug)
);
CREATE INDEX IF NOT EXISTS idx_voucher_products_comp ON voucher_products(company_id, active);

CREATE TABLE IF NOT EXISTS voucher_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    order_ref TEXT NOT NULL UNIQUE,
    product_id INTEGER,
    product_title TEXT NOT NULL DEFAULT 'Wertgutschein',
    voucher_kind TEXT NOT NULL DEFAULT 'value_mehrzweck',
    amount_minor INTEGER NOT NULL,
    buyer_name TEXT NOT NULL,
    buyer_email TEXT NOT NULL,
    recipient_name TEXT NOT NULL,
    recipient_email TEXT NOT NULL DEFAULT '',
    greeting_message TEXT NOT NULL DEFAULT '',
    send_at_date TEXT NOT NULL DEFAULT '',
    provider TEXT NOT NULL DEFAULT 'sandbox',
    provider_session_id TEXT NOT NULL DEFAULT '',
    checkout_url TEXT NOT NULL DEFAULT '',
    payment_status TEXT NOT NULL DEFAULT 'pending_payment',
    voucher_code TEXT NOT NULL DEFAULT '',
    expires_on TEXT NOT NULL DEFAULT '',
    gl_move_id INTEGER,
    receipt_outbox_id INTEGER,
    stripe_payment_intent_id TEXT NOT NULL DEFAULT '',
    stripe_charge_id TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    fulfilled_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_voucher_orders_comp ON voucher_orders(company_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_voucher_orders_code ON voucher_orders(voucher_code);

CREATE TABLE IF NOT EXISTS reservation_guarantees (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    reservation_id INTEGER NOT NULL UNIQUE,
    provider TEXT NOT NULL DEFAULT 'sandbox',
    setup_session_id TEXT NOT NULL DEFAULT '',
    payment_method_ref TEXT NOT NULL DEFAULT '',
    checkout_url TEXT NOT NULL DEFAULT '',
    authorized_minor INTEGER NOT NULL DEFAULT 0,
    free_cancel_hours INTEGER NOT NULL DEFAULT 2,
    status TEXT NOT NULL DEFAULT 'pending_card',
    captured_minor INTEGER NOT NULL DEFAULT 0,
    gl_move_id INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_res_guarantees_comp ON reservation_guarantees(company_id, reservation_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_res_guarantees_uniq_psp_ref
    ON reservation_guarantees(company_id, payment_method_ref)
    WHERE status = 'captured' AND payment_method_ref != '';
CREATE UNIQUE INDEX IF NOT EXISTS idx_res_guarantees_uniq_gl_move
    ON reservation_guarantees(company_id, gl_move_id)
    WHERE gl_move_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS reservation_lifecycle_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    reservation_id INTEGER NOT NULL,
    step_kind TEXT NOT NULL,
    channel TEXT NOT NULL DEFAULT 'email',
    outbox_id INTEGER,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, reservation_id, step_kind)
);
";

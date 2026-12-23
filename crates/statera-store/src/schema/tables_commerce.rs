//! Operational commerce, POS, hospitality, and gift voucher tables.

pub(super) const COMMERCE_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS products (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    sku TEXT NOT NULL,
    barcode_gs1 TEXT NOT NULL DEFAULT '',
    name TEXT NOT NULL,
    unit_price_minor INTEGER NOT NULL CHECK (unit_price_minor >= 0),
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    standard_cost_minor INTEGER NOT NULL DEFAULT 0,
    source_model TEXT,
    source_id TEXT,
    UNIQUE(company_id, sku)
);

CREATE TABLE IF NOT EXISTS sales_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    reference TEXT NOT NULL,
    buyer_name TEXT NOT NULL,
    buyer_email TEXT NOT NULL DEFAULT '',
    buyer_vat TEXT NOT NULL DEFAULT '',
    product_id INTEGER NOT NULL,
    qty INTEGER NOT NULL CHECK (qty > 0),
    unit_net_minor INTEGER NOT NULL CHECK (unit_net_minor >= 0),
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    gross_total_minor INTEGER NOT NULL,
    state TEXT NOT NULL,
    delivered INTEGER NOT NULL DEFAULT 0,
    invoiced INTEGER NOT NULL DEFAULT 0,
    invoice_move_id INTEGER,
    source_model TEXT,
    source_id TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, reference)
);

CREATE TABLE IF NOT EXISTS order_lines (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id INTEGER NOT NULL REFERENCES sales_orders(id),
    description TEXT NOT NULL,
    qty INTEGER NOT NULL DEFAULT 1,
    unit_net_minor INTEGER NOT NULL DEFAULT 0,
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    discount_bps INTEGER NOT NULL DEFAULT 0,
    line_net_minor INTEGER NOT NULL DEFAULT 0,
    line_gross_minor INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS vendor_bills (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    reference TEXT NOT NULL,
    supplier_name TEXT NOT NULL,
    venue_name TEXT NOT NULL DEFAULT '',
    bill_date TEXT NOT NULL,
    due_date TEXT NOT NULL DEFAULT '',
    net_minor INTEGER NOT NULL DEFAULT 0,
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    gross_minor INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'draft',
    doc_vault_id INTEGER,
    move_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS purchase_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    reference TEXT NOT NULL,
    supplier_name TEXT NOT NULL,
    product_sku TEXT NOT NULL,
    product_name TEXT NOT NULL,
    qty INTEGER NOT NULL CHECK (qty > 0),
    unit_cost_minor INTEGER NOT NULL DEFAULT 0,
    total_minor INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'ordered',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS subscription_contracts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    customer_name TEXT NOT NULL,
    plan_name TEXT NOT NULL,
    product_kind TEXT NOT NULL,
    recurring_minor INTEGER NOT NULL CHECK (recurring_minor > 0),
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    active INTEGER NOT NULL DEFAULT 1,
    collection_lock TEXT NOT NULL DEFAULT 'clear',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS subscription_invoices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    contract_id INTEGER NOT NULL REFERENCES subscription_contracts(id),
    period_id INTEGER NOT NULL,
    gross_minor INTEGER NOT NULL,
    move_id INTEGER,
    created_at TEXT NOT NULL,
    UNIQUE (company_id, contract_id, period_id)
);

CREATE TABLE IF NOT EXISTS pos_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    state TEXT NOT NULL,
    opening_cash_minor INTEGER NOT NULL CHECK (opening_cash_minor >= 0),
    cash_sales_minor INTEGER NOT NULL DEFAULT 0,
    card_sales_minor INTEGER NOT NULL DEFAULT 0,
    z_report_posted INTEGER NOT NULL DEFAULT 0,
    z_report_move_id INTEGER,
    opened_at TEXT NOT NULL,
    closed_at TEXT
);

CREATE TABLE IF NOT EXISTS pos_receipts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES pos_sessions(id),
    idempotency_key TEXT NOT NULL UNIQUE,
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    method TEXT NOT NULL,
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    is_tip INTEGER NOT NULL DEFAULT 0,
    tse_provider TEXT NOT NULL,
    tse_serial TEXT NOT NULL,
    tse_tx_number INTEGER NOT NULL,
    tse_sig_counter INTEGER NOT NULL,
    tse_sig_value TEXT NOT NULL,
    certified_bsi INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_update_pos_receipts
BEFORE UPDATE ON pos_receipts
BEGIN
    SELECT RAISE(ABORT, 'GoBD violation: pos_receipts rows are immutable');
END;
CREATE TRIGGER IF NOT EXISTS trg_gobd_no_delete_pos_receipts
BEFORE DELETE ON pos_receipts
BEGIN
    SELECT RAISE(ABORT, 'GoBD violation: pos_receipts rows cannot be deleted');
END;

CREATE TABLE IF NOT EXISTS pos_receipt_cancellations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    session_id INTEGER NOT NULL REFERENCES pos_sessions(id),
    orig_receipt_id INTEGER NOT NULL UNIQUE REFERENCES pos_receipts(id),
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    method TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pos_tables (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    floor_name TEXT NOT NULL,
    table_number INTEGER NOT NULL,
    label TEXT NOT NULL,
    seats INTEGER NOT NULL DEFAULT 4,
    x_pct INTEGER NOT NULL DEFAULT 20,
    y_pct INTEGER NOT NULL DEFAULT 20,
    shape TEXT NOT NULL DEFAULT 'rect',
    status TEXT NOT NULL DEFAULT 'free',
    UNIQUE(company_id, venue_name, floor_name, table_number)
);

CREATE TABLE IF NOT EXISTS pos_table_checks (
    table_id INTEGER PRIMARY KEY REFERENCES pos_tables(id),
    company_id INTEGER NOT NULL,
    guest_count INTEGER NOT NULL DEFAULT 2,
    note TEXT NOT NULL DEFAULT '',
    items_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pos_kitchen_tickets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    table_id INTEGER NOT NULL,
    table_label TEXT NOT NULL,
    venue_name TEXT NOT NULL,
    course TEXT NOT NULL DEFAULT 'Hauptgang',
    items_json TEXT NOT NULL DEFAULT '[]',
    notes TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'new',
    guest_count INTEGER NOT NULL DEFAULT 0,
    fired_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pos_table_reservations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    table_id INTEGER NOT NULL REFERENCES pos_tables(id),
    venue_name TEXT NOT NULL,
    table_label TEXT NOT NULL,
    guest_name TEXT NOT NULL,
    guest_email TEXT NOT NULL DEFAULT '',
    guest_phone TEXT NOT NULL DEFAULT '',
    party_size INTEGER NOT NULL DEFAULT 2,
    res_date TEXT NOT NULL,
    start_time TEXT NOT NULL,
    end_time TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'booked',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_pos_table_res_lookup
    ON pos_table_reservations(company_id, table_id, res_date, status);

CREATE TABLE IF NOT EXISTS hospitality_venues (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    room_name TEXT NOT NULL,
    capacity_seated INTEGER NOT NULL DEFAULT 0,
    capacity_standing INTEGER NOT NULL DEFAULT 0,
    notes TEXT NOT NULL DEFAULT '',
    UNIQUE(company_id, venue_name, room_name)
);

CREATE TABLE IF NOT EXISTS hospitality_menu_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    category TEXT NOT NULL,
    name TEXT NOT NULL,
    price_minor INTEGER NOT NULL CHECK (price_minor >= 0),
    dining_mode TEXT NOT NULL,
    vat_bps INTEGER NOT NULL,
    allergens TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS gift_vouchers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    code TEXT NOT NULL,
    recipient_name TEXT NOT NULL,
    initial_minor INTEGER NOT NULL CHECK (initial_minor > 0),
    balance_minor INTEGER NOT NULL CHECK (balance_minor >= 0),
    issue_move_id INTEGER,
    voucher_kind TEXT NOT NULL DEFAULT 'multi_purpose',
    vat_rate_bps INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, code)
);
";

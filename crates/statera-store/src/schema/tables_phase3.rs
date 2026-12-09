//! Schema Migration v4: Phase 3 Complete Odoo 19/20 Enterprise Parity (`O1–O8`).
//! Covers Group Consolidation (`HGB § 290/§ 311`), Cash-Basis VAT, FX Revaluation,
//! Bank Reconcile Models, Down Payments, Budgets, Multi-Step Approvals, 3-Level Dunning,
//! ARAP/PRAP Deferrals, Promotions, Multi-Warehouse/Bin WMS, AVCO/FIFO/Standard Valuation,
//! 3-Way Match, Recipes/BoM/Work Orders, HACCP, Maintenance, Edge POS Offline Delta Sync,
//! Field Service Worksheets, Helpdesk SLA, Staff Kiosk Timeclock (`ArbZG`/`MiLoG`/LODAS),
//! Expenses, and Leave/eAU.

pub(crate) const PHASE3_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS entity_consolidation_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_company_id INTEGER NOT NULL,
    child_company_id INTEGER NOT NULL,
    voting_share_bps INTEGER NOT NULL,
    has_control_agreement INTEGER NOT NULL DEFAULT 0,
    hgb_relation TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(parent_company_id, child_company_id)
);

CREATE TABLE IF NOT EXISTS intercompany_eliminations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    group_run_ref TEXT NOT NULL,
    parent_company_id INTEGER NOT NULL,
    seller_company_id INTEGER NOT NULL,
    buyer_company_id INTEGER NOT NULL,
    amount_minor INTEGER NOT NULL,
    status TEXT NOT NULL,
    move_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cash_basis_vat_invoices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    invoice_ref TEXT NOT NULL,
    invoice_move_id INTEGER NOT NULL,
    vat_rate_bps INTEGER NOT NULL,
    gross_minor INTEGER NOT NULL,
    total_vat_minor INTEGER NOT NULL,
    paid_minor INTEGER NOT NULL DEFAULT 0,
    released_vat_minor INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, invoice_ref)
);

CREATE TABLE IF NOT EXISTS fx_open_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    ref_code TEXT NOT NULL,
    currency TEXT NOT NULL,
    foreign_minor INTEGER NOT NULL,
    booking_rate_micro INTEGER NOT NULL,
    closing_rate_micro INTEGER NOT NULL,
    home_booked_minor INTEGER NOT NULL,
    home_closing_minor INTEGER NOT NULL,
    last_reval_move_id INTEGER,
    reversed_move_id INTEGER,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, ref_code)
);

CREATE TABLE IF NOT EXISTS bank_reconcile_models (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    match_pattern TEXT NOT NULL,
    skonto_bps INTEGER NOT NULL DEFAULT 0,
    tolerance_minor INTEGER NOT NULL DEFAULT 0,
    writeoff_account_id INTEGER NOT NULL DEFAULT 4970,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS payment_terms (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    installments_json TEXT NOT NULL,
    skonto_days INTEGER NOT NULL DEFAULT 0,
    skonto_bps INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS down_payments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    order_ref TEXT NOT NULL,
    pct_bps INTEGER NOT NULL,
    amount_minor INTEGER NOT NULL,
    move_id INTEGER NOT NULL,
    settled_by_move_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS budgets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    period_key TEXT NOT NULL,
    account_id INTEGER NOT NULL,
    planned_minor INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, period_key, account_id)
);

CREATE TABLE IF NOT EXISTS approval_chains (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    doc_type TEXT NOT NULL,
    doc_ref TEXT NOT NULL,
    required_steps INTEGER NOT NULL,
    current_step INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'pending',
    approvers_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, doc_type, doc_ref)
);

CREATE TABLE IF NOT EXISTS dunning_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    invoice_ref TEXT NOT NULL,
    level INTEGER NOT NULL,
    fee_minor INTEGER NOT NULL,
    move_id INTEGER,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, invoice_ref, level)
);

CREATE TABLE IF NOT EXISTS deferral_schedules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    ref_code TEXT NOT NULL,
    kind TEXT NOT NULL,
    total_minor INTEGER NOT NULL,
    periods INTEGER NOT NULL,
    posted_periods INTEGER NOT NULL DEFAULT 0,
    source_account_id INTEGER NOT NULL,
    target_account_id INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, ref_code)
);

CREATE TABLE IF NOT EXISTS promotions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    code TEXT NOT NULL,
    discount_bps INTEGER NOT NULL DEFAULT 0,
    flat_minor INTEGER NOT NULL DEFAULT 0,
    min_order_minor INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1,
    uses_count INTEGER NOT NULL DEFAULT 0,
    max_uses INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, code)
);

CREATE TABLE IF NOT EXISTS warehouses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, code)
);

CREATE TABLE IF NOT EXISTS stock_bins (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    warehouse_id INTEGER NOT NULL,
    bin_code TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(warehouse_id, bin_code)
);

CREATE TABLE IF NOT EXISTS stock_lots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    product_id INTEGER NOT NULL,
    bin_id INTEGER,
    lot_number TEXT NOT NULL,
    serial_number TEXT NOT NULL DEFAULT '',
    expiry_date TEXT NOT NULL DEFAULT '9999-12-31',
    qty_remaining INTEGER NOT NULL DEFAULT 0,
    quality_hold INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(company_id, product_id, lot_number, serial_number)
);

CREATE TABLE IF NOT EXISTS avco_pools (
    company_id INTEGER NOT NULL,
    product_id INTEGER NOT NULL,
    costing_method TEXT NOT NULL DEFAULT 'avco',
    qty INTEGER NOT NULL DEFAULT 0,
    total_val_minor INTEGER NOT NULL DEFAULT 0,
    standard_cost_minor INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(company_id, product_id)
);

CREATE TABLE IF NOT EXISTS purchase_three_way (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    po_ref TEXT NOT NULL,
    vendor_name TEXT NOT NULL,
    ordered_qty INTEGER NOT NULL,
    received_qty INTEGER NOT NULL DEFAULT 0,
    billed_qty INTEGER NOT NULL DEFAULT 0,
    unit_price_minor INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'ordered',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, po_ref)
);

CREATE TABLE IF NOT EXISTS recipes_bom (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    finished_product_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    yield_qty INTEGER NOT NULL DEFAULT 1,
    selling_price_minor INTEGER NOT NULL DEFAULT 0,
    components_json TEXT NOT NULL DEFAULT '[]',
    byproduct_share_bps INTEGER NOT NULL DEFAULT 0,
    routing_json TEXT NOT NULL DEFAULT '[]',
    subcontract_vendor TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE TABLE IF NOT EXISTS work_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    recipe_id INTEGER NOT NULL,
    target_qty INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'planned',
    actual_cost_minor INTEGER NOT NULL DEFAULT 0,
    byproduct_cost_minor INTEGER NOT NULL DEFAULT 0,
    gl_move_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS haccp_checks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    venue_name TEXT NOT NULL,
    checkpoint TEXT NOT NULL,
    temp_decideg_c INTEGER NOT NULL,
    min_decideg_c INTEGER NOT NULL,
    max_decideg_c INTEGER NOT NULL,
    passed INTEGER NOT NULL,
    recorded_by TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS maintenance_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    asset_name TEXT NOT NULL,
    kind TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'scheduled',
    scheduled_date TEXT NOT NULL,
    completed_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS edge_pos_sync_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    kasse_client_id TEXT NOT NULL,
    local_receipt_uid TEXT NOT NULL,
    tse_counter INTEGER NOT NULL,
    net_minor INTEGER NOT NULL,
    vat_minor INTEGER NOT NULL,
    tip_minor INTEGER NOT NULL DEFAULT 0,
    change_minor INTEGER NOT NULL DEFAULT 0,
    voucher_minor INTEGER NOT NULL DEFAULT 0,
    promo_discount_minor INTEGER NOT NULL DEFAULT 0,
    payment_method TEXT NOT NULL,
    signature_hex TEXT NOT NULL,
    gl_move_id INTEGER NOT NULL,
    synced_at TEXT NOT NULL,
    UNIQUE(company_id, local_receipt_uid)
);

CREATE TABLE IF NOT EXISTS field_worksheets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    project_name TEXT NOT NULL,
    customer_name TEXT NOT NULL,
    technician TEXT NOT NULL,
    hours_minutes INTEGER NOT NULL,
    hourly_rate_minor INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft',
    invoice_move_id INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS helpdesk_tickets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    subject TEXT NOT NULL,
    priority TEXT NOT NULL DEFAULT 'normal',
    sla_target_mins INTEGER NOT NULL,
    elapsed_mins INTEGER NOT NULL DEFAULT 0,
    paused INTEGER NOT NULL DEFAULT 0,
    breached INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'open',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS payroll_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    minijob_cap_minor INTEGER NOT NULL DEFAULT 60300,
    warn_margin_minor INTEGER NOT NULL DEFAULT 5000,
    night_surcharge_bps INTEGER NOT NULL DEFAULT 2500,
    sunday_surcharge_bps INTEGER NOT NULL DEFAULT 5000,
    holiday_surcharge_bps INTEGER NOT NULL DEFAULT 12500,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS staff_workers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    full_name TEXT NOT NULL,
    pin_sha3_hex TEXT NOT NULL,
    minijob_flag INTEGER NOT NULL DEFAULT 0,
    hourly_rate_minor INTEGER NOT NULL,
    tax_class TEXT NOT NULL DEFAULT 'I',
    personal_nr TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS staff_time_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    worker_id INTEGER NOT NULL,
    work_date TEXT NOT NULL,
    month_key TEXT NOT NULL,
    net_work_mins INTEGER NOT NULL,
    break_mins INTEGER NOT NULL,
    rest_since_prior_mins INTEGER NOT NULL,
    night_mins INTEGER NOT NULL DEFAULT 0,
    sunday_mins INTEGER NOT NULL DEFAULT 0,
    holiday_mins INTEGER NOT NULL DEFAULT 0,
    hospitality_exception INTEGER NOT NULL DEFAULT 0,
    days_lag_to_record INTEGER NOT NULL DEFAULT 0,
    arbzg_verdict TEXT NOT NULL,
    gross_minor INTEGER NOT NULL,
    tax_free_surcharge_minor INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS staff_leave_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    worker_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    start_date TEXT NOT NULL,
    end_date TEXT NOT NULL,
    eau_ref TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'approved',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS expense_claims (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    employee_name TEXT NOT NULL,
    description TEXT NOT NULL,
    net_minor INTEGER NOT NULL,
    vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
    status TEXT NOT NULL DEFAULT 'submitted',
    gl_move_id INTEGER,
    created_at TEXT NOT NULL
);
";

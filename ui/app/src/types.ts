export type AppRoute =
  | 'overview'
  | 'inbox'
  | 'pipeline'
  | 'banquet'
  | 'documents'
  | 'accounting'
  | 'pos'
  | 'inventory'
  | 'projects'
  | 'contacts'
  | 'sign'
  | 'marketing'
  | 'team'
  | 'trust';

export type ThemeMode = 'chalk' | 'obsidian';
export type UxMode = 'simple' | 'pro';
export type RoleKey = 'owner' | 'manager' | 'waiter_pos' | 'accountant_readonly';

export interface CompanyInfo {
  id: number;
  name: string;
  country: string;
  iban: string;
  bic: string;
}

export interface TransportsStatus {
  mode: string;
  smtp_configured: boolean;
  openwa_configured: boolean;
}

export interface VerificationReport {
  ok: boolean;
  company_count: number;
  posted_moves_checked: number;
  total_debit_minor: number;
  total_credit_minor: number;
  audit_entries_verified: number;
  stock_quants_checked: number;
  pqc_admitted: boolean;
  issues: string[];
}

export interface VenueSpace {
  id: number;
  venue_name: string;
  room_name: string;
  capacity_seated: number;
  capacity_standing: number;
  notes: string;
}

export interface MenuItem {
  id: number;
  venue_name: string;
  category: string;
  name: string;
  price_minor: number;
  dining_mode: string;
  vat_bps: number;
  allergens: string;
}

export interface ContactAttribution {
  first_source?: string;
  first_campaign?: string;
  last_source?: string;
  last_campaign?: string;
  gclid?: string;
  fbclid?: string;
}

export interface Contact {
  id: number;
  name: string;
  email_lower: string;
  phone_e164: string;
  global_dnd: boolean;
  email_dnd: string;
  sms_dnd: string;
  whatsapp_dnd: string;
  tags: string[];
  source_utm: string;
  lead_score: number;
  segment: string;
  company_name: string;
  preferred_venue: string;
  notes: string;
  attribution?: ContactAttribution | null;
}

export interface Opportunity {
  id: number;
  contact_id: number;
  pipeline_name: string;
  stage_name: string;
  title: string;
  monetary_value_minor: number;
  status: 'open' | 'won' | 'lost' | string;
  converted_order_id?: number | null;
  expected_close?: string;
  lost_reason?: string;
}

export interface InboxMessage {
  id: number;
  contact_id: number;
  channel: string;
  direction: string;
  message_type: string;
  body: string;
  external_ref: string;
  created_at: string;
}

export interface InboxSnippet {
  id: number;
  title: string;
  channel: string;
  body: string;
}

export interface BanquetBooking {
  id: number;
  venue_name: string;
  room_name: string;
  title: string;
  contact_id?: number | null;
  opportunity_id?: number | null;
  contact_name: string;
  event_type: string;
  guests: number;
  occ_from: string;
  occ_until: string;
  event_start: string;
  event_end: string;
  state: 'anfrage' | 'option' | 'bestaetigt' | 'storniert';
  notes: string;
  created_at: string;
}

export interface SalesOrder {
  id: number;
  reference: string;
  buyer_name: string;
  buyer_vat: string;
  product_id: number;
  qty: number;
  unit_net_minor: number;
  vat_rate_bps: number;
  gross_total_minor: number;
  state: string;
  delivered: boolean;
  invoiced: boolean;
  invoice_move_id?: number | null;
}

export interface OrderLine {
  id: number;
  order_id: number;
  description: string;
  qty: number;
  unit_net_minor: number;
  vat_rate_bps: number;
  discount_bps: number;
  line_net_minor: number;
  line_gross_minor: number;
}

export interface VendorBill {
  id: number;
  company_id: number;
  reference: string;
  supplier_name: string;
  venue_name: string;
  bill_date: string;
  due_date: string;
  net_minor: number;
  vat_rate_bps: number;
  gross_minor: number;
  state: string;
  doc_vault_id?: number | null;
  move_id?: number | null;
  created_at: string;
}

export interface PosSession {
  id: number;
  state: string;
  opening_cash_minor: number;
  cash_sales_minor: number;
  card_sales_minor: number;
  z_report_posted: boolean;
}

export interface PosCheckItem {
  menu_item_id: number;
  name: string;
  qty: number;
  unit_minor: number;
  vat_bps: number;
  course: string;
}

export interface PosTable {
  id: number;
  venue_name: string;
  floor_name: string;
  table_number: number;
  label: string;
  seats: number;
  x_pct: number;
  y_pct: number;
  shape: string;
  status: string;
  guest_count: number;
  check_note: string;
  items: PosCheckItem[];
  check_total_minor: number;
}

export interface KitchenTicket {
  id: number;
  company_id: number;
  table_id: number;
  table_label: string;
  venue_name: string;
  course: string;
  items_json: string;
  notes: string;
  status: 'new' | 'cooking' | 'ready' | 'served' | string;
  fired_at: string;
  updated_at: string;
}

export interface GiftVoucher {
  id: number;
  code: string;
  recipient_name: string;
  initial_minor: number;
  balance_minor: number;
  created_at: string;
}

export interface BankTransaction {
  id: number;
  bank_account: string;
  bank_tx_id: string;
  booking_date: string;
  amount_minor: number;
  is_credit: boolean;
  remittance_info: string;
  matched_ref: string;
  move_id?: number | null;
  imported_at: string;
}

export interface SepaBatch {
  id: number;
  msg_id: string;
  creditor_name: string;
  creditor_iban: string;
  amount_minor: number;
  outcome: string;
  passkey_cosigned: boolean;
  ml_dsa_sig_prefix: string;
  created_at: string;
}

export interface TrialBalanceRow {
  account_id: number;
  code: number;
  name: string;
  debit_minor: number;
  credit_minor: number;
}

export interface LedgerLineDetail {
  account_code: number;
  account_name: string;
  debit_minor: number;
  credit_minor: number;
}

export interface LedgerMoveDetail {
  id: number;
  reference: string;
  state: string;
  total_debit_minor: number;
  total_credit_minor: number;
  created_at: string;
  lines: LedgerLineDetail[];
}

export interface DocVaultRow {
  id: number;
  sha3_256: string;
  original_name: string;
  canonical_filename: string;
  canonical_rel_path: string;
  category: string;
  folder: string;
  venue: string;
  counterparty: string;
  doc_date: string;
  doc_ref: string;
  amount_minor: number;
  retention_years: number;
  gobd_locked: boolean;
  summary: string;
  classifier_source: string;
  ml_dsa_sig_prefix: string;
  created_at: string;
}

export interface SignTemplate {
  id: number;
  title: string;
  category: string;
  body_markdown: string;
  fields_json: string;
  created_at: string;
}

export interface SignRequest {
  id: number;
  template_id: number;
  title: string;
  signer_name: string;
  signer_email: string;
  opportunity_id?: number | null;
  token: string;
  status: string;
  signature_text: string;
  signed_at?: string | null;
  audit_hash_hex: string;
  vault_doc_id?: number | null;
  created_at: string;
  signature_image_b64?: string;
  countersigner_name?: string;
  countersigned_at?: string | null;
}

export interface WorkflowRule {
  id: number;
  name: string;
  description: string;
  trigger_event: string;
  condition_summary: string;
  steps_json: string;
  active: boolean;
  run_count: number;
  last_run_at?: string | null;
  created_at: string;
}

export interface TriggerLink {
  id: number;
  slug: string;
  name: string;
  target_url: string;
  clicks: number;
}

export interface CapiOutboxRow {
  id: number;
  contact_id: number;
  destination: string;
  event_name: string;
  event_id: string;
  source_doc: string;
  revenue_minor: number;
  decision: string;
  ml_dsa_sig_prefix: string;
  created_at: string;
}

export interface RoasSummary {
  total_ad_spend_minor: number;
  total_posted_revenue_minor: number;
  posted_orders_revenue_minor: number;
  posted_pos_revenue_minor: number;
  cash_roas_bps: number;
  capi_admitted_count: number;
  capi_blocked_count: number;
}

export interface StaffEmployee {
  id: number;
  name: string;
  role: string;
  venue_name: string;
  email: string;
  hourly_rate_minor: number;
  active: boolean;
  checked_in: boolean;
  last_clock_at?: string | null;
}

export interface StaffShift {
  id: number;
  employee_id?: number | null;
  employee_name: string;
  venue_name: string;
  role: string;
  shift_date: string;
  start_time: string;
  end_time: string;
  notes: string;
  published: boolean;
}

export interface ChatterItem {
  id: number;
  record_type: string;
  record_id: number;
  kind: string;
  author: string;
  body: string;
  due_date: string;
  done: boolean;
  created_at: string;
}

export interface ProjectTask {
  id: number;
  company_id: number;
  project_name: string;
  venue_name: string;
  title: string;
  description: string;
  assignee: string;
  priority: string;
  stage: 'todo' | 'in_progress' | 'done' | string;
  due_date: string;
  linked_booking_id?: number | null;
  created_at: string;
}

export interface EmailCampaign {
  id: number;
  company_id: number;
  name: string;
  channel: string;
  segment: string;
  subject: string;
  body: string;
  status: string;
  sent_count: number;
  blocked_dnd_count: number;
  created_at: string;
}

export interface CustomForm {
  id: number;
  company_id: number;
  slug: string;
  title: string;
  description: string;
  fields_json: string;
  submissions_count: number;
  created_at: string;
}

export interface StockLevel {
  product_id: number;
  sku: string;
  barcode_gs1: string;
  name: string;
  unit_price_minor: number;
  standard_cost_minor: number;
  on_hand_qty: number;
  fifo_value_minor: number;
}

export interface PurchaseOrder {
  id: number;
  company_id: number;
  reference: string;
  supplier_name: string;
  product_sku: string;
  product_name: string;
  qty: number;
  unit_cost_minor: number;
  total_minor: number;
  state: string;
  created_at: string;
}

export interface FixedAsset {
  id: number;
  company_id: number;
  name: string;
  acquisition_minor: number;
  salvage_minor: number;
  periods_total: number;
  periods_posted: number;
  schedule_minor: number[];
}

export interface SubscriptionContract {
  id: number;
  company_id: number;
  customer_name: string;
  plan_name: string;
  product_kind: string;
  recurring_minor: number;
  vat_rate_bps: number;
  active: boolean;
  collection_lock: string;
  billed_periods: number[];
}

export interface LoyaltyAccount {
  contact_id: number;
  company_id: number;
  stamps: number;
  points: number;
  updated_at: string;
}

export interface AppUser {
  id: number;
  email: string;
  display_name: string;
  role: string;
  passkey_enabled: boolean;
  active: boolean;
}

export interface CompanyEntity {
  id: number;
  name: string;
  legal_form: string;
  vat_id: string;
  iban: string;
  city: string;
}

export interface OutboxDispatch {
  id: number;
  channel: string;
  recipient: string;
  subject: string;
  body: string;
  mode: string;
  status: string;
  created_at: string;
}

export interface ApprovalProposal {
  id: number;
  agent_name: string;
  kind: string;
  summary: string;
  status: string;
  created_at: string;
}

export interface BootstrapPayload {
  ok: boolean;
  version: string;
  lean_theorems: number;
  event_seq: number;
  transports?: TransportsStatus;
  company: CompanyInfo;
  kpis: {
    pipeline_open_minor: number;
    unmatched_bank_count: number;
    pending_sign_count: number;
    active_bookings_count: number;
    documents_count: number;
    inbox_count: number;
    open_kds_count?: number;
    open_tasks_count?: number;
    vendor_bills_count?: number;
    stock_skus_count?: number;
  };
  verification: VerificationReport | null;
  venues: VenueSpace[];
  menu_items: MenuItem[];
  contacts: Contact[];
  opportunities: Opportunity[];
  inbox_messages: InboxMessage[];
  inbox_snippets: InboxSnippet[];
  banquet_bookings: BanquetBooking[];
  orders: SalesOrder[];
  order_lines: OrderLine[];
  vendor_bills: VendorBill[];
  pos_sessions: PosSession[];
  pos_tables: PosTable[];
  kitchen_tickets: KitchenTicket[];
  gift_vouchers: GiftVoucher[];
  bank_transactions: BankTransaction[];
  sepa_batches: SepaBatch[];
  trial_balance: TrialBalanceRow[];
  journal_moves: LedgerMoveDetail[];
  documents: DocVaultRow[];
  sign_templates: SignTemplate[];
  sign_requests: SignRequest[];
  workflow_rules: WorkflowRule[];
  trigger_links: TriggerLink[];
  capi_outbox: CapiOutboxRow[];
  roas: RoasSummary | null;
  employees: StaffEmployee[];
  shifts: StaffShift[];
  approvals: ApprovalProposal[];
  project_tasks: ProjectTask[];
  campaigns: EmailCampaign[];
  custom_forms: CustomForm[];
  stock_levels: StockLevel[];
  purchase_orders: PurchaseOrder[];
  fixed_assets: FixedAsset[];
  subscriptions: SubscriptionContract[];
  loyalty_accounts: LoyaltyAccount[];
  users: AppUser[];
  company_entities: CompanyEntity[];
  transport_outbox: OutboxDispatch[];
}

import type {
  AuthPolicySummary,
  AuthSession,
  BanquetBooking,
  BankTransaction,
  CompanyInfo,
  Contact,
  InboxMessage,
  InboxSnippet,
  IntakeSummary,
  LedgerMoveDetail,
  MenuItem,
  Opportunity,
  OrderLine,
  RoleCapabilities,
  SalesOrder,
  SepaBatch,
  TransportsStatus,
  TrialBalanceRow,
  VendorBill,
  VenueSpace,
  VerificationReport,
} from './core';
import type { AgentNoteRow, BankDriverStatusRow, BankRailConfigRow, LearnedRuleRow, ModuleOverview, OpsLivePulse, PosVoidAuditRow, ServiceConnectorStatusRow, VerticalProfileSpec } from './modules';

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
  seat_no?: number | null;
}

export interface PosTableReservation {
  id: number;
  company_id: number;
  table_id: number;
  venue_name: string;
  table_label: string;
  guest_name: string;
  guest_email: string;
  guest_phone: string;
  party_size: number;
  res_date: string;
  start_time: string;
  end_time: string;
  status: string;
  dietary_tags?: string;
  notes: string;
  created_at: string;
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
  paid_minor?: number;
  remaining_minor?: number;
  active_reservation?: PosTableReservation | null;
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
  guest_count?: number;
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
  linked_booking_id?: number | null;
  linked_contact_id?: number | null;
}

export type DocVaultItem = DocVaultRow;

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
  qty_on_hand: number;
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
  access_expires_at?: string;
}

export interface CompanyEntity {
  id: number;
  name: string;
  legal_form: string;
  vat_id: string;
  iban: string;
  city: string;
  street?: string;
  postal_code?: string;
  phone?: string;
  email?: string;
  hrb_ref?: string;
  managing_director?: string;
  registry_court?: string;
  beraternummer?: string;
  mandantennummer?: string;
  steuernummer?: string;
  voucher_liability_account?: number;
  consolidation_mode?: string;
  ownership_bps?: number;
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
  lean_modules?: number;
  lean_oracle_vectors?: number;
  event_seq: number;
  fiscal_mode?: string;
  session?: AuthSession;
  capabilities?: RoleCapabilities;
  auth_policy?: AuthPolicySummary | null;
  transports?: TransportsStatus | null;
  intake_summary?: IntakeSummary | null;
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
  core_posted_revenue_minor?: number;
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
  modules?: ModuleOverview | null;
  module_profiles?: VerticalProfileSpec[];
  ops_pulse?: OpsLivePulse | null;
  pos_voids?: PosVoidAuditRow[];
  bank_drivers?: BankDriverStatusRow[];
  bank_rails?: BankRailConfigRow[];
  service_connectors?: ServiceConnectorStatusRow[];
  agent_notes?: AgentNoteRow[];
  learned_rules?: LearnedRuleRow[];
}

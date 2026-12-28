export type AppRoute =
  | 'overview'
  | 'inbox'
  | 'decisions'
  | 'meetings'
  | 'support'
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
  | 'ngo'
  | 'workspace'
  | 'prompts'
  | 'upgrades'
  | 'edge'
  | 'science'
  | 'forge'
  | 'team'
  | 'apps'
  | 'trust';

export type ThemeMode = 'chalk' | 'obsidian';
export type UxMode = 'simple' | 'pro';
export type RoleKey =
  | 'owner'
  | 'manager'
  | 'waiter_pos'
  | 'order_taker'
  | 'kitchen_kds'
  | 'host_desk'
  | 'cleaner'
  | 'technician'
  | 'lab_technician'
  | 'temp_worker'
  | 'tax_advisor'
  | 'betriebspruefer'
  | 'ai_agent';

export interface RoleCapabilities {
  read_ledger: boolean;
  take_order: boolean;
  ring_pos: boolean;
  void_pos_item: boolean;
  view_kds: boolean;
  manage_menu_86: boolean;
  book_table: boolean;
  edit_crm: boolean;
  export_pii: boolean;
  mutate_ledger: boolean;
  manage_staff_passkeys: boolean;
}

export interface AuthPolicySummary {
  company_id: number;
  passkey_only: boolean;
  allow_synced_passkeys: boolean;
  rp_name: string;
  updated_at: string;
}

export interface AuthSession {
  user_id: number;
  user_email: string;
  role: RoleKey;
  active_company_id: number;
  allowed_companies: number[];
  allowed_venues?: string[];
  expires_at: string;
}

export interface CompanyInfo {
  id: number;
  name: string;
  country: string;
  preset?: string;
  iban: string;
  bic: string;
  legal_form?: string;
  vat_id?: string;
  city?: string;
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
  brand_color?: string;
  brand_logo_url?: string;
  setup_completed_at?: string;
  totp_enrolled?: boolean;
}

export interface TransportsStatus {
  mode: string;
  module_enabled?: boolean;
  send_mode?: 'read_and_draft_only' | 'live_send' | string;
  imap_configured?: boolean;
  smtp_configured: boolean;
  email_address?: string;
  last_sync_at?: string;
  last_sync_status?: string;
  last_sync_error?: string;
  synced_messages?: number;
  synced_attachments?: number;
  outbox_pending?: number;
  openwa_configured: boolean;
}

export interface IntakeSummary {
  staged: number;
  high_confidence: number;
  needs_review: number;
  committed: number;
  rejected: number;
}

export interface VerificationReport {
  ok: boolean;
  company_count: number;
  posted_moves_checked: number;
  total_debit_minor: number;
  total_credit_minor: number;
  audit_entries_verified: number;
  stock_quants_checked: number;
  audit_private_key_external?: boolean;
  age_pq_binary_available?: boolean;
  issues: string[];
}

export interface VenueSpace {
  id: number;
  venue_name: string;
  room_name: string;
  capacity_seated: number;
  capacity_standing: number;
  notes: string;
  area_sqm?: number;
  capacity_by_seating?: Record<string, number>;
  blocks_rooms?: string[];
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
  sold_out?: boolean;
  portions_left?: number | null;
  name_de?: string;
  name_en?: string;
  desc_de?: string;
  desc_en?: string;
  allergen_codes?: string[];
  additive_codes?: string[];
  dietary_tags?: string[];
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
  leitweg_id?: string;
  attribution?: ContactAttribution | null;
}

export type CrmContact = Contact;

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
  subject?: string;
  body_html?: string;
  has_html?: boolean;
  cc_addresses?: string;
  in_reply_to?: string;
  thread_key?: string;
  imap_folder?: string;
  inline_cids?: string[];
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
  state: 'anfrage' | 'option' | 'bestaetigt' | 'abgeschlossen' | 'storniert';
  option_expires_at?: string;
  notes: string;
  created_at: string;
  va_number?: string;
  parent_event_id?: number | null;
  seating_style?: string;
  run_of_show_json?: string;
  menu_spec_json?: string;
  av_equipment_json?: string;
  sales_order_id?: number | null;
  invoice_id?: number | null;
  deposit_pct_bps?: number;
  deposit_minor?: number;
  deposit_due_date?: string;
  deposit_paid_at?: string;
  deposit_payment_method?: string;
  cancel_free_until?: string;
  headcount_deadline?: string;
  logistics_json?: string;
  lead_portal_source?: string;
  portal_clawback_warning?: string;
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
  issued_at?: string;
  created_at?: string;
  leitweg_id?: string;
  venue_name?: string;
  catering_series_id?: number | null;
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
  supplier_iban?: string;
  einvoice_format?: string;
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

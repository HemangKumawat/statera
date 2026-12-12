export interface CompanyModuleState {
  id: string;
  name: string;
  ring: 'ring0_core' | 'ring1_first_party' | 'ring2_cartridge' | string;
  category: string;
  summary: string;
  routes: string[];
  depends_on: string[];
  enabled: boolean;
  locked: boolean;
}

export interface InstalledCartridgeRow {
  slug: string;
  name: string;
  version: string;
  summary: string;
  provides_model: string;
  required_module: string;
  installed: boolean;
  manifest_sha3_hex: string;
  installed_at: string;
}

export interface ModuleOverview {
  company_id: number;
  active_profile?: string | null;
  route_labels?: Record<string, string>;
  modules: CompanyModuleState[];
  cartridges: InstalledCartridgeRow[];
  enabled_ids: string[];
  allowed_routes: string[];
}

export interface VerticalProfileSpec {
  slug: string;
  name: string;
  summary: string;
  default_chart_preset?: string;
  enabled_modules: string[];
  recommended_cartridges: string[];
}

export interface MissingReceiptAlert {
  bank_tx_id: number;
  booking_date: string;
  counterparty: string;
  remittance: string;
  amount_minor: number;
}

export interface OpsLivePulse {
  guests_inside_now: number;
  total_pos_seats: number;
  clocked_in_staff: number;
  est_daily_labor_minor: number;
  posted_sales_minor: number;
  labor_cost_pct_tenths: number;
  labor_health: 'idle' | 'healthy' | 'watch' | 'high' | string;
  sold_out_items_count: number;
  held_kds_courses_count: number;
  storno_voids_count: number;
  missing_receipts: MissingReceiptAlert[];
}

export interface PosVoidAuditRow {
  id: number;
  company_id: number;
  table_id: number;
  table_label: string;
  item_name: string;
  qty: number;
  amount_minor: number;
  seat_no?: number | null;
  reason_code: string;
  reason_text: string;
  actor_email: string;
  created_at: string;
}

export interface BankDriverManifest {
  slug: string;
  name: string;
  country: string;
  version: string;
  tier: string;
  bic_prefix: string;
  blz_examples: string[];
  primary_rail: string;
  supported_rails: string[];
  fints_url: string;
  ebics_url: string;
  ebics_host_id: string;
  ebics_version: string;
  tan_methods: string[];
  notes: string;
  github_path: string;
}

export interface BankDriverStatusRow {
  manifest: BankDriverManifest;
  installed: boolean;
  source_kind: string;
  source_url: string;
  manifest_sha3_hex: string;
  sig_verified: boolean;
  installed_at: string;
}

export interface BankRailConfigRow {
  id: number;
  company_id: number;
  account_label: string;
  iban: string;
  bic: string;
  rail_kind: string;
  endpoint: string;
  bank_code: string;
  user_id: string;
  customer_id: string;
  config_json: string;
  last_sync_at?: string | null;
  active: boolean;
  created_at: string;
}

export interface ServiceConnectorManifest {
  slug: string;
  name: string;
  category: string;
  auth_mode: string;
  version: string;
  cli_binary: string;
  endpoint_url: string;
  default_model: string;
  config_fields: string[];
  notes: string;
  github_path: string;
}

export interface ServiceConnectorStatusRow {
  manifest: ServiceConnectorManifest;
  installed: boolean;
  source_kind: string;
  source_url: string;
  config_public_json: string;
  has_secret: boolean;
  is_active_default: boolean;
  cli_detected_on_host: boolean;
  sig_verified: boolean;
  updated_at: string;
}

export interface AgentNoteRow {
  id: number;
  company_id: number;
  kind: string;
  area: string;
  title: string;
  body_md: string;
  severity: string;
  status: string;
  author: string;
  resolved_commit: string;
  created_at: string;
  updated_at: string;
}

export interface LearnedRuleRow {
  id: number;
  company_id: number;
  rule_kind: string;
  match_pattern: string;
  target_value: string;
  niche_note: string;
  assurance_band: string;
  times_applied: number;
  quarantined: boolean;
  quarantine_reason: string;
  created_by: string;
  created_at: string;
}

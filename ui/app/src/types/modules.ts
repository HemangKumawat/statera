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
  modules: CompanyModuleState[];
  cartridges: InstalledCartridgeRow[];
  enabled_ids: string[];
  allowed_routes: string[];
}

export interface VerticalProfileSpec {
  slug: string;
  name: string;
  summary: string;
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

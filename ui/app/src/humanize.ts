const ENUM_LABELS: Record<string, string> = {
  owner: 'Owner', manager: 'Manager', waiter_pos: 'Waiter (POS)', order_taker: 'Order Taker',
  kitchen_kds: 'Kitchen Display', host_desk: 'Host Desk', cleaner: 'Housekeeping', technician: 'Technician',
  lab_technician: 'Lab Technician', temp_worker: 'Temporary Staff', temp_agency: 'Agency Staff',
  full_time: 'Full-Time', part_time: 'Part-Time', minijob: 'Minijob', contractor: 'Contractor',
  tax_advisor: 'Tax Advisor', betriebspruefer: 'External Auditor', ai_agent: 'Assistant Agent',
  blocked_dsgvo: 'Blocked (DSGVO)', not_connected: 'Not Connected', drift_detected: 'Drift Detected',
  in_progress: 'In Progress', signed_locked: 'Signed & Locked', on_file_staged: 'On File (Staged)',
  security_cve: 'Security Advisory', security_only: 'Security Patches Only', full_release: 'Full Releases',
  security_patch: 'Security Patch', feature_release: 'Feature Release',
  deny_invalid_pqc_sig: 'Signature Verification Failed', deny_rollback: 'Older Release Blocked',
  deny_expired: 'Release Expired', deny_non_reversible_schema: 'Manual Migration Required',
  deny_maintenance_window: 'Outside Maintenance Window', deny_channel_policy: 'Blocked by Channel Policy',
  apply_atomic_swap: 'Atomic Update Ready', commit_new_slot: 'Active Slot Committed',
  rollback_to_previous: 'Rolled Back to Previous Slot', keep_active_slot: 'Active Slot Retained',
  slot_a: 'Slot A', slot_b: 'Slot B', ring1_early: 'Early Tier', ring2_stable: 'Stable Tier',
  ota_signed_override: 'Signed Update', tailscale_p2p: 'Direct Mesh Peer',
  control_input: 'Remote Control', power_atx: 'Power Action', session_authorized: 'Session Authorized',
  private_collaborator: 'Private Collaborator', private_deploy_key: 'Private Deploy Key',
  forgejo_internal: 'Internal Git Host', office_campus_standard: 'Office & Campus',
  frigate_openvino_igpu: 'Local Vision Engine', delivery_door: 'Delivery Entrance', closed_hours: 'Closed Hours',
  aruba_cisco: 'Aruba / Cisco', unifi_controller: 'UniFi Controller', mikrotik_routeros: 'MikroTik',
  last_24h: 'Last 24 Hours', last_7d: 'Last 7 Days', fiskaly_cloud_v2: 'Fiskaly Cloud TSE',
  swissbit_usb_local: 'Swissbit Local TSE', dev_sandbox: 'Preview Sandbox', non_fiscal: 'Non-Fiscal',
  mains_served: 'Mains Served', check_requested: 'Check Requested', no_show: 'No-Show',
  whatsapp_group: 'WhatsApp Group', google_ad_grants: 'Google Ad Grants', meta_ads: 'Meta Ads',
  vermoegensverwaltung: 'Asset Management', ideeller_bereich: 'Charitable Operations',
  zweckbetrieb: 'Purpose Operations', wirtschaftlicher_geschaeftsbetrieb: 'Commercial Operations',
  approve_sepa_batch: 'Approve SEPA Transfer', mutate_ledger: 'Post Ledger Entry', read_ledger: 'Read Ledger',
  change_lock_date: 'Change Lock Date', rotate_keys: 'Rotate Security Keys', export_pii: 'Export Personal Data',
  take_order: 'Take Order', ring_pos: 'Checkout Register', void_pos_item: 'Void Register Item',
  view_kds: 'View Kitchen Display', manage_menu_86: 'Manage Out-of-Stock', book_table: 'Book Table',
  facility_task: 'Facility Task', manage_maintenance: 'Manage Maintenance', operate_lab_safety: 'Lab Safety',
  run_diagnostics: 'Run Diagnostics', edit_crm: 'Edit Contacts',
  meta_capi: 'Meta CAPI', google_offline: 'Google Offline', ga4_measurement: 'GA4 Measurement',
  custom_audience: 'Custom Audience', admitted: 'Admitted', duplicate_noop: 'Duplicate (Skipped)',
  deny_no_consent: 'Blocked: No Consent', deny_global_dnd: 'Blocked: Global Do-Not-Contact',
  deny_unhashed_pii: 'Blocked: Unhashed Personal Data', deny_unverified_revenue: 'Blocked: Unverified Revenue',
  deny_unsigned_pqc: 'Blocked: Missing Signature', pending_publish: 'Pending Publish',
  not_published_yet: 'Not Published Yet', needs_follow_up: 'Needs Follow-Up',
  yes: 'Resolved', no: 'Open', pending: 'Pending',
  fints_3: 'FinTS 3.0', ebics_3: 'EBICS 3.0', psd2_xs2a: 'PSD2 / XS2A',
  aqbanking_bridge: 'AqBanking Bridge', file_import: 'Manual File Import',
  ai_cloud: 'Cloud AI', ai_local: 'Local AI', mail_smtp: 'Email (SMTP/IMAP)',
  messaging: 'Messaging', payments: 'Payments', calendar: 'Calendar',
  social_bridge: 'External Social API Bridge', direct_api: 'Direct API', manual_handoff: 'Manual Handoff',
  low_latency_pos: 'Low-Latency POS', high_density_event: 'High-Density Event',
  multi_building_campus: 'Multi-Building Campus',
  not_verified: 'Not Verified', safe_outbox: 'Safe Outbox (Draft-Only)', live: 'Live Delivery',
  executed_typed: 'Executed (Allowed)', unknown_action: 'Unknown Action',
  refused_illegal_or_banned: 'Refused (§ 7 UWG / Guardrail)',
  blocked_dnd_immediate_halt: 'Blocked (DND Immediate Halt)',
  eu_reverse_charge_13b: 'EU Reverse Charge (§ 13b UStG)',
  de_vat_19: '19% DE VAT',
  direct_zero: 'Direct (0% fee)',
  lieferando: 'Lieferando',
  wolt: 'Wolt',
  ubereats: 'Uber Eats',
  boltfood: 'Bolt Food',
  glovo: 'Glovo',
  opening_control: 'Opening Control',
  wispr_flow: 'Wispr Flow',
  blocked_by_dnd: 'Blocked (Do-Not-Contact active)',
};

const ACRONYMS = new Set([
  'pos', 'kds', 'crm', 'vat', 'sepa', 'iban', 'dsgvo', 'gobd', 'pdf', 'qr',
  'api', 'url', 'ota', 'cve', 'kev', 'sla', 'kvm', 'atx', 'p2p', 'wifi',
  'lan', 'cctv', 'ai', 'hr', 'ngo', 'uni', 'tse', 'imap', 'smtp', 'sms', 'dnd',
]);

/** Convert raw backend `snake_case` status/role/action identifiers into clean human-readable labels. */
export function humanizeEnum(raw?: string | null): string {
  if (!raw) return '—';
  const key = raw.trim().toLowerCase();
  if (!key) return '—';
  if (ENUM_LABELS[key]) return ENUM_LABELS[key];
  return key
    .split(/[_\s-]+/)
    .filter((w) => w && !/^pq[c]?$/.test(w))
    .map((w) => (ACRONYMS.has(w) ? w.toUpperCase() : w.slice(0, 1).toUpperCase() + w.slice(1)))
    .join(' ');
}

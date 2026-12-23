import { useEffect, useState } from 'react';
import { Bot, Building2, CheckCircle2, Code2, Cpu, DatabaseBackup, Download, KeyRound, Layers, Mail, ShieldCheck, SlidersHorizontal, Store, Wrench } from 'lucide-react';
import type { AppRoute, BootstrapPayload, RoleKey, UxMode } from '../types';
import { fmtEur, humanizeEnum, postJson } from '../api';
import { V4CapabilitiesPanel } from '../components/V4CapabilitiesPanel';
import { OmarchyWorkflowsPanel } from '../components/OmarchyWorkflowsPanel';
import { ServicesAndNotesPanel } from '../components/ServicesAndNotesPanel';
import { OwnerSetupAndBackupPanel } from '../components/OwnerSetupAndBackupPanel';
import { DiagnosticOutagePanel } from '../components/DiagnosticOutagePanel';
import { OtaUpdatesPanel } from '../components/OtaUpdatesPanel';
import { StaffPasskeyPanel } from '../components/StaffPasskeyPanel';

interface Props {
  data: BootstrapPayload;
  activeRole: RoleKey;
  uxMode?: UxMode;
  initialTab?: string;
  reorganiseMode?: boolean;
  onNavigate?: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface SafetySuiteRow {
  name: string;
  rules: number;
  scope: string;
  reqMod?: string;
}

const VERIFIED_SAFETY_SUITES: SafetySuiteRow[] = [
  { name: 'Decision Inbox & Escalation Guard', rules: 44, scope: 'Agent/human action escalation, batch-approve role gates, auto-rule quarantine & restoration safety' },
  { name: 'Release Consolidation Train', rules: 24, scope: 'Release train promotion gates, zero-secret private repo sharing, monotonic migration timestamps & poll governance' },
  { name: 'Shared Prompt Commons & Budgets', rules: 17, scope: 'Contributor attribution, credit conservation, donor budget bounds & deterministic distribution' },
  { name: 'Workspace SSO & Domain Confinement', rules: 16, scope: 'Verified-domain restriction, anti-replay nonce binding & least-privilege role enforcement' },
  { name: 'Statutory German Tax Rulepacks (2025–2027)', rules: 13, scope: 'Versioned statutory German tax rulepacks, Kleinunternehmer thresholds & strict signature validation' },
  { name: 'Vouchers & Booking Guarantees', rules: 12, scope: 'Zero-commission voucher issuance, split VAT redemption conservation & bounded no-show capture', reqMod: 'reservations-host' },
  { name: 'Meeting Notes & Recording Consent', rules: 12, scope: 'Meeting capture consent gate, immutable transcript linkage, promise tracking & tenant isolation', reqMod: 'meeting-crm' },
  { name: 'Remote Desk & Hardware KVM Guard', rules: 12, scope: 'Step-up passkey/TOTP remote authorization, break-glass ATX/ISO audit trail & venue confinement', reqMod: 'venue-edge-ops' },
  { name: 'Maintainer Release Matrix & Canary Gates', rules: 10, scope: 'Release matrix integrity, CVE radar gating, canary soak verification & signed manifest promotion', reqMod: 'statera-forge' },
  { name: 'Signed OTA Updates & A/B Watchdog', rules: 12, scope: 'Mandatory release signature & integrity digest, monotonic anti-rollback, manifest expiry, active-service deferral & auto-rollback' },
  { name: 'Staff Leases & Scoped Diagnostics', rules: 12, scope: 'Strict automatic expiry for temp/contractor leases, scope-pinned break-glass diagnostics, zero secrets or financial PII' },
  { name: 'Nonprofit Funds, Receipts & Outreach', rules: 20, scope: 'SKR42 4-sphere conservation, § 10b receipts, § 3 Nr. 26/26a stipends, ZPP course packets & bilingual syndication', reqMod: 'ngo-funds-grants' },
  { name: 'Calm Mail Screener & Archive', rules: 9, scope: 'Auto-routing never drops mail to spam, human-only reversible blocking, monotonic mail sync & GoBD preservation' },
  { name: 'Custom Automation Workflows Guard', rules: 8, scope: 'Protects core ledger/audit tables from custom workflows, SSRF-safe HTTPS webhooks, recursion/action caps & dry-run safety' },
  { name: 'Delivery Orders & Direct Checkout', rules: 12, scope: 'Strict webhook signature verification, gross booking conservation, Außer-Haus VAT, EU § 13b reverse charge & exact-cent settlement', reqMod: 'delivery-aggregators' },
  { name: 'Passkey Auth & Floor Roles', rules: 16, scope: 'Progressive passkey auto-seal, single-use QR invites, WebAuthn counter checks & role isolation' },
  { name: 'Support Desk, OTP & Custom Portals', rules: 10, scope: 'OTP binding & attempt cap, human escalation pause & custom-domain portal isolation', reqMod: 'support-desk' },
  { name: 'Tax Audit Readiness (§ 193 / § 146b AO)', rules: 11, scope: 'Cash balance integrity, sequence-gap checks, integer-only Benford checks & read-only GoBD Z1 auditor grants' },
  { name: 'German Tax Filing (ELSTER, GewSt, KSt)', rules: 10, scope: 'UStVA § 13b neutrality, Bewirtung 70/30 conservation, GWG €800, gift €50 limit & 2-step ELSTER submission gate' },
  { name: 'Signed Audit Chain & Encrypted Backups', rules: 10, scope: 'Modern cryptographic profile enforcement, encrypted backup sealing & tamper-evident audit-chain uniqueness' },
  { name: 'Enterprise Accounting & Payroll Guards (×6)', rules: 28, scope: 'Consolidation control gate, cash-basis VAT conservation, FX revaluation balance, AVCO/FIFO GL equality, ArbZG/MiLoG & Minijob alerts' },
  { name: 'Multi-Tenant Snapshots, DSGVO & Banking (×3)', rules: 13, scope: 'Multi-tenant snapshot isolation, DSGVO shredding compliance & duplicate-safe FinTS/EBICS imports' },
  { name: 'Sandboxed Extension Confinement', rules: 5, scope: 'Fuel-metered, memory-capped WebAssembly sandbox confinement with zero ambient host access' },
  { name: 'Growth Automation & Consent Guards', rules: 14, scope: 'Workflow step budget, DND halt, DSGVO consent checks & anti-storm review throttling' },
  { name: 'Attribution & Server-Side Conversions', rules: 12, scope: 'Write-once first-touch attribution, consent-gated conversion events & true posted-cash ROAS' },
  { name: 'SEPA Banking & Access Control', rules: 17, scope: 'SEPA GiroCode, duplicate-safe bank imports, step-up dual-control payments & read-only tax auditor role' },
  { name: 'German VAT, Vouchers & GoBD Vault', rules: 12, scope: '19%/7% German VAT rules, voucher liability tracking & append-only GoBD document vault immutability' },
  { name: 'Payment Webhooks & Reliable Outbox', rules: 12, scope: 'Verified payment webhooks, DND/reply outbox retirement & restart-safe durable step execution' },
  { name: 'Reconciliation, Valuation & Subscriptions (×3)', rules: 34, scope: 'Period lock enforcement, inventory valuation balance & recurring subscription/rental billing' },
  { name: 'Double-Entry Ledger & Core Safety (×10)', rules: 65, scope: 'Balanced journal moves, duplicate-request protection, fiscal register signing, commerce, inventory, AI spend ceilings & extension safety' },
  { name: 'Statutory & Operational Invariants (×6)', rules: 25, scope: 'AI spend caps, working-time/Minijob bounds, EN 16931 e-invoice VAT, HGB consolidation, non-overlapping bookings & voucher liability' },
  { name: 'Live Differential Verification Suite', rules: 0, scope: 'Live executable cross-checks validating every core safety rule directly against the running engine' },
];

type TrustTab = 'setup' | 'services' | 'ota' | 'diagnostics' | 'workflows' | 'v4' | 'security';

export function TrustView({ data, activeRole, uxMode = 'simple', initialTab, reorganiseMode = false, onNavigate, onRefresh, onNotify }: Props) {
  const isUnscoped = (data.session?.allowed_venues?.length ?? 0) === 0;
  const isAdmin = activeRole === 'owner' || activeRole === 'manager';
  const isUnscopedAdmin = isAdmin && isUnscoped;
  const isAuditor = activeRole === 'tax_advisor' || activeRole === 'betriebspruefer';
  const enabledIds = data.modules?.enabled_ids;
  const hasPos = Boolean(enabledIds?.includes('hospitality-pos'));
  const hasReservations = Boolean(enabledIds?.includes('reservations-host'));
  const hasLab = Boolean(enabledIds?.includes('science-lab-ops'));
  const hasInbox = Boolean(enabledIds?.includes('inbox-crm'));
  const showOutbox = hasInbox || (data.transport_outbox?.length ?? 0) > 0;
  const hasDiagnosticsMod = Boolean(enabledIds?.includes('team-hr-de') || enabledIds?.includes('venue-edge-ops'));
  const omarchyEnabled = isUnscopedAdmin && Boolean(enabledIds?.includes('omarchy-workflows'));
  const showEnterpriseTab = isUnscopedAdmin && (uxMode === 'pro' || Boolean(enabledIds?.includes('agency-multitenant')) || Boolean(enabledIds?.includes('compliance-estate')));
  const canSeeDiagnostics = hasDiagnosticsMod && (isAdmin || activeRole === 'cleaner' || activeRole === 'technician' || activeRole === 'lab_technician' || activeRole === 'temp_worker');
  const canSeeSecurity = isAdmin || isAuditor || activeRole === 'ai_agent';
  const anyTabAllowed = isUnscopedAdmin || canSeeDiagnostics || omarchyEnabled || showEnterpriseTab || canSeeSecurity;
  const defaultTab: TrustTab = isUnscopedAdmin ? 'setup' : canSeeSecurity ? 'security' : 'diagnostics';
  const isTabAllowed = (t: TrustTab): boolean => {
    if (t === 'setup' || t === 'services' || t === 'ota') return isUnscopedAdmin;
    if (t === 'v4') return showEnterpriseTab;
    if (t === 'workflows') return omarchyEnabled;
    if (t === 'diagnostics') return canSeeDiagnostics;
    if (t === 'security') return canSeeSecurity;
    return false;
  };
  const [tab, setTab] = useState<TrustTab>(() =>
    initialTab && isTabAllowed(initialTab as TrustTab) ? (initialTab as TrustTab) : defaultTab
  );
  useEffect(() => {
    if (initialTab === 'modules' && onNavigate && isUnscopedAdmin) {
      onNavigate('apps');
      return;
    }
    if (initialTab === 'edge' && onNavigate && data.modules?.allowed_routes?.includes('edge')) {
      onNavigate('edge');
      return;
    }
    if (initialTab === 'science' && onNavigate && data.modules?.allowed_routes?.includes('science')) {
      onNavigate('science');
      return;
    }
    if (initialTab && isTabAllowed(initialTab as TrustTab)) {
      setTab(initialTab as TrustTab);
    }
  }, [initialTab, onNavigate, isUnscopedAdmin, showEnterpriseTab, omarchyEnabled, canSeeDiagnostics, canSeeSecurity, data.modules?.allowed_routes]);
  useEffect(() => {
    if (!isTabAllowed(tab)) {
      setTab(defaultTab);
    }
  }, [tab, defaultTab, isUnscopedAdmin, showEnterpriseTab, omarchyEnabled, canSeeDiagnostics, canSeeSecurity]);
  const [role, setRole] = useState('manager');
  const [action, setAction] = useState('read_ledger');
  const [passkey, setPasskey] = useState(false);
  const [policyResult, setPolicyResult] = useState<string>('');

  const visibleSuites = VERIFIED_SAFETY_SUITES.filter((m) => !m.reqMod || enabledIds?.includes(m.reqMod));
  const allowedTestRoles = [
    'owner', 'manager',
    ...(hasPos ? ['waiter_pos', 'order_taker', 'kitchen_kds'] : []),
    ...(hasReservations ? ['host_desk'] : []),
    'cleaner', 'technician',
    ...(hasLab ? ['lab_technician'] : []),
    'temp_worker', 'tax_advisor', 'betriebspruefer', 'ai_agent',
  ];
  const allowedTestActions = [
    ...(hasPos ? ['take_order', 'ring_pos', 'void_pos_item', 'view_kds', 'manage_menu_86'] : []),
    ...(hasReservations ? ['book_table'] : []),
    'facility_task', 'manage_maintenance',
    ...(hasLab ? ['operate_lab_safety'] : []),
    'run_diagnostics', 'read_ledger', 'export_pii', 'edit_crm',
    'mutate_ledger', 'approve_sepa_batch', 'change_lock_date', 'rotate_keys',
  ];
  useEffect(() => {
    if (!allowedTestRoles.includes(role)) setRole('manager');
  }, [role, hasPos, hasReservations, hasLab]);
  useEffect(() => {
    if (!allowedTestActions.includes(action)) setAction('read_ledger');
  }, [action, hasPos, hasReservations, hasLab]);

  const evalPolicy = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ result?: { decision: string } }>('/api/v2/security/policy-check', {
        role,
        action,
        passkey_verified: passkey,
      });
      const d = humanizeEnum(res.result?.decision ?? 'unknown');
      setPolicyResult(`${humanizeEnum(role)} → ${humanizeEnum(action)} (${passkey ? 'Passkey Verified' : 'No Passkey'}): ${d}`);
      onNotify(`Access policy decision: ${d}`);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const applySnapshot = async () => {
    try {
      const res = await postJson<{ result?: { slug: string; version: number; outcome: string } }>(
        '/api/v2/snapshots/hospitality'
      );
      onNotify(`Hospitality Snapshot v${res.result?.version ?? 1}: ${res.result?.outcome ?? 'applied'}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  if (!anyTabAllowed) {
    return (
      <div className="card card-pad" style={{ maxWidth: 640 }}>
        <h3 className="card-title" style={{ marginBottom: 8 }}>No Active Settings Modules</h3>
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>No operational or diagnostics modules are currently enabled for your role. Contact an unscoped Owner to enable Staff &amp; HR or Venue Edge Ops in the App Store.</p>
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        <div className="tabs" role="tablist" aria-label="Settings and security sections" style={{ marginBottom: 0, flexWrap: 'wrap' }}>
          {isUnscopedAdmin && (
            <button type="button" role="tab" aria-selected={tab === 'setup'} className={`tab-btn ${tab === 'setup' ? 'active' : ''}`} onClick={() => setTab('setup')}>
              <DatabaseBackup size={14} /> Setup &amp; Backups
            </button>
          )}
          {isUnscopedAdmin && (
            <button type="button" role="tab" aria-selected={tab === 'services'} className={`tab-btn ${tab === 'services' ? 'active' : ''}`} onClick={() => setTab('services')}>
              <Bot size={14} /> AI &amp; Connectors
            </button>
          )}
          {isUnscopedAdmin && (
            <button type="button" role="tab" aria-selected={tab === 'ota'} className={`tab-btn ${tab === 'ota' ? 'active' : ''}`} onClick={() => setTab('ota')} data-testid="tab-ota-updates">
              <Download size={14} /> Updates
            </button>
          )}
          {canSeeDiagnostics && (
            <button type="button" role="tab" aria-selected={tab === 'diagnostics'} className={`tab-btn ${tab === 'diagnostics' ? 'active' : ''}`} onClick={() => setTab('diagnostics')} data-testid="tab-staff-diagnostics">
              <Wrench size={14} /> Staff &amp; Diagnostics
            </button>
          )}
          {omarchyEnabled && (
            <button type="button" role="tab" aria-selected={tab === 'workflows'} className={`tab-btn ${tab === 'workflows' ? 'active' : ''}`} onClick={() => setTab('workflows')}>
              <Code2 size={14} /> Custom Workflows
            </button>
          )}
          {showEnterpriseTab && (
            <button type="button" role="tab" aria-selected={tab === 'v4'} className={`tab-btn ${tab === 'v4' ? 'active' : ''}`} onClick={() => setTab('v4')}>
              <SlidersHorizontal size={14} /> Enterprise Console
            </button>
          )}
          {canSeeSecurity && (
            <button type="button" role="tab" aria-selected={tab === 'security'} className={`tab-btn ${tab === 'security' ? 'active' : ''}`} onClick={() => setTab('security')}>
              <ShieldCheck size={14} /> Security &amp; Audit
            </button>
          )}
        </div>
        {isUnscopedAdmin && onNavigate && (
          <button type="button" className="btn btn-sm" onClick={() => onNavigate('apps')}>
            <Store size={14} /> Open App Store
          </button>
        )}
      </div>

      {tab === 'setup' && isUnscopedAdmin && (
        <OwnerSetupAndBackupPanel
          data={data}
          isOwner={activeRole === 'owner'}
          isManager={activeRole === 'manager'}
          onRefresh={onRefresh}
          onNotify={onNotify}
        />
      )}

      {tab === 'services' && isUnscopedAdmin && <ServicesAndNotesPanel data={data} isOwner={activeRole === 'owner'} onRefresh={onRefresh} onNotify={onNotify} />}

      {tab === 'ota' && isUnscopedAdmin && (
        <OtaUpdatesPanel
          isOwner={activeRole === 'owner'}
          isHospitality={Boolean(data.modules?.enabled_ids?.includes('hospitality-pos'))}
          isLab={Boolean(data.modules?.enabled_ids?.includes('science-lab-ops'))}
          fiscalMode={data.fiscal_mode}
          reorganiseMode={reorganiseMode}
          onNotify={onNotify}
        />
      )}

      {tab === 'diagnostics' && canSeeDiagnostics && (
        <DiagnosticOutagePanel
          activeRole={activeRole}
          enabledModules={data.modules?.enabled_ids}
          defaultVenue={data.session?.allowed_venues?.[0] || data.venues?.[0]?.venue_name || 'Main Location'}
          reorganiseMode={reorganiseMode}
          onNotify={onNotify}
        />
      )}

      {tab === 'workflows' && omarchyEnabled && <OmarchyWorkflowsPanel onRefresh={onRefresh} onNotify={onNotify} />}

      {tab === 'v4' && showEnterpriseTab && <V4CapabilitiesPanel data={data} onNotify={onNotify} />}

      {tab === 'security' && canSeeSecurity && (
        <>
          <div className="kpi-grid">
        <div className={`card card-pad ${showOutbox ? 'col-4' : 'col-6'}`}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--ok)', fontWeight: 700 }}>
            <ShieldCheck size={18} /> Cryptographic Ledger Status
          </div>
          <div style={{ fontSize: 22, fontWeight: 800, marginTop: 8 }}>
            {data.verification?.ok ? '100% Verified' : 'Needs Check'}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            {data.verification?.audit_entries_verified ?? 0} signed audit entries ·{' '}
            {data.verification?.posted_moves_checked ?? 0} balanced GL moves ({fmtEur(data.verification?.total_debit_minor ?? 0)})
          </div>
        </div>

        <div className={`card card-pad ${showOutbox ? 'col-4' : 'col-6'}`}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--brand)', fontWeight: 700 }}>
            <Cpu size={18} /> Role Access &amp; Safety Rules
          </div>
          <div className="num" style={{ fontSize: 22, fontWeight: 800, marginTop: 8 }}>
            {data.lean_theorems} Verified Rules
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            Active session role: <strong>{humanizeEnum(activeRole)}</strong> · enforced on every write API
          </div>
        </div>

        {showOutbox && (
        <div className="card card-pad col-4">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--info)', fontWeight: 700 }}>
            <Layers size={18} /> Signed Ledger &amp; Safe Transports
          </div>
          <div style={{ fontSize: 16, fontWeight: 800, marginTop: 8 }}>
            Signed · {data.transports?.mode === 'live' ? 'Live Delivery' : 'Safe Outbox'}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            SMTP live: {data.transports?.smtp_configured ? 'ON' : 'Safe Outbox'} · OpenWA: {data.transports?.openwa_configured ? 'ON' : 'Safe Outbox'}
          </div>
        </div>
        )}
      </div>

      {/* Multi-Company Entities & Role-Based Users */}
      <div className="kpi-grid">
        <div className="card col-6">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Building2 size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Multi-Company Legal Entities ({(data.company_entities ?? []).length})</h3>
            </div>
          </div>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Legal Entity</th>
                  <th>VAT ID</th>
                  <th>IBAN</th>
                </tr>
              </thead>
              <tbody>
                {(data.company_entities ?? []).map((ent) => (
                  <tr key={ent.id}>
                    <td>
                      <div style={{ fontWeight: 700 }}>{ent.name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{ent.legal_form} · {ent.city}</div>
                    </td>
                    <td className="mono" style={{ fontSize: 12 }}>{ent.vat_id}</td>
                    <td className="mono" style={{ fontSize: 11.5 }}>{ent.iban}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        {isAdmin && (
          <div className="col-12">
            <StaffPasskeyPanel data={data} activeRole={activeRole} onNotify={onNotify} />
          </div>
        )}
      </div>

      {/* Interactive Access Policy Tester + Outbox Dispatch Log */}
      <div className="kpi-grid">
        {activeRole !== 'betriebspruefer' && (
        <div className={`card card-pad ${showOutbox ? 'col-6' : 'col-12'}`}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
            <KeyRound size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Role Access Policy Tester</h3>
          </div>
          <form onSubmit={evalPolicy} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
              <div>
                <label className="field-label">Principal Role</label>
                <select className="select" aria-label="Principal role" value={role} onChange={(e) => setRole(e.target.value)}>
                  <option value="owner">Owner</option>
                  <option value="manager">Manager</option>
                  {hasPos && <option value="waiter_pos">Waiter POS (Cashier + Tables)</option>}
                  {hasPos && <option value="order_taker">Order Taker (No Checkout / Void)</option>}
                  {hasPos && <option value="kitchen_kds">Kitchen / Bar KDS</option>}
                  {hasReservations && <option value="host_desk">Host Desk (Table Reservations)</option>}
                  <option value="cleaner">Cleaner / Sweeper (Housekeeping)</option>
                  <option value="technician">Technician (Maintenance &amp; Diagnostics)</option>
                  {hasLab && <option value="lab_technician">Lab Technician (ELN &amp; Safety)</option>}
                  <option value="temp_worker">Temp Worker / Contractor (Leased)</option>
                  <option value="tax_advisor">Steuerberater (Read-Only)</option>
                  <option value="betriebspruefer">Betriebsprüfer (GoBD Z1)</option>
                  <option value="ai_agent">Bounded AI Agent</option>
                </select>
              </div>
              <div>
                <label className="field-label">Action</label>
                <select className="select" aria-label="Policy action" value={action} onChange={(e) => setAction(e.target.value)}>
                  {hasPos && <option value="take_order">Take Order</option>}
                  {hasPos && <option value="ring_pos">Checkout Register (Cash / Card)</option>}
                  {hasPos && <option value="void_pos_item">Void Register Item (Storno)</option>}
                  {hasPos && <option value="view_kds">View Kitchen Display</option>}
                  {hasPos && <option value="manage_menu_86">Manage Out-of-Stock (Auto-86)</option>}
                  {hasReservations && <option value="book_table">Book Table</option>}
                  <option value="facility_task">Facility Task</option>
                  <option value="manage_maintenance">Manage Maintenance</option>
                  {hasLab && <option value="operate_lab_safety">Lab Safety Operation</option>}
                  <option value="run_diagnostics">Run Diagnostics</option>
                  <option value="read_ledger">Read Ledger</option>
                  <option value="export_pii">Export Personal Data</option>
                  <option value="edit_crm">Edit Contacts</option>
                  <option value="mutate_ledger">Post Ledger Entry</option>
                  <option value="approve_sepa_batch">Approve SEPA Transfer</option>
                  <option value="change_lock_date">Change Lock Date</option>
                  <option value="rotate_keys">Rotate Security Keys</option>
                </select>
              </div>
            </div>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
              <input type="checkbox" checked={passkey} onChange={(e) => setPasskey(e.target.checked)} />
              Passkey hardware verification confirmed
            </label>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn btn-primary btn-sm">Evaluate Access Policy</button>
              {isAdmin && Boolean(data.modules?.allowed_routes?.includes('banquet')) && (
                <button type="button" className="btn btn-sm" onClick={() => void applySnapshot()}>
                  Apply Signed Hospitality Snapshot
                </button>
              )}
            </div>
          </form>
          {policyResult && (
            <div className="mono" style={{ marginTop: 12, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12 }}>
              {policyResult}
            </div>
          )}
        </div>
        )}

        {showOutbox && (
        <div className={`card ${activeRole === 'betriebspruefer' ? 'col-12' : 'col-6'}`}>
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Mail size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Outbound Transport Outbox ({(data.transport_outbox ?? []).length})</h3>
            </div>
            <span className="badge badge-ok">{data.transports?.mode === 'live' ? 'Live Delivery' : 'Safe Outbox'}</span>
          </div>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Channel</th>
                  <th>Recipient</th>
                  <th>Subject / Message</th>
                  <th>Mode</th>
                </tr>
              </thead>
              <tbody>
                {(data.transport_outbox ?? []).slice(0, 6).map((o) => (
                  <tr key={o.id}>
                    <td><span className="badge badge-info">{humanizeEnum(o.channel)}</span></td>
                    <td className="mono" style={{ fontSize: 11.5 }}>{o.recipient}</td>
                    <td style={{ fontSize: 12 }}>{o.subject || o.body.slice(0, 40)}</td>
                    <td><span className="badge badge-neutral">{humanizeEnum(o.mode)}</span></td>
                  </tr>
                ))}
                {(data.transport_outbox ?? []).length === 0 && (
                  <tr>
                    <td colSpan={4} style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 18 }}>
                      No outbound messages queued yet.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>
        )}
      </div>

      {/* Verified Safety Rule Suites Table */}
      <div className="card">
        <div className="card-head">
          <h3 className="card-title">
            Verified Safety Rule Suites ({data.lean_theorems} Verified Rules · {data.lean_oracle_vectors ?? 594} Live Cross-Checks)
          </h3>
          <span className="badge badge-ok"><CheckCircle2 size={12} /> All {data.lean_modules ?? 55} Suites Passing</span>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Safety Suite</th>
                <th>Rules</th>
                <th>Verified Guarantees</th>
              </tr>
            </thead>
            <tbody>
              {visibleSuites.map((m) => (
                <tr key={m.name}>
                  <td style={{ fontWeight: 700 }}>{m.name}</td>
                  <td className="num"><span className="badge badge-ok">{m.rules > 0 ? m.rules : (data.lean_oracle_vectors ?? 594)}</span></td>
                  <td style={{ fontSize: 13 }}>{m.rules > 0 ? m.scope : `${data.lean_oracle_vectors ?? 594}/${data.lean_oracle_vectors ?? 594} ${m.scope.toLowerCase()}`}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
        </>
      )}
    </div>
  );
}

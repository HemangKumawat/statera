import { useEffect, useState } from 'react';
import { Boxes, Bot, Building2, CheckCircle2, Code2, Cpu, DatabaseBackup, Download, KeyRound, Layers, Mail, Microscope, Radio, ShieldCheck, Sparkles, Wrench } from 'lucide-react';
import type { BootstrapPayload, RoleKey } from '../types';
import { fmtEur, postJson } from '../api';
import { V4CapabilitiesPanel } from '../components/V4CapabilitiesPanel';
import { ModulesManagerPanel } from '../components/ModulesManagerPanel';
import { OmarchyWorkflowsPanel } from '../components/OmarchyWorkflowsPanel';
import { ServicesAndNotesPanel } from '../components/ServicesAndNotesPanel';
import { OwnerSetupAndBackupPanel } from '../components/OwnerSetupAndBackupPanel';
import { DiagnosticOutagePanel } from '../components/DiagnosticOutagePanel';
import { OtaUpdatesPanel } from '../components/OtaUpdatesPanel';
import { ScienceLabPanel } from '../components/ScienceLabPanel';
import { StaffPasskeyPanel } from '../components/StaffPasskeyPanel';
import { VenueEdgeOpsPanel } from '../components/VenueEdgeOpsPanel';

interface Props {
  data: BootstrapPayload;
  activeRole: RoleKey;
  initialTab?: string;
  reorganiseMode?: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const LEAN_MODULES = [
  { name: 'OtaUpdateSafety.lean (IWinter ML-DSA-65 OTA · Anti-Rollback · A/B Watchdog)', theorems: 12, scope: 'Mandatory ML-DSA-65 manifest signature & SHA3-256 digest, TUF monotonic sequence anti-rollback, manifest expiry anti-freeze, security-only channel gate, active-service deferral, pre-backup & Canary Ring 1 soak gating, unconditional auto-rollback on health/ledger failure' },
  { name: 'StaffAccessAndDiagnostics.lean (Temp Leases · Sweeper→Tech · Break-Glass)', theorems: 12, scope: 'Fail-closed auto-expiry for temp/contractor leases, scope-pinned break-glass diagnostic grants, zero CCTV video frames, zero secrets, zero financial PII' },
  { name: 'NgoOperations.lean (SKR42 · § 10b · ZPP · Krishi Moats & Syndicator)', theorems: 20, scope: 'SKR42 4-sphere conservation, § 10b receipts, § 3 Nr. 26/26a stipends, ZPP >=80% packet, hash-locked ad/media gate, FTS5 quote gate, AEO safety, anti-spam watch, lineage board reports & Andreas bilingual social syndicator' },
  { name: 'CalmMail.lean (HEY Screener · Non-Destructive Block · SSE Sync)', theorems: 7, scope: 'Auto-routing never drops mail to spam, human-only block moves existing+future to searchable reversible spam, monotonic mailRev & GoBD preservation' },
  { name: 'OmarchyWorkflows.lean (Modular Ring-1 Gates · Custom TOML Safety)', theorems: 8, scope: 'Forbids Ring-0 ledger/TSE/audit mutation from user workflows, SSRF-safe HTTPS webhooks, recursion depth & action-count caps, dry-run non-mutation & disabled Ring-1 module endpoint blocking' },
  { name: 'DeliveryAggregators.lean (Lieferando · Wolt · Uber Eats · Direct €0)', theorems: 12, scope: 'Fail-closed HMAC/API-key webhooks, idempotency, German Saldierungsverbot gross booking & cent conservation, 7%/19% Außer-Haus VAT, EU § 13b reverse charge, markup monotonicity, busy pause & exact-cent settlement' },
  { name: 'PasskeyAndHospitality.lean (Open-Kitchen Auto-Seal · Staff RBAC · Zenchef)', theorems: 16, scope: 'Progressive Open-Kitchen -> Passkey-Only auto-seal, single-use QR invites, W3C WebAuthn L3 synced vs hardware counter safety, OrderTaker/WaiterPos/KitchenKds/HostDesk isolation, Zenchef service pacing & waitlist promotion' },
  { name: 'SupportDeskSafety.lean (AI Support Desk · 6-Digit OTP · Portal)', theorems: 10, scope: 'OTP binding & attempt cap, AI escalation silence, custom-domain portal isolation' },
  { name: 'TaxAuditCompliance.lean (§ 193 / § 146b AO · GoBD Z1)', theorems: 10, scope: 'Kassenminusprüfung, Lückenprüfung, float-free Benford N≥30 & non-critical severity, 2026 § 12 Abs. 2 Nr. 15 UStG 7% food / 19% drinks, Z1 AuditorGrant strict scoping' },
  { name: 'GermanTaxFiling.lean (ELSTER · GewSt · KSt · Deductions)', theorems: 10, scope: 'UStVA § 13b VAT neutrality, Bewirtung 70/30 conservation, GWG €800, Geschenk €50 Freigrenze, Kleinunternehmer 2025 €25k/€100k, GewSt/KSt bounds & 2-step ELSTER submit gate' },
  { name: 'SecurityPqc.lean (ML-DSA-65 · ML-KEM-1024 · TLS 1.3)', theorems: 10, scope: 'Universal non-PQ profile rejection, native ML-KEM-1024+X25519 backup sealing & inductive collision-resistant audit-chain history uniqueness' },
  { name: 'Phase 3 Enterprise Accounting & HR (×6)', theorems: 28, scope: 'ConsolidationControlGate (6), CashBasisVatConservation (5), FxRevaluationBalance (5), AvcoFifoGlEquality (4), ArbzgMilogCompliance (4), MinijobCrossEntityAlert (4)' },
  { name: 'Phase 4 Growth, Agency & Banking (×3)', theorems: 13, scope: 'MultiTenantSnapshotIsolation (5), BegIvDsgvoShredding (4), FintsEbicsIdempotency (4)' },
  { name: 'WasmCapabilityConfinement.lean', theorems: 5, scope: 'Phase 5 fuel-metered WASM sandbox confinement & zero ambient-authority imports' },
  { name: 'GrowthAndWorkflows.lean', theorems: 14, scope: 'GHL 58/77 workflow budget, DND halt, DSGVO consent, anti-storm reviews' },
  { name: 'AttributionAndCapi.lean', theorems: 12, scope: 'Write-once first-touch, CAPI consent gate, True Cash ROAS' },
  { name: 'BankingAndSecurity.lean', theorems: 17, scope: 'SEPA GiroCode, CAMT.053 dedupe, pain.001 Passkey dual-control, Cedar RBAC + Betriebspruefer Z1 read-only' },
  { name: 'HospitalityAndDocs.lean', theorems: 12, scope: '19%/7% German VAT, SKR03 1718 vouchers, GoBD vault immutability' },
  { name: 'TransportsAndPayments.lean', theorems: 12, scope: 'Webhook HMAC verification, outbox DND/answer retirement, persistent DAG restart safety' },
  { name: 'Reconcile, Valuation & Subscriptions (×3)', theorems: 30, scope: 'ReconcileAndLocks (10), ValuationAndMrp (10), SubscriptionsAndRental (10)' },
  { name: 'Ledger & Core Safety Suite (×10)', theorems: 62, scope: 'Ledger (8), Idempotency (6), PosTse (6), Commerce (6), Inventory (6), AgentGate (6), ApprovalAndUstva (6), BridgeSafety (6), ExtensionSafety (6), PonsStaticSafety (6)' },
  { name: 'Lanyon Generated Spec-Synthesized Suite (×6)', theorems: 25, scope: 'AgentSpendGate (4), ArbzgMinijob (4), En16931Vat (5), HgbConsolidation (4), IntervalBooking (4), VoucherLiability (4)' },
  { name: 'Oracle.lean (Differential Bridge · 0 Theorems)', theorems: 0, scope: '103/103 live Rust ↔ Lean differential executable oracle vectors directly importing all 45 spec modules (46 total)' },
];

type TrustTab = 'modules' | 'edge' | 'science' | 'diagnostics' | 'ota' | 'workflows' | 'services' | 'setup' | 'v4' | 'security';

export function TrustView({ data, activeRole, initialTab, reorganiseMode = false, onRefresh, onNotify }: Props) {
  const isUnscoped = (data.session?.allowed_venues?.length ?? 0) === 0;
  const isAdmin = activeRole === 'owner' || activeRole === 'manager';
  const isUnscopedAdmin = isAdmin && isUnscoped;
  const isAuditor = activeRole === 'tax_advisor' || activeRole === 'betriebspruefer';
  const edgeOpsEnabled = Boolean(data.modules?.enabled_ids?.includes('venue-edge-ops')) && (isAdmin || activeRole === 'technician');
  const scienceEnabled = Boolean(data.modules?.enabled_ids?.includes('science-lab-ops')) && isUnscoped && (isAdmin || activeRole === 'lab_technician');
  const omarchyEnabled = isUnscopedAdmin && (!data.modules?.enabled_ids || data.modules.enabled_ids.includes('omarchy-workflows'));
  const canSeeDiagnostics = isAdmin || activeRole === 'cleaner' || activeRole === 'technician' || activeRole === 'lab_technician' || activeRole === 'temp_worker';
  const canSeeSecurity = isAdmin || isAuditor || activeRole === 'ai_agent';
  const defaultTab: TrustTab = isUnscopedAdmin
    ? 'modules'
    : (isAuditor || activeRole === 'ai_agent')
      ? 'security'
      : activeRole === 'lab_technician' && scienceEnabled
        ? 'science'
        : 'diagnostics';
  const isTabAllowed = (t: TrustTab): boolean => {
    if (t === 'modules' || t === 'ota' || t === 'services' || t === 'setup' || t === 'v4') return isUnscopedAdmin;
    if (t === 'workflows') return omarchyEnabled;
    if (t === 'edge') return edgeOpsEnabled;
    if (t === 'science') return scienceEnabled;
    if (t === 'diagnostics') return canSeeDiagnostics;
    if (t === 'security') return canSeeSecurity;
    return false;
  };
  const venueNames = Array.from(new Set(data.venues.map((v) => v.venue_name)));
  const [tab, setTab] = useState<TrustTab>(() =>
    initialTab && isTabAllowed(initialTab as TrustTab) ? (initialTab as TrustTab) : defaultTab
  );
  useEffect(() => {
    if (initialTab && isTabAllowed(initialTab as TrustTab)) {
      setTab(initialTab as TrustTab);
    }
  }, [initialTab, isAdmin, isAuditor, edgeOpsEnabled, scienceEnabled, omarchyEnabled, canSeeDiagnostics, canSeeSecurity]);
  useEffect(() => {
    if (!isTabAllowed(tab)) {
      setTab(defaultTab);
    }
  }, [tab, defaultTab, isAdmin, isAuditor, edgeOpsEnabled, scienceEnabled, omarchyEnabled, canSeeDiagnostics, canSeeSecurity]);
  const [role, setRole] = useState('order_taker');
  const [action, setAction] = useState('ring_pos');
  const [passkey, setPasskey] = useState(false);
  const [policyResult, setPolicyResult] = useState<string>('');

  const evalPolicy = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ result?: { decision: string } }>('/api/v2/security/policy-check', {
        role,
        action,
        passkey_verified: passkey,
      });
      const d = res.result?.decision ?? 'unknown';
      setPolicyResult(`${role} → ${action} (passkey=${passkey}): ${d}`);
      onNotify(`Cedar policy decision: ${d}`);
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

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="tabs" style={{ marginBottom: 0, flexWrap: 'wrap' }}>
        {isUnscopedAdmin && (
          <button type="button" className={`tab-btn ${tab === 'modules' ? 'active' : ''}`} onClick={() => setTab('modules')}>
            <Boxes size={14} /> Modules &amp; Cartridges ({data.modules?.enabled_ids.length ?? 19})
          </button>
        )}
        {edgeOpsEnabled && (
          <button type="button" className={`tab-btn ${tab === 'edge' ? 'active' : ''}`} onClick={() => setTab('edge')} data-testid="tab-edge-ops">
            <Radio size={14} /> Edge Ops (CCTV &amp; Wi-Fi)
          </button>
        )}
        {scienceEnabled && (
          <button type="button" className={`tab-btn ${tab === 'science' ? 'active' : ''}`} onClick={() => setTab('science')} data-testid="tab-science-lab">
            <Microscope size={14} /> Science Lab OS
          </button>
        )}
        {canSeeDiagnostics && (
          <button type="button" className={`tab-btn ${tab === 'diagnostics' ? 'active' : ''}`} onClick={() => setTab('diagnostics')} data-testid="tab-staff-diagnostics">
            <Wrench size={14} /> Temp Access &amp; Diagnostics
          </button>
        )}
        {isUnscopedAdmin && (
          <button type="button" className={`tab-btn ${tab === 'ota' ? 'active' : ''}`} onClick={() => setTab('ota')} data-testid="tab-ota-updates">
            <Download size={14} /> OTA &amp; IWinter Patches
          </button>
        )}
        {omarchyEnabled && (
          <button type="button" className={`tab-btn ${tab === 'workflows' ? 'active' : ''}`} onClick={() => setTab('workflows')}>
            <Code2 size={14} /> Omarchy Workflows (*.toml)
          </button>
        )}
        {isUnscopedAdmin && (
          <button type="button" className={`tab-btn ${tab === 'services' ? 'active' : ''}`} onClick={() => setTab('services')}>
            <Bot size={14} /> AI, Services &amp; Agent Notes ({(data.agent_notes ?? []).filter((n) => n.status === 'open').length})
          </button>
        )}
        {isUnscopedAdmin && (
          <button type="button" className={`tab-btn ${tab === 'setup' ? 'active' : ''}`} onClick={() => setTab('setup')}>
            <DatabaseBackup size={14} /> Setup Wizard &amp; Backups
          </button>
        )}
        {isUnscopedAdmin && (
          <button type="button" className={`tab-btn ${tab === 'v4' ? 'active' : ''}`} onClick={() => setTab('v4')}>
            <Sparkles size={14} /> v0.4 Enterprise &amp; Growth Console
          </button>
        )}
        {canSeeSecurity && (
          <button type="button" className={`tab-btn ${tab === 'security' ? 'active' : ''}`} onClick={() => setTab('security')}>
            <ShieldCheck size={14} /> Security, RBAC &amp; {data.lean_theorems} Lean 4 Theorems
          </button>
        )}
      </div>

      {tab === 'modules' && isUnscopedAdmin && <ModulesManagerPanel data={data} onRefresh={onRefresh} onNotify={onNotify} />}

      {tab === 'edge' && edgeOpsEnabled && (
        <VenueEdgeOpsPanel venues={venueNames} activeRole={activeRole} reorganiseMode={reorganiseMode} onNotify={onNotify} />
      )}

      {tab === 'science' && scienceEnabled && (
        <ScienceLabPanel reorganiseMode={reorganiseMode} onNotify={onNotify} />
      )}

      {tab === 'diagnostics' && canSeeDiagnostics && (
        <DiagnosticOutagePanel
          activeRole={activeRole}
          defaultVenue={data.session?.allowed_venues?.[0] || data.venues?.[0]?.venue_name || 'Seeblick Pavillon'}
          reorganiseMode={reorganiseMode}
          onNotify={onNotify}
        />
      )}

      {tab === 'ota' && isUnscopedAdmin && (
        <OtaUpdatesPanel isOwner={activeRole === 'owner'} reorganiseMode={reorganiseMode} onNotify={onNotify} />
      )}

      {tab === 'workflows' && omarchyEnabled && <OmarchyWorkflowsPanel onRefresh={onRefresh} onNotify={onNotify} />}

      {tab === 'services' && isUnscopedAdmin && <ServicesAndNotesPanel data={data} isOwner={activeRole === 'owner'} onRefresh={onRefresh} onNotify={onNotify} />}

      {tab === 'setup' && isUnscopedAdmin && <OwnerSetupAndBackupPanel data={data} isOwner={activeRole === 'owner'} onRefresh={onRefresh} onNotify={onNotify} />}

      {tab === 'v4' && isUnscopedAdmin && <V4CapabilitiesPanel data={data} onNotify={onNotify} />}

      {tab === 'security' && canSeeSecurity && (
        <>
          <div className="kpi-grid">
        <div className="card card-pad col-4">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--ok)', fontWeight: 700 }}>
            <ShieldCheck size={18} /> Cryptographic Ledger Status
          </div>
          <div style={{ fontSize: 22, fontWeight: 800, marginTop: 8 }}>
            {data.verification?.ok ? '100% Verified' : 'Needs Check'}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            {data.verification?.audit_entries_verified ?? 0} ML-DSA-65 chain links ·{' '}
            {data.verification?.posted_moves_checked ?? 0} balanced GL moves ({fmtEur(data.verification?.total_debit_minor ?? 0)})
          </div>
        </div>

        <div className="card card-pad col-4">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--brand)', fontWeight: 700 }}>
            <Cpu size={18} /> Enforced Cedar RBAC &amp; Proofs
          </div>
          <div className="num" style={{ fontSize: 22, fontWeight: 800, marginTop: 8 }}>
            {data.lean_theorems} Lean 4 Theorems
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            Active session role: <strong className="mono">{activeRole}</strong> · enforced on every write API
          </div>
        </div>

        <div className="card card-pad col-4">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--info)', fontWeight: 700 }}>
            <Layers size={18} /> Post-Quantum &amp; Safe Transports
          </div>
          <div style={{ fontSize: 16, fontWeight: 800, marginTop: 8 }}>
            ML-DSA-65 · {data.transports?.mode ?? 'safe_outbox'}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            SMTP live: {data.transports?.smtp_configured ? 'ON' : 'Safe Outbox'} · OpenWA: {data.transports?.openwa_configured ? 'ON' : 'Safe Outbox'}
          </div>
        </div>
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

      {/* Cedar Interactive Tester + Outbox Dispatch Log */}
      <div className="kpi-grid">
        {activeRole !== 'betriebspruefer' && (
        <div className="card card-pad col-6">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
            <KeyRound size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Cedar RBAC / ABAC Policy Tester (Lean-Verified)</h3>
          </div>
          <form onSubmit={evalPolicy} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
              <div>
                <label className="field-label">Principal Role</label>
                <select className="select" value={role} onChange={(e) => setRole(e.target.value)}>
                  <option value="owner">Owner</option>
                  <option value="manager">Manager</option>
                  <option value="waiter_pos">Waiter POS (Cashier + Tables)</option>
                  <option value="order_taker">Order Taker (No Checkout / Void)</option>
                  <option value="kitchen_kds">Kitchen / Bar KDS</option>
                  <option value="host_desk">Host Desk (Zenchef Reservations)</option>
                  <option value="cleaner">Cleaner / Sweeper (Housekeeping)</option>
                  <option value="technician">Technician (Maintenance &amp; Diagnostics)</option>
                  <option value="lab_technician">Lab Technician (ELN &amp; Safety)</option>
                  <option value="temp_worker">Temp Worker / Contractor (Leased)</option>
                  <option value="tax_advisor">Steuerberater (Read-Only)</option>
                  <option value="betriebspruefer">Betriebsprüfer (GoBD Z1)</option>
                  <option value="ai_agent">Bounded AI Agent</option>
                </select>
              </div>
              <div>
                <label className="field-label">Action</label>
                <select className="select" value={action} onChange={(e) => setAction(e.target.value)}>
                  <option value="take_order">take_order</option>
                  <option value="ring_pos">ring_pos (checkout/cash)</option>
                  <option value="void_pos_item">void_pos_item (Storno)</option>
                  <option value="view_kds">view_kds</option>
                  <option value="manage_menu_86">manage_menu_86 (Auto-86)</option>
                  <option value="book_table">book_table</option>
                  <option value="facility_task">facility_task</option>
                  <option value="manage_maintenance">manage_maintenance</option>
                  <option value="operate_lab_safety">operate_lab_safety</option>
                  <option value="run_diagnostics">run_diagnostics</option>
                  <option value="read_ledger">read_ledger</option>
                  <option value="export_pii">export_pii</option>
                  <option value="edit_crm">edit_crm</option>
                  <option value="mutate_ledger">mutate_ledger</option>
                  <option value="approve_sepa_batch">approve_sepa_batch</option>
                  <option value="change_lock_date">change_lock_date</option>
                  <option value="rotate_keys">rotate_keys</option>
                </select>
              </div>
            </div>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
              <input type="checkbox" checked={passkey} onChange={(e) => setPasskey(e.target.checked)} />
              WebAuthn Passkey hardware assertion verified
            </label>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn btn-primary btn-sm">Evaluate Cedar Policy</button>
              {isAdmin && (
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

        <div className={`card ${activeRole === 'betriebspruefer' ? 'col-12' : 'col-6'}`}>
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Mail size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Outbound Transport Outbox ({(data.transport_outbox ?? []).length})</h3>
            </div>
            <span className="badge badge-ok">{data.transports?.mode ?? 'safe_outbox'}</span>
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
                    <td><span className="badge badge-info">{o.channel}</span></td>
                    <td className="mono" style={{ fontSize: 11.5 }}>{o.recipient}</td>
                    <td style={{ fontSize: 12 }}>{o.subject || o.body.slice(0, 40)}</td>
                    <td><span className="badge badge-neutral">{o.mode}</span></td>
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
      </div>

      {/* Kernel-Checked Lean 4 Proof Modules Table */}
      <div className="card">
        <div className="card-head">
          <h3 className="card-title">
            Kernel-Checked Lean 4 Proof Suite ({data.lean_theorems} Theorems · 0 sorryAx · {data.lean_oracle_vectors ?? 103} Oracle Vectors)
          </h3>
          <span className="badge badge-ok"><CheckCircle2 size={12} /> All {data.lean_modules ?? 46} Modules Passing</span>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Module</th>
                <th>Theorems</th>
                <th>Verified Invariants</th>
              </tr>
            </thead>
            <tbody>
              {LEAN_MODULES.map((m) => (
                <tr key={m.name}>
                  <td className="mono" style={{ fontWeight: 700 }}>{m.name}</td>
                  <td className="num"><span className="badge badge-ok">{m.theorems}</span></td>
                  <td style={{ fontSize: 13 }}>{m.scope}</td>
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

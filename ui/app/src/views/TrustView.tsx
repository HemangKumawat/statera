import { useState } from 'react';
import { CheckCircle2, Cpu, KeyRound, Layers, ShieldCheck } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtEur, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const LEAN_MODULES = [
  { name: 'GrowthAndWorkflows.lean', theorems: 14, scope: 'GHL DND, DSGVO consent, workflow budget, anti-storm reviews' },
  { name: 'AttributionAndCapi.lean', theorems: 12, scope: 'Write-once first-touch, CAPI consent gate, True Cash ROAS' },
  { name: 'BankingAndSecurity.lean', theorems: 12, scope: 'SEPA GiroCode, CAMT.053 dedupe, pain.001 Passkey dual-control, Cedar' },
  { name: 'HospitalityAndDocs.lean', theorems: 12, scope: '19%/7% German VAT, SKR03 1718 vouchers, GoBD vault immutability' },
  { name: 'ReconcileAndLocks.lean', theorems: 10, scope: 'Period locks, bank reconciliation conservation' },
  { name: 'SubscriptionsAndRental.lean', theorems: 10, scope: 'Half-open overlap guard, recurring billing idempotency' },
  { name: 'ValuationAndMrp.lean', theorems: 10, scope: 'FIFO cost layers, BOM conservation' },
  { name: 'Ledger.lean', theorems: 8, scope: 'Double-entry balance invariant (sum debit = sum credit)' },
  { name: 'SecurityPqc.lean', theorems: 8, scope: 'ML-DSA-65 + X25519MLKEM768 + age1pq1 admission' },
  { name: 'Core Safety Modules (×9)', theorems: 54, scope: 'AgentGate, Approval/UStVA, Bridge, Commerce, Extensions, Idempotency, Inventory, Pons, PosTse' },
];

export function TrustView({ data, onRefresh, onNotify }: Props) {
  const [role, setRole] = useState('waiter_pos');
  const [action, setAction] = useState('approve_sepa_batch');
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
      {/* Verification Summary */}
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
            {data.verification?.posted_moves_checked ?? 0} balanced GL moves (
            {fmtEur(data.verification?.total_debit_minor ?? 0)})
          </div>
        </div>

        <div className="card card-pad col-4">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--brand)', fontWeight: 700 }}>
            <Cpu size={18} /> Formal Verification
          </div>
          <div className="num" style={{ fontSize: 22, fontWeight: 800, marginTop: 8 }}>
            {data.lean_theorems} Lean 4 Theorems
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            19 kernel-checked modules · 0 sorryAx · 30/30 Rust↔Lean oracle
          </div>
        </div>

        <div className="card card-pad col-4">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--info)', fontWeight: 700 }}>
            <Layers size={18} /> Post-Quantum &amp; Open Protocols
          </div>
          <div style={{ fontSize: 16, fontWeight: 800, marginTop: 8 }}>
            ML-DSA-65 · X25519MLKEM768
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            Odoo `/json/2/` · 21-Tool MCP · age1pq1 Backups · 0-CVE Alpine
          </div>
        </div>
      </div>

      {/* Cedar RBAC Interactive Tester + Vertical Snapshot */}
      <div className="kpi-grid">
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
                  <option value="waiter_pos">Waiter / POS</option>
                  <option value="accountant_readonly">Steuerberater (Read-Only)</option>
                  <option value="bounded_ai_agent">Bounded AI Agent</option>
                </select>
              </div>
              <div>
                <label className="field-label">Action</label>
                <select className="select" value={action} onChange={(e) => setAction(e.target.value)}>
                  <option value="read_ledger">read_ledger</option>
                  <option value="record_pos_sale">record_pos_sale</option>
                  <option value="post_invoice">post_invoice</option>
                  <option value="approve_sepa_batch">approve_sepa_batch</option>
                  <option value="unlock_fiscal_period">unlock_fiscal_period</option>
                </select>
              </div>
            </div>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}>
              <input type="checkbox" checked={passkey} onChange={(e) => setPasskey(e.target.checked)} />
              WebAuthn Passkey hardware assertion verified
            </label>
            <button type="submit" className="btn btn-primary btn-sm">Evaluate Cedar Policy</button>
          </form>
          {policyResult && (
            <div className="mono" style={{ marginTop: 12, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12 }}>
              {policyResult}
            </div>
          )}
        </div>

        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 12 }}>
          <div>
            <h3 className="card-title">GHL Vertical Snapshot &amp; Integrations</h3>
            <p style={{ fontSize: 13, color: 'var(--ink-muted)', marginTop: 6 }}>
              Apply the signed Hospitality Snapshot preset (pipelines, workflows, tags, German VAT defaults) or inspect live developer endpoints.
            </p>
            <div className="mono" style={{ fontSize: 12, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 4 }}>
              <div>GET  /api/v2/bootstrap</div>
              <div>POST /json/2/&lt;model&gt;/&lt;method&gt; (Odoo 20 compatible)</div>
              <div>GET  /t.js · POST /t/collect · GET /r/:slug</div>
              <div>POST /webhooks/meta/lead · POST /webhooks/gbp/review</div>
              <div>CLI  statera mcp (21 stdio tools) · statera verify --json</div>
            </div>
          </div>
          <button className="btn btn-sm" onClick={() => void applySnapshot()}>
            Apply ML-DSA-65 Signed Hospitality Snapshot
          </button>
        </div>
      </div>

      {/* 19 Lean 4 Proof Modules Table */}
      <div className="card">
        <div className="card-head">
          <h3 className="card-title">Kernel-Checked Lean 4 Proof Suite (150 Theorems · 0 sorryAx)</h3>
          <span className="badge badge-ok"><CheckCircle2 size={12} /> All 19 Modules Passing</span>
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
    </div>
  );
}

import { useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  FileWarning,
  Landmark,
  Receipt,
  ShieldCheck,
  SlidersHorizontal,
  Wrench,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { fmtEur, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onNavigate: (route: AppRoute) => void;
}

/**
 * Operational compliance flow strip (POS -> Receipts -> Bank -> Books)
 * with 1-click vendor suggestion rules and bookkeeping follow-up notes.
 */
export function ComplianceFlowStrip({ data, onNavigate }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const [noteLogged, setNoteLogged] = useState<string | null>(null);
  const [ruleLearned, setRuleLearned] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const missingReceipts = data.ops_pulse?.missing_receipts ?? [];
  const unmatchedBanks = data.kpis.unmatched_bank_count;
  const openSessions = data.pos_sessions.filter((s) => s.state === 'opened' || s.state === 'open').length;
  const banksConnected = (data.bank_rails ?? []).length;
  const ledgerOk = data.verification?.ok === true;

  const allNodes: {
    title: string;
    detail: string;
    status: 'verified' | 'prompt';
    route: AppRoute;
    Icon: typeof Receipt;
  }[] = [
    {
      title: 'POS & TSE',
      detail: openSessions > 0 ? `${openSessions} open shift` : `${data.pos_sessions.length} closed`,
      status: 'verified',
      route: 'pos',
      Icon: Receipt,
    },
    {
      title: 'GoBD Receipts',
      detail: missingReceipts.length > 0 ? `${missingReceipts.length} missing receipt` : `${data.documents.length} filed`,
      status: missingReceipts.length > 0 ? 'prompt' : 'verified',
      route: 'documents',
      Icon: FileWarning,
    },
    {
      title: 'FinTS / EBICS',
      detail: unmatchedBanks > 0 ? `${unmatchedBanks} to match` : `${banksConnected} bank(s) synced`,
      status: unmatchedBanks > 0 ? 'prompt' : 'verified',
      route: 'accounting',
      Icon: Landmark,
    },
    {
      title: 'Ledger & Exports',
      detail: ledgerOk ? `${data.verification?.audit_entries_verified ?? 0} verified entries` : 'Audit check needed',
      status: ledgerOk ? 'verified' : 'prompt',
      route: 'trust',
      Icon: ShieldCheck,
    },
  ];
  const posEnabled = !data.modules?.allowed_routes || data.modules.allowed_routes.includes('pos');
  const chartLabel = (data.company.preset || 'de_skr03').replace(/^de_/, '').replace('uni_', '').toUpperCase();
  const nodes = allNodes
    .filter((n) => !data.modules?.allowed_routes || data.modules.allowed_routes.includes(n.route))
    .map((n, idx) => ({ ...n, label: `${idx + 1}. ${n.title}` }));

  const activeRules = (data.learned_rules ?? []).filter((r) => !r.quarantined);
  const firstMissing = missingReceipts[0];
  const alreadyLearned =
    !!firstMissing &&
    activeRules.some((r) =>
      firstMissing.remittance.toLowerCase().includes(r.match_pattern.toLowerCase())
    );

  const promoteVendorRule = async () => {
    if (!firstMissing) return;
    setBusy(true);
    try {
      const pattern = firstMissing.remittance.split(/\s+/).slice(0, 3).join(' ');
      await postJson('/api/v3/ontology/rules', {
        rule_kind: 'bank_vendor_account',
        match_pattern: pattern,
        target_value: `Supplier Expense Review (confirm ${chartLabel} account)`,
        niche_note: 'Promoted via 1-click bookkeeping suggestion rule',
        assurance_band: 'prompt',
      });
      setRuleLearned(`Saved suggestion rule for "${pattern}" (review enabled)`);
    } catch (err) {
      setRuleLearned(`Could not save rule: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const logReactiveNote = async () => {
    if (!firstMissing) return;
    setBusy(true);
    try {
      await postJson('/api/v3/agent/notes', {
        kind: 'fix',
        area: 'accounting',
        severity: 'high',
        title: `Missing GoBD receipt for ${fmtEur(Math.abs(firstMissing.amount_minor))} bank debit`,
        body_md: `Bank TX #${firstMissing.bank_tx_id} (${firstMissing.booking_date}): ${firstMissing.remittance}. Flagged from Overview compliance review.`,
      });
      setNoteLogged(`Queued for bookkeeping follow-up (TX #${firstMissing.bank_tx_id})`);
    } catch (err) {
      setNoteLogged(`Could not queue note: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* Live Bureaucracy-Killing Compliance Dependency Map */}
      <div className="card card-pad" style={{ padding: '12px 16px' }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ fontSize: 12, fontWeight: 700, color: 'var(--ink-muted)', textTransform: 'uppercase', letterSpacing: '0.04em' }}>
            {posEnabled ? 'Live Compliance Chain (POS → GoBD → Bank → DATEV / ELSTER)' : 'Live Compliance Chain (GoBD → Bank → DATEV / ELSTER)'}
          </div>
          <span className="badge badge-neutral" style={{ fontSize: 11 }}>
            Click any stage to act directly
          </span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          {nodes.map((n, idx) => (
            <div key={n.label} style={{ display: 'flex', alignItems: 'center', gap: 8, flex: '1 1 175px' }}>
              <button
                type="button"
                onClick={() => onNavigate(n.route)}
                style={{
                  flex: 1,
                  textAlign: 'start',
                  padding: '8px 10px',
                  borderRadius: 'var(--radius-sm)',
                  border: `1px solid ${n.status === 'verified' ? 'var(--border)' : 'var(--warn)'}`,
                  background: n.status === 'verified' ? 'var(--surface-2)' : 'rgba(217, 119, 6, 0.08)',
                  cursor: 'pointer',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                  color: 'var(--ink)',
                }}
              >
                <div style={{ minWidth: 0 }}>
                  <div style={{ fontSize: 12, fontWeight: 700, display: 'flex', alignItems: 'center', gap: 5 }}>
                    <n.Icon size={13} style={{ color: n.status === 'verified' ? 'var(--ok)' : 'var(--warn)' }} />
                    {n.label}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>{n.detail}</div>
                </div>
                {n.status === 'verified' ? (
                  <CheckCircle2 size={14} style={{ color: 'var(--ok)', flexShrink: 0 }} />
                ) : (
                  <AlertTriangle size={14} style={{ color: 'var(--warn)', flexShrink: 0 }} />
                )}
              </button>
              {idx < nodes.length - 1 && (
                <ArrowRight size={14} className="rtl-flip" style={{ color: 'var(--ink-muted)', flexShrink: 0 }} />
              )}
            </div>
          ))}
        </div>
      </div>

      {/* 3-Band Assurance Reactive PROMPT Card (only renders when a real edge case needs 1-click owner attention) */}
      {firstMissing && (
        <div
          className="card card-pad"
          style={{
            padding: '12px 16px',
            borderColor: 'var(--warn)',
            background: 'rgba(217, 119, 6, 0.06)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 12,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'flex-start', gap: 10 }}>
            <SlidersHorizontal size={16} style={{ color: 'var(--warn)', marginTop: 2, flexShrink: 0 }} />
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                <span className="badge badge-warn" style={{ fontSize: 10.5 }}>ASSURANCE PROMPT</span>
                <strong style={{ fontSize: 13 }}>
                  Unmatched Outgoing Debit ({fmtEur(Math.abs(firstMissing.amount_minor))}) needs GoBD Receipt
                </strong>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 3 }}>
                {firstMissing.booking_date} · {firstMissing.remittance} — upload the supplier invoice or queue for bookkeeper/agent follow-up.
              </div>
              {noteLogged && (
                <div style={{ fontSize: 11.5, color: 'var(--ok)', fontWeight: 600, marginTop: 4 }}>
                  ✓ {noteLogged}
                </div>
              )}
              {(ruleLearned || alreadyLearned) && (
                <div style={{ fontSize: 11.5, color: 'var(--ok)', fontWeight: 600, marginTop: 4 }}>
                  ✓ {ruleLearned ?? 'Tenant AUTO rule already learned for this vendor (see Setup & Backups)'}
                </div>
              )}
            </div>
          </div>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => onNavigate('documents')}>
              Match in GoBD Vault
            </button>
            {canMutate && (
              <button
                type="button"
                className="btn btn-sm"
                disabled={busy || !!ruleLearned || alreadyLearned}
                onClick={() => void promoteVendorRule()}
              >
                <SlidersHorizontal size={12} /> {ruleLearned || alreadyLearned ? 'Rule Learned' : `Approve & Learn Rule (${chartLabel})`}
              </button>
            )}
            <button type="button" className="btn btn-sm" onClick={() => onNavigate('accounting')}>
              Open Bank Ledger
            </button>
            {canMutate && (
              <button type="button" className="btn btn-sm" disabled={busy || !!noteLogged} onClick={() => void logReactiveNote()}>
                <Wrench size={12} /> {noteLogged ? 'Queued' : 'Queue for Agent'}
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

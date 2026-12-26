import { AlertTriangle, ShieldCheck, SlidersHorizontal, Store } from 'lucide-react';
import type { AppRoute, BootstrapPayload, UxMode } from '../../types';
import { humanizeEnum } from '../../api';
import { ComplianceFlowStrip } from '../../components/ComplianceFlowStrip';
import { WorkspaceGateStrip } from '../../components/WorkspaceGateStrip';

interface Props {
  data: BootstrapPayload;
  uxMode: UxMode;
  reorganiseMode: boolean;
  onToggleReorganise?: () => void;
  banquetEnabled: boolean;
  posEnabled: boolean;
  inboxEnabled: boolean;
  canNav: (r: AppRoute) => boolean;
  aiBrief: { provider: string; draft: string } | null;
  onDismissBrief: () => void;
  onNavigate: (route: AppRoute) => void;
}

export function OverviewHeader({
  data,
  uxMode,
  reorganiseMode,
  onToggleReorganise,
  banquetEnabled,
  posEnabled,
  inboxEnabled,
  canNav,
  aiBrief,
  onDismissBrief,
  onNavigate,
}: Props) {
  const verification = data.verification;
  const issueCount = verification?.issues?.length ?? 0;

  const ledgerBadge = verification?.ok ? (
    <span className="badge badge-ok" style={{ padding: '5px 11px', fontSize: 12 }} data-testid="overview-ledger-badge">
      <ShieldCheck size={13} /> Ledger balanced
    </span>
  ) : verification ? (
    <span className="badge badge-danger" style={{ padding: '5px 11px', fontSize: 12 }} data-testid="overview-ledger-badge">
      <AlertTriangle size={13} />{' '}
      {issueCount > 0 ? `${issueCount} ledger issue${issueCount === 1 ? '' : 's'}` : 'Ledger verification failed'}
    </span>
  ) : (
    <span className="badge badge-warn" style={{ padding: '5px 11px', fontSize: 12 }} data-testid="overview-ledger-badge">
      <AlertTriangle size={13} /> Ledger check pending
    </span>
  );

  const customizeBtn = onToggleReorganise ? (
    <button
      type="button"
      className={`btn btn-sm ${reorganiseMode ? 'btn-primary' : ''}`}
      onClick={onToggleReorganise}
      data-testid="overview-customize-layout-btn"
    >
      <SlidersHorizontal size={13} /> {reorganiseMode ? 'Done customizing' : 'Customize layout'}
    </button>
  ) : null;

  return (
    <>
      {aiBrief && (
        <div className="card card-pad" style={{ borderColor: 'var(--brand)', background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
            <strong style={{ fontSize: 13 }}>
              <SlidersHorizontal size={13} style={{ marginInlineEnd: 6, verticalAlign: '-2px', color: 'var(--brand)' }} />
              AI Owner Brief (Draft-Only · {humanizeEnum(aiBrief.provider)})
            </strong>
            <button type="button" className="btn btn-sm" onClick={onDismissBrief}>Dismiss</button>
          </div>
          <pre className="prose-cap" style={{ margin: 0, whiteSpace: 'pre-wrap', fontFamily: 'inherit', fontSize: 12.5, lineHeight: 1.5 }}>{aiBrief.draft}</pre>
        </div>
      )}

      {uxMode === 'simple' && (
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
          <div>
            <h2 style={{ margin: 0, fontSize: 18, fontWeight: 700, letterSpacing: '-0.02em' }}>
              Today at {data.company.name}
            </h2>
            <p className="prose-cap" style={{ margin: '2px 0 0', fontSize: 12.5, color: 'var(--ink-muted)' }}>
              {[
                banquetEnabled ? `${data.venues.length} halls` : null,
                posEnabled ? `${data.pos_tables.length} POS tables` : null,
                inboxEnabled ? `${data.inbox_messages.length} inbox threads` : null,
                `${data.documents.length} archived documents`,
              ].filter(Boolean).join(' · ')}
            </p>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            {ledgerBadge}
            {customizeBtn}
            {canNav('apps') && (
              <button type="button" className="btn btn-sm" onClick={() => onNavigate('apps')} data-testid="overview-open-app-store">
                <Store size={13} /> App Store
              </button>
            )}
          </div>
        </div>
      )}

      {uxMode === 'pro' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 8, flexWrap: 'wrap' }}>
            {verification && !verification.ok && ledgerBadge}
            {customizeBtn}
          </div>
          <ComplianceFlowStrip data={data} onNavigate={onNavigate} />
        </div>
      )}

      <WorkspaceGateStrip data={data} mode="overview" onNavigate={canNav('documents') ? onNavigate : undefined} />
    </>
  );
}

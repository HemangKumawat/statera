import { useCallback, useEffect, useState } from 'react';
import { BookOpen, Headphones, MessageSquare, SlidersHorizontal, Ticket } from 'lucide-react';
import type { SupportOverviewPayload } from '../types';
import { fmtEur } from '../api';
import { SupportKbPanel } from './support/SupportKbPanel';
import { SupportTicketsPanel } from './support/SupportTicketsPanel';
import { SupportWidgetStudio } from './support/SupportWidgetStudio';

interface Props {
  onNotify: (msg: string, isError?: boolean) => void;
}

type SupportTab = 'widget' | 'kb' | 'tickets';

export function SupportView({ onNotify }: Props) {
  const [tab, setTab] = useState<SupportTab>('widget');
  const [overview, setOverview] = useState<SupportOverviewPayload | null>(null);
  const [err, setErr] = useState('');

  const load = useCallback(async () => {
    try {
      const res = await fetch('/api/v3/support/overview', { credentials: 'same-origin' });
      if (!res.ok) throw new Error(`SupportDesk load failed (${res.status})`);
      const json = (await res.json()) as SupportOverviewPayload;
      setOverview(json);
      setErr('');
    } catch (e) {
      setErr(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  if (err) {
    return (
      <div className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
        <strong>SupportDesk error:</strong> {err}
      </div>
    );
  }

  if (!overview) {
    return (
      <div className="kpi-grid">
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-12" style={{ height: 380 }} />
      </div>
    );
  }

  const m = overview.metrics;
  const deflectionPct = (m.deflection_rate_bps / 100).toFixed(1);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* KPI Strip: Deflection Rate & $0/Resolution Savings */}
      <div className="kpi-grid">
        <div className="card kpi-card col-3">
          <div className="kpi-label">AI Deflection Rate</div>
          <div className="kpi-value num">{deflectionPct}%</div>
          <div className="kpi-sub">{m.ai_resolved_sessions} / {m.total_sessions} sessions AI-resolved</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">$0/Resolution Savings</div>
          <div className="kpi-value num">{fmtEur(m.zendesk_saved_cents)}</div>
          <div className="kpi-sub">vs Zendesk ({fmtEur(m.intercom_saved_cents)} vs Intercom Fin)</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">SQLite FTS5 KB & Gaps</div>
          <div className="kpi-value num">{m.kb_docs_count} docs</div>
          <div className="kpi-sub">{m.open_unanswered_questions} unanswered ready for 1-click FAQ</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Support Tickets & Handoffs</div>
          <div className="kpi-value num">{m.open_tickets} open</div>
          <div className="kpi-sub">{m.escalated_sessions} escalated · {m.resolved_tickets} resolved</div>
        </div>
      </div>

      {/* Tab Bar */}
      <div className="card card-pad" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div className="seg-toggle">
          <button type="button" className={`seg-btn ${tab === 'widget' ? 'active' : ''}`} onClick={() => setTab('widget')}>
            <MessageSquare size={13} style={{ marginRight: 5 }} /> Widget Studio & Live Chat
          </button>
          <button type="button" className={`seg-btn ${tab === 'kb' ? 'active' : ''}`} onClick={() => setTab('kb')}>
            <BookOpen size={13} style={{ marginRight: 5 }} /> Knowledge Base & Unanswered ({m.open_unanswered_questions})
          </button>
          <button type="button" className={`seg-btn ${tab === 'tickets' ? 'active' : ''}`} onClick={() => setTab('tickets')}>
            <Ticket size={13} style={{ marginRight: 5 }} /> Tickets, Live Takeover & Portal ({m.open_tickets})
          </button>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, color: 'var(--ink-muted)' }}>
          <SlidersHorizontal size={13} />
          <span>10 Lean-4 SupportDesk Theorems, Untrusted Quarantine, 6-Digit OTP, Zero Qdrant</span>
          <Headphones size={13} />
        </div>
      </div>

      {tab === 'widget' && (
        <SupportWidgetStudio config={overview.config} onReload={load} onNotify={onNotify} />
      )}
      {tab === 'kb' && (
        <SupportKbPanel kbDocs={overview.kb_docs} unanswered={overview.unanswered} onReload={load} onNotify={onNotify} />
      )}
      {tab === 'tickets' && (
        <SupportTicketsPanel
          config={overview.config}
          sessions={overview.sessions}
          tickets={overview.tickets}
          onReload={load}
          onNotify={onNotify}
        />
      )}
    </div>
  );
}

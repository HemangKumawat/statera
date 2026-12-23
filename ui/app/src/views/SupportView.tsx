import { useCallback, useEffect, useRef, useState } from 'react';
import { BookOpen, Headphones, MessageSquare, SlidersHorizontal, Ticket } from 'lucide-react';
import type { SupportOverviewPayload } from '../types';
import { fmtEur, getJson } from '../api';
import { SupportKbPanel } from './support/SupportKbPanel';
import { SupportTicketsPanel } from './support/SupportTicketsPanel';
import { SupportWidgetStudio } from './support/SupportWidgetStudio';

interface Props {
  fiscalMode?: string;
  onNotify: (msg: string, isError?: boolean) => void;
}

type SupportTab = 'widget' | 'kb' | 'tickets';

export function SupportView({ fiscalMode, onNotify }: Props) {
  const [tab, setTab] = useState<SupportTab>('widget');
  const [overview, setOverview] = useState<SupportOverviewPayload | null>(null);
  const [err, setErr] = useState('');
  const reqIdRef = useRef(0);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    try {
      const json = await getJson<SupportOverviewPayload>('/api/v3/support/overview', { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setOverview(json);
      setErr('');
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => ac.abort();
  }, [load]);

  if (err && !overview) {
    return (
      <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
        <span><strong>SupportDesk error:</strong> {err}</span>
        <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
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
      {err && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, fontSize: 13 }}>
          <span>Could not refresh SupportDesk: {err}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}
      {/* KPI Strip: Deflection Rate & €0/Resolution Savings */}
      <div className="kpi-grid">
        <div className="card kpi-card col-3">
          <div className="kpi-label">AI Deflection Rate</div>
          <div className="kpi-value num">{deflectionPct}%</div>
          <div className="kpi-sub">{m.ai_resolved_sessions} / {m.total_sessions} sessions AI-resolved</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">€0/Resolution Savings</div>
          <div className="kpi-value num">{fmtEur(m.per_seat_saved_cents)}</div>
          <div className="kpi-sub">Estimated self-hosted savings</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Knowledge Base &amp; Gaps</div>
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
        <div className="seg-toggle" role="tablist" aria-label="Support workspace sections">
          <button type="button" role="tab" aria-selected={tab === 'widget'} className={`seg-btn ${tab === 'widget' ? 'active' : ''}`} onClick={() => setTab('widget')}>
            <MessageSquare size={13} style={{ marginInlineEnd: 5 }} /> Widget Studio & Live Chat
          </button>
          <button type="button" role="tab" aria-selected={tab === 'kb'} className={`seg-btn ${tab === 'kb' ? 'active' : ''}`} onClick={() => setTab('kb')}>
            <BookOpen size={13} style={{ marginInlineEnd: 5 }} /> Knowledge Base & Unanswered ({m.open_unanswered_questions})
          </button>
          <button type="button" role="tab" aria-selected={tab === 'tickets'} className={`seg-btn ${tab === 'tickets' ? 'active' : ''}`} onClick={() => setTab('tickets')}>
            <Ticket size={13} style={{ marginInlineEnd: 5 }} /> Tickets, Live Takeover & Portal ({m.open_tickets})
          </button>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'var(--ink-muted)' }}>
          <SlidersHorizontal size={13} />
          <span>Local search</span>
          <span>Email OTP</span>
          <span>Isolated portal</span>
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
          fiscalMode={fiscalMode}
          onReload={load}
          onNotify={onNotify}
        />
      )}
    </div>
  );
}

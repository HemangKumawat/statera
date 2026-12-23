import { useCallback, useEffect, useRef, useState } from 'react';
import { Clock, Cpu, RefreshCw, Terminal } from 'lucide-react';
import type { AuthSession, PromptCommonsOverview } from '../types';
import { getJson } from '../api';
import { QueueTab } from './prompts/QueueTab';
import { DonorSettingsTab } from './prompts/DonorSettingsTab';
import { PowerCliMcpTab } from './prompts/PowerCliMcpTab';

type TabKey = 'queue' | 'donor' | 'power';

interface Props {
  session: AuthSession;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PromptCommonsView({ session, onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<TabKey>('queue');
  const [data, setData] = useState<PromptCommonsOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);

  const load = useCallback(async (externalSignal?: AbortSignal) => {
    ctrlRef.current?.abort();
    const localCtrl = externalSignal ? null : new AbortController();
    ctrlRef.current = localCtrl;
    const signal = externalSignal ?? localCtrl?.signal;
    const reqId = ++reqIdRef.current;
    try {
      setErr(null);
      const res = await getJson<PromptCommonsOverview>('/api/v3/prompts/overview', { signal });
      if (reqId === reqIdRef.current && !signal?.aborted) setData(res);
    } catch (e) {
      if (reqId === reqIdRef.current && !signal?.aborted) {
        setErr(e instanceof Error ? e.message : 'Could not load AI Commons');
      }
    } finally {
      if (reqId === reqIdRef.current && !signal?.aborted) setLoading(false);
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    setData(null);
    setErr(null);
    setLoading(true);
    void load(ac.signal);
    return () => {
      reqIdRef.current += 1;
      ac.abort();
      ctrlRef.current?.abort();
    };
  }, [load, session.active_company_id]);

  const reloadAll = useCallback(async () => {
    await load();
    await onRefresh();
  }, [load, onRefresh]);

  if (loading && !data) {
    return (
      <div className="kpi-grid">
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-12" style={{ height: 340 }} />
      </div>
    );
  }

  if (err && !data) {
    return (
      <section role="alert" className="card card-pad calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <h2 style={{ margin: 0, fontSize: 18, color: 'var(--ink)' }}>AI Commons unavailable</h2>
        <p style={{ margin: 0, color: 'var(--ink-secondary)' }}>{err}</p>
        <div>
          <button type="button" className="btn btn-primary" onClick={() => void load()}>
            Try Again
          </button>
        </div>
      </section>
    );
  }

  const donor = data?.my_donor;
  const donorBadge = donor?.in_reset_window
    ? 'Window Open'
    : donor?.opted_in
      ? 'Opted In'
      : 'Off';

  return (
    <div className="calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <section
        className="card card-pad"
        style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxWidth: 720 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <h2 style={{ margin: 0, fontSize: 20, color: 'var(--ink)' }}>AI Commons</h2>
            <span className="badge badge-ok">Zero Account Sharing</span>
            <span className="badge">Verbatim Delivery</span>
          </div>
          <p style={{ margin: 0, fontSize: 13.5, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
            Send heavy mega-prompts to volunteers who have spare AI credits before their allowance resets.
            Your logins and keys always stay strictly on your own device.
          </p>
        </div>
        <button
          type="button"
          className="btn btn-sm"
          onClick={() => void load()}
          aria-label="Refresh AI Commons"
        >
          <RefreshCw size={14} /> Refresh
        </button>
      </section>

      {err && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', fontSize: 13, display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
          <span>{err}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}

      {data && (
        <section
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))', gap: 12 }}
        >
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Open Requests</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.counts.open}
            </div>
          </div>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Active Credit Donors</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.active_donors_count}
            </div>
          </div>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Reset Windows Open Now</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.donors_in_window_count}
            </div>
          </div>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Completed Results</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.counts.completed}
            </div>
          </div>
        </section>
      )}

      <div
        role="tablist"
        aria-label="AI Commons sections"
        style={{ display: 'flex', gap: 8, flexWrap: 'wrap', borderBottom: '1px solid var(--border)', paddingBottom: 8 }}
      >
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'queue'}
          className={`btn btn-sm ${tab === 'queue' ? 'btn-primary' : ''}`}
          onClick={() => setTab('queue')}
        >
          <Cpu size={14} /> Queue &amp; Submit
          {data ? <span className="badge" style={{ marginInlineStart: 4 }}>{data.counts.open + data.counts.assigned}</span> : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'donor'}
          className={`btn btn-sm ${tab === 'donor' ? 'btn-primary' : ''}`}
          onClick={() => setTab('donor')}
        >
          <Clock size={14} /> My Spare Capacity
          <span className={`badge ${donor?.in_reset_window ? 'badge-ok' : ''}`} style={{ marginInlineStart: 4 }}>
            {donorBadge}
          </span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'power'}
          className={`btn btn-sm ${tab === 'power' ? 'btn-primary' : ''}`}
          onClick={() => setTab('power')}
        >
          <Terminal size={14} /> CLI &amp; MCP
        </button>
      </div>

      {data && tab === 'queue' && (
        <QueueTab
          data={data}
          isOwner={session.role === 'owner'}
          onChanged={reloadAll}
          onNotify={onNotify}
        />
      )}
      {data && tab === 'donor' && (
        <DonorSettingsTab
          donor={data.my_donor}
          nowSec={data.now_sec}
          onChanged={reloadAll}
          onNotify={onNotify}
        />
      )}
      {tab === 'power' && <PowerCliMcpTab onNotify={onNotify} />}
    </div>
  );
}

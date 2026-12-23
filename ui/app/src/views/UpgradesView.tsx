import { useCallback, useEffect, useRef, useState } from 'react';
import { BarChart3, ExternalLink, GitBranch, GitPullRequest, RefreshCw, ShieldCheck } from 'lucide-react';
import type { AuthSession, UpgradesOverviewPayload } from '../types';
import { getJson } from '../api';
import { ProposalsTab } from './upgrades/ProposalsTab';
import { GithubLinkTab } from './upgrades/GithubLinkTab';
import { ReleaseTrainTab } from './upgrades/ReleaseTrainTab';
import { FeaturePollsTab } from './upgrades/FeaturePollsTab';

type TabKey = 'proposals' | 'polls' | 'github' | 'train';

interface Props {
  session: AuthSession;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function UpgradesView({ session, onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<TabKey>('proposals');
  const [data, setData] = useState<UpgradesOverviewPayload | null>(null);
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
      const res = await getJson<UpgradesOverviewPayload>('/api/v3/upgrades/overview', { signal });
      if (reqId === reqIdRef.current && !signal?.aborted) setData(res);
    } catch (e) {
      if (reqId === reqIdRef.current && !signal?.aborted) {
        setErr(e instanceof Error ? e.message : 'Could not load Upgrades');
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
        <div className="skeleton col-3" style={{ height: 92 }} />
        <div className="skeleton col-3" style={{ height: 92 }} />
        <div className="skeleton col-3" style={{ height: 92 }} />
        <div className="skeleton col-3" style={{ height: 92 }} />
        <div className="skeleton col-12" style={{ height: 340 }} />
      </div>
    );
  }

  if (err && !data) {
    return (
      <section role="alert" className="card card-pad calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <h2 style={{ margin: 0, fontSize: 18, color: 'var(--ink)' }}>Upgrades unavailable</h2>
        <p style={{ margin: 0, color: 'var(--ink-secondary)' }}>{err}</p>
        <div>
          <button type="button" className="btn btn-primary" onClick={() => void load()}>
            Try Again
          </button>
        </div>
      </section>
    );
  }

  const linkedHandle = data?.my_link.github_handle ?? '';

  return (
    <div className="calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <section
        className="card card-pad"
        style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxWidth: 740 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <h2 style={{ margin: 0, fontSize: 20, color: 'var(--ink)' }}>Upgrades &amp; Consolidation</h2>
            <span className="badge badge-ok">Omarchy Release Train</span>
            {linkedHandle ? (
              <span className="badge">GitHub @{linkedHandle}</span>
            ) : (
              <span className="badge badge-warn">Link GitHub Handle</span>
            )}
          </div>
          <p style={{ margin: 0, fontSize: 13.5, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
            Link your GitHub handle to propose plugins, workflows, mini-apps, or patches — including private repos via
            read-only collaborator invites handled by your AI agent. Workspace Admins review and consolidate through
            Proposal, Release Candidate, and Stable.
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <a href="/agent-build-guide.md" target="_blank" rel="noreferrer" className="btn btn-sm">
            <ExternalLink size={14} /> Agent Build Guide
          </a>
          <button type="button" className="btn btn-sm" onClick={() => void load()} aria-label="Refresh Upgrades">
            <RefreshCw size={14} /> Refresh
          </button>
        </div>
      </section>

      {err && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', fontSize: 13, display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
          <span>{err}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}

      {data && (
        <section style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(160px, 1fr))', gap: 12 }}>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Awaiting Review</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.counts.proposal}
            </div>
          </div>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Release Candidates (RC)</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.counts.rc}
            </div>
          </div>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Shipped to Stable</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.counts.stable}
            </div>
          </div>
          <div className="card card-pad">
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Applied Migrations</div>
            <div style={{ fontSize: 24, fontWeight: 600, color: 'var(--ink)', marginTop: 4 }}>
              {data.counts.migrations_applied}
            </div>
          </div>
        </section>
      )}

      <div
        role="tablist"
        aria-label="Upgrades sections"
        style={{ display: 'flex', gap: 8, flexWrap: 'wrap', borderBottom: '1px solid var(--border)', paddingBottom: 8 }}
      >
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'proposals'}
          className={`btn btn-sm ${tab === 'proposals' ? 'btn-primary' : ''}`}
          onClick={() => setTab('proposals')}
        >
          <GitPullRequest size={14} /> Proposals &amp; Review
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'polls'}
          className={`btn btn-sm ${tab === 'polls' ? 'btn-primary' : ''}`}
          onClick={() => setTab('polls')}
        >
          <BarChart3 size={14} /> Feature Polls
          {data && data.counts.open_polls > 0 ? <span className="badge badge-ok" style={{ marginInlineStart: 4 }}>{data.counts.open_polls}</span> : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'github'}
          className={`btn btn-sm ${tab === 'github' ? 'btn-primary' : ''}`}
          onClick={() => setTab('github')}
        >
          <GitBranch size={14} /> My GitHub &amp; Private Sharing
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'train'}
          className={`btn btn-sm ${tab === 'train' ? 'btn-primary' : ''}`}
          onClick={() => setTab('train')}
        >
          <ShieldCheck size={14} /> Migrations, CLI &amp; MCP
        </button>
      </div>

      {data && tab === 'proposals' && (
        <ProposalsTab
          data={data}
          onChanged={reloadAll}
          onOpenGithubTab={() => setTab('github')}
          onNotify={onNotify}
        />
      )}
      {data && tab === 'polls' && (
        <FeaturePollsTab data={data} onChanged={reloadAll} onNotify={onNotify} />
      )}
      {data && tab === 'github' && (
        <GithubLinkTab data={data} onChanged={reloadAll} onNotify={onNotify} />
      )}
      {data && tab === 'train' && (
        <ReleaseTrainTab data={data} onChanged={reloadAll} onNotify={onNotify} />
      )}
    </div>
  );
}

import { useCallback, useEffect, useRef, useState } from 'react';
import { BookOpen, Compass, Eye, EyeOff, Shield, Users } from 'lucide-react';
import type { RoleKey, WorkspaceOverviewPayload } from '../types';
import { getJson } from '../api';
import { BaselineTab } from './workspace/BaselineTab';
import { DriveGuideTab } from './workspace/DriveGuideTab';
import { QuietHygieneTab } from './workspace/QuietHygieneTab';
import { TeamsSnapshotTab } from './workspace/TeamsSnapshotTab';
import { ToolsDirectoryTab } from './workspace/ToolsDirectoryTab';

interface Props {
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  isOwner?: boolean;
  currentRole?: RoleKey;
  actorEmail?: string;
}

type StudioTab = 'baseline' | 'tools' | 'teams' | 'guide' | 'hygiene';

export function WorkspaceStudioView({ onRefresh, onNotify, currentRole, actorEmail = '' }: Props) {
  const [tab, setTab] = useState<StudioTab>('baseline');
  const [privacy, setPrivacy] = useState(false);
  const [overview, setOverview] = useState<WorkspaceOverviewPayload | null>(null);
  const [err, setErr] = useState('');
  const reqIdRef = useRef(0);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    try {
      const res = await getJson<WorkspaceOverviewPayload>(`/api/v3/workspace-studio/overview?privacy=${privacy ? 1 : 0}`, { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setOverview({
        ...res,
        pillars: res.pillars ?? [],
        tools: res.tools ?? [],
        pending_steward_count: res.pending_steward_count ?? 0,
        is_admin: Boolean(res.is_admin),
        snapshot: res.snapshot && typeof res.snapshot === 'object' ? res.snapshot : null,
      });
      setErr('');
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, [privacy]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => ac.abort();
  }, [load]);

  const changed = async () => {
    await Promise.all([load(), onRefresh()]);
  };

  if (err && !overview) {
    return (
      <div role="alert" className="card card-pad calm-touch" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
        <strong>Workspace Studio unavailable.</strong> {err}
        <div style={{ marginTop: 10 }}><button type="button" className="btn" onClick={() => void load()}>Try again</button></div>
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
        <div className="skeleton col-12" style={{ height: 360 }} />
      </div>
    );
  }

  const teams = overview.snapshot?.teams?.length ?? 0;
  const people = overview.snapshot?.active_users;
  const storage = overview.snapshot;
  const hygiene = overview.is_admin ? (overview.snapshot?.quiet_hygiene ?? []) : [];
  const activeTab: StudioTab = tab === 'hygiene' && !overview.is_admin ? 'baseline' : tab;

  return (
    <div className="calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {err && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, fontSize: 13 }}>
          <span>Could not refresh Workspace Studio: {err}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}
      <div className="kpi-grid">
        <div className="card kpi-card col-3">
          <div className="kpi-label">Active People</div>
          <div className="kpi-value num">{people ?? '—'}</div>
          <div className="kpi-sub">
            {storage?.storage_used_tb != null ? `${storage.storage_used_tb} / ${storage.storage_quota_tb ?? '—'} TB` : 'From the directory snapshot'}
          </div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Emergent Teams</div>
          <div className="kpi-value num">{overview.snapshot ? teams : '—'}</div>
          <div className="kpi-sub">{overview.snapshot_synced_at ? 'Snapshot synced' : 'Snapshot not synced yet'}</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Workspace &amp; Open-Source Tools</div>
          <div className="kpi-value num">{overview.tools.length}</div>
          <div className="kpi-sub">Catalog of 28</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Pending Steward Requests</div>
          <div className="kpi-value num">{overview.pending_steward_count}</div>
          <div className="kpi-sub">{currentRole ? currentRole.replace(/_/g, ' ') : 'Signed in'}</div>
        </div>
      </div>

      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
        <div className="seg-toggle" role="tablist" aria-label="Workspace Studio" style={{ flexWrap: 'wrap' }}>
          <button type="button" role="tab" aria-selected={activeTab === 'baseline'} className={`seg-btn ${activeTab === 'baseline' ? 'active' : ''}`} onClick={() => setTab('baseline')}><BookOpen size={13} /> Baseline</button>
          <button type="button" role="tab" aria-selected={activeTab === 'tools'} className={`seg-btn ${activeTab === 'tools' ? 'active' : ''}`} onClick={() => setTab('tools')}><Compass size={13} /> Tools</button>
          <button type="button" role="tab" aria-selected={activeTab === 'teams'} className={`seg-btn ${activeTab === 'teams' ? 'active' : ''}`} onClick={() => setTab('teams')}><Users size={13} /> Teams</button>
          <button type="button" role="tab" aria-selected={activeTab === 'guide'} className={`seg-btn ${activeTab === 'guide' ? 'active' : ''}`} onClick={() => setTab('guide')}>Drive Guide</button>
          {overview.is_admin && (
            <button type="button" role="tab" aria-selected={activeTab === 'hygiene'} className={`seg-btn ${activeTab === 'hygiene' ? 'active' : ''}`} onClick={() => setTab('hygiene')}><Shield size={13} /> Quiet Hygiene</button>
          )}
        </div>
        <button type="button" className={`btn ${privacy ? 'btn-primary' : ''}`} aria-pressed={privacy} onClick={() => setPrivacy((v) => !v)}>
          {privacy ? <EyeOff size={14} /> : <Eye size={14} />} {privacy ? 'Privacy on' : 'Privacy Mode'}
        </button>
      </div>

      {activeTab === 'baseline' && <BaselineTab pillars={overview.pillars} isAdmin={overview.is_admin} onChanged={changed} onNotify={onNotify} />}
      {activeTab === 'tools' && (
        <ToolsDirectoryTab tools={overview.tools} isAdmin={overview.is_admin} privacy={privacy} actorEmail={actorEmail} onChanged={changed} onNotify={onNotify} />
      )}
      {activeTab === 'teams' && <TeamsSnapshotTab snapshot={overview.snapshot} syncedAt={overview.snapshot_synced_at} />}
      {activeTab === 'guide' && <DriveGuideTab privacy={privacy} onNotify={onNotify} />}
      {activeTab === 'hygiene' && overview.is_admin && <QuietHygieneTab items={hygiene} />}
    </div>
  );
}

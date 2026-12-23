import { useCallback, useEffect, useRef, useState } from 'react';
import { CalendarDays, CheckSquare, GitBranch, Mic, Plus, Search, ShieldCheck, Upload } from 'lucide-react';
import type { MeetingsOverviewPayload } from '../types';
import { getJson, postJson } from '../api';
import { MeetingAskGraphTab } from './meetings/MeetingAskGraphTab';
import { MeetingBriefTab } from './meetings/MeetingBriefTab';
import { MeetingImportModal } from './meetings/MeetingImportModal';
import { MeetingListDetailTab } from './meetings/MeetingListDetailTab';
import { MeetingPromisesTab } from './meetings/MeetingPromisesTab';

interface Props {
  fiscalMode?: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type MeetingsTab = 'brief' | 'meetings' | 'promises' | 'ask';

export function MeetingsView({ fiscalMode = 'de_prod', onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<MeetingsTab>('brief');
  const [overview, setOverview] = useState<MeetingsOverviewPayload | null>(null);
  const [selectedMeetingId, setSelectedMeetingId] = useState<number | null>(null);
  const [importOpen, setImportOpen] = useState(false);
  const [seeding, setSeeding] = useState(false);
  const [err, setErr] = useState('');
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);

  const load = useCallback(async (externalSignal?: AbortSignal) => {
    ctrlRef.current?.abort();
    const localCtrl = externalSignal ? null : new AbortController();
    ctrlRef.current = localCtrl;
    const signal = externalSignal ?? localCtrl?.signal;
    const reqId = ++reqIdRef.current;
    try {
      const res = await getJson<MeetingsOverviewPayload>('/api/v3/meetings/overview', { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setOverview(res);
      setErr('');
      setSelectedMeetingId((cur) => cur ?? res.meetings[0]?.id ?? null);
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => {
      reqIdRef.current += 1;
      ac.abort();
      ctrlRef.current?.abort();
    };
  }, [load]);

  const seedSamples = async () => {
    setSeeding(true);
    try {
      const res = await postJson<{ created: number }>('/api/v3/meetings/seed-demo', {});
      onNotify(res.created > 0 ? `Loaded ${res.created} sample meetings` : 'Sample meetings already loaded');
      await Promise.all([load(), onRefresh()]);
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setSeeding(false);
    }
  };

  const openMeetingById = (id: number) => {
    setSelectedMeetingId(id);
    setTab('meetings');
  };

  if (err) {
    return (
      <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
        <span><strong>Meeting CRM unavailable:</strong> {err}</span>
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

  const wd = overview.weekly_digest;
  const db = overview.daily_brief;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="kpi-grid">
        <div className="card kpi-card col-3">
          <div className="kpi-label">Calls Held (7d)</div>
          <div className="kpi-value num">{wd.meetings_held}</div>
          <div className="kpi-sub">{overview.meetings.length} total recorded</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Promises I Owe</div>
          <div className="kpi-value num">{wd.open_i_owe}</div>
          <div className="kpi-sub">{db.overdue_i_owe.length} overdue right now</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Waiting On Them</div>
          <div className="kpi-value num">{wd.open_they_owe}</div>
          <div className="kpi-sub">{db.waiting_they_owe.length} open over 3 days</div>
        </div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Average Call Score</div>
          <div className="kpi-value num">{wd.avg_scorecard > 0 ? `${wd.avg_scorecard}/10` : 'Unscored'}</div>
          <div className="kpi-sub">
            {db.private_excluded_count > 0
              ? `${db.private_excluded_count} private locked locally`
              : `${wd.promises_completed_7d} completed this week`}
          </div>
        </div>
      </div>

      <div
        className="card card-pad"
        style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}
      >
        <div className="seg-toggle" role="tablist" aria-label="Meeting CRM sections" style={{ flexWrap: 'wrap', maxWidth: '100%' }}>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'brief'}
            className={`seg-btn ${tab === 'brief' ? 'active' : ''}`}
            onClick={() => setTab('brief')}
          >
            <CalendarDays size={13} /> Daily Brief
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'meetings'}
            className={`seg-btn ${tab === 'meetings' ? 'active' : ''}`}
            onClick={() => setTab('meetings')}
          >
            <Mic size={13} /> Meetings ({overview.meetings.length})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'promises'}
            className={`seg-btn ${tab === 'promises' ? 'active' : ''}`}
            onClick={() => setTab('promises')}
          >
            <CheckSquare size={13} /> Promises ({wd.open_i_owe + wd.open_they_owe})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'ask'}
            className={`seg-btn ${tab === 'ask' ? 'active' : ''}`}
            onClick={() => setTab('ask')}
          >
            <Search size={13} /> Ask & Intro Path
          </button>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <span className="badge badge-ok" title="Private sessions stay strictly local and out of search, briefs, recaps, and MCP">
            <ShieldCheck size={12} /> Stored locally on your server
          </span>
          {overview.meetings.length === 0 && fiscalMode === 'dev_sandbox' && (
            <button type="button" className="btn btn-sm" disabled={seeding} onClick={() => void seedSamples()}>
              <Plus size={13} /> {seeding ? 'Loading samples' : 'Load sample calls'}
            </button>
          )}
          <button type="button" className="btn btn-sm btn-primary" onClick={() => setImportOpen(true)}>
            <Upload size={13} /> Import Transcript
          </button>
        </div>
      </div>

      {tab === 'brief' && (
        <MeetingBriefTab
          overview={overview}
          onOpenMeeting={openMeetingById}
          onReload={load}
          onNotify={onNotify}
        />
      )}

      {tab === 'meetings' && (
        <MeetingListDetailTab
          overview={overview}
          selectedId={selectedMeetingId}
          onSelect={setSelectedMeetingId}
          onReload={load}
          onRefreshApp={onRefresh}
          onNotify={onNotify}
        />
      )}

      {tab === 'promises' && (
        <MeetingPromisesTab
          promises={overview.promises}
          meetings={overview.meetings}
          onOpenMeeting={openMeetingById}
          onReload={load}
          onNotify={onNotify}
        />
      )}

      {tab === 'ask' && (
        <MeetingAskGraphTab
          contacts={overview.contacts}
          onOpenMeeting={openMeetingById}
          onNotify={onNotify}
        />
      )}

      {importOpen && (
        <MeetingImportModal
          onClose={() => setImportOpen(false)}
          onImported={async (id) => {
            setImportOpen(false);
            await Promise.all([load(), onRefresh()]);
            setSelectedMeetingId(id);
            setTab('meetings');
          }}
          onNotify={onNotify}
        />
      )}

      <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'var(--ink-muted)' }}>
        <GitBranch size={13} />
        <span>
          Meeting Intelligence & Promise CRM is an optional local-first plugin. Connect Wispr Flow or any call recorder via the built-in meeting sync integration.
        </span>
      </div>
    </div>
  );
}

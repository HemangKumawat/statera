import { useEffect, useRef, useState } from 'react';
import { Replayer, type eventWithTime } from 'rrweb';
import { Play, Pause, RefreshCw, X } from 'lucide-react';
import { getJson, humanizeEnum, patchJson } from '../api';
import { calc480pDimensions } from '../layout/useViewportProfile';

export interface BlackboxReportSummaryRow {
  id: number;
  user_email: string;
  user_role: string;
  category: string;
  title: string;
  transcript: string;
  route: string;
  viewport: { width?: number; height?: number; aspectLabel?: string; tier?: string };
  replay_mode: string;
  replay_bytes: number;
  has_audio: boolean;
  pre_client_log_count: number;
  post_client_log_count: number;
  pre_server_log_count: number;
  post_server_log_count: number;
  status: string;
  created_at: string;
}

interface BlackboxDetailRow extends BlackboxReportSummaryRow {
  replay_json: string;
  audio_data_url: string;
  pre_client_logs: Array<Record<string, unknown>>;
  post_client_logs: Array<Record<string, unknown>>;
  pre_server_logs: Array<Record<string, unknown>>;
  post_server_logs: Array<Record<string, unknown>>;
}

interface Props {
  open: boolean;
  canTriage?: boolean;
  onClose: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function BlackboxReplayModal({ open, canTriage = false, onClose, onNotify }: Props) {
  const [reports, setReports] = useState<BlackboxReportSummaryRow[]>([]);
  const [listErr, setListErr] = useState('');
  const [selected, setSelected] = useState<BlackboxDetailRow | null>(null);
  const [logTab, setLogTab] = useState<'pre_server' | 'post_server' | 'pre_client' | 'post_client'>('pre_server');
  const [playing, setPlaying] = useState(false);
  const finishedRef = useRef(false);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const replayerRef = useRef<Replayer | null>(null);

  const listAbortRef = useRef<AbortController | null>(null);
  const detailAbortRef = useRef<AbortController | null>(null);

  const loadList = async () => {
    listAbortRef.current?.abort();
    const controller = new AbortController();
    listAbortRef.current = controller;
    setListErr('');
    try {
      const body = await getJson<{ reports?: BlackboxReportSummaryRow[] }>('/api/v3/blackbox/reports?limit=50', {
        signal: controller.signal,
      });
      if (!controller.signal.aborted) setReports(body.reports ?? []);
    } catch (err) {
      if (!controller.signal.aborted && !(err instanceof DOMException && err.name === 'AbortError')) {
        setListErr(err instanceof Error ? err.message : 'Failed to load issue reports');
      }
    }
  };

  useEffect(() => {
    if (!open) {
      listAbortRef.current?.abort();
      detailAbortRef.current?.abort();
      return;
    }
    void loadList();
    const onTopic = (ev: Event) => {
      const topic = (ev as CustomEvent<string>).detail;
      if (topic === 'blackbox' || topic === 'reconnect') void loadList();
    };
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') onClose();
    };
    window.addEventListener('statera:live-topic', onTopic);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('statera:live-topic', onTopic);
      window.removeEventListener('keydown', onKey);
      listAbortRef.current?.abort();
      detailAbortRef.current?.abort();
    };
  }, [open, onClose]);

  const openReport = async (id: number) => {
    detailAbortRef.current?.abort();
    const controller = new AbortController();
    detailAbortRef.current = controller;
    try {
      const body = await getJson<{ report: BlackboxDetailRow }>(`/api/v3/blackbox/reports/${id}`, {
        signal: controller.signal,
      });
      if (!controller.signal.aborted) {
        setSelected(body.report);
        setPlaying(false);
      }
    } catch (err) {
      if (!controller.signal.aborted) {
        onNotify(err instanceof Error ? err.message : String(err), true);
      }
    }
  };

  useEffect(() => {
    if (replayerRef.current) {
      replayerRef.current.pause();
      replayerRef.current = null;
    }
    const host = stageRef.current;
    if (host) host.innerHTML = '';
    if (!selected || selected.replay_mode !== 'rrweb' || !host) return;
    try {
      const events = JSON.parse(selected.replay_json) as eventWithTime[];
      if (!Array.isArray(events) || events.length < 2) return;
      const replayer = new Replayer(events, {
        root: host,
        skipInactive: true,
        speed: 1,
        UNSAFE_replayCanvas: false,
      });
      finishedRef.current = false;
      replayer.on('finish', () => {
        finishedRef.current = true;
        setPlaying(false);
      });
      replayerRef.current = replayer;
    } catch {
      // Malformed or empty replay payload
    }
    return () => {
      replayerRef.current?.pause();
      replayerRef.current = null;
    };
  }, [selected]);

  const togglePlay = () => {
    if (!replayerRef.current) return;
    if (playing) {
      replayerRef.current.pause();
      setPlaying(false);
    } else {
      if (finishedRef.current) {
        finishedRef.current = false;
        replayerRef.current.play(0);
      } else {
        replayerRef.current.play();
      }
      setPlaying(true);
    }
  };

  const setStatus = async (id: number, status: string) => {
    try {
      await patchJson(`/api/v3/blackbox/reports/${id}`, { status });
      onNotify(`Report #${id} marked ${humanizeEnum(status)}`);
      await loadList();
      if (selected?.id === id) setSelected({ ...selected, status });
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  if (!open) return null;

  const vpW = selected?.viewport?.width ?? 1280;
  const vpH = selected?.viewport?.height ?? 720;
  const target480 = calc480pDimensions(vpW, vpH);
  const scale = Math.min(1, 560 / Math.max(1, vpW));

  let videoDataUrl = '';
  if (selected?.replay_mode === 'video_480p_10fps') {
    try {
      videoDataUrl = String((JSON.parse(selected.replay_json) as { data_url?: string }).data_url ?? '');
    } catch {
      videoDataUrl = '';
    }
  }

  const activeLogs =
    logTab === 'pre_server'
      ? selected?.pre_server_logs ?? []
      : logTab === 'post_server'
        ? selected?.post_server_logs ?? []
        : logTab === 'pre_client'
          ? selected?.pre_client_logs ?? []
          : selected?.post_client_logs ?? [];

  return (
    <div className="modal-backdrop statera-no-record" role="dialog" aria-modal="true" aria-label="Saved Issue & Feedback Reports">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div
        className="modal-card"
        style={{ maxWidth: 980, padding: 18 }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
          <div>
            <h3 style={{ margin: 0, fontSize: 16 }}>Saved Issue &amp; Feedback Reports</h3>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Each report bundles your note, a short replay, and recent diagnostic logs for troubleshooting.
            </div>
          </div>
          <div style={{ display: 'flex', gap: 6 }}>
            <button type="button" className="btn btn-sm" onClick={() => void loadList()}>
              <RefreshCw size={12} /> Refresh
            </button>
            <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close issue reports">
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="bb-replay-grid" style={{ display: 'grid', gridTemplateColumns: '280px minmax(0, 1fr)', gap: 14, minHeight: 420 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, overflowY: 'auto', maxHeight: 520 }}>
            {listErr && (
              <div role="alert" style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12, display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <span>Could not load reports: {listErr}</span>
                <button type="button" className="btn btn-sm" onClick={() => void loadList()}>Retry</button>
              </div>
            )}
            {!listErr && reports.length === 0 && (
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', padding: 12 }}>
                No issue reports filed yet. Click the Report Issue button anytime to attach a short screen replay and recent activity logs.
              </div>
            )}
            {reports.map((r) => (
              <button
                key={r.id}
                type="button"
                aria-pressed={selected?.id === r.id}
                className="btn"
                style={{
                  flexDirection: 'column',
                  alignItems: 'flex-start',
                  textAlign: 'start',
                  height: 'auto',
                  padding: '9px 10px',
                  borderColor: selected?.id === r.id ? 'var(--brand)' : undefined,
                }}
                onClick={() => void openReport(r.id)}
              >
                <div style={{ display: 'flex', width: '100%', justifyContent: 'space-between', gap: 6 }}>
                  <span className="badge badge-brand">{humanizeEnum(r.category)}</span>
                  <span className="badge">{humanizeEnum(r.status)}</span>
                </div>
                <strong style={{ fontSize: 12.5, marginTop: 4 }}>{r.title}</strong>
                <span style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                  #{r.id}, {r.user_email}, {r.route}, {r.viewport?.aspectLabel ?? 'screen'}
                </span>
              </button>
            ))}
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 10, minWidth: 0 }}>
            {!selected ? (
              <div className="card card-pad" style={{ color: 'var(--ink-muted)' }}>
                Select a report to inspect its screen replay, notes, and diagnostic logs.
              </div>
            ) : (
              <>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                  <div>
                    <strong style={{ fontSize: 14 }}>#{selected.id} — {selected.title}</strong>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {selected.user_email} ({humanizeEnum(selected.user_role)}) · Screen {vpW}×{vpH} (scaled {target480.width}×{target480.height})
                    </div>
                  </div>
                  {canTriage && (
                    <div style={{ display: 'flex', gap: 6 }}>
                      {(['open', 'triaged', 'in_progress', 'resolved'] as const).map((st) => (
                        <button
                          key={st}
                          type="button"
                          aria-pressed={selected.status === st}
                          className={`btn btn-sm ${selected.status === st ? 'btn-primary' : ''}`}
                          onClick={() => void setStatus(selected.id, st)}
                        >
                          {humanizeEnum(st)}
                        </button>
                      ))}
                    </div>
                  )}
                </div>

                {selected.transcript && (
                  <div className="card card-pad" style={{ background: 'var(--surface-2)', fontSize: 12.5 }}>
                    <strong>Voice / Note Transcript:</strong> {selected.transcript}
                  </div>
                )}

                {selected.audio_data_url && (
                  <audio controls src={selected.audio_data_url} style={{ width: '100%', height: 34 }} />
                )}

                {selected.replay_mode === 'video_480p_10fps' && videoDataUrl ? (
                  <video
                    controls
                    src={videoDataUrl}
                    style={{ width: '100%', maxHeight: 300, borderRadius: 'var(--radius-sm)', background: '#000' }}
                  />
                ) : (
                  <div style={{ border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', padding: 8, background: 'var(--surface-2)' }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
                      <span style={{ fontSize: 11.5, fontWeight: 600 }}>
                        Page Replay ({Math.round(((selected.replay_bytes ?? selected.replay_json.length) || 0) / 1024)} KB)
                      </span>
                      <button type="button" className="btn btn-sm btn-primary" onClick={togglePlay}>
                        {playing ? <Pause size={12} /> : <Play size={12} />}
                        {playing ? 'Pause' : 'Play 60s Replay'}
                      </button>
                    </div>
                    <div style={{ overflow: 'hidden', height: Math.min(260, Math.round(vpH * scale) + 12), position: 'relative' }}>
                      <div ref={stageRef} style={{ transform: `scale(${scale})`, transformOrigin: 'top center' }} />
                    </div>
                  </div>
                )}

                <details>
                  <summary style={{ cursor: 'pointer', fontSize: 12, fontWeight: 600, color: 'var(--ink-secondary)', marginBottom: 6 }}>
                    Technical diagnostic logs ({selected.pre_server_logs.length + selected.post_server_logs.length + selected.pre_client_logs.length + selected.post_client_logs.length} events)
                  </summary>
                  <div className="seg-toggle" role="tablist" aria-label="Blackbox diagnostic logs" style={{ marginBottom: 6, marginTop: 6, flexWrap: 'wrap' }}>
                    <button type="button" role="tab" aria-selected={logTab === 'pre_server'} tabIndex={logTab === 'pre_server' ? 0 : -1} className={`seg-btn ${logTab === 'pre_server' ? 'active' : ''}`} onClick={() => setLogTab('pre_server')}>
                      Server -1h ({selected.pre_server_logs.length})
                    </button>
                    <button type="button" role="tab" aria-selected={logTab === 'post_server'} tabIndex={logTab === 'post_server' ? 0 : -1} className={`seg-btn ${logTab === 'post_server' ? 'active' : ''}`} onClick={() => setLogTab('post_server')}>
                      Server +1h ({selected.post_server_logs.length})
                    </button>
                    <button type="button" role="tab" aria-selected={logTab === 'pre_client'} tabIndex={logTab === 'pre_client' ? 0 : -1} className={`seg-btn ${logTab === 'pre_client' ? 'active' : ''}`} onClick={() => setLogTab('pre_client')}>
                      Client -1h ({selected.pre_client_logs.length})
                    </button>
                    <button type="button" role="tab" aria-selected={logTab === 'post_client'} tabIndex={logTab === 'post_client' ? 0 : -1} className={`seg-btn ${logTab === 'post_client' ? 'active' : ''}`} onClick={() => setLogTab('post_client')}>
                      Client +1h ({selected.post_client_logs.length})
                    </button>
                  </div>
                  <pre
                    role="tabpanel"
                    className="mono"
                    style={{
                      margin: 0,
                      maxHeight: 140,
                      overflowY: 'auto',
                      padding: 8,
                      borderRadius: 'var(--radius-sm)',
                      background: 'var(--surface-2)',
                      fontSize: 11,
                    }}
                  >
                    {activeLogs.length === 0
                      ? 'No events recorded in this window yet (follow-up activity is collected for up to 60 minutes after submission).'
                      : JSON.stringify(activeLogs.slice(-40), null, 2)}
                  </pre>
                </details>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

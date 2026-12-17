import { useEffect, useRef, useState } from 'react';
import { Replayer, type eventWithTime } from 'rrweb';
import { Play, Pause, RefreshCw, X } from 'lucide-react';
import { patchJson } from '../api';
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
  const [selected, setSelected] = useState<BlackboxDetailRow | null>(null);
  const [logTab, setLogTab] = useState<'pre_server' | 'post_server' | 'pre_client' | 'post_client'>('pre_server');
  const [playing, setPlaying] = useState(false);
  const finishedRef = useRef(false);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const replayerRef = useRef<Replayer | null>(null);

  const loadList = async () => {
    try {
      const res = await fetch('/api/v3/blackbox/reports?limit=50', { credentials: 'same-origin' });
      if (res.ok) {
        const body = (await res.json()) as { reports?: BlackboxReportSummaryRow[] };
        setReports(body.reports ?? []);
      }
    } catch {
      // Ignore transient errors
    }
  };

  useEffect(() => {
    if (!open) return;
    void loadList();
    const onTopic = (ev: Event) => {
      const topic = (ev as CustomEvent<string>).detail;
      if (topic === 'blackbox' || topic === 'reconnect') void loadList();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, [open]);

  const openReport = async (id: number) => {
    try {
      const res = await fetch(`/api/v3/blackbox/reports/${id}`, { credentials: 'same-origin' });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const body = (await res.json()) as { report: BlackboxDetailRow };
      setSelected(body.report);
      setPlaying(false);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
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
      onNotify(`Report #${id} marked ${status}`);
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
    <div className="modal-backdrop statera-no-record" role="dialog" aria-modal="true">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div
        className="modal-card"
        style={{ maxWidth: 980, padding: 18 }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
          <div>
            <h3 style={{ margin: 0, fontSize: 16 }}>Voice Blackbox Reports (30s Pre/Post Replay &amp; ±1h RAM Logs)</h3>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Accessible directly by AI agents via MCP tool <code>statera_blackbox_reports</code>.
            </div>
          </div>
          <div style={{ display: 'flex', gap: 6 }}>
            <button type="button" className="btn btn-sm" onClick={() => void loadList()}>
              <RefreshCw size={12} /> Refresh
            </button>
            <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close blackbox inbox">
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="bb-replay-grid" style={{ display: 'grid', gridTemplateColumns: '280px minmax(0, 1fr)', gap: 14, minHeight: 420 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, overflowY: 'auto', maxHeight: 520 }}>
            {reports.length === 0 && (
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', padding: 12 }}>
                No voice reports filed yet. Click the floating mic button anytime to capture 30s before + 30s after + ±1h RAM logs.
              </div>
            )}
            {reports.map((r) => (
              <button
                key={r.id}
                type="button"
                className="btn"
                style={{
                  flexDirection: 'column',
                  alignItems: 'flex-start',
                  textAlign: 'left',
                  height: 'auto',
                  padding: '9px 10px',
                  borderColor: selected?.id === r.id ? 'var(--brand)' : undefined,
                }}
                onClick={() => void openReport(r.id)}
              >
                <div style={{ display: 'flex', width: '100%', justifyContent: 'space-between', gap: 6 }}>
                  <span className="badge badge-brand">{r.category}</span>
                  <span className="badge">{r.status}</span>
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
                Select a report on the left to inspect its 480p@10fps aspect-scaled replay, voice transcript, and ±1h RAM diagnostic logs.
              </div>
            ) : (
              <>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                  <div>
                    <strong style={{ fontSize: 14 }}>#{selected.id} — {selected.title}</strong>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {selected.user_email} ({selected.user_role}) · Viewport {vpW}×{vpH} → 480p replay {target480.width}×{target480.height} @ 10fps
                    </div>
                  </div>
                  {canTriage && (
                    <div style={{ display: 'flex', gap: 6 }}>
                      {(['open', 'triaged', 'in_progress', 'resolved'] as const).map((st) => (
                        <button
                          key={st}
                          type="button"
                          className={`btn btn-sm ${selected.status === st ? 'btn-primary' : ''}`}
                          onClick={() => void setStatus(selected.id, st)}
                        >
                          {st}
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
                        In-App DOM Replay ({Math.round(((selected.replay_bytes ?? selected.replay_json.length) || 0) / 1024)} KB, 10fps, scaled {target480.width}×{target480.height})
                      </span>
                      <button type="button" className="btn btn-sm btn-primary" onClick={togglePlay}>
                        {playing ? <Pause size={12} /> : <Play size={12} />}
                        {playing ? 'Pause' : 'Play 60s Replay'}
                      </button>
                    </div>
                    <div style={{ overflow: 'hidden', height: Math.min(260, Math.round(vpH * scale) + 12), position: 'relative' }}>
                      <div ref={stageRef} style={{ transform: `scale(${scale})`, transformOrigin: 'top left' }} />
                    </div>
                  </div>
                )}

                <div>
                  <div className="seg-toggle" style={{ marginBottom: 6 }}>
                    <button type="button" className={`seg-btn ${logTab === 'pre_server' ? 'active' : ''}`} onClick={() => setLogTab('pre_server')}>
                      Server -1h ({selected.pre_server_logs.length})
                    </button>
                    <button type="button" className={`seg-btn ${logTab === 'post_server' ? 'active' : ''}`} onClick={() => setLogTab('post_server')}>
                      Server +1h ({selected.post_server_logs.length})
                    </button>
                    <button type="button" className={`seg-btn ${logTab === 'pre_client' ? 'active' : ''}`} onClick={() => setLogTab('pre_client')}>
                      Client -1h ({selected.pre_client_logs.length})
                    </button>
                    <button type="button" className={`seg-btn ${logTab === 'post_client' ? 'active' : ''}`} onClick={() => setLogTab('post_client')}>
                      Client +1h ({selected.post_client_logs.length})
                    </button>
                  </div>
                  <pre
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
                      ? 'No events recorded in this window yet (post-1h tail fills live in RAM for 60 min after submission).'
                      : JSON.stringify(activeLogs.slice(-40), null, 2)}
                  </pre>
                </div>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { Check, Film, Inbox, Mic, MicOff, Square, Video, X } from 'lucide-react';
import { clientBlackboxLog } from '../blackbox/blackboxLog';
import { RamDashcamRecorder, blobToDataUrl } from '../blackbox/blackboxRecorder';
import { BlackboxReplayModal } from './BlackboxReplayModal';
import { calc480pDimensions, type ViewportProfile } from '../layout/useViewportProfile';
import { type LocaleCode, localeDir } from '../i18n';
import { postJson } from '../api';
import { assertSyncWritable } from '../sync/syncGuard';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface Props {
  enabled: boolean;
  canTriage?: boolean;
  route: string;
  locale?: LocaleCode;
  viewport: ViewportProfile;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface SpeechRecognitionLike {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((ev: { results: ArrayLike<{ 0?: { transcript?: string } }> }) => void) | null;
  start: () => void;
  stop: () => void;
}

const POST_RECORD_SECONDS = 30;

export function FloatingMicBlackbox({ enabled, canTriage = false, route, locale, viewport, onNotify }: Props) {
  const recorderRef = useRef<RamDashcamRecorder | null>(null);
  const micRecorderRef = useRef<MediaRecorder | null>(null);
  const micChunksRef = useRef<Blob[]>([]);
  const speechRef = useRef<SpeechRecognitionLike | null>(null);

  const [hudOpen, setHudOpen] = useState(false);
  const [inboxOpen, setInboxOpen] = useState(false);
  const [recording, setRecording] = useState(false);
  const [postElapsed, setPostElapsed] = useState(0);
  const [category, setCategory] = useState<'bug' | 'feature' | 'ux' | 'idea'>('bug');
  const [title, setTitle] = useState('');
  const [transcript, setTranscript] = useState('');
  const [saving, setSaving] = useState(false);
  const [videoMode, setVideoMode] = useState(false);
  const [ramKb, setRamKb] = useState(0);
  const [preRollSecs, setPreRollSecs] = useState(0);

  // Draggable pill with edge auto-snap
  const [pos, setPos] = useState<{ x: number; y: number }>(() => ({
    x: typeof window === 'undefined' ? 24 : Math.max(16, window.innerWidth - 172),
    y: typeof window === 'undefined' ? 24 : Math.max(72, window.innerHeight - 72),
  }));
  const [dragging, setDragging] = useState(false);
  const dragOriginRef = useRef<{ px: number; py: number; x: number; y: number; moved: boolean } | null>(null);

  // Start / stop RAM-only ring buffers strictly when module is enabled
  useEffect(() => {
    if (!enabled) {
      recorderRef.current?.stopAll();
      recorderRef.current = null;
      clientBlackboxLog.stop();
      return;
    }
    clientBlackboxLog.start();
    const rec = new RamDashcamRecorder();
    rec.startDomRing();
    recorderRef.current = rec;
    const statsTimer = window.setInterval(() => {
      const bytes = rec.approxRamBytes() + clientBlackboxLog.approxRamBytes();
      setRamKb(Math.max(1, Math.round(bytes / 1024)));
      setPreRollSecs(rec.preRollSeconds());
    }, 2_000);
    return () => {
      window.clearInterval(statsTimer);
      rec.stopAll();
      recorderRef.current = null;
      clientBlackboxLog.stop();
    };
  }, [enabled]);

  useEffect(() => {
    if (enabled) {
      clientBlackboxLog.push('route', `Navigated to /${route}`);
    }
  }, [enabled, route]);

  useEffect(() => {
    if (enabled) {
      clientBlackboxLog.push(
        'viewport',
        `${viewport.width}x${viewport.height} (${viewport.aspectLabel}, ${viewport.tier}, ${viewport.cols} cols)`
      );
    }
  }, [enabled, viewport.aspectLabel, viewport.cols, viewport.height, viewport.tier, viewport.width]);

  // Keep pill snapped inside viewport on resize/orientation change
  useEffect(() => {
    setPos((prev) => ({
      x: prev.x > viewport.width / 2 ? Math.max(16, viewport.width - 172) : 16,
      y: Math.min(Math.max(68, prev.y), Math.max(68, viewport.height - 72)),
    }));
  }, [viewport.height, viewport.width]);

  const stopMicAndSpeech = useCallback((): Promise<void> => {
    try {
      speechRef.current?.stop();
    } catch {
      // Ignore stop race
    }
    speechRef.current = null;
    const mr = micRecorderRef.current;
    micRecorderRef.current = null;
    if (!mr) return Promise.resolve();
    const stopTracks = () => {
      try {
        for (const t of mr.stream.getTracks()) t.stop();
      } catch {
        // Ignore track teardown race
      }
    };
    if (mr.state === 'inactive') {
      stopTracks();
      return Promise.resolve();
    }
    return new Promise((resolve) => {
      let settled = false;
      const finish = () => {
        if (settled) return;
        settled = true;
        stopTracks();
        resolve();
      };
      const timer = window.setTimeout(finish, 600);
      mr.addEventListener(
        'stop',
        () => {
          window.clearTimeout(timer);
          finish();
        },
        { once: true }
      );
      try {
        mr.stop();
      } catch {
        window.clearTimeout(timer);
        finish();
      }
    });
  }, []);

  useEffect(() => {
    return () => {
      void stopMicAndSpeech();
    };
  }, [stopMicAndSpeech]);

  const startCapture = useCallback(async () => {
    const rec = recorderRef.current;
    if (!rec) return;
    rec.beginPostClickCapture();
    setRecording(true);
    setPostElapsed(0);
    setHudOpen(true);
    micChunksRef.current = [];

    // Live speech-to-text if supported
    const win = window as unknown as {
      SpeechRecognition?: new () => SpeechRecognitionLike;
      webkitSpeechRecognition?: new () => SpeechRecognitionLike;
    };
    const SR = win.SpeechRecognition ?? win.webkitSpeechRecognition;
    if (SR) {
      try {
        const sr = new SR();
        const docLang = document.documentElement.lang.toLowerCase();
        sr.lang =
          docLang.startsWith('en')
            ? 'en-US'
            : docLang.startsWith('hi')
              ? 'hi-IN'
              : docLang.startsWith('ar')
                ? 'ar-SA'
                : 'de-DE';
        sr.continuous = true;
        sr.interimResults = true;
        sr.onresult = (ev) => {
          const text = Array.from(ev.results)
            .map((r) => r[0]?.transcript ?? '')
            .join(' ')
            .trim();
          if (text) setTranscript(text);
        };
        sr.start();
        speechRef.current = sr;
      } catch {
        // Browser blocked speech API; user can type or record audio
      }
    }

    // Optional voice audio clip in RAM
    if (navigator.mediaDevices?.getUserMedia) {
      try {
        const audioStream = await navigator.mediaDevices.getUserMedia({ audio: true });
        const mr = new MediaRecorder(audioStream);
        mr.ondataavailable = (ev) => {
          if (ev.data.size > 0) micChunksRef.current.push(ev.data);
        };
        mr.start(500);
        micRecorderRef.current = mr;
      } catch {
        // Microphone unavailable or denied; text + 60s dashcam + ±1h RAM logs still work!
      }
    }
  }, []);

  // 30-second post-click countdown timer (pure state increment; stop runs in dedicated effect)
  useEffect(() => {
    if (!recording) return;
    const t = window.setInterval(() => {
      setPostElapsed((s) => Math.min(POST_RECORD_SECONDS, s + 1));
    }, 1_000);
    return () => window.clearInterval(t);
  }, [recording]);

  useEffect(() => {
    if (recording && postElapsed >= POST_RECORD_SECONDS) {
      recorderRef.current?.freezeCapture();
      void stopMicAndSpeech();
      setRecording(false);
    }
  }, [recording, postElapsed, stopMicAndSpeech]);

  // Keyboard shortcut Alt+M
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.altKey && e.key.toLowerCase() === 'm') {
        e.preventDefault();
        if (!hudOpen) void startCapture();
        else setHudOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [enabled, hudOpen, startCapture]);

  const submitCapture = async () => {
    const rec = recorderRef.current;
    if (!rec) return;
    try {
      assertSyncWritable();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
      return;
    }
    setSaving(true);
    await stopMicAndSpeech();
    setRecording(false);
    try {
      const captured = await rec.finishCapture();
      let audioDataUrl = '';
      if (micChunksRef.current.length > 0) {
        audioDataUrl = await blobToDataUrl(new Blob(micChunksRef.current, { type: 'audio/webm' }));
      }
      const cleanTitle = title.trim() || transcript.trim().slice(0, 72) || `${category.toUpperCase()} capture on /${route}`;
      const preClientLogs = clientBlackboxLog.snapshotPreHour();
      const dim480 = calc480pDimensions(viewport.width, viewport.height);
      const body = await postJson<{ ok?: boolean; id?: number; error?: string }>('/api/v3/blackbox/reports', {
        category,
        title: cleanTitle,
        transcript: transcript.trim(),
        route,
        viewport: { ...viewport, replay480p: dim480, fps: 10 },
        replay_mode: captured.mode,
        replay_json: captured.payload,
        audio_data_url: audioDataUrl,
        pre_client_logs: preClientLogs,
      });
      if (!body.id) {
        throw new Error(body.error ?? 'Save failed');
      }
      clientBlackboxLog.registerPostHourWatcher(body.id);
      onNotify(`Issue Report #${body.id} saved with replay and diagnostic timeline`);
      setTitle('');
      setTranscript('');
      setPostElapsed(0);
      setHudOpen(false);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const cancelCapture = useCallback(() => {
    void stopMicAndSpeech();
    recorderRef.current?.cancelCapture();
    setRecording(false);
    setPostElapsed(0);
    setHudOpen(false);
  }, [stopMicAndSpeech]);

  useEscapeKey(hudOpen, cancelCapture);

  const toggle480pVideo = async () => {
    const rec = recorderRef.current;
    if (!rec) return;
    if (videoMode) {
      rec.stopVideoRing();
      setVideoMode(false);
      onNotify('Switched back to lightweight page replay');
    } else {
      const ok = await rec.enable480pVideoRing(viewport.width, viewport.height);
      setVideoMode(ok);
      onNotify(ok ? 'Screen capture active for issue reports' : 'Screen capture cancelled — staying on lightweight page replay');
    }
  };

  const suppressClickRef = useRef(false);
  const onPointerDown = (e: ReactPointerEvent<HTMLButtonElement>) => {
    suppressClickRef.current = false;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragOriginRef.current = { px: e.clientX, py: e.clientY, x: pos.x, y: pos.y, moved: false };
    setDragging(true);
  };
  const onPointerMove = (e: ReactPointerEvent<HTMLButtonElement>) => {
    const orig = dragOriginRef.current;
    if (!orig) return;
    const dx = e.clientX - orig.px;
    const dy = e.clientY - orig.py;
    if (Math.abs(dx) > 5 || Math.abs(dy) > 5) orig.moved = true;
    if (orig.moved) setPos({ x: Math.min(Math.max(12, orig.x + dx), window.innerWidth - 160), y: Math.min(Math.max(64, orig.y + dy), window.innerHeight - 62) });
  };

  const onPointerUp = () => {
    const orig = dragOriginRef.current;
    dragOriginRef.current = null;
    setDragging(false);
    if (!orig || !orig.moved) return;
    suppressClickRef.current = true;
    window.setTimeout(() => { suppressClickRef.current = false; }, 0);
    const snapX = pos.x + 80 > window.innerWidth / 2 ? Math.max(16, window.innerWidth - 172) : 16;
    setPos((p) => ({ x: snapX, y: p.y }));
  };

  const onPointerCancel = () => {
    dragOriginRef.current = null;
    suppressClickRef.current = false;
    setDragging(false);
  };

  const onFabClick = () => {
    if (suppressClickRef.current) { suppressClickRef.current = false; return; }
    if (!hudOpen) void startCapture(); else setHudOpen(false);
  };

  if (!enabled) return null;

  const dim480 = calc480pDimensions(viewport.width, viewport.height);
  const isRtl = locale ? localeDir(locale) === 'rtl' : (typeof document !== 'undefined' && document.documentElement.dir === 'rtl');
  const fabX = Math.max(8, pos.x - 42);
  const fabInlineStart = isRtl ? Math.max(8, viewport.width - fabX - 180) : fabX;
  const hudNearEnd = isRtl ? pos.x <= viewport.width / 2 : pos.x > viewport.width / 2;

  return (
    <>
      <div className="statera-no-record" style={{ position: 'fixed', insetInlineStart: fabInlineStart, top: pos.y, zIndex: 50, display: 'flex', alignItems: 'center', gap: 6 }}>
        <button
          type="button"
          className="btn btn-sm"
          style={{ borderRadius: 999, padding: '6px 9px', boxShadow: 'var(--shadow-md)' }}
          onClick={() => setInboxOpen(true)}
          title="View saved issue reports"
          aria-label="View saved issue reports"
          data-testid="blackbox-reports-btn"
        >
          <Inbox size={13} />
        </button>
        <button
          type="button"
          className={`blackbox-fab ${dragging ? 'dragging' : ''} ${recording ? 'recording' : ''}`}
          style={{ position: 'static' }}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={onPointerCancel}
          onClick={onFabClick}
          title="Report an issue or idea (Alt+M) · Captures last 30s of screen and diagnostics on demand · Drag to reposition"
          data-testid="floating-mic-blackbox"
        >
          <span className="blackbox-pulse" />
          {recording ? <MicOff size={15} /> : <Mic size={15} />}
          <span>{recording ? `Recording +${postElapsed}s / 30s` : 'Report Issue'}</span>
        </button>
      </div>

      {hudOpen && (
        <div
          className="blackbox-hud statera-no-record"
          role="dialog"
          aria-modal="false"
          aria-label="Issue and feedback capture"
          style={{
            insetInlineEnd: hudNearEnd ? 16 : undefined,
            insetInlineStart: !hudNearEnd ? 16 : undefined,
            bottom: 78,
          }}
          data-testid="blackbox-hud"
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <div>
              <strong style={{ fontSize: 13.5 }}>Issue &amp; Feedback Capture</strong>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                Captures the last {preRollSecs}s of screen &amp; recent diagnostics on demand ({ramKb} KB in memory · {dim480.width}×{dim480.height})
              </div>
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <button type="button" className="btn btn-sm" onClick={() => setInboxOpen(true)} title="Open saved reports">
                <Inbox size={12} /> Reports
              </button>
              <button type="button" className="btn btn-icon" onClick={cancelCapture} aria-label="Close voice capture">
                <X size={14} />
              </button>
            </div>
          </div>

          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {(['bug', 'feature', 'ux', 'idea'] as const).map((cat) => (
              <button
                key={cat}
                type="button"
                aria-pressed={category === cat}
                className={`btn btn-sm ${category === cat ? 'btn-primary' : ''}`}
                onClick={() => setCategory(cat)}
              >
                {cat === 'bug' ? 'Bug' : cat === 'feature' ? 'Feature Request' : cat === 'ux' ? 'UI / Layout' : 'Idea'}
              </button>
            ))}
            <button
              type="button"
              aria-pressed={videoMode}
              className="btn btn-sm"
              style={{ marginInlineStart: 'auto' }}
              onClick={() => void toggle480pVideo()}
              title="Switch between lightweight page snapshots and screen video recording"
            >
              {videoMode ? <Video size={12} /> : <Film size={12} />}
              {videoMode ? 'Screen Video ON' : 'Page Replay'}
            </button>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: 12, padding: '6px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
            <span>Last 30s saved · Recording: <strong>+{postElapsed}s / {POST_RECORD_SECONDS}s</strong></span>
            {recording && (
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  recorderRef.current?.freezeCapture();
                  void stopMicAndSpeech();
                  setRecording(false);
                }}
              >
                <Square size={11} /> Stop Early
              </button>
            )}
          </div>

          <input className="input" aria-label="Short title (optional: auto-filled from voice transcript)" placeholder="Short title (optional: auto-filled from voice transcript)" value={title} onChange={(e) => setTitle(e.target.value)} />
          <textarea className="input" rows={3} aria-label="Speak naturally or type the bug / feature request here" placeholder="Speak naturally or type the bug / feature request here…" value={transcript} onChange={(e) => setTranscript(e.target.value)} />

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <span style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
              Recent browser ({clientBlackboxLog.count()}) and server diagnostic logs attached automatically
            </span>
            <button type="button" className="btn btn-primary" disabled={saving} onClick={() => void submitCapture()} data-testid="blackbox-save-btn">
              <Check size={14} /> {saving ? 'Saving…' : 'Save Capture'}
            </button>
          </div>
        </div>
      )}

      <BlackboxReplayModal open={inboxOpen} canTriage={canTriage} onClose={() => setInboxOpen(false)} onNotify={onNotify} />
    </>
  );
}

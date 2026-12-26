import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, Film, Inbox, Mic, MicOff, Square, Video, X } from 'lucide-react';
import { clientBlackboxLog } from '../blackbox/blackboxLog';
import { RamDashcamRecorder, blobToDataUrl } from '../blackbox/blackboxRecorder';
import { BlackboxReplayModal } from './BlackboxReplayModal';
import { calc480pDimensions, type ViewportProfile } from '../layout/useViewportProfile';
import { type LocaleCode } from '../i18n';
import { postJson } from '../api';
import { assertSyncWritable } from '../sync/syncGuard';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface Props {
  enabled: boolean;
  canTriage?: boolean;
  hudOpen: boolean;
  onHudOpenChange: (open: boolean) => void;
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
const PREROLL_OPTOUT_KEY = 'statera_blackbox_preroll_optout';

function readPreRollOptOut(): boolean {
  try {
    return localStorage.getItem(PREROLL_OPTOUT_KEY) === '1';
  } catch {
    return false;
  }
}

export function FloatingMicBlackbox({
  enabled,
  canTriage = false,
  hudOpen,
  onHudOpenChange,
  route,
  viewport,
  onNotify,
}: Props) {
  const recorderRef = useRef<RamDashcamRecorder | null>(null);
  const micRecorderRef = useRef<MediaRecorder | null>(null);
  const micChunksRef = useRef<Blob[]>([]);
  const speechRef = useRef<SpeechRecognitionLike | null>(null);
  const prevHudOpenRef = useRef(false);

  const [preRollOptOut, setPreRollOptOut] = useState<boolean>(readPreRollOptOut);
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
  const [capturedPreRollSecs, setCapturedPreRollSecs] = useState(0);

  // Keep lightweight RAM-only ring mounted whenever enabled (unless opted out in localStorage)
  useEffect(() => {
    if (!enabled) {
      recorderRef.current?.stopAll();
      recorderRef.current = null;
      clientBlackboxLog.stop();
      setPreRollSecs(0);
      return;
    }
    const rec = recorderRef.current ?? new RamDashcamRecorder();
    recorderRef.current = rec;
    if (!preRollOptOut) {
      clientBlackboxLog.start();
      rec.startDomRing();
    } else if (!recording && !hudOpen) {
      rec.stopDomRing();
      clientBlackboxLog.stop();
      setPreRollSecs(0);
    }
    const statsTimer = window.setInterval(() => {
      const bytes = rec.approxRamBytes() + clientBlackboxLog.approxRamBytes();
      setRamKb(bytes > 0 ? Math.max(1, Math.round(bytes / 1024)) : 0);
      setPreRollSecs(rec.preRollSeconds());
    }, 1_000);
    return () => {
      window.clearInterval(statsTimer);
    };
  }, [enabled, preRollOptOut, recording, hudOpen]);

  // Teardown only on actual unmount or disable
  useEffect(() => {
    return () => {
      recorderRef.current?.stopAll();
      recorderRef.current = null;
      clientBlackboxLog.stop();
    };
  }, []);

  useEffect(() => {
    if (enabled && !preRollOptOut) {
      clientBlackboxLog.push('route', `Navigated to /${route}`);
    }
  }, [enabled, preRollOptOut, route]);

  useEffect(() => {
    if (enabled && !preRollOptOut) {
      clientBlackboxLog.push(
        'viewport',
        `${viewport.width}x${viewport.height} (${viewport.aspectLabel}, ${viewport.tier}, ${viewport.cols} cols)`
      );
    }
  }, [enabled, preRollOptOut, viewport.aspectLabel, viewport.cols, viewport.height, viewport.tier, viewport.width]);

  const stopMicAndSpeech = useCallback((): Promise<void> => {
    try { speechRef.current?.stop(); } catch { /* ignore */ }
    speechRef.current = null;
    const mr = micRecorderRef.current;
    micRecorderRef.current = null;
    if (!mr) return Promise.resolve();
    const stopTracks = () => {
      try {
        for (const trk of mr.stream.getTracks()) trk.stop();
      } catch { /* ignore */ }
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
      mr.addEventListener('stop', () => { window.clearTimeout(timer); finish(); }, { once: true });
      try { mr.stop(); } catch { window.clearTimeout(timer); finish(); }
    });
  }, []);

  useEffect(() => () => { void stopMicAndSpeech(); }, [stopMicAndSpeech]);

  const startCapture = useCallback(async () => {
    let rec = recorderRef.current;
    if (!rec) {
      rec = new RamDashcamRecorder();
      recorderRef.current = rec;
    }
    if (preRollOptOut) {
      clientBlackboxLog.start();
      rec.startDomRing();
    }
    const exactPreRoll = rec.preRollSeconds();
    setPreRollSecs(exactPreRoll);
    setCapturedPreRollSecs(exactPreRoll);
    rec.beginPostClickCapture();
    setRecording(true);
    setPostElapsed(0);
    micChunksRef.current = [];

    const win = window as unknown as {
      SpeechRecognition?: new () => SpeechRecognitionLike;
      webkitSpeechRecognition?: new () => SpeechRecognitionLike;
    };
    const SR = win.SpeechRecognition ?? win.webkitSpeechRecognition;
    if (SR) {
      try {
        const sr = new SR();
        const docLang = document.documentElement.lang.toLowerCase();
        sr.lang = docLang.startsWith('en') ? 'en-US' : docLang.startsWith('hi') ? 'hi-IN' : docLang.startsWith('ar') ? 'ar-SA' : 'de-DE';
        sr.continuous = true;
        sr.interimResults = true;
        sr.onresult = (ev) => {
          const text = Array.from(ev.results).map((r) => r[0]?.transcript ?? '').join(' ').trim();
          if (text) setTranscript(text);
        };
        sr.start();
        speechRef.current = sr;
      } catch { /* browser speech API unavailable */ }
    }

    if (navigator.mediaDevices?.getUserMedia) {
      try {
        const audioStream = await navigator.mediaDevices.getUserMedia({ audio: true });
        const mr = new MediaRecorder(audioStream);
        mr.ondataavailable = (ev) => {
          if (ev.data.size > 0) micChunksRef.current.push(ev.data);
        };
        mr.start(500);
        micRecorderRef.current = mr;
      } catch { /* microphone denied; replay + logs still capture cleanly */ }
    }
  }, [preRollOptOut]);

  const cancelCapture = useCallback(() => {
    void stopMicAndSpeech();
    recorderRef.current?.cancelCapture();
    setRecording(false);
    setPostElapsed(0);
    onHudOpenChange(false);
  }, [onHudOpenChange, stopMicAndSpeech]);

  // React to controlled HUD toggle (⌘K -> Report Issue OR Alt+M) without unmounting ring
  useEffect(() => {
    const wasOpen = prevHudOpenRef.current;
    prevHudOpenRef.current = hudOpen;
    if (hudOpen && !wasOpen) {
      void startCapture();
    } else if (!hudOpen && wasOpen && recording) {
      void stopMicAndSpeech();
      recorderRef.current?.cancelCapture();
      setRecording(false);
      setPostElapsed(0);
    }
  }, [hudOpen, recording, startCapture, stopMicAndSpeech]);

  useEffect(() => {
    if (!recording) return;
    const timer = window.setInterval(() => {
      setPostElapsed((s) => Math.min(POST_RECORD_SECONDS, s + 1));
    }, 1_000);
    return () => window.clearInterval(timer);
  }, [recording]);

  useEffect(() => {
    if (recording && postElapsed >= POST_RECORD_SECONDS) {
      recorderRef.current?.freezeCapture();
      void stopMicAndSpeech();
      setRecording(false);
    }
  }, [recording, postElapsed, stopMicAndSpeech]);

  // Always-active Alt+M global shortcut while voice-blackbox module is enabled
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.altKey && e.key.toLowerCase() === 'm') {
        e.preventDefault();
        onHudOpenChange(!hudOpen);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [enabled, hudOpen, onHudOpenChange]);

  useEscapeKey(hudOpen && !inboxOpen, cancelCapture);

  const togglePreRollPref = (keepAlwaysOn: boolean) => {
    const nextOptOut = !keepAlwaysOn;
    setPreRollOptOut(nextOptOut);
    try {
      localStorage.setItem(PREROLL_OPTOUT_KEY, nextOptOut ? '1' : '0');
    } catch { /* restricted storage */ }
    onNotify(
      nextOptOut
        ? 'Background 30s RAM pre-roll paused (captures still start on Alt+M)'
        : 'Always-on 30s RAM pre-roll buffer enabled'
    );
  };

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
      if (!body.id) throw new Error(body.error ?? 'Save failed');
      clientBlackboxLog.registerPostHourWatcher(body.id);
      onNotify(`Issue Report #${body.id} saved with replay and diagnostic timeline`);
      setTitle('');
      setTranscript('');
      setPostElapsed(0);
      onHudOpenChange(false);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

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
      onNotify(ok ? 'Keyframe-safe 480p video ring active' : 'Screen capture cancelled: staying on lightweight page replay');
    }
  };

  if (!enabled) return null;
  if (!hudOpen && !recording && !inboxOpen) return null;

  const dim480 = calc480pDimensions(viewport.width, viewport.height);
  const shownPreRoll = recording || hudOpen ? capturedPreRollSecs : preRollSecs;
  const preRollStatusText =
    shownPreRoll > 0
      ? `Last ${shownPreRoll}s captured`
      : preRollOptOut
        ? 'Pre-roll off (0s)'
        : 'Pre-roll 0s (buffering)';

  return (
    <>
      {(hudOpen || recording) && (
        <div className="statera-no-record" style={{ position: 'fixed', insetInlineEnd: 16, bottom: 16, zIndex: 50, display: 'flex', alignItems: 'center', gap: 6 }}>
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
            className={`blackbox-fab ${recording ? 'recording' : ''}`}
            style={{ position: 'static', cursor: 'pointer' }}
            onClick={() => onHudOpenChange(!hudOpen)}
            title="Toggle issue recorder HUD (Alt+M)"
            data-testid="floating-mic-blackbox"
          >
            <span className="blackbox-pulse" />
            {recording ? <MicOff size={15} /> : <Mic size={15} />}
            <span>{recording ? `Recording +${postElapsed}s / 30s` : 'Report Issue'}</span>
          </button>
        </div>
      )}

      {hudOpen && (
        <div
          className="blackbox-hud statera-no-record"
          role="dialog"
          aria-modal="false"
          aria-label="Issue and feedback capture"
          style={{ insetInlineEnd: 16, bottom: 78 }}
          data-testid="blackbox-hud"
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <div>
              <strong style={{ fontSize: 13.5 }}>Issue &amp; Feedback Capture</strong>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                {shownPreRoll}s pre-roll buffered in RAM ({ramKb} KB · {dim480.width}×{dim480.height})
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
              title="Switch between lightweight page snapshots and keyframe-safe 480p screen video"
            >
              {videoMode ? <Video size={12} /> : <Film size={12} />}
              {videoMode ? 'Screen Video ON' : 'Page Replay'}
            </button>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: 12, padding: '6px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }} data-testid="blackbox-preroll-status">
            <span>{preRollStatusText} · Recording: <strong>+{postElapsed}s / {POST_RECORD_SECONDS}s</strong></span>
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

          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 11.5, color: 'var(--ink-muted)', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={!preRollOptOut}
              onChange={(e) => togglePreRollPref(e.target.checked)}
              data-testid="blackbox-preroll-toggle"
            />
            Keep 30s RAM-only pre-roll buffer warm in background (Alt+M anytime)
          </label>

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

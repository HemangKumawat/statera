import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Renderer } from '@openuidev/react-lang';
import { Bookmark, Code2, LayoutDashboard, Mic, MicOff, PanelLeft, Send, Sparkles, Trash2, X } from 'lucide-react';
import type { AppRoute } from '../types';
import { postJson } from '../api';
import { stateraOpenUiLibrary } from '../openui/stateraLibrary';
import {
  OpenUiFormExecutorContext,
  type OpenUiActionEvent,
  type SavedOpenUiSurface,
  executeOpenUiAction,
  stateraOpenUiToolProvider,
  useSavedOpenUiSurfaces,
} from '../openui/useOpenUiStudio';
import { MailboxSetupModal } from './MailboxSetupModal';

interface Props {
  open: boolean;
  companyId: number;
  canPin?: boolean;
  defaultVenue?: string;
  initialSurface?: SavedOpenUiSurface | null;
  initialPrompt?: string;
  onClose: () => void;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const STARTERS = [
  'How is business today?',
  'Build an event pricing calculator',
  'Build a shift tip-pool splitter',
  'Help me set up Gmail, Microsoft 365 and TSE',
  'Show GoBD documents & tax advisor view',
  'Build a daily opening & closing checklist',
];

type SpeechRecLike = {
  lang: string;
  interimResults: boolean;
  maxAlternatives: number;
  onresult: ((ev: { results?: ArrayLike<ArrayLike<{ transcript?: string }>> }) => void) | null;
  onerror: (() => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
};

export function GenerativeStudioDrawer({
  open,
  companyId,
  canPin = true,
  defaultVenue,
  initialSurface,
  initialPrompt,
  onClose,
  onNavigate,
  onRefresh,
  onNotify,
}: Props) {
  const [prompt, setPrompt] = useState('');
  const [title, setTitle] = useState('');
  const [code, setCode] = useState<string | null>(null);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [engineLabel, setEngineLabel] = useState('');
  const [busy, setBusy] = useState(false);
  const [showCode, setShowCode] = useState(false);
  const [mailboxOpen, setMailboxOpen] = useState(false);
  const [listening, setListening] = useState(false);
  const hydratedOpenRef = useRef<string | null>(null);

  const { surfaces: saved, pinSurface, togglePin, removeSurface } = useSavedOpenUiSurfaces(open && canPin, companyId, 0);

  const runPrompt = useCallback(async (q: string) => {
    const clean = q.trim();
    if (!clean) return;
    setBusy(true);
    setPrompt(clean);
    setActiveId(null);
    try {
      const spec = stateraOpenUiLibrary.prompt({ additionalRules: ['Keep layouts compact and calm.'] });
      const res = await postJson<{ ok: boolean; title: string; openui_code: string; provider: string }>('/api/v3/ai/generative-ui', {
        prompt: clean,
        openui_prompt_spec: spec,
      });
      setTitle(res.title);
      setCode(res.openui_code);
      setEngineLabel(res.provider);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  }, [onNotify]);

  useEffect(() => {
    if (!open) {
      hydratedOpenRef.current = null;
      return;
    }
    const key = initialSurface ? `surf:${initialSurface.id}` : initialPrompt ? `prm:${initialPrompt}` : 'default';
    if (hydratedOpenRef.current === key) return;
    hydratedOpenRef.current = key;
    if (initialSurface) {
      setActiveId(initialSurface.id);
      setTitle(initialSurface.title);
      setPrompt(initialSurface.prompt);
      setCode(initialSurface.openui_code);
      setEngineLabel('Pinned mini-app');
      return;
    }
    if (initialPrompt && initialPrompt.trim()) {
      void runPrompt(initialPrompt.trim());
      return;
    }
    void runPrompt('How is business today?');
  }, [open, initialSurface, initialPrompt, runPrompt]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !mailboxOpen) {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, mailboxOpen, onClose]);

  const pinCurrent = async (pinOverview: boolean, pinSidebar: boolean) => {
    if (!code || !title) return;
    try {
      const created = await pinSurface({ title, prompt, openui_code: code, pin_overview: pinOverview, pin_sidebar: pinSidebar });
      if (created) setActiveId(created.id);
      const where = pinOverview && pinSidebar ? 'Overview & Sidebar' : pinOverview ? 'Overview Dashboard' : 'Sidebar';
      onNotify(`Pinned '${title}' to ${where}`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleTogglePin = async (s: SavedOpenUiSurface, patch: { pin_overview?: boolean; pin_sidebar?: boolean }) => {
    try {
      await togglePin(s.id, patch);
      onNotify(`Updated '${s.title}' placement`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const deleteSaved = async (id: string) => {
    try {
      await removeSurface(id);
      if (activeId === id) setActiveId(null);
      onNotify('Removed pinned mini-app');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const toggleVoice = () => {
    const win = window as unknown as { SpeechRecognition?: new () => SpeechRecLike; webkitSpeechRecognition?: new () => SpeechRecLike };
    const Ctor = win.SpeechRecognition || win.webkitSpeechRecognition;
    if (!Ctor) {
      onNotify('Voice input is not available in this browser; type your request above.', true);
      return;
    }
    if (listening) {
      setListening(false);
      return;
    }
    const rec = new Ctor();
    rec.lang = document.documentElement.lang || 'de-DE';
    rec.interimResults = false;
    rec.maxAlternatives = 1;
    setListening(true);
    rec.onresult = (ev) => {
      const spoken = ev.results?.[0]?.[0]?.transcript?.trim() ?? '';
      setListening(false);
      if (spoken) void runPrompt(spoken);
    };
    rec.onerror = () => setListening(false);
    rec.onend = () => setListening(false);
    rec.start();
  };

  const handleAction = async (ev: OpenUiActionEvent) => {
    await executeOpenUiAction(ev, {
      onNavigate,
      onRefresh,
      onNotify,
      onOpenMailbox: () => setMailboxOpen(true),
      onRunPrompt: runPrompt,
      onCloseDrawer: onClose,
      defaultVenue,
    });
  };

  if (!open) return null;

  return createPortal(
    <>
      <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Ask & Build Studio">
        <button type="button" className="modal-scrim" aria-label="Close studio" onClick={onClose} tabIndex={-1} />
        <div
          className="modal-card organic-sheet"
          style={{ maxWidth: 820, width: '96vw', maxHeight: '92dvh', display: 'flex', flexDirection: 'column' }}
          data-testid="openui-studio-drawer"
        >
          <div className="card-head" style={{ flexWrap: 'wrap' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
              <Sparkles size={18} style={{ color: 'var(--brand)' }} />
              <div>
                <h3 className="card-title" style={{ margin: 0 }}>Ask &amp; Build Studio</h3>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  Ask anything or build custom interactive mini-tools ({engineLabel || 'live workspace data'})
                </div>
              </div>
            </div>
            <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
              {canPin && code && (
                <>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => void pinCurrent(true, true)}
                    title="Pin directly onto your Overview dashboard & Sidebar"
                    data-testid="openui-pin-overview-btn"
                  >
                    <LayoutDashboard size={13} /> Pin to Dashboard
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => void pinCurrent(false, true)}
                    title="Pin as a Sidebar shortcut"
                    data-testid="openui-pin-sidebar-btn"
                  >
                    <Bookmark size={13} /> Pin
                  </button>
                </>
              )}
              <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close Ask & Build Studio">
                <X size={16} />
              </button>
            </div>
          </div>

          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12, overflowY: 'auto', flex: 1 }}>
            <form onSubmit={(e) => { e.preventDefault(); void runPrompt(prompt); }} style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <input
                className="input"
                autoFocus
                style={{ flex: '1 1 220px' }}
                aria-label="Ask Statera or build a mini-tool"
                placeholder="Ask anything or describe a mini-tool (e.g. 'Shift tip-pool splitter', 'Daily HACCP log')"
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                data-testid="openui-prompt-input"
              />
              <button
                type="button"
                className={`btn ${listening ? 'btn-primary' : ''}`}
                onClick={toggleVoice}
                aria-label={listening ? 'Stop voice prompt' : 'Speak prompt with microphone'}
                title="Speak your request"
                data-testid="openui-voice-btn"
              >
                {listening ? <MicOff size={14} /> : <Mic size={14} />}
              </button>
              <button type="submit" className="btn btn-primary" disabled={busy || !prompt.trim()} data-testid="openui-prompt-submit">
                <Send size={14} /> {busy ? 'Building…' : 'Build'}
              </button>
            </form>

            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {STARTERS.map((s) => (
                <button key={s} type="button" className="btn btn-sm" disabled={busy} onClick={() => void runPrompt(s)}>
                  {s}
                </button>
              ))}
            </div>

            {canPin && saved.length > 0 && (
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center', paddingTop: 8, borderTop: '1px solid var(--border)' }} data-testid="openui-pinned-strip">
                <span style={{ fontSize: 11.5, color: 'var(--ink-muted)', fontWeight: 600 }}>Pinned:</span>
                {saved.map((s) => (
                  <span key={s.id} style={{ display: 'inline-flex', alignItems: 'center', gap: 3, padding: '2px 4px', borderRadius: 8, background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                    <button
                      type="button"
                      className="btn btn-sm"
                      style={{ border: 0, background: 'transparent', minHeight: 26, padding: '2px 6px' }}
                      onClick={() => { setActiveId(s.id); setTitle(s.title); setPrompt(s.prompt); setCode(s.openui_code); setEngineLabel('Pinned mini-app'); }}
                    >
                      <Bookmark size={11} /> {s.title}
                    </button>
                    <button
                      type="button"
                      className={`btn btn-sm ${s.pin_overview ? 'btn-primary' : ''}`}
                      style={{ minHeight: 24, padding: '2px 5px' }}
                      aria-label={`${s.pin_overview ? 'Unpin' : 'Pin'} ${s.title} on Dashboard`}
                      title={s.pin_overview ? 'Shown on Overview Dashboard (click to unpin)' : 'Add to Overview Dashboard'}
                      onClick={() => void handleTogglePin(s, { pin_overview: !s.pin_overview })}
                    >
                      <LayoutDashboard size={11} />
                    </button>
                    <button
                      type="button"
                      className={`btn btn-sm ${s.pin_sidebar !== false ? 'btn-ok' : ''}`}
                      style={{ minHeight: 24, padding: '2px 5px' }}
                      aria-label={`${s.pin_sidebar !== false ? 'Hide' : 'Show'} ${s.title} in Sidebar`}
                      title={s.pin_sidebar !== false ? 'Shown in Sidebar (click to hide)' : 'Pin to Sidebar'}
                      onClick={() => void handleTogglePin(s, { pin_sidebar: s.pin_sidebar === false })}
                    >
                      <PanelLeft size={11} />
                    </button>
                    <button type="button" className="btn btn-sm" style={{ minHeight: 24, padding: '2px 5px' }} aria-label={`Remove ${s.title}`} onClick={() => void deleteSaved(s.id)}>
                      <Trash2 size={11} />
                    </button>
                  </span>
                ))}
              </div>
            )}

            {busy && <div className="skeleton" style={{ height: 180, borderRadius: 'var(--radius-md)' }} />}

            {!busy && code && (
              <div style={{ padding: 4 }}>
                <OpenUiFormExecutorContext.Provider value={handleAction}>
                  <Renderer
                    response={code}
                    library={stateraOpenUiLibrary}
                    toolProvider={stateraOpenUiToolProvider}
                    onAction={(ev) => {
                      void handleAction(ev).catch((err) => onNotify(err instanceof Error ? err.message : String(err), true));
                    }}
                    onError={(errs) => {
                      if (errs.length > 0) onNotify('Adjusted layout for compatibility', false);
                    }}
                    publishObservability={false}
                  />
                </OpenUiFormExecutorContext.Provider>
              </div>
            )}

            {code && (
              <details style={{ borderTop: '1px solid var(--border)', paddingTop: 8 }}>
                <summary style={{ fontSize: 11.5, color: 'var(--ink-muted)', cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: 5 }} onClick={() => setShowCode((v) => !v)}>
                  <Code2 size={12} /> Advanced: Inspect blueprint source
                </summary>
                {showCode && (
                  <pre className="mono" style={{ margin: '8px 0 0', padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11.5, overflowX: 'auto', whiteSpace: 'pre-wrap' }}>
                    {code}
                  </pre>
                )}
              </details>
            )}
          </div>
        </div>
      </div>

      <MailboxSetupModal
        open={mailboxOpen}
        onClose={() => setMailboxOpen(false)}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
    </>,
    document.body,
  );
}

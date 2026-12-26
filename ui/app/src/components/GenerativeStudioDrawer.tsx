import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Renderer } from '@openuidev/react-lang';
import { Bookmark, Code2, Download, LayoutDashboard, Mic, MicOff, PanelLeft, Send, Sparkles, Trash2, X } from 'lucide-react';
import type { AppRoute } from '../types';
import { downloadWithRole, postJson } from '../api';
import { assertSyncWritable } from '../sync/syncGuard';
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
  enabledModules?: string[];
  allowedRoutes?: string[];
  initialSurface?: SavedOpenUiSurface | null;
  initialPrompt?: string;
  onClose: () => void;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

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
  open, companyId, canPin = true, defaultVenue, enabledModules, allowedRoutes,
  initialSurface, initialPrompt, onClose, onNavigate, onRefresh, onNotify,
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
  const streamCtrlRef = useRef<AbortController | null>(null);
  const streamGenRef = useRef(0);
  const speechRecRef = useRef<SpeechRecLike | null>(null);

  const starters = useMemo(() => {
    const hasMod = (id: string) => Boolean(enabledModules?.includes(id));
    const canRoute = (r: string) => !allowedRoutes || allowedRoutes.includes(r);
    const list: string[] = ['How is business today?'];
    if (hasMod('banquet-events') || canRoute('banquet')) list.push('Build an event pricing calculator');
    if (hasMod('hospitality-pos') || canRoute('pos')) list.push('Build a shift tip-pool splitter');
    if (hasMod('science-lab') || canRoute('science')) list.push('Build a lab safety & instrument checklist');
    if (hasMod('ngo-funds-grants') || canRoute('ngo')) list.push('Show NGO funds, grants & courses summary');
    if (hasMod('inbox-crm') && hasMod('hospitality-pos')) list.push('Help me set up Gmail, Microsoft 365 and TSE');
    else if (hasMod('inbox-crm')) list.push('Help me connect Gmail or Microsoft 365 mailbox');
    if (canRoute('documents') || canRoute('accounting')) list.push('Show GoBD documents & tax advisor view');
    if (canRoute('projects')) list.push(hasMod('hospitality-pos') ? 'Build a daily opening & closing checklist' : 'Build a daily team checklist');
    return list;
  }, [enabledModules, allowedRoutes]);

  const stopVoice = useCallback(() => {
    try { speechRecRef.current?.stop(); } catch { /* ignore stop race */ }
    speechRecRef.current = null;
    setListening(false);
  }, []);

  const cancelStream = useCallback(() => {
    streamGenRef.current += 1;
    streamCtrlRef.current?.abort();
    streamCtrlRef.current = null;
  }, []);

  useEffect(() => () => { cancelStream(); stopVoice(); }, [cancelStream, stopVoice]);
  useEffect(() => { if (!open) { cancelStream(); stopVoice(); } }, [open, companyId, cancelStream, stopVoice]);

  const { surfaces: saved, pinSurface, togglePin, removeSurface } = useSavedOpenUiSurfaces(open && canPin, companyId, 0);

  const runPrompt = useCallback(async (q: string) => {
    const clean = q.trim();
    if (!clean) return;
    cancelStream();
    const gen = streamGenRef.current;
    const ac = new AbortController();
    streamCtrlRef.current = ac;
    setBusy(true);
    setPrompt(clean);
    setActiveId(null);
    setCode('');
    try {
      assertSyncWritable();
      const spec = stateraOpenUiLibrary.prompt({ additionalRules: ['Keep layouts compact and calm.'] });
      const resp = await fetch('/api/v3/ai/generative-ui/stream', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json', Accept: 'text/event-stream' },
        body: JSON.stringify({ prompt: clean, openui_prompt_spec: spec }),
        signal: ac.signal,
      });
      if (ac.signal.aborted || gen !== streamGenRef.current) return;
      const ctype = resp.headers.get('content-type') ?? '';
      if (resp.status === 404 || resp.status === 405 || resp.status === 501 || (resp.ok && !ctype.includes('text/event-stream'))) {
        const res = await postJson<{ ok: boolean; title: string; openui_code: string; provider: string }>('/api/v3/ai/generative-ui', {
          prompt: clean,
          openui_prompt_spec: spec,
        });
        if (gen !== streamGenRef.current) return;
        setTitle(res.title);
        setCode(res.openui_code);
        setEngineLabel(res.provider);
        return;
      }
      if (!resp.ok || !resp.body) {
        const errJ = (await resp.json().catch(() => ({}))) as { error?: string };
        throw new Error(errJ.error || `Studio request failed (HTTP ${resp.status})`);
      }
      const reader = resp.body.getReader();
      const dec = new TextDecoder();
      let buf = '';
      let accLines: string[] = [];
      let curEvent = '';
      const processLine = (rawLine: string) => {
        const line = rawLine.trimEnd();
        if (line === '') { curEvent = ''; return; }
        if (line.startsWith('event:')) { curEvent = line.slice(6).trim(); return; }
        if (!line.startsWith('data:')) return;
        const payload = line.slice(5).trim();
        if (!payload) return;
        try {
          const j = JSON.parse(payload) as { title?: string; provider?: string; line?: string; openui_code?: string };
          if (curEvent === 'meta') {
            if (j.title) setTitle(j.title);
            if (j.provider) setEngineLabel(`${j.provider} · streaming`);
          } else if (curEvent === 'chunk' && typeof j.line === 'string') {
            accLines = [...accLines, j.line];
            setCode(accLines.join('\n'));
          } else if (curEvent === 'done') {
            if (j.title) setTitle(j.title);
            if (j.provider) setEngineLabel(j.provider);
            if (j.openui_code) setCode(j.openui_code);
          }
        } catch { /* ignore partial non-JSON keepalive */ }
      };
      for (;;) {
        const { done, value } = await reader.read();
        if (ac.signal.aborted || gen !== streamGenRef.current) return;
        if (done) {
          buf += dec.decode();
          for (const tailLine of buf.split('\n')) processLine(tailLine);
          break;
        }
        buf += dec.decode(value, { stream: true });
        const parts = buf.split('\n');
        buf = parts.pop() ?? '';
        for (const rawLine of parts) processLine(rawLine);
      }
    } catch (err) {
      if (ac.signal.aborted || gen !== streamGenRef.current || (err instanceof DOMException && err.name === 'AbortError')) return;
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      if (gen === streamGenRef.current) setBusy(false);
    }
  }, [cancelStream, onNotify]);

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
      const existing =
        (activeId ? saved.find((s) => s.id === activeId) : undefined) ??
        saved.find((s) => s.title === title && s.openui_code === code);
      if (existing) {
        await togglePin(existing.id, {
          title,
          pin_overview: pinOverview ? true : existing.pin_overview,
          pin_sidebar: pinSidebar ? true : existing.pin_sidebar,
        });
        setActiveId(existing.id);
        onNotify(`Updated pinned '${title}'`);
        return;
      }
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
    if (listening || speechRecRef.current) {
      stopVoice();
      return;
    }
    const win = window as unknown as { SpeechRecognition?: new () => SpeechRecLike; webkitSpeechRecognition?: new () => SpeechRecLike };
    const Ctor = win.SpeechRecognition || win.webkitSpeechRecognition;
    if (!Ctor) {
      onNotify('Voice input is not available in this browser; type your request above.', true);
      return;
    }
    const rec = new Ctor();
    rec.lang = document.documentElement.lang || 'de-DE';
    rec.interimResults = false;
    rec.maxAlternatives = 1;
    speechRecRef.current = rec;
    setListening(true);
    rec.onresult = (ev) => {
      const spoken = ev.results?.[0]?.[0]?.transcript?.trim() ?? '';
      speechRecRef.current = null;
      setListening(false);
      if (spoken) void runPrompt(spoken);
    };
    rec.onerror = () => { speechRecRef.current = null; setListening(false); };
    rec.onend = () => { speechRecRef.current = null; setListening(false); };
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
                  {activeId && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void downloadWithRole(`/api/v3/ai/generative-ui/saved/${encodeURIComponent(activeId)}/cartridge.toml`, `statera-miniapp-${activeId}.toml`).catch((err) => onNotify(String(err), true))}
                      title="Export as Omarchy-style shareable .toml cartridge for GitHub"
                      data-testid="openui-export-toml-btn"
                    >
                      <Download size={13} /> .toml
                    </button>
                  )}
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
                placeholder={enabledModules?.includes('hospitality-pos') ? "Ask anything or describe a mini-tool (e.g. 'Shift tip-pool splitter', 'Daily checklist')" : "Ask anything or describe a mini-tool (e.g. 'Weekly summary', 'Daily checklist')"}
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
              {starters.map((s) => (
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
                      onClick={() => { cancelStream(); setBusy(false); setActiveId(s.id); setTitle(s.title); setPrompt(s.prompt); setCode(s.openui_code); setEngineLabel('Pinned mini-app'); }}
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
                    <button
                      type="button"
                      className="btn btn-sm"
                      style={{ minHeight: 24, padding: '2px 5px' }}
                      aria-label={`Export ${s.title} as .toml cartridge`}
                      title="Export .toml cartridge"
                      onClick={() => void downloadWithRole(`/api/v3/ai/generative-ui/saved/${encodeURIComponent(s.id)}/cartridge.toml`, `statera-miniapp-${s.id}.toml`).catch((err) => onNotify(String(err), true))}
                    >
                      <Download size={11} />
                    </button>
                    <button type="button" className="btn btn-sm" style={{ minHeight: 24, padding: '2px 5px' }} aria-label={`Remove ${s.title}`} onClick={() => void deleteSaved(s.id)}>
                      <Trash2 size={11} />
                    </button>
                  </span>
                ))}
              </div>
            )}

            {busy && !code && <div className="skeleton" style={{ height: 180, borderRadius: 'var(--radius-md)' }} />}

            {code && (
              <div style={{ padding: 4 }}>
                <OpenUiFormExecutorContext.Provider value={handleAction}>
                  <Renderer
                    response={code}
                    isStreaming={busy}
                    library={stateraOpenUiLibrary}
                    toolProvider={stateraOpenUiToolProvider}
                    onAction={(ev) => {
                      void handleAction(ev).catch((err) => onNotify(err instanceof Error ? err.message : String(err), true));
                    }}
                    onError={(errs) => {
                      if (!busy && errs.length > 0) onNotify('Adjusted layout for compatibility', false);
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

              <MailboxSetupModal open={mailboxOpen} onClose={() => setMailboxOpen(false)} onRefresh={onRefresh} onNotify={onNotify} />
    </>,
    document.body,
  );
}

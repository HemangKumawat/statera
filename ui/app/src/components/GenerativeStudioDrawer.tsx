import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { Renderer } from '@openuidev/react-lang';
import { Bookmark, Code2, Send, Sparkles, Trash2, X } from 'lucide-react';
import type { AppRoute } from '../types';
import { getJson, postJson } from '../api';
import { stateraOpenUiLibrary } from '../openui/stateraLibrary';
import { MailboxSetupModal } from './MailboxSetupModal';

interface SavedSurface {
  id: string;
  title: string;
  prompt: string;
  openui_code: string;
}

interface Props {
  open: boolean;
  onClose: () => void;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const STARTERS = [
  'How is business today?',
  'Build an event pricing calculator',
  'Help me set up Gmail, Microsoft 365 and TSE',
  'Show GoBD documents & tax advisor view',
  'Build a daily opening & closing checklist',
];

export function GenerativeStudioDrawer({ open, onClose, onNavigate, onRefresh, onNotify }: Props) {
  const [prompt, setPrompt] = useState('');
  const [title, setTitle] = useState('');
  const [code, setCode] = useState<string | null>(null);
  const [engineLabel, setEngineLabel] = useState('');
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<SavedSurface[]>([]);
  const [showCode, setShowCode] = useState(false);
  const [mailboxOpen, setMailboxOpen] = useState(false);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape' && !mailboxOpen) onClose(); };
    window.addEventListener('keydown', onKey);
    void getJson<{ ok: boolean; surfaces?: SavedSurface[] }>('/api/v3/ai/generative-ui/saved')
      .then((res) => { if (res.surfaces) setSaved(res.surfaces); })
      .catch(() => {});
    if (!code) void runPrompt('How is business today?');
    return () => window.removeEventListener('keydown', onKey);
  }, [open, mailboxOpen]);

  const runPrompt = async (q: string) => {
    const clean = q.trim();
    if (!clean) return;
    setBusy(true);
    setPrompt(clean);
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
  };

  const pinCurrent = async () => {
    if (!code || !title) return;
    try {
      const res = await postJson<{ ok: boolean; surface?: SavedSurface }>('/api/v3/ai/generative-ui/saved', {
        title, prompt, openui_code: code,
      });
      if (res.surface) setSaved((prev) => [res.surface!, ...prev.filter((s) => s.id !== res.surface!.id)]);
      onNotify(`Pinned '${title}' to your Generative Studio`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const deleteSaved = async (id: string) => {
    try {
      const r = await fetch(`/api/v3/ai/generative-ui/saved/${encodeURIComponent(id)}`, { method: 'DELETE', credentials: 'same-origin' });
      if (!r.ok) throw new Error(`Delete failed (${r.status})`);
      setSaved((prev) => prev.filter((s) => s.id !== id));
      onNotify('Removed pinned mini-app');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleAction = async (ev: { type?: string; params?: Record<string, unknown>; humanFriendlyMessage?: string }) => {
    const act = ev.type || '';
    if (act === 'open_mailbox') { setMailboxOpen(true); return; }
    if (act.startsWith('navigate:')) {
      onNavigate(act.slice(9) as AppRoute);
      onClose();
      return;
    }
    if (act.startsWith('prompt:')) {
      await runPrompt(act.slice(7));
      return;
    }
    const p = ev.params ?? {};
    const firstVal = String(Object.values(p)[0] ?? ev.humanFriendlyMessage ?? 'Studio entry').trim();
    const secondVal = String(Object.values(p)[1] ?? '').trim();
    try {
      if (act === 'create_task') {
        await postJson('/api/v2/projects/tasks', { title: firstVal, description: secondVal, stage: 'todo' });
        onNotify(`Created task '${firstVal}'`);
        await onRefresh();
      } else if (act === 'create_note') {
        await postJson('/api/v3/agent/notes', { kind: 'idea', area: 'general', severity: 'normal', title: firstVal, body: secondVal || firstVal });
        onNotify(`Saved '${firstVal}' to workspace`);
        await onRefresh();
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  if (!open) return null;

  return createPortal(
    <>
      <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Ask & Build Generative UI Studio">
        <button type="button" className="modal-scrim" aria-label="Close studio" onClick={onClose} tabIndex={-1} />
        <div className="modal-card organic-sheet" style={{ maxWidth: 780, width: '94vw', maxHeight: '90vh', display: 'flex', flexDirection: 'column' }} data-testid="openui-studio-drawer">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
              <Sparkles size={18} style={{ color: 'var(--brand)' }} />
              <div>
                <h3 className="card-title" style={{ margin: 0 }}>Ask &amp; Build · Generative UI</h3>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  Powered by OpenUI Lang ({engineLabel || 'live workspace data'}) — ask questions or build interactive mini-tools
                </div>
              </div>
            </div>
            <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
              {code && (
                <button type="button" className="btn btn-sm" onClick={() => void pinCurrent()} title="Pin this interactive tool">
                  <Bookmark size={13} /> Pin
                </button>
              )}
              {code && (
                <button type="button" className="btn btn-sm" onClick={() => setShowCode((v) => !v)} title="Inspect OpenUI Lang source" aria-label="Inspect OpenUI Lang source">
                  <Code2 size={13} />
                </button>
              )}
              <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close Generative UI Studio">
                <X size={16} />
              </button>
            </div>
          </div>

          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12, overflowY: 'auto', flex: 1 }}>
            <form onSubmit={(e) => { e.preventDefault(); void runPrompt(prompt); }} style={{ display: 'flex', gap: 8 }}>
              <input
                className="input"
                autoFocus
                aria-label="Ask Statera or build a mini-tool"
                placeholder="Ask anything or build a tool (e.g. 'Build an event quote calculator', 'Set up my email')"
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                data-testid="openui-prompt-input"
              />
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

            {saved.length > 0 && (
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
                <span style={{ fontSize: 11.5, color: 'var(--ink-muted)', fontWeight: 600 }}>Pinned:</span>
                {saved.map((s) => (
                  <span key={s.id} style={{ display: 'inline-flex', alignItems: 'center', gap: 3 }}>
                    <button type="button" className="btn btn-sm" onClick={() => { setTitle(s.title); setPrompt(s.prompt); setCode(s.openui_code); setEngineLabel('Pinned'); }}>
                      <Bookmark size={11} /> {s.title}
                    </button>
                    <button type="button" className="btn btn-sm" aria-label={`Remove ${s.title}`} onClick={() => void deleteSaved(s.id)} style={{ padding: '4px 6px' }}>
                      <Trash2 size={11} />
                    </button>
                  </span>
                ))}
              </div>
            )}

            {busy && <div className="skeleton" style={{ height: 180, borderRadius: 'var(--radius-md)' }} />}

            {!busy && code && (
              <div style={{ padding: 4 }}>
                <Renderer
                  response={code}
                  library={stateraOpenUiLibrary}
                  onAction={(ev) => void handleAction(ev)}
                  publishObservability={false}
                />
              </div>
            )}

            {showCode && code && (
              <pre className="mono" style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11.5, overflowX: 'auto', whiteSpace: 'pre-wrap' }}>
                {code}
              </pre>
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
    document.body
  );
}

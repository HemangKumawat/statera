import { useEffect, useState } from 'react';
import type { DecisionCardItem, DecisionVerdict } from '../../types';
import { draftPreview, floorPill } from './labels';

interface Extra {
  edited_json?: unknown;
  note?: string;
  defer_hours?: number;
  delegate_email?: string;
}

interface Props {
  item: DecisionCardItem | null;
  busy: boolean;
  dwellReady: boolean;
  composer: 'edit' | 'delegate' | null;
  onComposer: (next: 'edit' | 'delegate' | null) => void;
  onDecide: (verdict: DecisionVerdict, extra?: Extra) => void;
}

export function DecisionDetail({ item, busy, dwellReady, composer, onComposer, onDecide }: Props) {
  const [note, setNote] = useState('');
  const [draft, setDraft] = useState('');
  const [email, setEmail] = useState('');
  const [draftOpen, setDraftOpen] = useState(false);

  useEffect(() => {
    setNote('');
    setEmail('');
    setDraft(item ? draftPreview(item.draft_json) : '');
    setDraftOpen(false);
  }, [item]);

  if (!item) {
    return (
      <div className="card card-pad" style={{ color: 'var(--ink-secondary)' }}>
        Choose a card. The consequence shows before any button.
      </div>
    );
  }

  const preview = draftPreview(item.draft_json);
  const longDraft = preview.length > 280;
  const submitEdit = () => {
    const raw = draft.trim();
    let edited: unknown = raw;
    if (raw.startsWith('{') || raw.startsWith('[')) {
      try {
        edited = JSON.parse(raw) as unknown;
      } catch {
        onDecide('approve_edit', { note: '__invalid_json__' });
        return;
      }
    }
    onDecide('approve_edit', { edited_json: edited, note: note.trim() });
  };

  return (
    <article className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
        <h2 style={{ margin: 0, fontSize: 18, color: 'var(--ink)' }}>{item.title}</h2>
        <span className="badge badge-brand">{floorPill(item)}</span>
      </div>
      <p style={{ margin: 0, color: 'var(--ink)', lineHeight: 1.55 }}>{item.why}</p>
      {preview && (
        <div>
          <button type="button" className="btn" aria-expanded={!longDraft || draftOpen} onClick={() => setDraftOpen((v) => !v)}>
            {longDraft && !draftOpen ? 'Show draft' : 'Draft'}
          </button>
          {(!longDraft || draftOpen) && (
            <pre style={{ whiteSpace: 'pre-wrap', color: 'var(--ink)', background: 'var(--surface-2)', borderRadius: 8, padding: 12, margin: '8px 0 0' }}>{preview}</pre>
          )}
        </div>
      )}
      <div className="consequence-strip">
        <div className="field-label">Before you click</div>
        <p style={{ margin: '0 0 6px', color: 'var(--ink)', lineHeight: 1.5 }}>{item.consequence || 'This card does not say what the click will change.'}</p>
        <p style={{ margin: 0, color: 'var(--ink)', lineHeight: 1.5 }}><strong>Undo: </strong>{item.rollback_text || 'No rollback is described.'}</p>
      </div>
      <div className="di-actions" style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
        <button type="button" className="btn btn-primary" disabled={busy} onClick={() => onDecide('approve')}>Approve</button>
        <button type="button" className="btn" disabled={busy} onClick={() => onComposer(composer === 'edit' ? null : 'edit')}>Edit & Approve</button>
        <button type="button" className="btn" disabled={busy} onClick={() => onDecide('defer', { defer_hours: 24 })}>Defer 24h</button>
        <button type="button" className="btn" disabled={busy} onClick={() => onComposer(composer === 'delegate' ? null : 'delegate')}>Delegate</button>
        <button type="button" className="btn" disabled={busy} onClick={() => onDecide('reject')}>Decline</button>
        {item.delegable && (
          <button
            type="button"
            className="btn"
            disabled={busy || !dwellReady}
            title={dwellReady ? 'Teach the inbox this kind of open, reversible choice' : 'Give it a breath before teaching the inbox'}
            onClick={() => onDecide('learn_similar')}
          >
            Handle similar next time
          </button>
        )}
      </div>
      {item.delegable && !dwellReady && (
        <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13 }}>Handle similar stays quiet for the first 1.5 seconds, so it is a real choice.</p>
      )}
      {composer === 'edit' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <label className="field-label" htmlFor="decision-draft">Draft tweak</label>
          <textarea id="decision-draft" className="textarea" value={draft} onChange={(e) => setDraft(e.target.value)} />
          <label className="field-label" htmlFor="decision-note">Note</label>
          <input id="decision-note" className="input" value={note} onChange={(e) => setNote(e.target.value)} />
          <button type="button" className="btn btn-primary" disabled={busy} onClick={submitEdit}>Save edit and approve</button>
        </div>
      )}
      {composer === 'delegate' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <label className="field-label" htmlFor="delegate-email">Colleague email</label>
          <input id="delegate-email" className="input" autoFocus value={email} onChange={(e) => setEmail(e.target.value)} placeholder="name@organisation.org" />
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy}
            onClick={() => onDecide('delegate', { delegate_email: email.trim(), note: note.trim() })}
          >Hand this to them</button>
        </div>
      )}
    </article>
  );
}

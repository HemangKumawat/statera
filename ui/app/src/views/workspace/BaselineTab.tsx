import { useState } from 'react';
import { Check, Pencil, ThumbsUp } from 'lucide-react';
import type { WsPillar } from '../../types';
import { postJson } from '../../api';

interface Props {
  pillars: WsPillar[];
  isAdmin: boolean;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function BaselineTab({ pillars, isAdmin, onChanged, onNotify }: Props) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const react = async (pillar: WsPillar, action: 'endorse' | 'agree' | 'refine') => {
    if (action === 'refine' && !draft.trim()) {
      onNotify('Write the refined practice before locking it', true);
      return;
    }
    setBusy(`${pillar.id}:${action}`);
    try {
      await postJson('/api/v3/workspace-studio/baseline/react', {
        pillar_id: pillar.id,
        action,
        custom_practice: action === 'refine' ? draft.trim() : '',
        note: note.trim(),
      });
      onNotify(action === 'endorse' ? 'Endorsed' : action === 'agree' ? 'Agreed and locked' : 'Standard refined');
      setEditing(null);
      setNote('');
      await onChanged();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const ordered = [...pillars].sort((a, b) => a.order - b.order);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {!isAdmin && (
        <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13.5 }}>
          Admins align and lock baseline updates. You can still endorse a practice you already live by.
        </p>
      )}
      {ordered.map((pillar) => {
        const open = editing === pillar.id;
        const endorsed = Array.isArray(pillar.endorsed_by) ? pillar.endorsed_by.length : 0;
        const agreed = Array.isArray(pillar.agreed_by) ? pillar.agreed_by.length : 0;
        return (
          <article key={pillar.id} className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
              <div>
                <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>{pillar.title}</h3>
                <p style={{ margin: '4px 0 0', color: 'var(--ink-secondary)', fontSize: 13.5 }}>{pillar.tagline}</p>
              </div>
              <span className="badge badge-neutral">{pillar.status || 'open'}</span>
            </div>
            <p style={{ margin: 0, color: 'var(--ink)', lineHeight: 1.5 }}>{pillar.agreed_practice}</p>
            <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13.5, lineHeight: 1.5 }}>{pillar.why_people_love_it}</p>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
              {(pillar.tools ?? []).map((tool) => (
                <span key={tool} className="badge badge-info">{tool}</span>
              ))}
            </div>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
              <span className="badge badge-ok">{endorsed} endorsed</span>
              <span className="badge badge-brand">{agreed} agreed</span>
            </div>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button type="button" className="btn" disabled={busy !== null} onClick={() => void react(pillar, 'endorse')}>
                <ThumbsUp size={14} /> Endorse
              </button>
              {isAdmin && (
                <>
                  <button type="button" className="btn btn-primary" disabled={busy !== null} onClick={() => void react(pillar, 'agree')}>
                    <Check size={14} /> Agree
                  </button>
                  <button
                    type="button"
                    className="btn"
                    aria-expanded={open}
                    onClick={() => {
                      setEditing(open ? null : pillar.id);
                      setDraft(pillar.custom_practice || pillar.agreed_practice || '');
                      setNote('');
                    }}
                  >
                    <Pencil size={14} /> Refine Standard
                  </button>
                </>
              )}
            </div>
            {isAdmin && open && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <label className="field-label" htmlFor={`refine-${pillar.id}`}>Agreed practice</label>
                <textarea id={`refine-${pillar.id}`} className="textarea" value={draft} onChange={(e) => setDraft(e.target.value)} />
                <label className="field-label" htmlFor={`note-${pillar.id}`}>Note for the record</label>
                <input id={`note-${pillar.id}`} className="input" value={note} onChange={(e) => setNote(e.target.value)} />
                <button type="button" className="btn btn-primary" disabled={busy !== null} onClick={() => void react(pillar, 'refine')}>
                  Lock refined practice
                </button>
              </div>
            )}
          </article>
        );
      })}
    </div>
  );
}

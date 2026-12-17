import { useEffect, useState } from 'react';
import { CalendarClock, CheckCircle2, Circle, MessageSquarePlus, StickyNote, X } from 'lucide-react';
import type { ChatterItem } from '../types';
import { fetchChatter, fmtDateTime, postJson } from '../api';

interface Props {
  open: boolean;
  onClose: () => void;
  title: string;
  subtitle?: string;
  recordType: string;
  recordId: number;
  readOnly?: boolean;
  children?: React.ReactNode;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ChatterDrawer({
  open,
  onClose,
  title,
  subtitle,
  recordType,
  recordId,
  readOnly = false,
  children,
  onNotify,
}: Props) {
  const [items, setItems] = useState<ChatterItem[]>([]);
  const [kind, setKind] = useState<'note' | 'activity'>('note');
  const [body, setBody] = useState('');
  const [dueDate, setDueDate] = useState('');
  const [saving, setSaving] = useState(false);

  const load = async () => {
    const rows = await fetchChatter(recordType, recordId);
    setItems(rows);
  };

  useEffect(() => {
    if (open && recordId > 0) {
      void load();
    }
  }, [open, recordType, recordId]);

  if (!open) return null;

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!body.trim()) return;
    setSaving(true);
    try {
      await postJson(`/api/v2/chatter/${recordType}/${recordId}`, {
        kind,
        body: body.trim(),
        due_date: kind === 'activity' ? dueDate : '',
      });
      setBody('');
      setDueDate('');
      await load();
      onNotify(kind === 'activity' ? 'Activity scheduled' : 'Internal note logged');
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const toggleDone = async (id: number) => {
    try {
      await postJson(`/api/v2/chatter/${id}/toggle`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="drawer-backdrop" role="dialog" aria-modal="true">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="drawer-panel">
        <div className="card-head">
          <div style={{ minWidth: 0 }}>
            <h2 className="card-title" style={{ fontSize: 16 }}>
              {title}
            </h2>
            {subtitle && (
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 2 }}>{subtitle}</div>
            )}
          </div>
          <button className="btn btn-icon" onClick={onClose} aria-label="Close drawer">
            <X size={16} />
          </button>
        </div>

        <div style={{ flex: 1, overflowY: 'auto', padding: 20, display: 'flex', flexDirection: 'column', gap: 20 }}>
          {children}

          <div style={{ borderTop: '1px solid var(--border)', paddingTop: 16 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 10 }}>
              <span style={{ fontWeight: 700, fontSize: 13.5 }}>Chatter &amp; Scheduled Activities</span>
              {!readOnly && (
                <div className="seg-toggle">
                  <button
                    type="button"
                    className={`seg-btn ${kind === 'note' ? 'active' : ''}`}
                    onClick={() => setKind('note')}
                  >
                    <StickyNote size={12} style={{ marginRight: 4 }} />
                    Log note
                  </button>
                  <button
                    type="button"
                    className={`seg-btn ${kind === 'activity' ? 'active' : ''}`}
                    onClick={() => setKind('activity')}
                  >
                    <CalendarClock size={12} style={{ marginRight: 4 }} />
                    Schedule task
                  </button>
                </div>
              )}
            </div>

            {!readOnly && (
              <form onSubmit={handleAdd} style={{ display: 'flex', flexDirection: 'column', gap: 8, marginBottom: 16 }}>
                <textarea
                  className="textarea"
                  style={{ minHeight: 68 }}
                  aria-label="Field input" placeholder={
                    kind === 'activity'
                      ? 'Follow-up call, menu tasting, contract check...'
                      : 'Write an internal note visible to your team...'
                  }
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                />
                <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                  {kind === 'activity' && (
                    <input
                      type="date"
                      className="input"
                      style={{ width: 170 }}
                      value={dueDate}
                      onChange={(e) => setDueDate(e.target.value)}
                    />
                  )}
                  <button type="submit" className="btn btn-primary btn-sm" disabled={saving || !body.trim()}>
                    <MessageSquarePlus size={14} />
                    {kind === 'activity' ? 'Schedule activity' : 'Post note'}
                  </button>
                </div>
              </form>
            )}

            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {items.length === 0 && (
                <div style={{ fontSize: 13, color: 'var(--ink-muted)', padding: '12px 0' }}>
                  No notes or scheduled activities yet.
                </div>
              )}
              {items.map((item) => (
                <div
                  key={item.id}
                  style={{
                    padding: '10px 12px',
                    borderRadius: 'var(--radius-sm)',
                    background: item.kind === 'activity' ? 'var(--warn-soft)' : 'var(--surface-2)',
                    border: '1px solid var(--border)',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 4 }}>
                    {item.kind === 'activity' && (
                      <button
                        type="button"
                        disabled={readOnly}
                        onClick={() => { if (!readOnly) void toggleDone(item.id); }}
                        style={{ border: 0, background: 'transparent', padding: 0, cursor: readOnly ? 'default' : 'pointer', color: item.done ? 'var(--ok)' : 'var(--warn)' }}
                        title={readOnly ? 'Read-only activity' : 'Toggle complete'}
                      >
                        {item.done ? <CheckCircle2 size={15} /> : <Circle size={15} />}
                      </button>
                    )}
                    <span style={{ fontWeight: 600, fontSize: 12.5 }}>{item.author}</span>
                    <span className="badge badge-neutral">{item.kind}</span>
                    {item.due_date && (
                      <span className="badge badge-warn">Due {item.due_date}</span>
                    )}
                    <span style={{ marginLeft: 'auto', fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {fmtDateTime(item.created_at)}
                    </span>
                  </div>
                  <div style={{ fontSize: 13, textDecoration: item.done && item.kind === 'activity' ? 'line-through' : 'none' }}>
                    {item.body}
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

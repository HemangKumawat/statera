import { useState } from 'react';
import { Check, Clock, Plus, RotateCcw, Trash2 } from 'lucide-react';
import type { MeetingListItem, MeetingPromiseRow } from '../../types';
import { humanizeEnum, postJson } from '../../api';

interface Props {
  promises: MeetingPromiseRow[];
  meetings: MeetingListItem[];
  onOpenMeeting: (id: number) => void;
  onReload: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

function addDaysIso(days: number): string {
  const d = new Date(Date.now() + days * 86_400_000);
  return d.toISOString().slice(0, 10);
}

export function MeetingPromisesTab({ promises, meetings, onOpenMeeting, onReload, onNotify }: Props) {
  const [statusFilter, setStatusFilter] = useState<'open' | 'snoozed' | 'done' | 'all'>('open');
  const [direction, setDirection] = useState<'i_owe' | 'they_owe'>('i_owe');
  const [ownerName, setOwnerName] = useState('');
  const [text, setText] = useState('');
  const [dueDate, setDueDate] = useState('');
  const [meetingId, setMeetingId] = useState<string>('');
  const [busyId, setBusyId] = useState<number | 'add' | null>(null);

  const filtered = promises.filter((p) => (statusFilter === 'all' ? true : p.status === statusFilter));
  const iOwe = filtered.filter((p) => p.direction === 'i_owe');
  const theyOwe = filtered.filter((p) => p.direction === 'they_owe');

  const addPromise = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!text.trim()) return;
    setBusyId('add');
    try {
      await postJson('/api/v3/meetings/promises', {
        meeting_id: meetingId ? Number(meetingId) : null,
        direction,
        owner_name: ownerName.trim() || (direction === 'i_owe' ? 'Me' : 'Contact'),
        text: text.trim(),
        due_date: dueDate,
      });
      setText('');
      setOwnerName('');
      setDueDate('');
      onNotify('Promise added to ledger');
      await onReload();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const patchPromise = async (id: number, body: Record<string, unknown>, msg: string) => {
    setBusyId(id);
    try {
      await postJson(`/api/v3/meetings/promises/${id}`, body);
      onNotify(msg);
      await onReload();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const renderColumn = (title: string, items: MeetingPromiseRow[]) => (
    <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <h2 style={{ margin: 0, fontSize: 15 }}>{title}</h2>
        <span className="badge">{items.length}</span>
      </div>
      {items.length === 0 ? (
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>No promises in this view.</p>
      ) : (
        items.map((p) => (
          <div
            key={p.id}
            style={{
              padding: '10px 12px',
              borderRadius: 10,
              border: '1px solid var(--border)',
              background: 'var(--surface-2)',
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, alignItems: 'flex-start' }}>
              <div>
                <div style={{ fontSize: 13.5, fontWeight: 500 }}>{p.text}</div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 3 }}>
                  {p.contact_name || p.owner_name || 'Owner'}
                  {p.due_date ? `, due ${p.due_date}` : ''}
                  {p.days_overdue > 0 && p.status === 'open' ? ` (${p.days_overdue}d overdue)` : ''}
                  {p.status === 'snoozed' && p.snooze_until ? `, wakes ${p.snooze_until}` : ''}
                </div>
              </div>
              <span className={`badge ${p.status === 'done' ? 'badge-ok' : p.days_overdue > 0 ? 'badge-warn' : ''}`}>
                {humanizeEnum(p.status)}
              </span>
            </div>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
              {p.meeting_id && (
                <button type="button" className="btn btn-sm" onClick={() => onOpenMeeting(p.meeting_id!)}>
                  {p.meeting_title || `Call #${p.meeting_id}`}
                </button>
              )}
              {p.status === 'open' || p.status === 'snoozed' ? (
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  disabled={busyId === p.id}
                  onClick={() => void patchPromise(p.id, { status: 'done' }, 'Marked done')}
                >
                  <Check size={12} /> Done
                </button>
              ) : (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyId === p.id}
                  onClick={() => void patchPromise(p.id, { status: 'open' }, 'Reopened promise')}
                >
                  <RotateCcw size={12} /> Reopen
                </button>
              )}
              {p.status === 'open' && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyId === p.id}
                  onClick={() =>
                    void patchPromise(p.id, { status: 'snoozed', snooze_until: addDaysIso(2) }, 'Snoozed 2 days')
                  }
                >
                  <Clock size={12} /> Snooze 2d
                </button>
              )}
              {p.status !== 'dropped' && p.status !== 'done' && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyId === p.id}
                  onClick={() => void patchPromise(p.id, { status: 'dropped' }, 'Dropped promise')}
                >
                  <Trash2 size={12} /> Drop
                </button>
              )}
            </div>
          </div>
        ))
      )}
    </div>
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <form
        onSubmit={(e) => void addPromise(e)}
        className="card card-pad"
        style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10, alignItems: 'end' }}
      >
        <div>
          <label htmlFor="prom-dir" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Direction
          </label>
          <select
            id="prom-dir"
            className="input"
            value={direction}
            onChange={(e) => setDirection(e.target.value as 'i_owe' | 'they_owe')}
          >
            <option value="i_owe">I Owe</option>
            <option value="they_owe">They Owe</option>
          </select>
        </div>
        <div>
          <label htmlFor="prom-owner" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Owner
          </label>
          <input
            id="prom-owner"
            className="input"
            value={ownerName}
            onChange={(e) => setOwnerName(e.target.value)}
            placeholder="Name"
          />
        </div>
        <div>
          <label htmlFor="prom-text" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Commitment
          </label>
          <input
            id="prom-text"
            className="input"
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="Send DIN 5008 proposal or wait for signed menu"
          />
        </div>
        <div>
          <label htmlFor="prom-due" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Due date
          </label>
          <input id="prom-due" type="date" className="input" value={dueDate} onChange={(e) => setDueDate(e.target.value)} />
        </div>
        <div>
          <label htmlFor="prom-meeting" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Linked call
          </label>
          <select id="prom-meeting" className="input" value={meetingId} onChange={(e) => setMeetingId(e.target.value)}>
            <option value="">Standalone</option>
            {meetings
              .filter((m) => !m.is_private)
              .map((m) => (
                <option key={m.id} value={String(m.id)}>
                  {m.title}
                </option>
              ))}
          </select>
        </div>
        <button type="submit" className="btn btn-primary" disabled={busyId === 'add' || !text.trim()}>
          <Plus size={14} /> Add Promise
        </button>
      </form>

      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
        <div className="seg-toggle" role="tablist" aria-label="Filter promises by status">
          {(['open', 'snoozed', 'done', 'all'] as const).map((st) => (
            <button
              key={st}
              type="button"
              role="tab"
              aria-selected={statusFilter === st}
              className={`seg-btn ${statusFilter === st ? 'active' : ''}`}
              onClick={() => setStatusFilter(st)}
            >
              {st[0].toUpperCase() + st.slice(1)}
            </button>
          ))}
        </div>
      </div>

      <div className="kpi-grid">
        {renderColumn('Promises I Owe', iOwe)}
        {renderColumn('Waiting On Others (They Owe)', theyOwe)}
      </div>
    </div>
  );
}

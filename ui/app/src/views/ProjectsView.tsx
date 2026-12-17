import { useMemo, useState } from 'react';
import { CalendarDays, CheckCircle2, Plus } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const COLS = [
  { key: 'todo', label: 'To Do / Open Requests', badge: 'badge-neutral' },
  { key: 'in_progress', label: 'In Progress', badge: 'badge-warn' },
  { key: 'done', label: 'Completed', badge: 'badge-ok' },
];

export function ProjectsView({ data, selectedVenue, onRefresh, onNotify }: Props) {
  const [filterProj, setFilterProj] = useState('ALL');
  const [showNew, setShowNew] = useState(false);

  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.venues.map((v) => v.venue_name).filter(Boolean)));
    return names.length > 0 ? names : ['Main Venue'];
  }, [data.venues]);

  const [projectName, setProjectName] = useState('Event Checklists');
  const [venueName, setVenueName] = useState(venueOptions[0]);
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [assignee, setAssignee] = useState(data.employees[0]?.name ?? 'Team');
  const [priority, setPriority] = useState('high');
  const [dueDate, setDueDate] = useState('2026-12-14');
  const [bookingId, setBookingId] = useState<string>('');

  const projects = useMemo(
    () => ['ALL', ...Array.from(new Set((data.project_tasks ?? []).map((t) => t.project_name)))],
    [data.project_tasks]
  );

  const tasks = useMemo(
    () =>
      (data.project_tasks ?? []).filter((t) => {
        if (selectedVenue !== 'ALL' && t.venue_name !== selectedVenue) return false;
        if (filterProj !== 'ALL' && t.project_name !== filterProj) return false;
        return true;
      }),
    [data.project_tasks, selectedVenue, filterProj]
  );

  const moveStage = async (taskId: number, stage: string) => {
    try {
      await postJson(`/api/v2/projects/tasks/${taskId}/stage`, { stage });
      onNotify(`Task #${taskId} moved to ${stage}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/projects/tasks', {
        project_name: projectName,
        venue_name: venueName,
        title: title.trim(),
        description: description.trim(),
        assignee,
        priority,
        due_date: dueDate,
        linked_booking_id: bookingId ? Number(bookingId) : null,
      });
      setTitle('');
      setDescription('');
      setShowNew(false);
      onNotify(`Created task '${title.trim()}'`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          {projects.map((p) => (
            <button
              key={p}
              className={`btn btn-sm ${filterProj === p ? 'btn-primary' : ''}`}
              onClick={() => setFilterProj(p)}
            >
              {p}
            </button>
          ))}
        </div>
        <button className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
          <Plus size={14} /> New Task / Staff Request
        </button>
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(290px, 1fr))', gap: 16 }}>
        {COLS.map((col) => {
          const items = tasks.filter((t) => t.stage === col.key);
          return (
            <div key={col.key} className="card" style={{ display: 'flex', flexDirection: 'column' }}>
              <div className="card-head">
                <strong style={{ fontSize: 13.5 }}>{col.label}</strong>
                <span className={`badge ${col.badge}`}>{items.length}</span>
              </div>
              <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                {items.map((t) => {
                  const bk = t.linked_booking_id
                    ? data.banquet_bookings.find((b) => b.id === t.linked_booking_id)
                    : undefined;
                  return (
                    <div key={t.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8 }}>
                        <strong style={{ fontSize: 13.5 }}>{t.title}</strong>
                        <span className={`badge ${t.priority === 'urgent' ? 'badge-danger' : t.priority === 'high' ? 'badge-warn' : 'badge-neutral'}`}>
                          {t.priority}
                        </span>
                      </div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>
                        {t.project_name} · {t.venue_name}
                      </div>
                      {t.description && (
                        <div style={{ fontSize: 12.5, marginTop: 6, color: 'var(--ink-secondary)' }}>{t.description}</div>
                      )}
                      {bk && (
                        <div style={{ fontSize: 11.5, color: 'var(--info)', display: 'flex', alignItems: 'center', gap: 4, marginTop: 6 }}>
                          <CalendarDays size={12} /> BEO: {bk.title}
                        </div>
                      )}
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 10, paddingTop: 8, borderTop: '1px solid var(--border)' }}>
                        <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                          {t.assignee} · Due <span className="num">{t.due_date}</span>
                        </span>
                        <div style={{ display: 'flex', gap: 4 }}>
                          {col.key !== 'in_progress' && col.key !== 'done' && (
                            <button className="btn btn-sm" onClick={() => void moveStage(t.id, 'in_progress')}>
                              Start
                            </button>
                          )}
                          {col.key !== 'done' && (
                            <button className="btn btn-sm btn-ok" onClick={() => void moveStage(t.id, 'done')}>
                              <CheckCircle2 size={12} /> Done
                            </button>
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })}
                {items.length === 0 && (
                  <div style={{ textAlign: 'center', padding: 24, color: 'var(--ink-muted)', fontSize: 12.5 }}>
                    No items here
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {showNew && (
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNew(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Create Event Checklist Task / Staff Request</h3>
              <button className="btn btn-sm" onClick={() => setShowNew(false)}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Board / Project</label>
                  <select className="select" value={projectName} onChange={(e) => setProjectName(e.target.value)}>
                    <option value="Event Checklists">Event Checklists (BEO)</option>
                    <option value="Staff Requests">Staff Requests</option>
                    <option value="Maintenance">Facility &amp; Maintenance</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={venueName} onChange={(e) => setVenueName(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
              </div>
              <div>
                <label className="field-label">Title</label>
                <input className="input" required aria-label="e.g. Floristik & Menü-Karten Palais aufstellen" placeholder="e.g. Floristik & Menü-Karten Palais aufstellen" value={title} onChange={(e) => setTitle(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Details</label>
                <textarea className="textarea" rows={2} value={description} onChange={(e) => setDescription(e.target.value)} />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Assignee</label>
                  <select className="select" value={assignee} onChange={(e) => setAssignee(e.target.value)}>
                    {data.employees.map((em) => (
                      <option key={em.id} value={em.name}>{em.name}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Priority</label>
                  <select className="select" value={priority} onChange={(e) => setPriority(e.target.value)}>
                    <option value="normal">Normal</option>
                    <option value="high">High</option>
                    <option value="urgent">Urgent</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">Due Date</label>
                  <input type="date" className="input num" value={dueDate} onChange={(e) => setDueDate(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Link to Banquet Booking (appears on BEO PDF!)</label>
                <select className="select" value={bookingId} onChange={(e) => setBookingId(e.target.value)}>
                  <option value="">None</option>
                  {data.banquet_bookings.map((b) => (
                    <option key={b.id} value={b.id}>#{b.id} · {b.title} ({b.room_name})</option>
                  ))}
                </select>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNew(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Create Task</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}

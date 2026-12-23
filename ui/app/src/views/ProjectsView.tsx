import { useCallback, useEffect, useMemo, useState } from 'react';
import { CalendarDays, CheckCircle2, ExternalLink, GitPullRequest, Lock, Plus, Terminal } from 'lucide-react';
import type { BootstrapPayload, ProjectTask, UpgradeProposalItem, UpgradesOverviewPayload } from '../types';
import { getJson, postJson, safeExternalHref } from '../api';
import { ProjectAgentModal } from './projects/ProjectAgentModal';
import { useEscapeKey } from '../hooks/useEscapeKey';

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
  useEscapeKey(showNew, () => setShowNew(false));
  const [upgrades, setUpgrades] = useState<UpgradesOverviewPayload | null>(null);
  const [agentTask, setAgentTask] = useState<ProjectTask | null>(null);

  const loadUpgrades = useCallback(async () => {
    try {
      const res = await getJson<UpgradesOverviewPayload>('/api/v3/upgrades/overview');
      setUpgrades(res);
    } catch {
      /* upgrade-consolidation module optional */
    }
  }, []);

  useEffect(() => {
    void loadUpgrades();
  }, [loadUpgrades, data.company?.id]);

  const proposalsByTask = useMemo(() => {
    const map = new Map<number, UpgradeProposalItem[]>();
    for (const p of upgrades?.proposals ?? []) {
      if (p.project_task_id > 0) {
        const list = map.get(p.project_task_id) ?? [];
        list.push(p);
        map.set(p.project_task_id, list);
      }
    }
    return map;
  }, [upgrades?.proposals]);

  const banquetEnabled = Boolean(data.modules?.allowed_routes?.includes('banquet'));
  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.venues.map((v) => v.venue_name).filter(Boolean)));
    return names.length > 0 ? names : [data.company.name || 'Main Location'];
  }, [data.venues, data.company.name]);

  const [projectName, setProjectName] = useState(banquetEnabled ? 'Event Checklists' : 'Operations');
  const [venueName, setVenueName] = useState(venueOptions[0]);
  useEffect(() => {
    if (!venueOptions.includes(venueName)) setVenueName(venueOptions[0]);
  }, [venueOptions, venueName]);
  useEffect(() => {
    if (!banquetEnabled && projectName === 'Event Checklists') setProjectName('Operations');
    if (banquetEnabled && projectName === 'Operations') setProjectName('Event Checklists');
  }, [banquetEnabled, projectName]);
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [assignee, setAssignee] = useState(data.employees[0]?.name ?? 'Team');
  useEffect(() => {
    if (data.employees.length === 0) {
      if (assignee !== 'Team') setAssignee('Team');
    } else if (!data.employees.some((em) => em.name === assignee)) {
      setAssignee(data.employees[0].name);
    }
  }, [data.employees, assignee]);
  const [priority, setPriority] = useState('high');
  const [dueDate, setDueDate] = useState(() => new Date(Date.now() + 7 * 86_400_000).toISOString().slice(0, 10));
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
              type="button"
              aria-pressed={filterProj === p}
              className={`btn btn-sm ${filterProj === p ? 'btn-primary' : ''}`}
              onClick={() => setFilterProj(p)}
            >
              {p}
            </button>
          ))}
        </div>
        <button type="button" className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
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
                  const linkedMods = proposalsByTask.get(t.id) ?? [];
                  return (
                    <div key={t.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8 }}>
                        <strong style={{ fontSize: 13.5 }}>{t.title}</strong>
                        <span className={`badge ${t.priority === 'urgent' ? 'badge-danger' : t.priority === 'high' ? 'badge-warn' : 'badge-neutral'}`}>
                          {t.priority}
                        </span>
                      </div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4, display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                        <span>{t.project_name}</span>
                        <span>{t.venue_name}</span>
                      </div>
                      {t.description && (
                        <div style={{ fontSize: 12.5, marginTop: 6, color: 'var(--ink-secondary)' }}>{t.description}</div>
                      )}
                      {bk && (
                        <div style={{ fontSize: 11.5, color: 'var(--info)', display: 'flex', alignItems: 'center', gap: 4, marginTop: 6 }}>
                          <CalendarDays size={12} /> BEO: {bk.title}
                        </div>
                      )}
                      {linkedMods.length > 0 && (
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 4, marginTop: 8 }}>
                          {linkedMods.map((m) => (
                            <div
                              key={m.id}
                              style={{
                                display: 'flex',
                                justifyContent: 'space-between',
                                alignItems: 'center',
                                gap: 6,
                                flexWrap: 'wrap',
                                padding: '5px 8px',
                                borderRadius: 6,
                                background: 'var(--surface)',
                                border: '1px solid var(--border)',
                                fontSize: 11.5,
                              }}
                            >
                              <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                                <GitPullRequest size={11} />
                                <strong>{m.title}</strong>
                                <span className={`badge ${m.stage === 'stable' ? 'badge-ok' : m.stage === 'rc' ? 'badge-warn' : ''}`}>
                                  {m.stage}
                                </span>
                                {m.visibility !== 'public' && <Lock size={10} />}
                              </span>
                              {(() => {
                                const safeRepo = safeExternalHref(m.repo_url, ['https:', 'http:']);
                                return safeRepo ? (
                                  <a href={safeRepo} target="_blank" rel="noreferrer" style={{ display: 'inline-flex', alignItems: 'center', gap: 3, color: 'var(--accent)' }}>
                                    Repo <ExternalLink size={10} />
                                  </a>
                                ) : null;
                              })()}
                            </div>
                          ))}
                        </div>
                      )}
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6, flexWrap: 'wrap', marginTop: 10, paddingTop: 8, borderTop: '1px solid var(--border)' }}>
                        <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                          {t.assignee} <span className="num">{t.due_date}</span>
                        </span>
                        <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                          <button
                            type="button"
                            className="btn btn-sm"
                            onClick={() => setAgentTask(t)}
                            data-testid={`project-agent-btn-${t.id}`}
                          >
                            <Terminal size={12} /> Build with AI
                          </button>
                          {col.key !== 'in_progress' && col.key !== 'done' && (
                            <button type="button" className="btn btn-sm" onClick={() => void moveStage(t.id, 'in_progress')}>
                              Start
                            </button>
                          )}
                          {col.key !== 'done' && (
                            <button type="button" className="btn btn-sm btn-ok" onClick={() => void moveStage(t.id, 'done')}>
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

      {agentTask && (
        <ProjectAgentModal
          task={agentTask}
          upgrades={upgrades}
          linkedProposals={proposalsByTask.get(agentTask.id) ?? []}
          onClose={() => setAgentTask(null)}
          onCreated={async () => {
            await loadUpgrades();
            await onRefresh();
          }}
          onNotify={onNotify}
        />
      )}

      {showNew && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={banquetEnabled ? 'Create Event Checklist Task / Staff Request' : 'Create Project Task'}>
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNew(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">{banquetEnabled ? 'Create Event Checklist Task / Staff Request' : 'Create Project Task'}</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowNew(false)}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Board / Project</label>
                  <select className="select" aria-label="Board or project" value={projectName} onChange={(e) => setProjectName(e.target.value)}>
                    {banquetEnabled ? (
                      <option value="Event Checklists">Event Checklists (BEO)</option>
                    ) : (
                      <option value="Operations">Operations</option>
                    )}
                    <option value="Staff Requests">Team Requests</option>
                    <option value="Maintenance">Facility &amp; Maintenance</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">{banquetEnabled ? 'Venue' : 'Location'}</label>
                  <select className="select" aria-label={banquetEnabled ? 'Venue' : 'Location'} value={venueName} onChange={(e) => setVenueName(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
              </div>
              <div>
                <label className="field-label">Title</label>
                <input
                  className="input"
                  required
                  aria-label="Task title"
                  placeholder={banquetEnabled ? 'e.g. Arrange floral centerpieces & table cards' : 'e.g. Prepare monthly board update'}
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                />
              </div>
              <div>
                <label className="field-label">Details</label>
                <textarea className="textarea" aria-label="Task details" rows={2} value={description} onChange={(e) => setDescription(e.target.value)} />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Assignee</label>
                  <select className="select" aria-label="Task assignee" value={assignee} onChange={(e) => setAssignee(e.target.value)}>
                    {data.employees.length === 0 ? (
                      <option value="Team">Team</option>
                    ) : (
                      data.employees.map((em) => (
                        <option key={em.id} value={em.name}>{em.name}</option>
                      ))
                    )}
                  </select>
                </div>
                <div>
                  <label className="field-label">Priority</label>
                  <select className="select" aria-label="Task priority" value={priority} onChange={(e) => setPriority(e.target.value)}>
                    <option value="normal">Normal</option>
                    <option value="high">High</option>
                    <option value="urgent">Urgent</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">Due Date</label>
                  <input type="date" aria-label="Due date" className="input num" value={dueDate} onChange={(e) => setDueDate(e.target.value)} />
                </div>
              </div>
              {banquetEnabled && (
                <div>
                  <label className="field-label">Link to Banquet Booking (appears on BEO PDF)</label>
                  <select className="select" aria-label="Linked banquet booking" value={bookingId} onChange={(e) => setBookingId(e.target.value)}>
                    <option value="">None</option>
                    {data.banquet_bookings.map((b) => (
                      <option key={b.id} value={b.id}>#{b.id} · {b.title} ({b.room_name})</option>
                    ))}
                  </select>
                </div>
              )}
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

import { useEffect, useMemo, useState } from 'react';
import { ChevronLeft, ChevronRight, Clock, Download, LogIn, LogOut, Plus, Trash2, UserCheck, UserPlus, Users } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { downloadWithRole, fmtEur, parseEurToMinor, postJson } from '../api';
import { StaffPasskeyPanel } from '../components/StaffPasskeyPanel';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

function mondayOfWeekIso(anchor: Date): string {
  const d = new Date(Date.UTC(anchor.getUTCFullYear(), anchor.getUTCMonth(), anchor.getUTCDate()));
  const dow = (d.getUTCDay() + 6) % 7;
  d.setUTCDate(d.getUTCDate() - dow);
  return d.toISOString().slice(0, 10);
}

function shiftIsoDate(iso: string, days: number): string {
  const [y, m, d] = iso.split('-').map(Number);
  const yr = new Date().getUTCFullYear();
  return new Date(Date.UTC(y || yr, (m || 1) - 1, (d || 1) + days)).toISOString().slice(0, 10);
}

function shortDayHeader(iso: string): string {
  const [y, m, d] = iso.split('-').map(Number);
  const yr = new Date().getUTCFullYear();
  return new Date(Date.UTC(y || yr, (m || 1) - 1, d || 1)).toLocaleDateString('en-GB', { weekday: 'short', day: '2-digit', month: '2-digit', timeZone: 'UTC' });
}

export function TeamView({ data, selectedVenue, onRefresh, onNotify }: Props) {
  const [showNewShift, setShowNewShift] = useState(false);
  const [showNewEmp, setShowNewEmp] = useState(false);
  useEscapeKey(showNewShift || showNewEmp, () => { setShowNewShift(false); setShowNewEmp(false); });
  const [weekStart, setWeekStart] = useState(() => {
    const first = data.shifts[0]?.shift_date;
    return first ? mondayOfWeekIso(new Date(`${first}T00:00:00Z`)) : mondayOfWeekIso(new Date());
  });
  const weekDays = useMemo(() => Array.from({ length: 7 }, (_, i) => shiftIsoDate(weekStart, i)), [weekStart]);
  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.venues.map((v) => v.venue_name).filter(Boolean)));
    return names.length > 0 ? names : ['Main Location'];
  }, [data.venues]);

  const [empId, setEmpId] = useState<string>(String(data.employees[0]?.id ?? ''));
  const [venue, setVenue] = useState(venueOptions[0]);
  const [role, setRole] = useState('Operations');
  const [shiftDate, setShiftDate] = useState(() => weekDays[0] ?? mondayOfWeekIso(new Date()));
  const [startTime, setStartTime] = useState('14:00');
  const [endTime, setEndTime] = useState('22:00');

  const isHospitality = Boolean(
    data.modules?.allowed_routes?.includes('banquet') || data.modules?.allowed_routes?.includes('pos')
  );
  const [newEmpName, setNewEmpName] = useState('');
  const [newEmpRole, setNewEmpRole] = useState(isHospitality ? 'Service & Events' : 'Operations');
  const [newEmpVenue, setNewEmpVenue] = useState(venueOptions[0]);
  const [newEmpEmail, setNewEmpEmail] = useState('');
  const [newEmpRate, setNewEmpRate] = useState('18.50');
  const [claimMap, setClaimMap] = useState<Record<number, string>>({});

  useEffect(() => {
    if (empId && !data.employees.some((e) => String(e.id) === empId)) {
      setEmpId(String(data.employees[0]?.id ?? ''));
    }
  }, [data.employees, empId]);
  useEffect(() => {
    if (!venueOptions.includes(venue)) setVenue(venueOptions[0]);
    if (!venueOptions.includes(newEmpVenue)) setNewEmpVenue(venueOptions[0]);
  }, [venueOptions, venue, newEmpVenue]);
  useEffect(() => {
    setNewEmpRole((prev) =>
      isHospitality && prev === 'Operations'
        ? 'Service & Events'
        : !isHospitality && prev === 'Service & Events'
          ? 'Operations'
          : prev
    );
  }, [isHospitality]);

  const employees =
    selectedVenue === 'ALL'
      ? data.employees
      : data.employees.filter((e) => e.venue_name === selectedVenue);

  const openShifts = data.shifts.filter(
    (s) => !s.employee_id && (selectedVenue === 'ALL' || s.venue_name === selectedVenue)
  );

  const handleClock = async (id: number, name: string) => {
    try {
      const res = await postJson<{ checked_in: boolean }>(`/api/v2/team/employees/${id}/clock`);
      onNotify(`${name} ${res.checked_in ? 'clocked IN' : 'clocked OUT'}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleCreateShift = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/team/shifts', {
        employee_id: empId ? Number(empId) : null,
        venue_name: venue,
        role,
        shift_date: shiftDate,
        start_time: startTime,
        end_time: endTime,
      });
      setShowNewShift(false);
      onNotify('Shift published to weekly roster');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleAddEmployee = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/team/employees', {
        name: newEmpName.trim(),
        role: newEmpRole.trim(),
        venue_name: newEmpVenue,
        email: newEmpEmail.trim(),
        hourly_rate_minor: parseEurToMinor(newEmpRate),
      });
      setNewEmpName('');
      setNewEmpEmail('');
      setShowNewEmp(false);
      onNotify(`Added employee '${newEmpName.trim()}'`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleDeleteShift = async (id: number) => {
    try {
      await postJson(`/api/v2/team/shifts/${id}/delete`);
      onNotify(`Removed shift #${id}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleClaimShift = async (shiftId: number, targetEmpId: number) => {
    try {
      await postJson(`/api/v2/team/shifts/${shiftId}/claim`, { employee_id: targetEmpId });
      onNotify(`Assigned open shift #${shiftId}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {(data.capabilities?.manage_staff_passkeys ?? true) && (
        <StaffPasskeyPanel data={data} onNotify={onNotify} />
      )}
      <div className="card" style={{ overflowX: 'auto' }}>
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <Clock size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Weekly Shift Roster &amp; Attendance</h3>
            <div style={{ display: 'flex', alignItems: 'center', gap: 4, marginInlineStart: 8 }}>
              <button type="button" className="btn btn-sm" onClick={() => setWeekStart(shiftIsoDate(weekStart, -7))} aria-label="Previous week"><ChevronLeft size={13} className="rtl-flip" /></button>
              <button type="button" className="btn btn-sm" onClick={() => setWeekStart(mondayOfWeekIso(new Date()))}>This Week</button>
              <button type="button" className="btn btn-sm" onClick={() => setWeekStart(shiftIsoDate(weekStart, 7))} aria-label="Next week"><ChevronRight size={13} className="rtl-flip" /></button>
            </div>
          </div>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button type="button"
              className="btn btn-sm"
              onClick={() =>
                void downloadWithRole('/api/v2/team/payroll.csv', `statera-payroll-${new Date().toISOString().slice(0, 7)}.csv`).catch((err) =>
                  onNotify(String(err), true)
                )
              }
            >
              <Download size={13} /> Payroll Hours CSV
            </button>
            <button type="button" className="btn btn-sm" onClick={() => setShowNewEmp(true)}>
              <UserPlus size={13} /> Add Staff
            </button>
            <button type="button" className="btn btn-primary btn-sm" onClick={() => setShowNewShift(true)}>
              <Plus size={14} /> Schedule Shift
            </button>
          </div>
        </div>

        <table className="data-table" style={{ minWidth: 920 }}>
          <thead>
            <tr>
              <th style={{ width: 230 }}>Employee &amp; Role</th>
              {weekDays.map((d) => (
                <th key={d} style={{ textAlign: 'center' }}>{shortDayHeader(d)}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {employees.map((emp) => (
              <tr key={emp.id}>
                <td>
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                    <div>
                      <div style={{ fontWeight: 700, fontSize: 13 }}>{emp.name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {emp.role} · {emp.venue_name}
                      </div>
                    </div>
                    <button
                      type="button"
                      aria-pressed={Boolean(emp.checked_in)}
                      className={`btn btn-sm ${emp.checked_in ? 'btn-ok' : ''}`}
                      onClick={() => void handleClock(emp.id, emp.name)}
                      title="Toggle attendance clock"
                    >
                      {emp.checked_in ? <LogOut size={12} /> : <LogIn size={12} />}
                      {emp.checked_in ? 'In' : 'Clock In'}
                    </button>
                  </div>
                </td>
                {weekDays.map((day) => {
                  const dayShifts = data.shifts.filter((s) => s.employee_id === emp.id && s.shift_date === day);
                  return (
                    <td key={day} style={{ padding: 5, borderInlineStart: '1px solid var(--border)', verticalAlign: 'top' }}>
                      {dayShifts.map((sh) => (
                        <div
                          key={sh.id}
                          style={{
                            padding: '5px 7px',
                            borderRadius: 6,
                            background: 'var(--brand-soft)',
                            border: '1px solid var(--brand)',
                            fontSize: 11.5,
                            fontWeight: 600,
                            marginBottom: 4,
                            position: 'relative',
                          }}
                        >
                          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                            <span className="num">{sh.start_time}–{sh.end_time}</span>
                            <button
                              type="button"
                              aria-label="Remove shift"
                              onClick={() => void handleDeleteShift(sh.id)}
                              title="Remove shift"
                              style={{ background: 'none', border: 0, cursor: 'pointer', padding: 0, color: 'var(--ink-muted)' }}
                            >
                              <Trash2 size={11} />
                            </button>
                          </div>
                          <div style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>{sh.role}</div>
                        </div>
                      ))}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {/* Open Unassigned Shifts (1-Click Claim / Assign) */}
      {openShifts.length > 0 && (
        <div className="card card-pad">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
            <UserCheck size={16} style={{ color: 'var(--warn)' }} />
            <h3 className="card-title">Open Unassigned Shifts ({openShifts.length})</h3>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 10 }}>
            {openShifts.map((sh) => (
              <div key={sh.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px dashed var(--warn)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <strong>{sh.role} · {sh.venue_name}</strong>
                  <span className="num" style={{ fontSize: 12 }}>{sh.shift_date}</span>
                </div>
                <div className="num" style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>{sh.start_time}–{sh.end_time}</div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <select
                    className="select"
                    aria-label={`Assign staff to open shift ${sh.role}`}
                    value={claimMap[sh.id] ?? ''}
                    onChange={(e) => {
                      const val = e.target.value;
                      setClaimMap((m) => ({ ...m, [sh.id]: val }));
                      if (val) {
                        void handleClaimShift(sh.id, Number(val)).finally(() =>
                          setClaimMap((m) => ({ ...m, [sh.id]: '' }))
                        );
                      }
                    }}
                  >
                    <option value="">Assign / Claim Staff...</option>
                    {data.employees.map((em) => (
                      <option key={em.id} value={em.id}>{em.name}</option>
                    ))}
                  </select>
                  <button type="button" className="btn btn-sm" aria-label={`Delete open shift ${sh.role}`} onClick={() => void handleDeleteShift(sh.id)}>
                    <Trash2 size={12} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
          <Users size={16} style={{ color: 'var(--brand)' }} />
          <h3 className="card-title">Team Directory &amp; Live Attendance</h3>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(240px, 1fr))', gap: 12 }}>
          {employees.map((e) => (
            <div key={e.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <strong>{e.name}</strong>
                <span className={`badge ${e.checked_in ? 'badge-ok' : 'badge-neutral'}`}>
                  {e.checked_in ? 'On Shift' : 'Off Shift'}
                </span>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>
                {e.role} · {e.venue_name} · <span className="num">{fmtEur(e.hourly_rate_minor)}/h</span>
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* Schedule Shift Modal */}
      {showNewShift && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Publish Shift">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewShift(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Publish Shift</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowNewShift(false)}>Close</button>
            </div>
            <form onSubmit={handleCreateShift} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Employee (or Open Shift)</label>
                  <select className="select" aria-label="Employee or open shift" value={empId} onChange={(e) => setEmpId(e.target.value)}>
                    <option value="">Open Shift (Unassigned)</option>
                    {data.employees.map((e) => (
                      <option key={e.id} value={e.id}>{e.name}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">{isHospitality ? 'Venue' : 'Location'}</label>
                  <select className="select" aria-label={isHospitality ? 'Shift venue' : 'Shift location'} value={venue} onChange={(e) => setVenue(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Role</label>
                  <input className="input" aria-label="Shift role" value={role} onChange={(e) => setRole(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Date</label>
                  <input type="date" aria-label="Shift date" className="input num" value={shiftDate} onChange={(e) => setShiftDate(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Start</label>
                  <input type="time" aria-label="Shift start time" className="input num" value={startTime} onChange={(e) => setStartTime(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">End</label>
                  <input type="time" aria-label="Shift end time" className="input num" value={endTime} onChange={(e) => setEndTime(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewShift(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Publish Shift</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Add Employee Modal */}
      {showNewEmp && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add Staff Member">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewEmp(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Add Staff Member</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowNewEmp(false)}>Close</button>
            </div>
            <form onSubmit={handleAddEmployee} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label htmlFor="new-emp-name" className="field-label">Full name</label>
                  <input id="new-emp-name" className="input" required value={newEmpName} onChange={(e) => setNewEmpName(e.target.value)} />
                </div>
                <div>
                  <label htmlFor="new-emp-role" className="field-label">Role</label>
                  <input id="new-emp-role" className="input" required value={newEmpRole} onChange={(e) => setNewEmpRole(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1.2fr 1.2fr 90px', gap: 10 }}>
                <div>
                  <label className="field-label">{isHospitality ? 'Venue' : 'Location'}</label>
                  <select className="select" aria-label={isHospitality ? 'Staff venue' : 'Staff location'} value={newEmpVenue} onChange={(e) => setNewEmpVenue(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Email</label>
                  <input className="input" aria-label="Staff email" value={newEmpEmail} onChange={(e) => setNewEmpEmail(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">EUR/hr</label>
                  <input className="input num" aria-label="Hourly rate EUR" value={newEmpRate} onChange={(e) => setNewEmpRate(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewEmp(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Add Employee</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}

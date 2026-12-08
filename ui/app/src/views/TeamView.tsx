import { useState } from 'react';
import { Clock, LogIn, LogOut, Plus, Users } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtEur, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const WEEK_DAYS = ['2026-12-08', '2026-12-09', '2026-12-10', '2026-12-11', '2026-12-12', '2026-12-13', '2026-12-14'];
const DAY_NAMES = ['Tue 08', 'Wed 09', 'Thu 10', 'Fri 11', 'Sat 12', 'Sun 13', 'Mon 14'];

export function TeamView({ data, selectedVenue, onRefresh, onNotify }: Props) {
  const [showNewShift, setShowNewShift] = useState(false);
  const [empId, setEmpId] = useState<string>(String(data.employees[0]?.id ?? ''));
  const [venue, setVenue] = useState('Tegeler Seeterrassen');
  const [role, setRole] = useState('Service');
  const [shiftDate, setShiftDate] = useState('2026-12-12');
  const [startTime, setStartTime] = useState('14:00');
  const [endTime, setEndTime] = useState('22:00');

  const employees =
    selectedVenue === 'ALL'
      ? data.employees
      : data.employees.filter((e) => e.venue_name === selectedVenue);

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

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Weekly Shift Gantt (Odoo Planning Parity) */}
      <div className="card" style={{ overflowX: 'auto' }}>
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Clock size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Weekly Staff Shift Roster (Odoo Planning + Attendance)</h3>
          </div>
          <button className="btn btn-primary btn-sm" onClick={() => setShowNewShift(true)}>
            <Plus size={14} /> Schedule Shift
          </button>
        </div>

        <table className="data-table" style={{ minWidth: 920 }}>
          <thead>
            <tr>
              <th style={{ width: 220 }}>Employee &amp; Role</th>
              {DAY_NAMES.map((d) => (
                <th key={d} style={{ textAlign: 'center' }}>{d}</th>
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
                      className={`btn btn-sm ${emp.checked_in ? 'btn-ok' : ''}`}
                      onClick={() => void handleClock(emp.id, emp.name)}
                      title="Toggle attendance clock"
                    >
                      {emp.checked_in ? <LogOut size={12} /> : <LogIn size={12} />}
                      {emp.checked_in ? 'In' : 'Clock In'}
                    </button>
                  </div>
                </td>
                {WEEK_DAYS.map((day) => {
                  const dayShifts = data.shifts.filter((s) => s.employee_id === emp.id && s.shift_date === day);
                  return (
                    <td key={day} style={{ padding: 5, borderLeft: '1px solid var(--border)', verticalAlign: 'top' }}>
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
                          }}
                        >
                          <div className="num">{sh.start_time}–{sh.end_time}</div>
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

      {/* Staff Attendance Kiosk Cards */}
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

      {showNewShift && (
        <div className="modal-backdrop" onClick={() => setShowNewShift(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Publish Shift</h3>
              <button className="btn btn-sm" onClick={() => setShowNewShift(false)}>Close</button>
            </div>
            <form onSubmit={handleCreateShift} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Employee (or Open Shift)</label>
                  <select className="select" value={empId} onChange={(e) => setEmpId(e.target.value)}>
                    <option value="">Open Shift (Unassigned)</option>
                    {data.employees.map((e) => (
                      <option key={e.id} value={e.id}>{e.name}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={venue} onChange={(e) => setVenue(e.target.value)}>
                    <option value="Tegeler Seeterrassen">Tegeler Seeterrassen</option>
                    <option value="Restaurant Neumanns">Restaurant Neumanns</option>
                    <option value="Neffes">Neffes</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Role</label>
                  <input className="input" value={role} onChange={(e) => setRole(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Date</label>
                  <input type="date" className="input num" value={shiftDate} onChange={(e) => setShiftDate(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Start</label>
                  <input type="time" className="input num" value={startTime} onChange={(e) => setStartTime(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">End</label>
                  <input type="time" className="input num" value={endTime} onChange={(e) => setEndTime(e.target.value)} />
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
    </div>
  );
}

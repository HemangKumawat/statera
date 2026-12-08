import { useEffect, useMemo, useState } from 'react';
import {
  CalendarDays,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  FileDown,
  List,
  Pencil,
  Plus,
  Save,
  ShieldAlert,
  XCircle,
} from 'lucide-react';
import type { BanquetBooking, BootstrapPayload } from '../types';
import { fmtDateTime, fmtShortDate, postJson } from '../api';
import { ChatterDrawer } from '../components/ChatterDrawer';

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  focusId?: number | null;
  onClearFocus?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

function addDays(isoDate: string, days: number): string {
  const [y, m, d] = isoDate.split('-').map(Number);
  const dt = new Date(Date.UTC(y, (m || 1) - 1, (d || 1) + days));
  return dt.toISOString().slice(0, 10);
}

function dayLabel(isoDate: string): string {
  const [y, m, d] = isoDate.split('-').map(Number);
  const dt = new Date(Date.UTC(y, (m || 1) - 1, d || 1));
  return dt.toLocaleDateString('de-DE', { weekday: 'short', day: '2-digit', month: '2-digit', timeZone: 'UTC' });
}

export function BanquetView({ data, selectedVenue, focusId, onClearFocus, onRefresh, onNotify }: Props) {
  const [viewMode, setViewMode] = useState<'gantt' | 'list'>('gantt');
  const [spanDays, setSpanDays] = useState<7 | 10 | 21>(10);
  const [startDate, setStartDate] = useState(() => {
    const first = data.banquet_bookings[0]?.occ_from?.slice(0, 10);
    return first || '2026-12-08';
  });
  const [selectedBooking, setSelectedBooking] = useState<BanquetBooking | null>(null);
  const [editing, setEditing] = useState(false);
  const [showNew, setShowNew] = useState(false);

  const visibleVenues = useMemo(
    () => (selectedVenue === 'ALL' ? data.venues : data.venues.filter((v) => v.venue_name === selectedVenue)),
    [data.venues, selectedVenue]
  );

  const [formVenue, setFormVenue] = useState(visibleVenues[0]?.venue_name ?? 'Tegeler Seeterrassen');
  const [formRoom, setFormRoom] = useState(visibleVenues[0]?.room_name ?? 'Palais + Galerie');
  const [formTitle, setFormTitle] = useState('');
  const [formContact, setFormContact] = useState('');
  const [formType, setFormType] = useState('Hochzeit');
  const [formGuests, setFormGuests] = useState('120');
  const [formDate, setFormDate] = useState('2026-12-12');
  const [formFrom, setFormFrom] = useState('14:00');
  const [formUntil, setFormUntil] = useState('22:00');
  const [formState, setFormState] = useState<'anfrage' | 'option' | 'bestaetigt'>('option');
  const [formNotes, setFormNotes] = useState('');

  // Edit state for drawer
  const [edVenue, setEdVenue] = useState('');
  const [edRoom, setEdRoom] = useState('');
  const [edTitle, setEdTitle] = useState('');
  const [edContact, setEdContact] = useState('');
  const [edType, setEdType] = useState('Hochzeit');
  const [edGuests, setEdGuests] = useState('80');
  const [edDate, setEdDate] = useState('2026-12-12');
  const [edFrom, setEdFrom] = useState('14:00');
  const [edUntil, setEdUntil] = useState('22:00');
  const [edState, setEdState] = useState('option');
  const [edNotes, setEdNotes] = useState('');

  const openBooking = (b: BanquetBooking) => {
    setSelectedBooking(b);
    setEdVenue(b.venue_name);
    setEdRoom(b.room_name);
    setEdTitle(b.title);
    setEdContact(b.contact_name);
    setEdType(b.event_type);
    setEdGuests(String(b.guests));
    setEdDate(b.occ_from.slice(0, 10));
    setEdFrom(b.occ_from.slice(11, 16) || '14:00');
    setEdUntil(b.occ_until.slice(11, 16) || '22:00');
    setEdState(b.state);
    setEdNotes(b.notes);
    setEditing(false);
  };

  useEffect(() => {
    if (focusId) {
      const found = data.banquet_bookings.find((b) => b.id === focusId);
      if (found) openBooking(found);
      onClearFocus?.();
    }
  }, [focusId, data.banquet_bookings, onClearFocus]);

  const days = useMemo(() => Array.from({ length: spanDays }, (_, i) => addDays(startDate, i)), [startDate, spanDays]);

  const bookings = useMemo(
    () =>
      selectedVenue === 'ALL'
        ? data.banquet_bookings
        : data.banquet_bookings.filter((b) => b.venue_name === selectedVenue),
    [data.banquet_bookings, selectedVenue]
  );

  const roomsForFormVenue = data.venues.filter((v) => v.venue_name === formVenue);
  const roomsForEdVenue = data.venues.filter((v) => v.venue_name === edVenue);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/banquet/bookings', {
        venue_name: formVenue,
        room_name: formRoom,
        title: formTitle.trim(),
        contact_name: formContact.trim() || 'Guest',
        event_type: formType,
        guests: Number.parseInt(formGuests, 10) || 40,
        occ_from: `${formDate}T${formFrom}`,
        occ_until: `${formDate}T${formUntil}`,
        event_start: `${formDate}T${formFrom}`,
        event_end: `${formDate}T${formUntil}`,
        state: formState,
        notes: formNotes,
      });
      setShowNew(false);
      setFormTitle('');
      setFormNotes('');
      onNotify(`Room '${formRoom}' booked (${formState})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSaveEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedBooking) return;
    try {
      const res = await postJson<{ booking?: BanquetBooking }>(`/api/v2/banquet/bookings/${selectedBooking.id}/edit`, {
        venue_name: edVenue,
        room_name: edRoom,
        title: edTitle.trim(),
        contact_name: edContact.trim(),
        event_type: edType,
        guests: Number.parseInt(edGuests, 10) || 40,
        occ_from: `${edDate}T${edFrom}`,
        occ_until: `${edDate}T${edUntil}`,
        event_start: `${edDate}T${edFrom}`,
        event_end: `${edDate}T${edUntil}`,
        state: edState,
        notes: edNotes,
      });
      onNotify(`Updated booking '${edTitle.trim()}'`);
      if (res.booking) setSelectedBooking(res.booking);
      setEditing(false);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const transitionState = async (b: BanquetBooking, nextState: string) => {
    try {
      const res = await postJson<{ booking?: BanquetBooking }>(`/api/v2/banquet/bookings/${b.id}/state`, {
        state: nextState,
      });
      onNotify(`Booking '${b.title}' updated to ${nextState}`);
      if (res.booking) setSelectedBooking(res.booking);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const stateStyle = (st: string): React.CSSProperties => {
    if (st === 'bestaetigt') return { background: 'var(--ok-soft)', border: '1px solid var(--ok)', color: 'var(--ok)' };
    if (st === 'option') return { background: 'var(--warn-soft)', border: '1px solid var(--warn)', color: 'var(--warn)' };
    if (st === 'storniert') return { background: 'var(--surface-2)', border: '1px solid var(--border)', color: 'var(--ink-muted)', textDecoration: 'line-through' };
    return { background: 'var(--info-soft)', border: '1px dashed var(--info)', color: 'var(--info)' };
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <button className="btn btn-sm" onClick={() => setStartDate(addDays(startDate, -7))}>
            <ChevronLeft size={14} /> Prev
          </button>
          <span className="num" style={{ fontWeight: 700, fontSize: 13.5, padding: '0 4px' }}>
            {fmtShortDate(days[0])} — {fmtShortDate(days[days.length - 1])}
          </span>
          <button className="btn btn-sm" onClick={() => setStartDate(addDays(startDate, 7))}>
            Next <ChevronRight size={14} />
          </button>
          <div className="seg-toggle">
            {([7, 10, 21] as const).map((n) => (
              <button key={n} className={`seg-btn ${spanDays === n ? 'active' : ''}`} onClick={() => setSpanDays(n)}>
                {n}d
              </button>
            ))}
          </div>
          <span className="badge badge-ok">Bestätigt</span>
          <span className="badge badge-warn">Option</span>
          <span className="badge badge-info">Anfrage</span>
        </div>

        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <a className="btn btn-sm" href="/api/v2/banquet/calendar.ics">
            <Download size={13} /> .ics Feed
          </a>
          <a className="btn btn-sm" href="/book" target="_blank" rel="noreferrer">
            <ExternalLink size={13} /> Public /book
          </a>
          <div className="seg-toggle">
            <button className={`seg-btn ${viewMode === 'gantt' ? 'active' : ''}`} onClick={() => setViewMode('gantt')}>
              <CalendarDays size={13} style={{ marginRight: 4 }} /> Gantt
            </button>
            <button className={`seg-btn ${viewMode === 'list' ? 'active' : ''}`} onClick={() => setViewMode('list')}>
              <List size={13} style={{ marginRight: 4 }} /> List
            </button>
          </div>
          <button className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
            <Plus size={14} /> Book Room
          </button>
        </div>
      </div>

      {viewMode === 'gantt' ? (
        <div className="card" style={{ overflowX: 'auto' }}>
          <table className="data-table" style={{ minWidth: spanDays > 10 ? 1750 : 1020 }}>
            <thead>
              <tr>
                <th style={{ width: 220, position: 'sticky', left: 0, zIndex: 2, background: 'var(--surface-2)' }}>
                  Room / Hall
                </th>
                {days.map((d) => (
                  <th key={d} className="num" style={{ textAlign: 'center', minWidth: 88 }}>
                    {dayLabel(d)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {visibleVenues.map((room) => (
                <tr key={room.id}>
                  <td style={{ position: 'sticky', left: 0, background: 'var(--surface)', zIndex: 1, borderRight: '1px solid var(--border)' }}>
                    <div style={{ fontWeight: 700, fontSize: 13 }}>{room.room_name}</div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {room.venue_name} · {room.capacity_seated > 0 ? `${room.capacity_seated} seated` : `${room.capacity_standing} standing`}
                    </div>
                  </td>
                  {days.map((d) => {
                    const dayBookings = bookings.filter(
                      (b) =>
                        b.venue_name === room.venue_name &&
                        b.room_name === room.room_name &&
                        b.occ_from.slice(0, 10) === d
                    );
                    return (
                      <td
                        key={d}
                        style={{ padding: 5, verticalAlign: 'top', borderLeft: '1px solid var(--border)', cursor: 'pointer' }}
                        onClick={() => {
                          if (dayBookings.length === 0) {
                            setFormVenue(room.venue_name);
                            setFormRoom(room.room_name);
                            setFormDate(d);
                            setShowNew(true);
                          }
                        }}
                      >
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          {dayBookings.map((b) => (
                            <button
                              key={b.id}
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                openBooking(b);
                              }}
                              style={{
                                ...stateStyle(b.state),
                                borderRadius: 6,
                                padding: '5px 7px',
                                textAlign: 'left',
                                cursor: 'pointer',
                                fontSize: 11.5,
                                fontWeight: 600,
                                lineHeight: 1.25,
                              }}
                            >
                              <div style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                {b.title}
                              </div>
                              <div className="num" style={{ fontSize: 10.5, opacity: 0.9, marginTop: 2 }}>
                                {b.occ_from.slice(11, 16)}–{b.occ_until.slice(11, 16)} · {b.guests}p
                              </div>
                            </button>
                          ))}
                        </div>
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="card">
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Event</th>
                  <th>Venue &amp; Room</th>
                  <th>Occupancy Window</th>
                  <th>Guests</th>
                  <th>State</th>
                  <th>BEO / Actions</th>
                </tr>
              </thead>
              <tbody>
                {bookings.map((b) => (
                  <tr key={b.id} style={{ cursor: 'pointer' }} onClick={() => openBooking(b)}>
                    <td>
                      <div style={{ fontWeight: 700 }}>{b.title}</div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{b.contact_name} · {b.event_type}</div>
                    </td>
                    <td>
                      <div style={{ fontWeight: 600 }}>{b.room_name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{b.venue_name}</div>
                    </td>
                    <td className="num" style={{ fontSize: 12.5 }}>
                      {fmtDateTime(b.occ_from)} → {b.occ_until.slice(11, 16)}
                    </td>
                    <td className="num">{b.guests}</td>
                    <td>
                      <span
                        className={`badge ${
                          b.state === 'bestaetigt'
                            ? 'badge-ok'
                            : b.state === 'option'
                              ? 'badge-warn'
                              : b.state === 'storniert'
                                ? 'badge-neutral'
                                : 'badge-info'
                        }`}
                      >
                        {b.state}
                      </span>
                    </td>
                    <td onClick={(e) => e.stopPropagation()} style={{ display: 'flex', gap: 6 }}>
                      <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${b.id}/beo.pdf`} target="_blank" rel="noreferrer">
                        <FileDown size={12} /> BEO PDF
                      </a>
                      {b.state !== 'bestaetigt' && b.state !== 'storniert' && (
                        <button className="btn btn-sm btn-ok" onClick={() => void transitionState(b, 'bestaetigt')}>
                          Bestätigen
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* New Room Booking Modal */}
      {showNew && (
        <div className="modal-backdrop" onClick={() => setShowNew(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Schedule Room / Banquet Occupancy</h3>
              <button className="btn btn-sm" onClick={() => setShowNew(false)}>Close</button>
            </div>
            <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--info-soft)', color: 'var(--info)', fontSize: 12.5, display: 'flex', gap: 8, alignItems: 'center' }}>
                <ShieldAlert size={15} />
                Half-open overlap guard active: adjacent back-to-back events (14:00–18:00 &amp; 18:00–22:00) are allowed; conflicts in Option/Bestätigt are refused atomically.
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select
                    className="select"
                    value={formVenue}
                    onChange={(e) => {
                      const v = e.target.value;
                      setFormVenue(v);
                      setFormRoom(data.venues.find((x) => x.venue_name === v)?.room_name ?? '');
                    }}
                  >
                    {Array.from(new Set(data.venues.map((v) => v.venue_name))).map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Room / Hall</label>
                  <select className="select" value={formRoom} onChange={(e) => setFormRoom(e.target.value)}>
                    {roomsForFormVenue.map((r) => (
                      <option key={r.id} value={r.room_name}>
                        {r.room_name} ({r.capacity_seated > 0 ? `${r.capacity_seated}p` : `${r.capacity_standing} st.`})
                      </option>
                    ))}
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '2fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Event title</label>
                  <input className="input" required placeholder="e.g. Hochzeit Familie Weber" value={formTitle} onChange={(e) => setFormTitle(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Occasion</label>
                  <select className="select" value={formType} onChange={(e) => setFormType(e.target.value)}>
                    <option value="Hochzeit">Hochzeit</option>
                    <option value="Firmenfeier">Firmenfeier</option>
                    <option value="Tagung">Tagung</option>
                    <option value="Geburtstag">Geburtstag</option>
                    <option value="Jubiläum">Jubiläum</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 90px 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Guest / Client name</label>
                  <input className="input" required placeholder="Name" value={formContact} onChange={(e) => setFormContact(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Guests</label>
                  <input className="input num" type="number" min={1} value={formGuests} onChange={(e) => setFormGuests(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">State</label>
                  <select className="select" value={formState} onChange={(e) => setFormState(e.target.value as 'anfrage' | 'option' | 'bestaetigt')}>
                    <option value="anfrage">Anfrage</option>
                    <option value="option">Option (blocks)</option>
                    <option value="bestaetigt">Bestätigt</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1.2fr 1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Date</label>
                  <input type="date" className="input num" value={formDate} onChange={(e) => setFormDate(e.target.value)} required />
                </div>
                <div>
                  <label className="field-label">Setup from</label>
                  <input type="time" className="input num" value={formFrom} onChange={(e) => setFormFrom(e.target.value)} required />
                </div>
                <div>
                  <label className="field-label">Teardown until</label>
                  <input type="time" className="input num" value={formUntil} onChange={(e) => setFormUntil(e.target.value)} required />
                </div>
              </div>
              <div>
                <label className="field-label">BEO Setup &amp; Kitchen Notes</label>
                <textarea className="textarea" rows={2} placeholder="Bestuhlung, Sektempfang, Allergene..." value={formNotes} onChange={(e) => setFormNotes(e.target.value)} />
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 6 }}>
                <button type="button" className="btn" onClick={() => setShowNew(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Booking</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Slide-Over Booking Sheet + BEO PDF + Full Edit + Chatter */}
      <ChatterDrawer
        open={selectedBooking !== null}
        onClose={() => setSelectedBooking(null)}
        title={selectedBooking?.title ?? ''}
        subtitle={
          selectedBooking
            ? `${selectedBooking.venue_name} · ${selectedBooking.room_name} · ${fmtDateTime(selectedBooking.occ_from)}–${selectedBooking.occ_until.slice(11, 16)}`
            : ''
        }
        recordType="booking"
        recordId={selectedBooking?.id ?? 0}
        onNotify={onNotify}
      >
        {selectedBooking && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <a className="btn btn-primary btn-sm" href={`/api/v2/banquet/bookings/${selectedBooking.id}/beo.pdf`} target="_blank" rel="noreferrer">
                <FileDown size={13} /> Printable BEO PDF
              </a>
              <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${selectedBooking.id}/ics`}>
                <Download size={13} /> Event .ics
              </a>
              <button className="btn btn-sm" onClick={() => setEditing((v) => !v)}>
                <Pencil size={13} /> {editing ? 'Cancel Edit' : 'Edit Booking'}
              </button>
            </div>

            {editing ? (
              <form onSubmit={handleSaveEdit} style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  <div>
                    <label className="field-label">Venue</label>
                    <select className="select" value={edVenue} onChange={(e) => {
                      setEdVenue(e.target.value);
                      setEdRoom(data.venues.find((x) => x.venue_name === e.target.value)?.room_name ?? '');
                    }}>
                      {Array.from(new Set(data.venues.map((v) => v.venue_name))).map((vn) => (
                        <option key={vn} value={vn}>{vn}</option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label className="field-label">Room</label>
                    <select className="select" value={edRoom} onChange={(e) => setEdRoom(e.target.value)}>
                      {roomsForEdVenue.map((r) => (
                        <option key={r.id} value={r.room_name}>{r.room_name}</option>
                      ))}
                    </select>
                  </div>
                </div>
                <div>
                  <label className="field-label">Title</label>
                  <input className="input" required value={edTitle} onChange={(e) => setEdTitle(e.target.value)} />
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 80px 1fr', gap: 8 }}>
                  <div>
                    <label className="field-label">Contact</label>
                    <input className="input" value={edContact} onChange={(e) => setEdContact(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Guests</label>
                    <input className="input num" type="number" value={edGuests} onChange={(e) => setEdGuests(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">State</label>
                    <select className="select" value={edState} onChange={(e) => setEdState(e.target.value)}>
                      <option value="anfrage">Anfrage</option>
                      <option value="option">Option</option>
                      <option value="bestaetigt">Bestätigt</option>
                      <option value="storniert">Storniert</option>
                    </select>
                  </div>
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1.2fr 1fr 1fr', gap: 8 }}>
                  <input type="date" className="input num" value={edDate} onChange={(e) => setEdDate(e.target.value)} />
                  <input type="time" className="input num" value={edFrom} onChange={(e) => setEdFrom(e.target.value)} />
                  <input type="time" className="input num" value={edUntil} onChange={(e) => setEdUntil(e.target.value)} />
                </div>
                <textarea className="textarea" rows={2} value={edNotes} onChange={(e) => setEdNotes(e.target.value)} placeholder="BEO notes..." />
                <button type="submit" className="btn btn-primary btn-sm">
                  <Save size={13} /> Save Booking (Overlap Guard Checked)
                </button>
              </form>
            ) : (
              <>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                  <div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Guest / Contact</div>
                    <div style={{ fontWeight: 600 }}>{selectedBooking.contact_name}</div>
                  </div>
                  <div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Guests &amp; Type</div>
                    <div style={{ fontWeight: 600 }}>{selectedBooking.guests}p · {selectedBooking.event_type}</div>
                  </div>
                  <div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Occupancy (Setup–Teardown)</div>
                    <div className="num" style={{ fontWeight: 600 }}>
                      {fmtDateTime(selectedBooking.occ_from)} – {selectedBooking.occ_until.slice(11, 16)}
                    </div>
                  </div>
                  <div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Current State</div>
                    <span className="badge badge-info">{selectedBooking.state}</span>
                  </div>
                </div>

                {selectedBooking.notes && (
                  <div style={{ padding: 10, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', fontSize: 12.5 }}>
                    {selectedBooking.notes}
                  </div>
                )}

                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  {selectedBooking.state !== 'option' && selectedBooking.state !== 'storniert' && (
                    <button className="btn btn-sm" onClick={() => void transitionState(selectedBooking, 'option')}>
                      Option setzen
                    </button>
                  )}
                  {selectedBooking.state !== 'bestaetigt' && selectedBooking.state !== 'storniert' && (
                    <button className="btn btn-sm btn-ok" onClick={() => void transitionState(selectedBooking, 'bestaetigt')}>
                      <CheckCircle2 size={14} /> Bestätigen
                    </button>
                  )}
                  {selectedBooking.state !== 'storniert' && (
                    <button className="btn btn-sm" onClick={() => void transitionState(selectedBooking, 'storniert')}>
                      <XCircle size={14} /> Stornieren
                    </button>
                  )}
                </div>
              </>
            )}
          </div>
        )}
      </ChatterDrawer>
    </div>
  );
}

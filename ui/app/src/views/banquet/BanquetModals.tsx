import { useEffect, useState } from 'react';
import { CheckCircle2, Download, FileDown, Pencil, Save, ShieldAlert, XCircle } from 'lucide-react';
import type { BanquetBooking, BootstrapPayload } from '../../types';
import { fmtDateTime, postJson } from '../../api';
import { ChatterDrawer } from '../../components/ChatterDrawer';

interface NewModalProps {
  open: boolean;
  data: BootstrapPayload;
  initialVenue: string;
  initialRoom: string;
  initialDate: string;
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function NewBookingModal({
  open,
  data,
  initialVenue,
  initialRoom,
  initialDate,
  onClose,
  onRefresh,
  onNotify,
}: NewModalProps) {
  const [formVenue, setFormVenue] = useState(initialVenue);
  const [formRoom, setFormRoom] = useState(initialRoom);
  const [formTitle, setFormTitle] = useState('');
  const [formContact, setFormContact] = useState('');
  const [formType, setFormType] = useState('Hochzeit');
  const [formGuests, setFormGuests] = useState('120');
  const [formDate, setFormDate] = useState(initialDate);
  const [formFrom, setFormFrom] = useState('14:00');
  const [formUntil, setFormUntil] = useState('22:00');
  const [formState, setFormState] = useState<'anfrage' | 'option' | 'bestaetigt'>('option');
  const [formNotes, setFormNotes] = useState('');

  useEffect(() => {
    if (open) {
      setFormVenue(initialVenue);
      setFormRoom(initialRoom);
      setFormDate(initialDate);
    }
  }, [open, initialVenue, initialRoom, initialDate]);

  if (!open) return null;

  const roomsForFormVenue = data.venues.filter((v) => v.venue_name === formVenue);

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
      setFormTitle('');
      setFormNotes('');
      onClose();
      onNotify(`Room '${formRoom}' booked (${formState})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="card-head">
          <h3 className="card-title">Schedule Room / Banquet Occupancy</h3>
          <button className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form onSubmit={handleCreate} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--info-soft)', color: 'var(--info)', fontSize: 12.5, display: 'flex', gap: 8, alignItems: 'center' }}>
            <ShieldAlert size={15} />
            Cross-entity half-open overlap guard active: adjacent back-to-back events (14:00–18:00 &amp; 18:00–22:00) are allowed; conflicts in Option/Bestätigt are refused atomically.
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
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary">Save Booking</button>
          </div>
        </form>
      </div>
    </div>
  );
}

interface DrawerProps {
  data: BootstrapPayload;
  booking: BanquetBooking | null;
  onClose: () => void;
  onUpdateBooking: (b: BanquetBooking) => void;
  onTransition: (b: BanquetBooking, nextState: string) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function BookingDetailDrawer({
  data,
  booking,
  onClose,
  onUpdateBooking,
  onTransition,
  onRefresh,
  onNotify,
}: DrawerProps) {
  const [editing, setEditing] = useState(false);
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

  useEffect(() => {
    if (booking) {
      setEdVenue(booking.venue_name);
      setEdRoom(booking.room_name);
      setEdTitle(booking.title);
      setEdContact(booking.contact_name);
      setEdType(booking.event_type);
      setEdGuests(String(booking.guests));
      setEdDate(booking.occ_from.slice(0, 10));
      setEdFrom(booking.occ_from.slice(11, 16) || '14:00');
      setEdUntil(booking.occ_until.slice(11, 16) || '22:00');
      setEdState(booking.state);
      setEdNotes(booking.notes);
      setEditing(false);
    }
  }, [booking]);

  const roomsForEdVenue = data.venues.filter((v) => v.venue_name === edVenue);

  const handleSaveEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!booking) return;
    try {
      const res = await postJson<{ booking?: BanquetBooking }>(`/api/v2/banquet/bookings/${booking.id}/edit`, {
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
      if (res.booking) onUpdateBooking(res.booking);
      setEditing(false);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <ChatterDrawer
      open={booking !== null}
      onClose={onClose}
      title={booking?.title ?? ''}
      subtitle={
        booking
          ? `${booking.venue_name} · ${booking.room_name} · ${fmtDateTime(booking.occ_from)}–${booking.occ_until.slice(11, 16)}`
          : ''
      }
      recordType="booking"
      recordId={booking?.id ?? 0}
      onNotify={onNotify}
    >
      {booking && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <a className="btn btn-primary btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/beo.pdf`} target="_blank" rel="noreferrer">
              <FileDown size={13} /> Printable BEO PDF
            </a>
            <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/ics`}>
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
                  <div style={{ fontWeight: 600 }}>{booking.contact_name}</div>
                </div>
                <div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Guests &amp; Type</div>
                  <div style={{ fontWeight: 600 }}>{booking.guests}p · {booking.event_type}</div>
                </div>
                <div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Occupancy (Setup–Teardown)</div>
                  <div className="num" style={{ fontWeight: 600 }}>
                    {fmtDateTime(booking.occ_from)} – {booking.occ_until.slice(11, 16)}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Current State</div>
                  <span className="badge badge-info">{booking.state}</span>
                </div>
              </div>

              {booking.notes && (
                <div style={{ padding: 10, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', fontSize: 12.5 }}>
                  {booking.notes}
                </div>
              )}

              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                {booking.state !== 'option' && booking.state !== 'storniert' && (
                  <button className="btn btn-sm" onClick={() => void onTransition(booking, 'option')}>
                    Option setzen
                  </button>
                )}
                {booking.state !== 'bestaetigt' && booking.state !== 'storniert' && (
                  <button className="btn btn-sm btn-ok" onClick={() => void onTransition(booking, 'bestaetigt')}>
                    <CheckCircle2 size={14} /> Bestätigen
                  </button>
                )}
                {booking.state !== 'storniert' && (
                  <button className="btn btn-sm" onClick={() => void onTransition(booking, 'storniert')}>
                    <XCircle size={14} /> Stornieren
                  </button>
                )}
              </div>
            </>
          )}
        </div>
      )}
    </ChatterDrawer>
  );
}

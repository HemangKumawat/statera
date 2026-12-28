import { useEffect, useState } from 'react';
import { AlertTriangle, ShieldAlert } from 'lucide-react';
import type { BootstrapPayload } from '../../types';
import { postJson } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';
import type { BanquetDraftPrefill } from '../BanquetView';
import { SEATING_STYLES, findRoomForBooking, getCapacityWarning } from './banquetHelpers';

export interface NewModalProps {
  open: boolean;
  data: BootstrapPayload;
  initialVenue: string;
  initialRoom: string;
  initialDate: string;
  prefill?: BanquetDraftPrefill | null;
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
  prefill,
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
  const [formSeating, setFormSeating] = useState('');
  const [formDate, setFormDate] = useState(initialDate);
  const [formEndDate, setFormEndDate] = useState(initialDate);
  const [formFrom, setFormFrom] = useState('12:00');
  const [formUntil, setFormUntil] = useState('23:00');
  const [formEvtStart, setFormEvtStart] = useState('14:00');
  const [formEvtEnd, setFormEvtEnd] = useState('22:00');
  const [formState, setFormState] = useState<'anfrage' | 'option' | 'bestaetigt'>('option');
  const [formOptionExp, setFormOptionExp] = useState('');
  const [formNotes, setFormNotes] = useState('');
  useEscapeKey(open, onClose);

  useEffect(() => {
    if (open) {
      setFormVenue(initialVenue);
      setFormRoom(initialRoom);
      setFormDate(initialDate);
      setFormEndDate(initialDate);
      setFormSeating('');
      if (prefill) {
        setFormTitle(prefill.title);
        setFormContact(prefill.contactName);
      }
    }
  }, [open, initialVenue, initialRoom, initialDate, prefill]);

  if (!open) return null;

  const roomsForFormVenue = data.venues.filter((v) => v.venue_name === formVenue);
  const selectedRoomObj = findRoomForBooking(data.venues, formVenue, formRoom);
  const parsedGuests = Number.parseInt(formGuests, 10) || 0;
  const capacityWarning = getCapacityWarning(selectedRoomObj, formSeating, parsedGuests);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const created = await postJson<{ booking?: { id: number } }>('/api/v2/banquet/bookings', {
        venue_name: formVenue,
        room_name: formRoom,
        title: formTitle.trim(),
        contact_id: prefill?.contactId ?? null,
        opportunity_id: prefill?.opportunityId ?? null,
        contact_name: formContact.trim() || 'Guest',
        event_type: formType,
        guests: Number.parseInt(formGuests, 10) || 40,
        occ_from: `${formDate}T${formFrom}`,
        occ_until: `${formEndDate}T${formUntil}`,
        event_start: `${formDate}T${formEvtStart || formFrom}`,
        event_end: `${formEndDate}T${formEvtEnd || formUntil}`,
        state: formState,
        option_expires_at: formState === 'option' ? formOptionExp : '',
        notes: formNotes,
      });
      if (created.booking?.id && formSeating) {
        await postJson(`/api/v3/banquet/bookings/${created.booking.id}/extended`, {
          seating_style: formSeating,
        }).catch(() => undefined);
      }
      setFormTitle('');
      setFormNotes('');
      setFormSeating('');
      onClose();
      onNotify(`Room '${formRoom}' booked (${formState})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Schedule Room or Banquet Occupancy">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card">
        <div className="card-head">
          <h3 className="card-title">Schedule Room / Banquet Occupancy</h3>
          <button type="button" className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form onSubmit={(e) => void handleCreate(e)} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 11 }}>
          <div style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--info-soft)', color: 'var(--info)', fontSize: 12, display: 'flex', gap: 8, alignItems: 'center' }}>
            <ShieldAlert size={15} />
            Cross-entity &amp; combinable-hall overlap guard active: parent/child halls (e.g. &ldquo;Main Hall + Terrace&rdquo; vs &ldquo;Main Hall&rdquo;) block conflicts atomically.
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
            <div>
              <label className="field-label">Venue</label>
              <select className="select" aria-label="Booking venue" value={formVenue} onChange={(e) => { setFormVenue(e.target.value); setFormRoom(data.venues.find((x) => x.venue_name === e.target.value)?.room_name ?? ''); }}>
                {Array.from(new Set(data.venues.map((v) => v.venue_name))).map((vn) => <option key={vn} value={vn}>{vn}</option>)}
              </select>
            </div>
            <div>
              <label className="field-label">Room / Hall</label>
              <select className="select" aria-label="Room or hall" value={formRoom} onChange={(e) => setFormRoom(e.target.value)}>
                {roomsForFormVenue.map((r) => (
                  <option key={r.id} value={r.room_name}>
                    {r.room_name} ({r.area_sqm ? `${Math.round(r.area_sqm)}m² · ` : ''}{r.capacity_seated > 0 ? `${r.capacity_seated}p` : `${r.capacity_standing} st.`})
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="form-grid-2">
            <div><label className="field-label">Event title</label><input className="input" required aria-label="Event title" placeholder="e.g. Hochzeit Familie Weber" value={formTitle} onChange={(e) => setFormTitle(e.target.value)} /></div>
            <div>
              <label className="field-label">Occasion</label>
              <select className="select" aria-label="Event occasion" value={formType} onChange={(e) => setFormType(e.target.value)}>
                {['Hochzeit', 'Firmenfeier', 'Tagung', 'Geburtstag', 'Jubiläum'].map((t) => <option key={t} value={t}>{t}</option>)}
              </select>
            </div>
          </div>
          <div className="form-grid-4">
            <div><label className="field-label">Guest / Client</label><input className="input" required aria-label="Guest or client name" placeholder="Name" value={formContact} onChange={(e) => setFormContact(e.target.value)} /></div>
            <div><label className="field-label">Guests</label><input className="input num" type="number" min={1} aria-label="Guest count" value={formGuests} onChange={(e) => setFormGuests(e.target.value)} /></div>
            <div>
              <label className="field-label">Bestuhlung</label>
              <select className="select" aria-label="Seating style" value={formSeating} onChange={(e) => setFormSeating(e.target.value)}>
                <option value="">Standard</option>
                {SEATING_STYLES.map((s) => <option key={s.key} value={s.key}>{s.label}</option>)}
              </select>
            </div>
            <div>
              <label className="field-label">State</label>
              <select className="select" aria-label="Booking state" value={formState} onChange={(e) => setFormState(e.target.value as 'anfrage' | 'option' | 'bestaetigt')}>
                <option value="anfrage">Anfrage</option>
                <option value="option">Option (blocks)</option>
                <option value="bestaetigt">Bestätigt</option>
              </select>
            </div>
          </div>
          {capacityWarning && (
            <div role="status" style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--warn-soft)', border: '1px solid var(--warn)', color: 'var(--warn)', fontSize: 12, display: 'flex', gap: 8, alignItems: 'center' }}>
              <AlertTriangle size={14} style={{ flexShrink: 0 }} />
              <span><strong>Kapazitätshinweis (nicht blockierend):</strong> {capacityWarning}</span>
            </div>
          )}
          <div className="form-grid-4">
            <div><label className="field-label">Setup Date</label><input type="date" aria-label="Setup date" className="input num" value={formDate} onChange={(e) => { setFormDate(e.target.value); if (formEndDate < e.target.value) setFormEndDate(e.target.value); }} required /></div>
            <div><label className="field-label">Setup</label><input type="time" aria-label="Setup start time" className="input num" value={formFrom} onChange={(e) => setFormFrom(e.target.value)} required /></div>
            <div><label className="field-label">Teardown Date</label><input type="date" aria-label="Teardown date" className="input num" value={formEndDate} min={formDate} onChange={(e) => setFormEndDate(e.target.value)} required /></div>
            <div><label className="field-label">Teardown</label><input type="time" aria-label="Teardown end time" className="input num" value={formUntil} onChange={(e) => setFormUntil(e.target.value)} required /></div>
          </div>
          <div className="form-grid-3">
            <div><label className="field-label">Guests Arrive</label><input type="time" aria-label="Guests arrive time" className="input num" value={formEvtStart} onChange={(e) => setFormEvtStart(e.target.value)} /></div>
            <div><label className="field-label">Guests Depart</label><input type="time" aria-label="Guests depart time" className="input num" value={formEvtEnd} onChange={(e) => setFormEvtEnd(e.target.value)} /></div>
            <div><label className="field-label">Option Expires</label><input type="date" aria-label="Option expiry date" className="input num" value={formOptionExp} disabled={formState !== 'option'} onChange={(e) => setFormOptionExp(e.target.value)} /></div>
          </div>
          <div><label className="field-label">BEO Setup, AV &amp; Kitchen Notes</label><textarea className="textarea" rows={2} aria-label="BEO setup, AV and kitchen notes" placeholder="Bestuhlung, Sektempfang, Allergene, Technik…" value={formNotes} onChange={(e) => setFormNotes(e.target.value)} /></div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 4 }}>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary">Save Booking</button>
          </div>
        </form>
      </div>
    </div>
  );
}

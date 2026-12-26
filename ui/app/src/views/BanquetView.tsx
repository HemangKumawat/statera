import { useEffect, useMemo, useState } from 'react';
import {
  CalendarDays,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  FileDown,
  FileSpreadsheet,
  List,
  Plus,
} from 'lucide-react';
import type { BanquetBooking, BootstrapPayload } from '../types';
import { downloadWithRole, fmtDateTime, fmtShortDate, postJson } from '../api';
import { BookingDetailDrawer, NewBookingModal } from './banquet/BanquetModals';
import { useEscapeKey } from '../hooks/useEscapeKey';
import { humanizeEnum } from '../humanize';

export interface BanquetDraftPrefill {
  title: string;
  contactName: string;
  contactId?: number;
  opportunityId?: number;
}

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  focusId?: number | null;
  onClearFocus?: () => void;
  prefillDraft?: BanquetDraftPrefill | null;
  onClearPrefill?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const TODAY_ISO = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date());

function roomsOverlap(roomA: string, roomB: string): boolean {
  const split = (s: string) => s.split(/[+&/]/).map((p) => p.trim().toLowerCase()).filter(Boolean);
  const a = split(roomA);
  const b = split(roomB);
  return a.some((x) => b.includes(x));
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

export function BanquetView({
  data,
  selectedVenue,
  focusId,
  onClearFocus,
  prefillDraft,
  onClearPrefill,
  onRefresh,
  onNotify,
}: Props) {
  const [viewMode, setViewMode] = useState<'gantt' | 'list'>('gantt');
  const [spanDays, setSpanDays] = useState<7 | 10 | 21>(10);
  const [startDate, setStartDate] = useState(() => {
    const first = data.banquet_bookings[0]?.occ_from?.slice(0, 10);
    return first || TODAY_ISO;
  });
  const [selectedBooking, setSelectedBooking] = useState<BanquetBooking | null>(null);
  const [showNew, setShowNew] = useState(false);
  const [showAddRoom, setShowAddRoom] = useState(false);
  useEscapeKey(showAddRoom, () => setShowAddRoom(false));
  const [newRoomVenue, setNewRoomVenue] = useState(() => data.venues[0]?.venue_name ?? data.company.name);
  const [newRoomName, setNewRoomName] = useState('');
  const [newRoomCap, setNewRoomCap] = useState('60');

  const handleAddRoom = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/venues/spaces', {
        venue_name: newRoomVenue.trim() || data.company.name,
        room_name: newRoomName.trim(),
        capacity: Number.parseInt(newRoomCap, 10) || 40,
      });
      setNewRoomName('');
      setShowAddRoom(false);
      onNotify(`Added room '${newRoomName.trim()}'`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const visibleVenues = useMemo(
    () => (selectedVenue === 'ALL' ? data.venues : data.venues.filter((v) => v.venue_name === selectedVenue)),
    [data.venues, selectedVenue]
  );

  const [draftVenue, setDraftVenue] = useState(visibleVenues[0]?.venue_name ?? 'Main Venue');
  const [draftRoom, setDraftRoom] = useState(visibleVenues[0]?.room_name ?? 'Main Hall');
  const [draftDate, setDraftDate] = useState(TODAY_ISO);
  const canEditBanquet = Boolean(data.capabilities?.book_table ?? (data.session?.role === 'owner' || data.session?.role === 'manager'));

  useEffect(() => {
    if (prefillDraft) {
      setShowNew(true);
    }
  }, [prefillDraft]);

  useEffect(() => {
    if (focusId) {
      const found = data.banquet_bookings.find((b) => b.id === focusId);
      if (found) setSelectedBooking(found);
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
          <button type="button" className="btn btn-sm" onClick={() => setStartDate(addDays(startDate, -7))}>
            <ChevronLeft size={14} className="rtl-flip" /> Prev
          </button>
          <span className="num" style={{ fontWeight: 700, fontSize: 13.5, padding: '0 4px' }}>
            {fmtShortDate(days[0])} — {fmtShortDate(days[days.length - 1])}
          </span>
          <button type="button" className="btn btn-sm" onClick={() => setStartDate(addDays(startDate, 7))}>
            Next <ChevronRight size={14} className="rtl-flip" />
          </button>
          <div className="seg-toggle" role="group" aria-label="Calendar day span">
            {([7, 10, 21] as const).map((n) => (
              <button key={n} type="button" aria-pressed={spanDays === n} className={`seg-btn ${spanDays === n ? 'active' : ''}`} onClick={() => setSpanDays(n)}>
                {n}d
              </button>
            ))}
          </div>
          <span className="badge badge-ok">Bestätigt</span>
          <span className="badge badge-warn">Option</span>
          <span className="badge badge-info">Anfrage</span>
        </div>

        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <button type="button" className="btn btn-sm" onClick={() => void downloadWithRole('/api/v3/export/banquet.xlsx', 'statera-banquet-bookings.xlsx').catch((err) => onNotify(String(err), true))}>
            <FileSpreadsheet size={13} /> Excel (.xlsx)
          </button>
          <button type="button" className="btn btn-sm" onClick={() => void downloadWithRole('/api/v2/banquet/calendar.ics', 'statera-banquet.ics').catch((err) => onNotify(String(err), true))}>
            <Download size={13} /> .ics Feed
          </button>
          <a className="btn btn-sm" href="/book" target="_blank" rel="noreferrer">
            <ExternalLink size={13} /> Public /book
          </a>
          <div className="seg-toggle" role="tablist" aria-label="Banquet view mode">
            <button type="button" role="tab" aria-selected={viewMode === 'gantt'} className={`seg-btn ${viewMode === 'gantt' ? 'active' : ''}`} onClick={() => setViewMode('gantt')}>
              <CalendarDays size={13} style={{ marginInlineEnd: 4 }} /> Gantt
            </button>
            <button type="button" role="tab" aria-selected={viewMode === 'list'} className={`seg-btn ${viewMode === 'list' ? 'active' : ''}`} onClick={() => setViewMode('list')}>
              <List size={13} style={{ marginInlineEnd: 4 }} /> List
            </button>
          </div>
          {canEditBanquet && (
            <>
              <button type="button" className="btn btn-sm" onClick={() => setShowAddRoom(true)}>
                <Plus size={14} /> Add Room
              </button>
              <button type="button" className="btn btn-primary btn-sm" onClick={() => setShowNew(true)}>
                <Plus size={14} /> Book Room
              </button>
            </>
          )}
        </div>
      </div>

      {viewMode === 'gantt' ? (
        <div className="card" style={{ overflowX: 'auto' }}>
          <table className="data-table" style={{ minWidth: spanDays > 10 ? 1750 : 1020 }}>
            <thead>
              <tr>
                <th style={{ width: 220, position: 'sticky', insetInlineStart: 0, zIndex: 2, background: 'var(--surface-2)' }}>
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
                  <td style={{ position: 'sticky', insetInlineStart: 0, background: 'var(--surface)', zIndex: 1, borderInlineEnd: '1px solid var(--border)' }}>
                    <div style={{ fontWeight: 700, fontSize: 13 }}>{room.room_name}</div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {room.venue_name} · {room.capacity_seated > 0 ? `${room.capacity_seated} seated` : `${room.capacity_standing} standing`}
                    </div>
                  </td>
                  {days.map((d) => {
                    const dayBookings = bookings.filter((b) => {
                      if (b.venue_name !== room.venue_name || !roomsOverlap(b.room_name, room.room_name)) return false;
                      const fromDay = b.occ_from.slice(0, 10);
                      const untilDay = (b.occ_until || b.occ_from).slice(0, 10);
                      return fromDay <= d && d <= untilDay;
                    });
                    return (
                      <td
                        key={d}
                        style={{ padding: 5, verticalAlign: 'top', borderInlineStart: '1px solid var(--border)' }}
                      >
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          {canEditBanquet && dayBookings.length === 0 && (
                            <button
                              type="button"
                              aria-label={`Add booking for ${room.room_name} on ${d}`}
                              style={{ width: '100%', minHeight: 36, border: '1px dashed transparent', borderRadius: 6, background: 'transparent', cursor: 'pointer' }}
                              onClick={() => {
                                setDraftVenue(room.venue_name);
                                setDraftRoom(room.room_name);
                                setDraftDate(d);
                                setShowNew(true);
                              }}
                            />
                          )}
                          {dayBookings.map((b) => {
                            const fromDay = b.occ_from.slice(0, 10);
                            const untilDay = (b.occ_until || b.occ_from).slice(0, 10);
                            const isMulti = fromDay !== untilDay;
                            const spanText = !isMulti
                              ? `${b.occ_from.slice(11, 16)}–${b.occ_until.slice(11, 16)}`
                              : d === fromDay
                                ? `${b.occ_from.slice(11, 16)}→ (Tag 1)`
                                : d === untilDay
                                  ? `→${b.occ_until.slice(11, 16)} (Ende)`
                                  : '↔ Ganztägig';
                            const optExpired =
                              b.state === 'option' &&
                              Boolean(b.option_expires_at) &&
                              b.option_expires_at! < TODAY_ISO;
                            return (
                              <button
                                key={b.id}
                                type="button"
                                title={`Setup: ${b.occ_from} – ${b.occ_until} | Event: ${b.event_start} – ${b.event_end}${b.option_expires_at ? ` | Option bis ${b.option_expires_at}` : ''}`}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setSelectedBooking(b);
                                }}
                                style={{
                                  ...stateStyle(b.state),
                                  borderRadius: 6,
                                  padding: '5px 7px',
                                  textAlign: 'start',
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
                                  {spanText} · {b.guests}p
                                </div>
                                {b.state === 'option' && b.option_expires_at && (
                                  <div className="num" style={{ fontSize: 9.5, marginTop: 2, color: optExpired ? 'var(--danger)' : undefined, fontWeight: 700 }}>
                                    {optExpired ? `⚠ Abgelaufen ${b.option_expires_at}` : `Opt bis ${b.option_expires_at}`}
                                  </div>
                                )}
                              </button>
                            );
                          })}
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
                  <tr key={b.id}>
                    <td>
                      <button
                        type="button"
                        onClick={() => setSelectedBooking(b)}
                        style={{ background: 'none', border: 0, padding: 0, cursor: 'pointer', textAlign: 'start', color: 'inherit', fontWeight: 700, font: 'inherit' }}
                      >
                        {b.title}
                      </button>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{b.contact_name} · {humanizeEnum(b.event_type)}</div>
                    </td>
                    <td>
                      <div style={{ fontWeight: 600 }}>{b.room_name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{b.venue_name}</div>
                    </td>
                    <td className="num" style={{ fontSize: 12.5 }}>
                      <div>{fmtDateTime(b.occ_from)} → {fmtDateTime(b.occ_until)}</div>
                      {(b.event_start !== b.occ_from || b.event_end !== b.occ_until) && (
                        <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                          Gäste: {b.event_start.slice(0, 10) !== b.event_end.slice(0, 10) ? `${fmtDateTime(b.event_start)} → ${fmtDateTime(b.event_end)}` : `${b.event_start.slice(11, 16)}–${b.event_end.slice(11, 16)}`}
                        </div>
                      )}
                    </td>
                    <td className="num">{b.guests}</td>
                    <td>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 3, alignItems: 'flex-start' }}>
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
                          {humanizeEnum(b.state)}
                        </span>
                        {b.state === 'option' && b.option_expires_at && (
                          <span className={`badge ${b.option_expires_at < TODAY_ISO ? 'badge-danger' : 'badge-neutral'}`} style={{ fontSize: 10 }}>
                            {b.option_expires_at < TODAY_ISO ? `Abgelaufen ${b.option_expires_at}` : `bis ${b.option_expires_at}`}
                          </span>
                        )}
                      </div>
                    </td>
                    <td style={{ display: 'flex', gap: 6 }}>
                      <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${b.id}/beo.pdf`} target="_blank" rel="noreferrer">
                        <FileDown size={12} /> BEO PDF
                      </a>
                      {canEditBanquet && b.state !== 'bestaetigt' && b.state !== 'storniert' && (
                        <button type="button" className="btn btn-sm btn-ok" onClick={() => void transitionState(b, 'bestaetigt')}>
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

      <NewBookingModal
        open={showNew}
        data={data}
        initialVenue={draftVenue}
        initialRoom={draftRoom}
        initialDate={draftDate}
        prefill={prefillDraft}
        onClose={() => {
          setShowNew(false);
          onClearPrefill?.();
        }}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />

      {showAddRoom && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add room or hall">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowAddRoom(false)} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 440 }}>
            <div className="card-head">
              <h3 className="card-title">Add Room / Hall</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowAddRoom(false)}>Close</button>
            </div>
            <form onSubmit={(e) => void handleAddRoom(e)} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <label style={{ display: 'block' }}><span className="field-label">Location / Venue Name</span><input className="input" required value={newRoomVenue} onChange={(e) => setNewRoomVenue(e.target.value)} /></label>
              <label style={{ display: 'block' }}><span className="field-label">Room / Hall Name</span><input className="input" required placeholder="e.g. Main Hall" value={newRoomName} onChange={(e) => setNewRoomName(e.target.value)} /></label>
              <label style={{ display: 'block' }}><span className="field-label">Guest Capacity</span><input className="input num" type="number" min={1} value={newRoomCap} onChange={(e) => setNewRoomCap(e.target.value)} /></label>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowAddRoom(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Room</button>
              </div>
            </form>
          </div>
        </div>
      )}

      <BookingDetailDrawer
        data={data}
        booking={selectedBooking}
        onClose={() => setSelectedBooking(null)}
        onUpdateBooking={setSelectedBooking}
        onTransition={transitionState}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
    </div>
  );
}

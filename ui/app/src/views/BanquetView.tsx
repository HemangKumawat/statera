import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  CalendarDays,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  FileDown,
  FileSpreadsheet,
  List,
  Plus,
  Search,
  ShieldAlert,
} from 'lucide-react';
import type { BanquetBooking, BootstrapPayload } from '../types';
import { downloadWithRole, fmtDateTime, fmtShortDate, postJson } from '../api';
import { BookingDetailDrawer, NewBookingModal } from './banquet/BanquetModals';
import { AddRoomModal } from './banquet/AddRoomModal';
import { BanquetArchiveBar } from './banquet/BanquetArchiveBar';
import {
  type BanquetArchiveFilters,
  DEFAULT_ARCHIVE_FILTERS,
  TODAY_ISO,
  buildBanquetFilterQuery,
  findRoomForBooking,
  formatRoomSummary,
  getCapacityWarning,
  matchesArchiveFilters,
  roomsOverlapWithBlocks,
} from './banquet/banquetHelpers';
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
  const [filters, setFilters] = useState<BanquetArchiveFilters>(DEFAULT_ARCHIVE_FILTERS);
  const [selectedBooking, setSelectedBooking] = useState<BanquetBooking | null>(null);
  const [showNew, setShowNew] = useState(false);
  const [showAddRoom, setShowAddRoom] = useState(false);

  const visibleVenues = useMemo(
    () => (selectedVenue === 'ALL' ? data.venues : data.venues.filter((v) => v.venue_name === selectedVenue)),
    [data.venues, selectedVenue]
  );

  const [draftVenue, setDraftVenue] = useState(visibleVenues[0]?.venue_name ?? 'Main Venue');
  const [draftRoom, setDraftRoom] = useState(visibleVenues[0]?.room_name ?? 'Main Hall');
  const [draftDate, setDraftDate] = useState(TODAY_ISO);
  const canEditBanquet = Boolean(data.capabilities?.book_table ?? (data.session?.role === 'owner' || data.session?.role === 'manager'));

  useEffect(() => {
    if (prefillDraft) setShowNew(true);
  }, [prefillDraft]);

  useEffect(() => {
    if (focusId) {
      const found = data.banquet_bookings.find((b) => b.id === focusId);
      if (found) setSelectedBooking(found);
      onClearFocus?.();
    }
  }, [focusId, data.banquet_bookings, onClearFocus]);

  const days = useMemo(() => Array.from({ length: spanDays }, (_, i) => addDays(startDate, i)), [startDate, spanDays]);

  const venueBookings = useMemo(
    () =>
      selectedVenue === 'ALL'
        ? data.banquet_bookings
        : data.banquet_bookings.filter((b) => b.venue_name === selectedVenue),
    [data.banquet_bookings, selectedVenue]
  );

  const ganttBookings = useMemo(
    () =>
      venueBookings.filter((b) => {
        if (!filters.includeInactive && (b.state === 'storniert' || b.state === 'abgeschlossen')) return false;
        return matchesArchiveFilters(b, filters, false);
      }),
    [venueBookings, filters]
  );

  const listBookings = useMemo(
    () => venueBookings.filter((b) => matchesArchiveFilters(b, filters, true)),
    [venueBookings, filters]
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
    if (st === 'abgeschlossen') return { background: 'var(--surface-2)', border: '1px solid var(--border-strong)', color: 'var(--ink-secondary)' };
    if (st === 'storniert') return { background: 'var(--surface-2)', border: '1px solid var(--border)', color: 'var(--ink-muted)', textDecoration: 'line-through' };
    return { background: 'var(--info-soft)', border: '1px dashed var(--info)', color: 'var(--info)' };
  };

  const stateBadgeClass = (st: string): string => {
    if (st === 'bestaetigt') return 'badge-ok';
    if (st === 'option') return 'badge-warn';
    if (st === 'abgeschlossen' || st === 'storniert') return 'badge-neutral';
    return 'badge-info';
  };

  const headerXlsxUrl = `/api/v3/export/banquet.xlsx${buildBanquetFilterQuery(filters, selectedVenue)}`;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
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
          <span className="badge badge-neutral">Abgeschlossen</span>
        </div>

        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          {viewMode === 'gantt' && (
            <>
              <div style={{ position: 'relative' }}>
                <Search size={13} style={{ position: 'absolute', insetInlineStart: 9, top: 9, color: 'var(--ink-muted)' }} />
                <input
                  className="input"
                  style={{ paddingInlineStart: 28, width: 175 }}
                  aria-label="Quick search banquet bookings"
                  placeholder="VA-Nr, Kunde, Titel…"
                  value={filters.searchQuery}
                  onChange={(e) => setFilters((f) => ({ ...f, searchQuery: e.target.value }))}
                />
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 12, cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  aria-label="Show inactive or past events"
                  checked={filters.includeInactive}
                  onChange={(e) => setFilters((f) => ({ ...f, includeInactive: e.target.checked }))}
                />
                <span>Inaktive</span>
              </label>
            </>
          )}
          <button type="button" className="btn btn-sm" onClick={() => void downloadWithRole(headerXlsxUrl, 'statera-banquet-bookings.xlsx').catch((err) => onNotify(String(err), true))}>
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

      {viewMode === 'list' && (
        <BanquetArchiveBar
          filters={filters}
          onChange={setFilters}
          selectedVenue={selectedVenue}
          filteredCount={listBookings.length}
          totalCount={venueBookings.length}
          onNotify={onNotify}
        />
      )}

      {viewMode === 'gantt' ? (
        <div className="card" style={{ overflowX: 'auto' }}>
          <table className="data-table" style={{ minWidth: spanDays > 10 ? 1750 : 1020 }}>
            <thead>
              <tr>
                <th style={{ width: 240, position: 'sticky', insetInlineStart: 0, zIndex: 2, background: 'var(--surface-2)' }}>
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
              {visibleVenues.map((room) => {
                const sameVenueRooms = data.venues.filter((v) => v.venue_name === room.venue_name);
                return (
                  <tr key={room.id}>
                    <td style={{ position: 'sticky', insetInlineStart: 0, background: 'var(--surface)', zIndex: 1, borderInlineEnd: '1px solid var(--border)' }}>
                      <div style={{ fontWeight: 700, fontSize: 13 }}>{room.room_name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {room.venue_name} · {formatRoomSummary(room)}
                      </div>
                    </td>
                    {days.map((d) => {
                      const dayBookings = ganttBookings.filter((b) => {
                        if (b.venue_name !== room.venue_name || !roomsOverlapWithBlocks(b.room_name, room.room_name, sameVenueRooms)) return false;
                        const fromDay = b.occ_from.slice(0, 10);
                        const untilDay = (b.occ_until || b.occ_from).slice(0, 10);
                        return fromDay <= d && d <= untilDay;
                      });
                      return (
                        <td key={d} style={{ padding: 5, verticalAlign: 'top', borderInlineStart: '1px solid var(--border)' }}>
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
                              const optExpired = b.state === 'option' && Boolean(b.option_expires_at) && b.option_expires_at! < TODAY_ISO;
                              const bRoom = findRoomForBooking(data.venues, b.venue_name, b.room_name);
                              const capWarn = getCapacityWarning(bRoom, b.seating_style, b.guests);
                              return (
                                <button
                                  key={b.id}
                                  type="button"
                                  title={`Setup: ${b.occ_from} – ${b.occ_until} | Event: ${b.event_start} – ${b.event_end}${capWarn ? ` | ⚠ ${capWarn}` : ''}${b.portal_clawback_warning ? ` | ⚠ ${b.portal_clawback_warning}` : ''}`}
                                  onClick={(e) => { e.stopPropagation(); setSelectedBooking(b); }}
                                  style={{ ...stateStyle(b.state), borderRadius: 6, padding: '5px 7px', textAlign: 'start', cursor: 'pointer', fontSize: 11.5, fontWeight: 600, lineHeight: 1.25 }}
                                >
                                  <div style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                    {b.va_number ? `[${b.va_number}] ` : ''}{b.title}
                                  </div>
                                  <div className="num" style={{ fontSize: 10.5, opacity: 0.9, marginTop: 2 }}>
                                    {spanText} · {b.guests}p
                                  </div>
                                  {(capWarn || b.portal_clawback_warning) && (
                                    <div style={{ fontSize: 9.5, marginTop: 2, color: 'var(--warn)', fontWeight: 700 }}>
                                      {capWarn ? '⚠ Kapazität' : ''}{capWarn && b.portal_clawback_warning ? ' · ' : ''}{b.portal_clawback_warning ? '⚠ Portal' : ''}
                                    </div>
                                  )}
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
                );
              })}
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
                {listBookings.map((b) => {
                  const roomObj = findRoomForBooking(data.venues, b.venue_name, b.room_name);
                  const capWarn = getCapacityWarning(roomObj, b.seating_style, b.guests);
                  return (
                    <tr key={b.id}>
                      <td>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                          {b.va_number && <span className="badge badge-neutral mono" style={{ fontSize: 10.5 }}>{b.va_number}</span>}
                          <button
                            type="button"
                            onClick={() => setSelectedBooking(b)}
                            style={{ background: 'none', border: 0, padding: 0, cursor: 'pointer', textAlign: 'start', color: 'inherit', fontWeight: 700, font: 'inherit' }}
                          >
                            {b.title}
                          </button>
                        </div>
                        <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                          {b.contact_name} · {humanizeEnum(b.event_type)}{b.seating_style ? ` · ${humanizeEnum(b.seating_style)}` : ''}
                        </div>
                        {b.portal_clawback_warning && (
                          <span className="badge badge-warn" style={{ marginTop: 4, fontSize: 10.5 }} title={b.portal_clawback_warning}>
                            <ShieldAlert size={11} /> Portal-Provisionshinweis
                          </span>
                        )}
                      </td>
                      <td>
                        <div style={{ fontWeight: 600 }}>{b.room_name}</div>
                        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                          {b.venue_name}{roomObj ? ` · ${formatRoomSummary(roomObj)}` : ''}
                        </div>
                      </td>
                      <td className="num" style={{ fontSize: 12.5 }}>
                        <div>{fmtDateTime(b.occ_from)} → {fmtDateTime(b.occ_until)}</div>
                        {(b.event_start !== b.occ_from || b.event_end !== b.occ_until) && (
                          <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                            Gäste: {b.event_start.slice(0, 10) !== b.event_end.slice(0, 10) ? `${fmtDateTime(b.event_start)} → ${fmtDateTime(b.event_end)}` : `${b.event_start.slice(11, 16)}–${b.event_end.slice(11, 16)}`}
                          </div>
                        )}
                      </td>
                      <td className="num">
                        <div>{b.guests}</div>
                        {capWarn && (
                          <span className="badge badge-warn" style={{ fontSize: 10, marginTop: 3 }} title={capWarn}>
                            <AlertTriangle size={10} /> Über Kapazität
                          </span>
                        )}
                      </td>
                      <td>
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 3, alignItems: 'flex-start' }}>
                          <span className={`badge ${stateBadgeClass(b.state)}`}>
                            {humanizeEnum(b.state)}
                          </span>
                          {b.state === 'option' && b.option_expires_at && (
                            <span className={`badge ${b.option_expires_at < TODAY_ISO ? 'badge-danger' : 'badge-neutral'}`} style={{ fontSize: 10 }}>
                              {b.option_expires_at < TODAY_ISO ? `Abgelaufen ${b.option_expires_at}` : `bis ${b.option_expires_at}`}
                            </span>
                          )}
                        </div>
                      </td>
                      <td style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                        <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${b.id}/beo.pdf`} target="_blank" rel="noreferrer">
                          <FileDown size={12} /> BEO PDF
                        </a>
                        {canEditBanquet && b.state !== 'bestaetigt' && b.state !== 'storniert' && b.state !== 'abgeschlossen' && (
                          <button type="button" className="btn btn-sm btn-ok" onClick={() => void transitionState(b, 'bestaetigt')}>
                            Bestätigen
                          </button>
                        )}
                      </td>
                    </tr>
                  );
                })}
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
        onClose={() => { setShowNew(false); onClearPrefill?.(); }}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />

      <AddRoomModal
        open={showAddRoom}
        defaultVenue={data.venues[0]?.venue_name ?? data.company.name}
        onClose={() => setShowAddRoom(false)}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />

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

import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Copy,
  FileDown,
  FileText,
  Layers,
  Plus,
  ShieldAlert,
  Wrench,
} from 'lucide-react';
import type { BanquetBooking, BootstrapPayload } from '../../types';
import { fmtEur, fmtShortDate, postJson } from '../../api';
import { BanquetLinkedDocs } from './BanquetLinkedDocs';
import { BanquetSheetEditor } from './BanquetSheetEditor';
import { SEATING_STYLES, findRoomForBooking, getCapacityWarning } from './banquetHelpers';

interface Props {
  data: BootstrapPayload;
  booking: BanquetBooking;
  canEdit: boolean;
  onUpdateBooking: (b: BanquetBooking) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type ExtraTab = 'sheet' | 'sub' | 'clone' | 'docs';

export function BanquetFunctionDrawerExtras({
  data,
  booking,
  canEdit,
  onUpdateBooking,
  onRefresh,
  onNotify,
}: Props) {
  const [activeTab, setActiveTab] = useState<ExtraTab>('sheet');

  // 1-Click Clone state
  const [cloneDate, setCloneDate] = useState(() => (booking.occ_from || '').slice(0, 10));
  const [cloneTitle, setCloneTitle] = useState('');
  const [cloneIncludeSubs, setCloneIncludeSubs] = useState(true);
  const [cloning, setCloning] = useState(false);

  // Sub-function state
  const venueRooms = useMemo(
    () => data.venues.filter((v) => v.venue_name === booking.venue_name),
    [data.venues, booking.venue_name]
  );
  const [showSubForm, setShowSubForm] = useState(false);
  const [subRoom, setSubRoom] = useState(() => venueRooms[0]?.room_name ?? booking.room_name);
  const [subTitle, setSubTitle] = useState('');
  const [subDate, setSubDate] = useState(() => (booking.occ_from || '').slice(0, 10));
  const [subFrom, setSubFrom] = useState('14:00');
  const [subUntil, setSubUntil] = useState('18:00');
  const [subGuests, setSubGuests] = useState(String(booking.guests || 40));
  const [subSeating, setSubSeating] = useState('');
  const [savingSub, setSavingSub] = useState(false);

  useEffect(() => {
    setCloneDate((booking.occ_from || '').slice(0, 10));
    setCloneTitle('');
    setSubDate((booking.occ_from || '').slice(0, 10));
    setSubGuests(String(booking.guests || 40));
    setSubTitle('');
    setSubSeating('');
    setShowSubForm(false);
  }, [booking.id, booking.occ_from, booking.guests]);

  useEffect(() => {
    if (venueRooms.length > 0 && !venueRooms.some((r) => r.room_name === subRoom)) {
      setSubRoom(venueRooms[0].room_name);
    }
  }, [venueRooms, subRoom]);

  const roomObj = findRoomForBooking(data.venues, booking.venue_name, booking.room_name);
  const capWarn = getCapacityWarning(roomObj, booking.seating_style, booking.guests);
  const depositPctDisplay = ((booking.deposit_pct_bps ?? 1500) / 100).toFixed(0);

  const relatedBookings = useMemo(() => {
    const rootId = booking.parent_event_id ?? booking.id;
    const va = (booking.va_number ?? '').trim();
    return data.banquet_bookings.filter((b) => {
      if (b.id === booking.id) return false;
      if (b.id === rootId || b.parent_event_id === rootId || b.parent_event_id === booking.id) return true;
      if (va && (b.va_number ?? '').trim() === va) return true;
      return false;
    });
  }, [data.banquet_bookings, booking.id, booking.parent_event_id, booking.va_number]);

  const handleClone = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!cloneDate) return;
    setCloning(true);
    try {
      const res = await postJson<{ count?: number; cloned?: BanquetBooking[]; booking?: BanquetBooking }>(
        `/api/v3/banquet/bookings/${booking.id}/clone`,
        {
          target_date: cloneDate,
          title: cloneTitle.trim() || undefined,
          include_sub_functions: cloneIncludeSubs,
        }
      );
      const count = res.cloned?.length ?? res.count ?? 1;
      onNotify(`Event geklont auf ${fmtShortDate(cloneDate)} (${count} Buchung${count === 1 ? '' : 'en'})`);
      const next = res.booking ?? res.cloned?.[0];
      if (next) onUpdateBooking(next);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCloning(false);
    }
  };

  const handleAddSubFunction = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!subTitle.trim()) return;
    setSavingSub(true);
    try {
      await postJson(`/api/v3/banquet/bookings/${booking.id}/sub-functions`, {
        venue_name: booking.venue_name,
        room_name: subRoom || booking.room_name,
        title: subTitle.trim(),
        contact_id: booking.contact_id ?? null,
        opportunity_id: booking.opportunity_id ?? null,
        contact_name: booking.contact_name,
        event_type: booking.event_type,
        guests: Number.parseInt(subGuests, 10) || booking.guests || 20,
        occ_from: `${subDate}T${subFrom}`,
        occ_until: `${subDate}T${subUntil}`,
        event_start: `${subDate}T${subFrom}`,
        event_end: `${subDate}T${subUntil}`,
        state: booking.state === 'bestaetigt' ? 'bestaetigt' : 'option',
        seating_style: subSeating,
      });
      setSubTitle('');
      setShowSubForm(false);
      onNotify(`Unterveranstaltung '${subTitle.trim()}' angelegt`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSavingSub(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
      {booking.portal_clawback_warning && (
        <div
          role="alert"
          style={{
            padding: '9px 12px',
            borderRadius: 'var(--radius-sm)',
            background: 'var(--warn-soft)',
            border: '1px solid var(--warn)',
            color: 'var(--warn)',
            fontSize: 12,
            display: 'flex',
            gap: 8,
            alignItems: 'flex-start',
          }}
        >
          <ShieldAlert size={15} style={{ flexShrink: 0, marginTop: 1 }} />
          <div>
            <strong>Portal-Provisionshinweis:</strong> {booking.portal_clawback_warning}
          </div>
        </div>
      )}

      {capWarn && (
        <div
          role="status"
          style={{
            padding: '8px 12px',
            borderRadius: 'var(--radius-sm)',
            background: 'var(--warn-soft)',
            border: '1px solid var(--warn)',
            color: 'var(--warn)',
            fontSize: 12,
            display: 'flex',
            gap: 8,
            alignItems: 'center',
          }}
        >
          <AlertTriangle size={14} style={{ flexShrink: 0 }} />
          <span><strong>Kapazitätswarnung:</strong> {capWarn}</span>
        </div>
      )}

      <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
        <div style={{ fontSize: 11.5, fontWeight: 700, color: 'var(--ink-muted)' }}>
          Rollen-BEO PDFs (Abteilungs-Ansichten)
        </div>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/beo.pdf?audience=customer`} target="_blank" rel="noreferrer">
            <FileDown size={12} /> BEO Kunde
          </a>
          <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/beo.pdf?audience=kitchen`} target="_blank" rel="noreferrer">
            <FileDown size={12} /> BEO Küche (ohne €)
          </a>
          <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/beo.pdf?audience=service`} target="_blank" rel="noreferrer">
            <FileDown size={12} /> BEO Service
          </a>
          <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/beo.pdf?audience=av`} target="_blank" rel="noreferrer">
            <FileDown size={12} /> BEO Technik/AV
          </a>
        </div>
      </div>

      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(135px, 1fr))',
          gap: 8,
          padding: 10,
          borderRadius: 'var(--radius-sm)',
          background: 'var(--surface-2)',
          border: '1px solid var(--border)',
          fontSize: 12,
        }}
      >
        <div>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{depositPctDisplay}% Anzahlung</div>
          <div className="num" style={{ fontWeight: 700 }}>
            {booking.deposit_minor ? fmtEur(booking.deposit_minor) : `${depositPctDisplay}%`}
            {booking.deposit_payment_method ? ` · ${booking.deposit_payment_method}` : ''}
          </div>
          <div style={{ fontSize: 11, color: booking.deposit_paid_at ? 'var(--ok)' : 'var(--ink-muted)' }}>
            {booking.deposit_paid_at
              ? `Bezahlt: ${fmtShortDate(booking.deposit_paid_at)}`
              : booking.deposit_due_date
                ? `Fällig: ${fmtShortDate(booking.deposit_due_date)}`
                : 'Offen'}
          </div>
        </div>
        <div>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Stornofrist (kostenfrei)</div>
          <div className="num" style={{ fontWeight: 700 }}>
            {booking.cancel_free_until ? fmtShortDate(booking.cancel_free_until) : '—'}
          </div>
        </div>
        <div>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Meldefrist Personen</div>
          <div className="num" style={{ fontWeight: 700 }}>
            {booking.headcount_deadline ? fmtShortDate(booking.headcount_deadline) : '—'}
          </div>
        </div>
        {(booking.sales_order_id || booking.invoice_id || booking.va_number) && (
          <div>
            <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Verknüpfungen</div>
            <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', marginTop: 2 }}>
              {booking.va_number && <span className="badge badge-neutral mono">{booking.va_number}</span>}
              {booking.sales_order_id && (
                <a className="badge badge-ok" href={`/api/v2/orders/${booking.sales_order_id}/invoice.pdf`} target="_blank" rel="noreferrer">
                  Auftrag #{booking.sales_order_id}
                </a>
              )}
              {booking.invoice_id && <span className="badge badge-info">Rechnung #{booking.invoice_id}</span>}
            </div>
          </div>
        )}
      </div>

      <div className="seg-toggle" role="tablist" aria-label="Function sheet sections" style={{ width: 'fit-content', flexWrap: 'wrap' }}>
        <button type="button" role="tab" aria-selected={activeTab === 'sheet'} className={`seg-btn ${activeTab === 'sheet' ? 'active' : ''}`} onClick={() => setActiveTab('sheet')}>
          <Wrench size={12} style={{ marginInlineEnd: 4 }} /> Function-Sheet
        </button>
        <button type="button" role="tab" aria-selected={activeTab === 'sub'} className={`seg-btn ${activeTab === 'sub' ? 'active' : ''}`} onClick={() => setActiveTab('sub')}>
          <Layers size={12} style={{ marginInlineEnd: 4 }} /> Unter-VAs ({relatedBookings.length})
        </button>
        {canEdit && (
          <button type="button" role="tab" aria-selected={activeTab === 'clone'} className={`seg-btn ${activeTab === 'clone' ? 'active' : ''}`} onClick={() => setActiveTab('clone')}>
            <Copy size={12} style={{ marginInlineEnd: 4 }} /> Klonen
          </button>
        )}
        <button type="button" role="tab" aria-selected={activeTab === 'docs'} className={`seg-btn ${activeTab === 'docs' ? 'active' : ''}`} onClick={() => setActiveTab('docs')}>
          <FileText size={12} style={{ marginInlineEnd: 4 }} /> Dokumente
        </button>
      </div>

      <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
        {activeTab === 'sheet' && (
          <BanquetSheetEditor
            booking={booking}
            canEdit={canEdit}
            onUpdated={onUpdateBooking}
            onRefresh={onRefresh}
            onNotify={onNotify}
          />
        )}

        {activeTab === 'sub' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <strong style={{ fontSize: 12.5 }}>Unterveranstaltungen &amp; Räume dieser VA</strong>
              {canEdit && (
                <button type="button" className="btn btn-sm" onClick={() => setShowSubForm((v) => !v)}>
                  <Plus size={12} /> {showSubForm ? 'Abbrechen' : 'Sub-Function'}
                </button>
              )}
            </div>
            {relatedBookings.length === 0 ? (
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                Keine verknüpften Unterveranstaltungen vorhanden.
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {relatedBookings.map((sib) => (
                  <button
                    key={sib.id}
                    type="button"
                    className="btn btn-sm"
                    style={{ justifyContent: 'space-between', textAlign: 'start' }}
                    onClick={() => onUpdateBooking(sib)}
                  >
                    <span>
                      <strong>{sib.title}</strong> · {sib.room_name} ({sib.guests}p)
                    </span>
                    <span className="num" style={{ color: 'var(--ink-muted)' }}>
                      {fmtShortDate(sib.occ_from)} {sib.occ_from.slice(11, 16)}–{sib.occ_until.slice(11, 16)}
                    </span>
                  </button>
                ))}
              </div>
            )}
            {showSubForm && canEdit && (
              <form onSubmit={(e) => void handleAddSubFunction(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 8, borderTop: '1px solid var(--border)' }}>
                <div className="form-grid-2">
                  <div>
                    <label className="field-label">Titel</label>
                    <input className="input" required aria-label="Sub-function title" placeholder="z. B. Sektempfang Terrasse" value={subTitle} onChange={(e) => setSubTitle(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Raum</label>
                    <select className="select" aria-label="Sub-function room" value={subRoom} onChange={(e) => setSubRoom(e.target.value)}>
                      {venueRooms.length === 0 && <option value={booking.room_name}>{booking.room_name}</option>}
                      {venueRooms.map((r) => <option key={r.id} value={r.room_name}>{r.room_name}</option>)}
                    </select>
                  </div>
                </div>
                <div className="form-grid-4">
                  <div><label className="field-label">Datum</label><input type="date" aria-label="Sub-function date" className="input num" required value={subDate} onChange={(e) => setSubDate(e.target.value)} /></div>
                  <div><label className="field-label">Von</label><input type="time" aria-label="Sub-function start time" className="input num" required value={subFrom} onChange={(e) => setSubFrom(e.target.value)} /></div>
                  <div><label className="field-label">Bis</label><input type="time" aria-label="Sub-function end time" className="input num" required value={subUntil} onChange={(e) => setSubUntil(e.target.value)} /></div>
                  <div><label className="field-label">Gäste</label><input type="number" min={1} aria-label="Sub-function guest count" className="input num" value={subGuests} onChange={(e) => setSubGuests(e.target.value)} /></div>
                </div>
                <div style={{ display: 'flex', gap: 8, alignItems: 'flex-end' }}>
                  <div style={{ flex: 1 }}>
                    <label className="field-label">Bestuhlung</label>
                    <select className="select" aria-label="Sub-function seating style" value={subSeating} onChange={(e) => setSubSeating(e.target.value)}>
                      <option value="">Standard</option>
                      {SEATING_STYLES.map((s) => <option key={s.key} value={s.key}>{s.label}</option>)}
                    </select>
                  </div>
                  <button type="submit" className="btn btn-primary btn-sm" disabled={savingSub}>
                    {savingSub ? 'Speichert…' : '+ Unterveranstaltung anlegen'}
                  </button>
                </div>
              </form>
            )}
          </div>
        )}

        {activeTab === 'clone' && canEdit && (
          <form onSubmit={(e) => void handleClone(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ fontSize: 12.5, fontWeight: 700 }}>1-Klick Event klonen (inkl. Zeiten, Menü &amp; AV)</div>
            <div className="form-grid-2">
              <div>
                <label className="field-label">Neues Zieldatum</label>
                <input type="date" className="input num" required aria-label="Clone target date" value={cloneDate} onChange={(e) => setCloneDate(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Neuer Titel (optional)</label>
                <input className="input" aria-label="Clone optional title" placeholder={booking.title} value={cloneTitle} onChange={(e) => setCloneTitle(e.target.value)} />
              </div>
            </div>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5 }}>
              <input type="checkbox" aria-label="Include sub-functions when cloning" checked={cloneIncludeSubs} onChange={(e) => setCloneIncludeSubs(e.target.checked)} />
              <span>Unterveranstaltungen ebenfalls klonen</span>
            </label>
            <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
              <button type="submit" className="btn btn-primary btn-sm" disabled={cloning}>
                <Copy size={12} /> {cloning ? 'Klont…' : 'Event klonen'}
              </button>
            </div>
          </form>
        )}

        {activeTab === 'docs' && (
          <BanquetLinkedDocs
            bookingId={booking.id}
            fallbackDocs={data.documents ?? []}
            canEdit={canEdit}
            onRefresh={onRefresh}
            onNotify={onNotify}
          />
        )}
      </div>
    </div>
  );
}

import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Download,
  ExternalLink,
  FileDown,
  FileSignature,
  Pencil,
  Receipt,
  Save,
  XCircle,
} from 'lucide-react';
import type { BanquetBooking, BootstrapPayload } from '../../types';
import { fmtDateTime, fmtEur, humanizeEnum, parseEurToMinor, postJson } from '../../api';
import { ChatterDrawer } from '../../components/ChatterDrawer';
import { BanquetFunctionDrawerExtras } from './BanquetFunctionDrawerExtras';

export { NewBookingModal } from './NewBookingModal';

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
  const [edDate, setEdDate] = useState('');
  const [edEndDate, setEdEndDate] = useState('');
  const [edFrom, setEdFrom] = useState('12:00');
  const [edUntil, setEdUntil] = useState('23:00');
  const [edEvtStart, setEdEvtStart] = useState('14:00');
  const [edEvtEnd, setEdEvtEnd] = useState('22:00');
  const [edState, setEdState] = useState('option');
  const [edOptionExp, setEdOptionExp] = useState('');
  const [edNotes, setEdNotes] = useState('');

  // 1-Click E-Sign Contract + Split-VAT Deposit (15% default / 30% / 100%) Invoice
  const [signUrl, setSignUrl] = useState('');
  const [invoicePdfUrl, setInvoicePdfUrl] = useState('');
  const [showInvoiceBox, setShowInvoiceBox] = useState(false);
  const [foodPerGuest, setFoodPerGuest] = useState('68.00');
  const [hallDrinksEur, setHallDrinksEur] = useState('1800.00');
  const priorDepositOrders = booking
    ? data.orders.filter((o) => o.reference.startsWith(`BQ-${booking.id}-ANZ-`))
    : [];
  const hasPriorDeposit = priorDepositOrders.length > 0;
  const priorDepositGross = priorDepositOrders.reduce((s, o) => s + (o.gross_total_minor ?? 0), 0);
  const [depositMode, setDepositMode] = useState<'15' | '30' | '100'>('15');
  const [signerEmail, setSignerEmail] = useState('');

  const canFinance = Boolean(
    data.capabilities?.mutate_ledger || data.session?.role === 'owner' || data.session?.role === 'manager'
  );
  const canEdit = Boolean(
    data.capabilities?.book_table ?? (data.session?.role === 'owner' || data.session?.role === 'manager')
  );
  const persistedSign = booking
    ? data.sign_requests.find(
        (r) =>
          (booking.opportunity_id && r.opportunity_id === booking.opportunity_id) ||
          (r.title.includes(booking.title) && r.title.includes(booking.occ_from.slice(0, 10)))
      )
    : undefined;
  const persistedOrder = booking
    ? data.orders.find(
        (o) => (booking.sales_order_id && o.id === booking.sales_order_id) || o.reference.startsWith(`BQ-${booking.id}-`)
      )
    : undefined;
  const effectiveSignUrl = signUrl || (persistedSign ? `/sign/${persistedSign.token}` : '');
  const effectiveInvoicePdfUrl =
    invoicePdfUrl ||
    (persistedOrder
      ? `/api/v2/orders/${persistedOrder.id}/invoice.pdf`
      : booking?.sales_order_id
        ? `/api/v2/orders/${booking.sales_order_id}/invoice.pdf`
        : '');

  useEffect(() => {
    if (booking) {
      setEdVenue(booking.venue_name);
      setEdRoom(booking.room_name);
      setEdTitle(booking.title);
      setEdContact(booking.contact_name);
      setEdType(booking.event_type);
      setEdGuests(String(booking.guests));
      setEdDate(booking.occ_from.slice(0, 10));
      setEdEndDate((booking.occ_until || booking.occ_from).slice(0, 10));
      setEdFrom(booking.occ_from.slice(11, 16) || '12:00');
      setEdUntil(booking.occ_until.slice(11, 16) || '23:00');
      setEdEvtStart(booking.event_start.slice(11, 16) || booking.occ_from.slice(11, 16) || '14:00');
      setEdEvtEnd(booking.event_end.slice(11, 16) || booking.occ_until.slice(11, 16) || '22:00');
      setEdState(booking.state);
      setEdOptionExp(booking.option_expires_at ?? '');
      setEdNotes(booking.notes);
      setEditing(false);
      setSignUrl('');
      setInvoicePdfUrl('');
      setShowInvoiceBox(false);
      const alreadyHasDeposit = data.orders.some((o) => o.reference.startsWith(`BQ-${booking.id}-ANZ-`));
      setDepositMode(alreadyHasDeposit ? '100' : '15');
      const linked = data.contacts.find((c) => c.id === booking.contact_id || c.name === booking.contact_name);
      setSignerEmail(linked?.email_lower ?? '');
    }
    // Reset drawer draft state ONLY when switching to a different booking.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [booking?.id]);

  useEffect(() => {
    setDepositMode(hasPriorDeposit ? '100' : '15');
  }, [hasPriorDeposit]);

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
        occ_until: `${edEndDate}T${edUntil}`,
        event_start: `${edDate}T${edEvtStart || edFrom}`,
        event_end: `${edEndDate}T${edEvtEnd || edUntil}`,
        state: edState,
        option_expires_at: edState === 'option' ? edOptionExp : '',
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

  const handleSendContract = async () => {
    if (!booking) return;
    const email = signerEmail.trim();
    if (!email || !email.includes('@')) return onNotify('Enter the client email below before sending E-Sign contract', true);
    try {
      let tmplId: number | undefined = data.sign_templates[0]?.id;
      if (!tmplId) {
        const created = await postJson<{ template?: { id: number } }>('/api/v2/sign/templates', {
          title: 'Standard Veranstaltungs- & Bankettvertrag',
          category: 'Vertrag',
          body_markdown: `## Veranstaltungsvereinbarung\n\nZwischen ${data.company.name} und dem Auftraggeber wird die Durchführung der Veranstaltung vereinbart.\n\n- 15% Anzahlung bei Vertragsabschluss\n- Kostenfreie Stornierung bis 1 Monat vor Termin\n- Verbindliche Gästezahl bis 14 Tage vor Termin`,
        });
        tmplId = created.template?.id;
      }
      if (!tmplId) return onNotify('Could not create default contract template', true);
      const res = await postJson<{ request?: { token?: string }; public_url?: string }>('/api/v2/sign/requests', {
        template_id: tmplId,
        title: `Bankettvertrag · ${booking.title} (${booking.room_name}, ${booking.occ_from.slice(0, 10)})`,
        signer_name: booking.contact_name || 'Guest',
        signer_email: email,
        opportunity_id: booking.opportunity_id ?? null,
      });
      const url = res.public_url || (res.request?.token ? `/sign/${res.request.token}` : '');
      setSignUrl(url);
      onNotify(`E-Sign banquet contract ready for ${booking.contact_name}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleCreateInvoice = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!booking) return;
    const rawFoodUnit = parseEurToMinor(foodPerGuest);
    const rawHall = parseEurToMinor(hallDrinksEur);
    const totalEstGross = Math.round(rawFoodUnit * Math.max(1, booking.guests) * 1.07 + rawHall * 1.19);
    const isDeposit = depositMode !== '100';
    const pctNum = depositMode === '15' ? 15 : depositMode === '30' ? 30 : 100;
    const remainingRatio =
      hasPriorDeposit && totalEstGross > 0
        ? Math.max(0, (totalEstGross - priorDepositGross) / totalEstGross)
        : 0.85;
    const factor = isDeposit ? pctNum / 100 : hasPriorDeposit ? remainingRatio : 1.0;
    const foodMinor = Math.round(rawFoodUnit * factor);
    const hallMinor = Math.round(rawHall * factor);
    const prefix = isDeposit
      ? `${pctNum}% Anzahlung · `
      : hasPriorDeposit
        ? `Schlussrechnung (abzgl. Anzahlung ${fmtEur(priorDepositGross)}) · `
        : '';
    const lines = [
      ...(foodMinor > 0 ? [{ description: `${prefix}Bankettmenü ${booking.title} (${booking.guests}p · 7% § 12 Abs. 2 Nr. 15 UStG)`, qty: Math.max(1, booking.guests), unit_net_minor: foodMinor, vat_rate_bps: 700, discount_bps: 0 }] : []),
      ...(hallMinor > 0 ? [{ description: `${prefix}Saalmiete & Getränke · ${booking.room_name} (19% MwSt)`, qty: 1, unit_net_minor: hallMinor, vat_rate_bps: 1900, discount_bps: 0 }] : []),
    ];
    if (lines.length === 0) {
      return onNotify(
        hasPriorDeposit && !isDeposit
          ? `Remaining balance is €0.00 (already covered by prior deposit ${fmtEur(priorDepositGross)})`
          : 'Enter at least one positive Food or Hall & Drinks amount',
        true
      );
    }
    try {
      const linkedContact = data.contacts.find((c) => c.id === booking.contact_id || c.name === booking.contact_name);
      const res = await postJson<{ order?: { id: number; reference: string; gross_total_minor?: number } }>('/api/v2/orders/multiline', {
        reference: `BQ-${booking.id}-${isDeposit ? 'ANZ' : 'FIN'}-${Date.now().toString().slice(-4)}`,
        buyer_name: booking.contact_name || booking.title,
        buyer_vat: '',
        venue_name: booking.venue_name,
        ...(linkedContact?.leitweg_id ? { leitweg_id: linkedContact.leitweg_id } : {}),
        lines,
      });
      const orderId = res.order?.id;
      if (orderId) {
        await postJson(`/api/v2/orders/${orderId}/confirm`, {});
        await postJson(`/api/v2/orders/${orderId}/invoice`, {});
        setInvoicePdfUrl(`/api/v2/orders/${orderId}/invoice.pdf`);
        const extRes = await postJson<{ booking?: BanquetBooking }>(`/api/v3/banquet/bookings/${booking.id}/extended`, {
          sales_order_id: orderId,
          ...(isDeposit ? { deposit_pct_bps: pctNum * 100, deposit_minor: res.order?.gross_total_minor ?? 0 } : {}),
        }).catch(() => ({ booking: undefined }));
        if (extRes.booking) onUpdateBooking(extRes.booking);
      }
      onNotify(`Invoice ${res.order?.reference ?? ''} confirmed & posted to ledger (${fmtEur(res.order?.gross_total_minor ?? 0)}, split 7%/19% VAT)`);
      setShowInvoiceBox(false);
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
      subtitle={booking ? `${booking.venue_name} · ${booking.room_name} · ${fmtDateTime(booking.occ_from)} → ${fmtDateTime(booking.occ_until)}` : ''}
      recordType="booking"
      recordId={booking?.id ?? 0}
      readOnly={!canFinance}
      onNotify={onNotify}
    >
      {booking && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <a className="btn btn-primary btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/beo.pdf`} target="_blank" rel="noreferrer">
              <FileDown size={13} /> Printable BEO PDF
            </a>
            {canFinance && (
              <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/quote.pdf?mode=itemized`} target="_blank" rel="noreferrer">
                <FileDown size={13} /> Quote PDF (DIN 5008)
              </a>
            )}
            <a className="btn btn-sm" href={`/api/v2/banquet/bookings/${booking.id}/ics`}>
              <Download size={13} /> Event .ics
            </a>
            {canEdit && (
              <button type="button" className="btn btn-sm" onClick={() => setEditing((v) => !v)}>
                <Pencil size={13} /> {editing ? 'Cancel Edit' : 'Edit'}
              </button>
            )}
            {canFinance && (
              <button type="button" className="btn btn-sm" onClick={() => setShowInvoiceBox((v) => !v)}>
                <Receipt size={13} /> Deposit / Split-VAT Invoice
              </button>
            )}
            {effectiveInvoicePdfUrl && (
              <a className="btn btn-sm btn-ok" href={effectiveInvoicePdfUrl} target="_blank" rel="noreferrer">
                <FileDown size={13} /> Posted Invoice PDF
              </a>
            )}
          </div>

          {canFinance && (
            <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap', padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              <input className="input" style={{ flex: 1, minWidth: 160 }} type="email" aria-label="Client email for E-Sign contract" placeholder="Client email for E-Sign contract…" value={signerEmail} onChange={(e) => setSignerEmail(e.target.value)} />
              <button type="button" className="btn btn-sm btn-primary" onClick={() => void handleSendContract()}>
                <FileSignature size={13} /> Send E-Sign Contract
              </button>
              {effectiveSignUrl && (
                <a className="btn btn-sm btn-ok" href={effectiveSignUrl} target="_blank" rel="noreferrer">
                  <ExternalLink size={12} /> Open {effectiveSignUrl}
                </a>
              )}
            </div>
          )}

          {showInvoiceBox && canFinance && (
            <form onSubmit={(e) => void handleCreateInvoice(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)' }}>
              <div style={{ fontWeight: 700, fontSize: 12.5 }}>Create Banquet Invoice (7% Food / 19% Hall &amp; Drinks)</div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                <div><label className="field-label">Food Net / Guest (7% MwSt)</label><input aria-label="Food net per guest EUR" className="input num" value={foodPerGuest} onChange={(e) => setFoodPerGuest(e.target.value)} /></div>
                <div><label className="field-label">Hall &amp; Drinks Net (19% MwSt)</label><input aria-label="Hall and drinks net EUR" className="input num" value={hallDrinksEur} onChange={(e) => setHallDrinksEur(e.target.value)} /></div>
              </div>
              <div>
                <label className="field-label">Abrechnungsart / Anzahlung</label>
                <select className="select" aria-label="Deposit or final invoice ratio" value={depositMode} onChange={(e) => setDepositMode(e.target.value as '15' | '30' | '100')}>
                  <option value="15">15% Anzahlung (Default)</option>
                  <option value="30">30% Anzahlung</option>
                  <option value="100">{hasPriorDeposit ? `Schlussrechnung (abzgl. ${fmtEur(priorDepositGross)})` : '100% Gesamtrechnung'}</option>
                </select>
              </div>
              <button type="submit" className="btn btn-sm btn-primary"><Receipt size={13} /> Issue GoBD Split-VAT Invoice</button>
            </form>
          )}

          {editing ? (
            <form onSubmit={(e) => void handleSaveEdit(e)} style={{ display: 'flex', flexDirection: 'column', gap: 9, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
              <div className="form-grid-2">
                <div><label className="field-label">Venue</label><select className="select" aria-label="Edit booking venue" value={edVenue} onChange={(e) => { setEdVenue(e.target.value); setEdRoom(data.venues.find((x) => x.venue_name === e.target.value)?.room_name ?? ''); }}>{Array.from(new Set(data.venues.map((v) => v.venue_name))).map((vn) => <option key={vn} value={vn}>{vn}</option>)}</select></div>
                <div><label className="field-label">Room</label><select className="select" aria-label="Edit booking room" value={edRoom} onChange={(e) => setEdRoom(e.target.value)}>{roomsForEdVenue.map((r) => <option key={r.id} value={r.room_name}>{r.room_name}</option>)}</select></div>
              </div>
              <div><label className="field-label">Title</label><input aria-label="Booking title" className="input" required value={edTitle} onChange={(e) => setEdTitle(e.target.value)} /></div>
              <div className="form-grid-3">
                <div><label className="field-label">Contact</label><input aria-label="Booking contact" className="input" value={edContact} onChange={(e) => setEdContact(e.target.value)} /></div>
                <div><label className="field-label">Guests</label><input aria-label="Edit guest count" className="input num" type="number" value={edGuests} onChange={(e) => setEdGuests(e.target.value)} /></div>
                <div>
                  <label className="field-label">State</label>
                  <select className="select" aria-label="Edit booking state" value={edState} onChange={(e) => setEdState(e.target.value)}>
                    <option value="anfrage">Anfrage</option>
                    <option value="option">Option</option>
                    <option value="bestaetigt">Bestätigt</option>
                    <option value="abgeschlossen">Abgeschlossen</option>
                    <option value="storniert">Storniert</option>
                  </select>
                </div>
              </div>
              <div className="form-grid-4">
                <input type="date" aria-label="Edit setup date" className="input num" value={edDate} onChange={(e) => setEdDate(e.target.value)} />
                <input type="time" aria-label="Edit setup time" className="input num" value={edFrom} onChange={(e) => setEdFrom(e.target.value)} title="Setup from" />
                <input type="date" aria-label="Edit teardown date" className="input num" value={edEndDate} min={edDate} onChange={(e) => setEdEndDate(e.target.value)} />
                <input type="time" aria-label="Edit teardown time" className="input num" value={edUntil} onChange={(e) => setEdUntil(e.target.value)} title="Teardown until" />
              </div>
              <div className="form-grid-3">
                <div><label className="field-label">Guests From</label><input type="time" aria-label="Edit guests arrive time" className="input num" value={edEvtStart} onChange={(e) => setEdEvtStart(e.target.value)} /></div>
                <div><label className="field-label">Guests Until</label><input type="time" aria-label="Edit guests depart time" className="input num" value={edEvtEnd} onChange={(e) => setEdEvtEnd(e.target.value)} /></div>
                <div><label className="field-label">Option Expires</label><input type="date" aria-label="Edit option expiry date" className="input num" value={edOptionExp} disabled={edState !== 'option'} onChange={(e) => setEdOptionExp(e.target.value)} /></div>
              </div>
              <textarea className="textarea" rows={2} value={edNotes} onChange={(e) => setEdNotes(e.target.value)} aria-label="BEO notes" placeholder="BEO notes…" />
              <button type="submit" className="btn btn-primary btn-sm"><Save size={13} /> Save Booking (Combinable-Hall Guard Checked)</button>
            </form>
          ) : (
            <>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10, padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Guest / Contact</div><div style={{ fontWeight: 600 }}>{booking.contact_name}</div></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Guests &amp; Type</div><div style={{ fontWeight: 600 }}>{booking.guests}p · {booking.event_type}{booking.seating_style ? ` · ${humanizeEnum(booking.seating_style)}` : ''}</div></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Setup → Teardown (Blocks Hall)</div><div className="num" style={{ fontWeight: 600 }}>{fmtDateTime(booking.occ_from)} → {fmtDateTime(booking.occ_until)}</div></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Guest Event Window</div><div className="num" style={{ fontWeight: 600 }}>{booking.event_start.slice(0, 10) !== booking.event_end.slice(0, 10) ? `${fmtDateTime(booking.event_start)} → ${fmtDateTime(booking.event_end)}` : `${booking.event_start.slice(11, 16)} – ${booking.event_end.slice(11, 16)}`}</div></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Current State</div><span className="badge badge-info">{humanizeEnum(booking.state)}</span></div>
                {booking.option_expires_at && (
                  <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Option Valid Until</div><span className="badge badge-warn num">{booking.option_expires_at}</span></div>
                )}
              </div>
              {booking.notes && <div style={{ padding: 10, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', fontSize: 12.5 }}>{booking.notes}</div>}
              {canEdit && (
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  {booking.state !== 'option' && booking.state !== 'storniert' && booking.state !== 'abgeschlossen' && <button type="button" className="btn btn-sm" onClick={() => void onTransition(booking, 'option')}>Option setzen</button>}
                  {booking.state !== 'bestaetigt' && booking.state !== 'storniert' && booking.state !== 'abgeschlossen' && <button type="button" className="btn btn-sm btn-ok" onClick={() => void onTransition(booking, 'bestaetigt')}><CheckCircle2 size={14} /> Bestätigen</button>}
                  {booking.state === 'bestaetigt' && <button type="button" className="btn btn-sm" onClick={() => void onTransition(booking, 'abgeschlossen')}><CheckCircle2 size={14} /> Abschließen</button>}
                  {booking.state !== 'storniert' && <button type="button" className="btn btn-sm" onClick={() => void onTransition(booking, 'storniert')}><XCircle size={14} /> Stornieren</button>}
                </div>
              )}
            </>
          )}

          <BanquetFunctionDrawerExtras
            data={data}
            booking={booking}
            canEdit={canEdit}
            onUpdateBooking={onUpdateBooking}
            onRefresh={onRefresh}
            onNotify={onNotify}
          />
        </div>
      )}
    </ChatterDrawer>
  );
}

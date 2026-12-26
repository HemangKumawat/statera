import { useMemo, useState } from 'react';
import {
  ArrowRightLeft, Banknote, CalendarCheck2, CreditCard, Flame, Minus, Plus, Users,
} from 'lucide-react';
import type { PosCheckItem, PosTable } from '../../types';
import { fmtEur, postJson } from '../../api';

export interface TseReceiptInfo {
  id?: number;
  receipt_id?: number;
  amount_minor: number;
  method: string;
  tse_serial: string;
  tse_tx_number: number;
  tse_sig_value: string;
  certified_bsi?: boolean;
}

interface Props {
  activeTable: PosTable | undefined;
  floorTables: PosTable[];
  selectedItemIdx: number[];
  soldOutMenuIds?: Set<number>;
  canTakeOrder?: boolean; canCheckout?: boolean; canVoid?: boolean;
  onToggleSplitItem: (idx: number) => void;
  onSelectSplitIndices: (indices: number[]) => void;
  onClearSplit: () => void;
  onSelectTable: (tableId: number) => void;
  onUpdateCheck: (table: PosTable, nextItems: PosCheckItem[], nextGuestCount?: number) => Promise<void>;
  onReceipt: (receipt: TseReceiptInfo) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosCheckPane({
  activeTable, floorTables, selectedItemIdx, soldOutMenuIds,
  canTakeOrder = true, canCheckout = true, canVoid = true,
  onToggleSplitItem,
  onSelectSplitIndices,
  onClearSplit,
  onSelectTable,
  onUpdateCheck,
  onReceipt,
  onRefresh,
  onNotify,
}: Props) {
  const [splitWays, setSplitWays] = useState(1);
  const [tipPct, setTipPct] = useState(0);
  const [voucherCode, setVoucherCode] = useState('');
  const [kdsCourse, setKdsCourse] = useState('Hauptgang');
  const [kdsNote, setKdsNote] = useState('');
  const [transferToId, setTransferToId] = useState<number>(0);
  const [voidIdx, setVoidIdx] = useState<number | null>(null);
  const [voidReason, setVoidReason] = useState('101');
  const [paying, setPaying] = useState(false);

  const changeQty = (idx: number, delta: number) => {
    if (!activeTable) return;
    const target = activeTable.items[idx];
    if (delta > 0 && target && soldOutMenuIds?.has(target.menu_item_id)) {
      onNotify(`${target.name} is 86'd (Sold Out) — kitchen must restore it first`, true);
      return;
    }
    const next = activeTable.items
      .map((i, ix) => (ix === idx ? { ...i, qty: i.qty + delta } : i))
      .filter((i) => i.qty > 0);
    void onUpdateCheck(activeTable, next);
  };

  const adjustGuests = (delta: number) => {
    if (!activeTable) return;
    const minAllowed = activeTable.items.length > 0 ? 1 : 0;
    const nextCount = Math.max(minAllowed, Math.min(20, activeTable.guest_count + delta));
    void onUpdateCheck(activeTable, activeTable.items, nextCount);
  };

  const seatBookedReservation = async () => {
    if (!activeTable?.active_reservation) return;
    try {
      const r = activeTable.active_reservation;
      await postJson(`/api/v2/pos/reservations/${r.id}/seat`, { actual_guests: r.party_size });
      onNotify(`Seated ${r.guest_name} (${r.party_size} guests) at ${activeTable.label}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const cancelReservation = async () => {
    if (!activeTable?.active_reservation) return;
    try {
      await postJson(`/api/v2/pos/reservations/${activeTable.active_reservation.id}/cancel`);
      onNotify(`Booking cancelled · ${activeTable.label} is now Empty`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const seatsPresent = useMemo(() => {
    if (!activeTable) return [] as Array<number | null>;
    const set = new Set<number | null>();
    for (const it of activeTable.items) set.add(it.seat_no ?? null);
    return Array.from(set).sort((a, b) => (a ?? 999) - (b ?? 999));
  }, [activeTable]);

  const selectSeatItems = (seat: number | null) => {
    if (!activeTable) return;
    const indices = activeTable.items
      .map((it, idx) => ((it.seat_no ?? null) === seat ? idx : -1))
      .filter((idx) => idx >= 0);
    onSelectSplitIndices(indices);
  };

  const fireToKitchen = async (hold = false) => {
    if (!activeTable || activeTable.items.length === 0) return;
    try {
      const res = await postJson<{ ticket?: { id: number } }>(`/api/v2/pos/tables/${activeTable.id}/fire-kds`, {
        course: kdsCourse,
        kitchen_note: kdsNote.trim(),
        hold,
      });
      setKdsNote('');
      onNotify(`${hold ? 'Held' : 'Fired'} KDS Ticket #${res.ticket?.id ?? ''} (${kdsCourse}) for ${activeTable.label}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const confirmStornoVoid = async (idx: number) => {
    if (!activeTable) return;
    const labels: Record<string, string> = {
      '101': 'Wrong Guest Order',
      '102': 'Quality Issue',
      '103': 'Kitchen Mistake / Waste',
      '104': 'Guest Changed Mind',
      '105': 'Entry Typo',
    };
    try {
      await postJson(`/api/v2/pos/tables/${activeTable.id}/void-item`, {
        item_index: idx,
        reason_code: voidReason,
        reason_text: labels[voidReason] ?? 'Storno',
      });
      setVoidIdx(null);
      onNotify(`Void #${voidReason} recorded in fiscal audit log`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const transferTable = async () => {
    if (!activeTable || !transferToId || transferToId === activeTable.id) return;
    try {
      await postJson(`/api/v2/pos/tables/${activeTable.id}/transfer`, { to_table_id: transferToId });
      onSelectTable(transferToId);
      setTransferToId(0);
      onClearSplit();
      onNotify('Transferred check to target table');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const isPartialSplit =
    activeTable !== undefined &&
    selectedItemIdx.length > 0 &&
    selectedItemIdx.length < activeTable.items.length;

  const subtotal = useMemo(() => {
    if (!activeTable) return 0;
    if (isPartialSplit) {
      return activeTable.items
        .filter((_, idx) => selectedItemIdx.includes(idx))
        .reduce((s, i) => s + i.unit_minor * i.qty, 0);
    }
    return activeTable.check_total_minor;
  }, [activeTable, isPartialSplit, selectedItemIdx]);

  const tipMinor = Math.round((subtotal * tipPct) / 100);
  const grandTotal = subtotal + tipMinor;

  const checkout = async (method: 'card' | 'cash') => {
    if (!activeTable || paying) return;
    setPaying(true);
    try {
      const endpoint = isPartialSplit
        ? `/api/v2/pos/tables/${activeTable.id}/checkout-items`
        : `/api/v2/pos/tables/${activeTable.id}/checkout`;
      const payload = isPartialSplit
        ? {
            selected_indices: selectedItemIdx,
            method,
            tip_minor: tipMinor,
            voucher_code: voucherCode.trim() || null,
          }
        : {
            method,
            tip_minor: tipMinor,
            voucher_code: voucherCode.trim() || null,
          };
      const res = await postJson<{ receipt: TseReceiptInfo }>(endpoint, payload);
      onReceipt(res.receipt);
      setVoucherCode('');
      setTipPct(0);
      setSplitWays(1);
      onClearSplit();
      const certLabel = res.receipt.certified_bsi ? 'BSI TSE certified' : 'sandbox receipt';
      onNotify(
        isPartialSplit
          ? `Settled selected person/items on ${activeTable.label} · remaining items stayed open`
          : `Table ${activeTable.label} paid (${method.toUpperCase()}) & marked EMPTY · ${certLabel}`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setPaying(false);
    }
  };

  return (
    <div className="card" style={{ position: 'sticky', top: 72 }}>
      <div className="card-head">
        <div>
          <h3 className="card-title">{activeTable ? `${activeTable.label} · ${activeTable.floor_name}` : 'Select a table'}</h3>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{activeTable?.venue_name}</div>
        </div>
        {activeTable && (
          <span
            className={`badge ${
              activeTable.status === 'occupied'
                ? 'badge-brand'
                : activeTable.status === 'reserved'
                  ? 'badge-warn'
                  : 'badge-ok'
            }`}
          >
            {activeTable.status === 'occupied'
              ? `Seated (${activeTable.guest_count})`
              : activeTable.status === 'reserved'
                ? 'Booked'
                : 'Empty'}
          </span>
        )}
      </div>

      <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        {/* Booked reservation banner with 1-tap Seat Check-In */}
        {activeTable?.active_reservation && activeTable.active_reservation.status === 'booked' && (
          <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--warn)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5, fontWeight: 700 }}>
              <CalendarCheck2 size={14} style={{ color: 'var(--warn)' }} />
              <span>
                Booked: {activeTable.active_reservation.guest_name} ({activeTable.active_reservation.party_size}p · {activeTable.active_reservation.start_time}–{activeTable.active_reservation.end_time})
              </span>
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <button type="button" className="btn btn-sm btn-primary" style={{ flex: 1 }} onClick={() => void seatBookedReservation()}>
                Seat Guests ({activeTable.active_reservation.party_size})
              </button>
              <button type="button" className="btn btn-sm" onClick={() => void cancelReservation()}>
                Release
              </button>
            </div>
          </div>
        )}

        {/* Live Seated Guests Stepper */}
        {activeTable && (
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5, fontWeight: 600 }}>
              <Users size={14} style={{ color: 'var(--brand)' }} />
              <span>Guests at table</span>
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              {canTakeOrder && (
                <button type="button" className="btn btn-sm btn-icon" aria-label="Decrease guest count" disabled={activeTable.guest_count <= (activeTable.items.length > 0 ? 1 : 0)} onClick={() => adjustGuests(-1)}>
                  <Minus size={12} />
                </button>
              )}
              <strong className="num" style={{ minWidth: 22, textAlign: 'center' }}>{activeTable.guest_count}</strong>
              {canTakeOrder && (
                <button type="button" className="btn btn-sm btn-icon" aria-label="Increase guest count" onClick={() => adjustGuests(1)}>
                  <Plus size={12} />
                </button>
              )}
            </div>
          </div>
        )}

        {activeTable && activeTable.items.length === 0 && (
          <div style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: '14px 0', fontSize: 13 }}>
            {activeTable.guest_count > 0
              ? `Seated (${activeTable.guest_count} guests). Pick a person (P1 to P${activeTable.guest_count}) on the left and tap dishes.`
              : 'Set guests above or tap a dish on the left to seat this table.'}
          </div>
        )}

        {activeTable && activeTable.items.length > 0 && seatsPresent.length > 1 && (
          <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexWrap: 'wrap' }}>
            <span style={{ fontSize: 11.5, color: 'var(--ink-muted)', fontWeight: 600, marginInlineEnd: 2 }}>Split by person:</span>
            <button type="button" aria-pressed={selectedItemIdx.length === 0} className={`btn btn-sm ${selectedItemIdx.length === 0 ? 'btn-primary' : ''}`} onClick={onClearSplit}>
              All
            </button>
            {seatsPresent.map((s) => (
              <button key={String(s)} type="button" className="btn btn-sm" onClick={() => selectSeatItems(s)}>
                {s ? `P${s}` : 'Shared'}
              </button>
            ))}
          </div>
        )}

        {activeTable?.items.map((line, idx) => (
          <div
            key={`${line.menu_item_id}-${line.seat_no ?? 's'}-${idx}`}
            style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, paddingBottom: 8, borderBottom: '1px solid var(--border)' }}
          >
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0, cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={selectedItemIdx.includes(idx)}
                onChange={() => onToggleSplitItem(idx)}
              />
              <div style={{ minWidth: 0 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <span className={`badge ${line.seat_no ? 'badge-info' : 'badge-neutral'}`} style={{ fontSize: 10.5, padding: '1px 6px' }}>
                    {line.seat_no ? `P${line.seat_no}` : 'Shared'}
                  </span>
                  <span style={{ fontWeight: 600, fontSize: 13 }}>{line.name}</span>
                </div>
                <div className="num" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  {fmtEur(line.unit_minor)} × {line.qty} · {(line.vat_bps / 100).toFixed(0)}%
                </div>
              </div>
            </label>
            <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
              {canTakeOrder && (
                <>
                  <button type="button" className="btn btn-sm btn-icon" aria-label={`Decrease quantity for ${line.name}`} onClick={() => changeQty(idx, -1)}>
                    <Minus size={12} />
                  </button>
                  <span className="num" style={{ minWidth: 16, textAlign: 'center', fontWeight: 700 }}>{line.qty}</span>
                  <button type="button" className="btn btn-sm btn-icon" aria-label={`Increase quantity for ${line.name}`} onClick={() => changeQty(idx, 1)}>
                    <Plus size={12} />
                  </button>
                </>
              )}
              <strong className="num" style={{ minWidth: 56, textAlign: 'end', fontSize: 12.5 }}>
                {fmtEur(line.unit_minor * line.qty)}
              </strong>
              {canVoid && (
                <button
                  type="button"
                  className="btn btn-sm"
                  style={{ padding: '2px 6px', fontSize: 10.5, color: 'var(--danger)' }}
                  title="GoBD Audited Storno Void"
                  onClick={() => setVoidIdx(voidIdx === idx ? null : idx)}
                >
                  Storno
                </button>
              )}
            </div>
          </div>
        ))}

        {voidIdx !== null && activeTable?.items[voidIdx] && (
          <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--danger)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ fontSize: 12, fontWeight: 700, color: 'var(--danger)' }}>
              Cancel / Void Item: {activeTable.items[voidIdx].name}
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <select className="select" aria-label="Storno void reason code" value={voidReason} onChange={(e) => setVoidReason(e.target.value)}>
                <option value="101">101: Wrong Guest Order</option>
                <option value="102">102: Quality Issue</option>
                <option value="103">103: Kitchen Mistake / Waste</option>
                <option value="104">104: Guest Changed Mind</option>
                <option value="105">105: Entry Typo</option>
              </select>
              <button type="button" className="btn btn-sm btn-primary" onClick={() => void confirmStornoVoid(voidIdx)}>
                Log Storno
              </button>
            </div>
          </div>
        )}

        {canTakeOrder && activeTable && activeTable.items.length > 0 && (
          <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', gap: 6 }}>
              <select className="select" aria-label="Kitchen display course" style={{ width: 120 }} value={kdsCourse} onChange={(e) => setKdsCourse(e.target.value)}>
                <option value="Vorspeise">Vorspeise</option>
                <option value="Hauptgang">Hauptgang</option>
                <option value="Dessert">Dessert</option>
                <option value="Bar">Bar</option>
              </select>
              <input
                className="input"
                aria-label="Kitchen note (e.g. ohne Nüsse)" placeholder="Kitchen note (e.g. ohne Nüsse)"
                value={kdsNote}
                onChange={(e) => setKdsNote(e.target.value)}
              />
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr auto', gap: 6 }}>
              <button type="button" className="btn btn-sm btn-primary" onClick={() => void fireToKitchen(false)}>
                <Flame size={13} /> Fire Course to KDS
              </button>
              <button type="button" className="btn btn-sm" onClick={() => void fireToKitchen(true)} title="Hold mains on KDS until starters finish">
                Hold Course
              </button>
            </div>

            <div style={{ display: 'flex', gap: 6, marginTop: 2 }}>
              <select className="select" aria-label="Destination table for transfer or merge" value={transferToId} onChange={(e) => setTransferToId(Number(e.target.value))}>
                <option value={0}>Transfer / Merge to Table...</option>
                {floorTables.filter((t) => t.id !== activeTable.id).map((t) => (
                  <option key={t.id} value={t.id}>{t.label} ({t.items.length > 0 ? 'Merge' : 'Move'})</option>
                ))}
              </select>
              <button type="button" className="btn btn-sm" disabled={!transferToId} onClick={() => void transferTable()}>
                <ArrowRightLeft size={13} /> Move
              </button>
            </div>
          </div>
        )}

        {canCheckout ? (
          <>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Tip</span>
                <div style={{ display: 'flex', gap: 4 }}>
                  {[0, 5, 10, 15].map((p) => (
                    <button key={p} type="button" aria-pressed={tipPct === p} className={`btn btn-sm ${tipPct === p ? 'btn-primary' : ''}`} onClick={() => setTipPct(p)}>{p}%</button>
                  ))}
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Equal split</span>
                <div style={{ display: 'flex', gap: 4 }}>
                  {[1, 2, 3, 4].map((w) => (
                    <button key={w} type="button" aria-pressed={splitWays === w} className={`btn btn-sm ${splitWays === w ? 'btn-primary' : ''}`} onClick={() => setSplitWays(w)}>÷{w}</button>
                  ))}
                </div>
              </div>
              <input className="input mono" aria-label="Gift Voucher Code" placeholder={`Gift Voucher Code (e.g. GIFT-${new Date().getFullYear()}-100)`} value={voucherCode} onChange={(e) => setVoucherCode(e.target.value)} />
            </div>

            <div style={{ padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12.5, color: 'var(--ink-muted)' }}>
                <span>{isPartialSplit ? `Selected (${selectedItemIdx.length} items)` : 'Subtotal'} + Tip ({tipPct}%)</span>
                <span className="num">{fmtEur(subtotal)} + {fmtEur(tipMinor)}</span>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 18, fontWeight: 800, marginTop: 4 }}>
                <span>{isPartialSplit ? 'Partial Pay' : 'Total'}</span>
                <span className="num">{fmtEur(grandTotal)}</span>
              </div>
              {splitWays > 1 && (
                <div style={{ fontSize: 12, color: 'var(--brand)', fontWeight: 600, marginTop: 2 }}>
                  Per guest (÷{splitWays}): {fmtEur(Math.ceil(grandTotal / splitWays))}
                </div>
              )}
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <button type="button" className="btn btn-primary btn-lg" disabled={paying || !activeTable || subtotal === 0} onClick={() => void checkout('card')}>
                <CreditCard size={16} /> {paying ? 'Settling…' : isPartialSplit ? 'Split Card' : 'Pay Card'}
              </button>
              <button type="button" className="btn btn-ok btn-lg" disabled={paying || !activeTable || subtotal === 0} onClick={() => void checkout('cash')}>
                <Banknote size={16} /> {paying ? 'Settling…' : isPartialSplit ? 'Split Cash' : 'Pay Cash'}
              </button>
            </div>
            {!isPartialSplit && subtotal > 0 && (
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', textAlign: 'center' }}>
                Full payment automatically marks {activeTable?.label} empty &amp; open on /book.
              </div>
            )}
          </>
        ) : (
          <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px dashed var(--border-strong)', fontSize: 12, color: 'var(--ink-muted)', textAlign: 'center' }}>
            <strong style={{ color: 'var(--ink)', display: 'block', marginBottom: 4 }}>
              Table Total: {fmtEur(subtotal)}
            </strong>
            Checkout, cash drawer &amp; voids are restricted to Waiter POS and Manager roles.
          </div>
        )}
      </div>
    </div>
  );
}

import { useMemo, useState } from 'react';
import {
  ArrowRightLeft, CalendarCheck2, Flame, Minus, Plus, Users,
} from 'lucide-react';
import type { PosCheckItem, PosTable } from '../../types';
import { fmtEur, postJson } from '../../api';
import { PosCheckoutPanel, type TseReceiptInfo } from './PosCheckoutPanel';

export type { TseReceiptInfo };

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
  const [kdsCourse, setKdsCourse] = useState('Hauptgang');
  const [kdsNote, setKdsNote] = useState('');
  const [transferToId, setTransferToId] = useState<number>(0);
  const [voidIdx, setVoidIdx] = useState<number | null>(null);
  const [voidReason, setVoidReason] = useState('101');

  const changeQty = (idx: number, delta: number) => {
    if (!activeTable) return;
    const target = activeTable.items[idx];
    if (delta > 0 && target && soldOutMenuIds?.has(target.menu_item_id)) {
      onNotify(`${target.name} is 86'd (Sold Out): kitchen must restore it first`, true);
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

        <PosCheckoutPanel
          activeTable={activeTable}
          selectedItemIdx={selectedItemIdx}
          canCheckout={canCheckout}
          onClearSplit={onClearSplit}
          onReceipt={onReceipt}
          onRefresh={onRefresh}
          onNotify={onNotify}
        />
      </div>
    </div>
  );
}

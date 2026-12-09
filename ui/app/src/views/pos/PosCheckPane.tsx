import { useMemo, useState } from 'react';
import {
  ArrowRightLeft,
  Banknote,
  CreditCard,
  Flame,
  Minus,
  Plus,
} from 'lucide-react';
import type { PosCheckItem, PosTable } from '../../types';
import { fmtEur, postJson } from '../../api';

export interface TseReceiptInfo {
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
  onToggleSplitItem: (idx: number) => void;
  onClearSplit: () => void;
  onSelectTable: (tableId: number) => void;
  onUpdateCheck: (table: PosTable, nextItems: PosCheckItem[]) => Promise<void>;
  onReceipt: (receipt: TseReceiptInfo) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosCheckPane({
  activeTable,
  floorTables,
  selectedItemIdx,
  onToggleSplitItem,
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

  const changeQty = (menuItemId: number, delta: number) => {
    if (!activeTable) return;
    const next = activeTable.items
      .map((i) => (i.menu_item_id === menuItemId ? { ...i, qty: i.qty + delta } : i))
      .filter((i) => i.qty > 0);
    void onUpdateCheck(activeTable, next);
  };

  const fireToKitchen = async () => {
    if (!activeTable || activeTable.items.length === 0) return;
    try {
      const res = await postJson<{ ticket?: { id: number } }>(`/api/v2/pos/tables/${activeTable.id}/fire-kds`, {
        course: kdsCourse,
        kitchen_note: kdsNote.trim(),
      });
      setKdsNote('');
      onNotify(`Fired KDS Ticket #${res.ticket?.id ?? ''} (${kdsCourse}) for ${activeTable.label}`);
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
    if (!activeTable) return;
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
          ? `Settled selected items on ${activeTable.label} · remaining items stayed open`
          : `Table ${activeTable.label} settled (${method.toUpperCase()}) · ${certLabel}`
      );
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
          <span className={`badge ${activeTable.items.length > 0 ? 'badge-brand' : 'badge-ok'}`}>
            {activeTable.items.length > 0 ? 'Open Check' : 'Free'}
          </span>
        )}
      </div>

      <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        {activeTable && activeTable.items.length === 0 && (
          <div style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: '20px 0', fontSize: 13 }}>
            Tap any dish or drink on the left to open this table&rsquo;s check.
          </div>
        )}

        {activeTable && activeTable.items.length > 0 && (
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
            Tip: tick checkboxes below to split-pay individual items separately.
          </div>
        )}

        {activeTable?.items.map((line, idx) => (
          <div
            key={`${line.menu_item_id}-${idx}`}
            style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, paddingBottom: 8, borderBottom: '1px solid var(--border)' }}
          >
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0, cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={selectedItemIdx.includes(idx)}
                onChange={() => onToggleSplitItem(idx)}
              />
              <div style={{ minWidth: 0 }}>
                <div style={{ fontWeight: 600, fontSize: 13 }}>{line.name}</div>
                <div className="num" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  {fmtEur(line.unit_minor)} × {line.qty} · {(line.vat_bps / 100).toFixed(0)}%
                </div>
              </div>
            </label>
            <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
              <button className="btn btn-sm btn-icon" onClick={() => changeQty(line.menu_item_id, -1)}>
                <Minus size={12} />
              </button>
              <span className="num" style={{ minWidth: 16, textAlign: 'center', fontWeight: 700 }}>{line.qty}</span>
              <button className="btn btn-sm btn-icon" onClick={() => changeQty(line.menu_item_id, 1)}>
                <Plus size={12} />
              </button>
              <strong className="num" style={{ minWidth: 60, textAlign: 'right', fontSize: 12.5 }}>
                {fmtEur(line.unit_minor * line.qty)}
              </strong>
            </div>
          </div>
        ))}

        {activeTable && activeTable.items.length > 0 && (
          <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', gap: 6 }}>
              <select className="select" style={{ width: 120 }} value={kdsCourse} onChange={(e) => setKdsCourse(e.target.value)}>
                <option value="Vorspeise">Vorspeise</option>
                <option value="Hauptgang">Hauptgang</option>
                <option value="Dessert">Dessert</option>
                <option value="Bar">Bar</option>
              </select>
              <input
                className="input"
                placeholder="Kitchen note (e.g. ohne Nüsse)"
                value={kdsNote}
                onChange={(e) => setKdsNote(e.target.value)}
              />
            </div>
            <button className="btn btn-sm btn-primary" onClick={() => void fireToKitchen()}>
              <Flame size={13} /> Fire Course to Kitchen Display (KDS)
            </button>

            <div style={{ display: 'flex', gap: 6, marginTop: 2 }}>
              <select
                className="select"
                value={transferToId}
                onChange={(e) => setTransferToId(Number(e.target.value))}
              >
                <option value={0}>Transfer / Merge to Table...</option>
                {floorTables
                  .filter((t) => t.id !== activeTable.id)
                  .map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.label} ({t.items.length > 0 ? 'Merge' : 'Move'})
                    </option>
                  ))}
              </select>
              <button className="btn btn-sm" disabled={!transferToId} onClick={() => void transferTable()}>
                <ArrowRightLeft size={13} /> Move
              </button>
            </div>
          </div>
        )}

        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span style={{ fontSize: 12.5, fontWeight: 600 }}>Tip</span>
            <div style={{ display: 'flex', gap: 4 }}>
              {[0, 5, 10, 15].map((p) => (
                <button key={p} className={`btn btn-sm ${tipPct === p ? 'btn-primary' : ''}`} onClick={() => setTipPct(p)}>
                  {p}%
                </button>
              ))}
            </div>
          </div>

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span style={{ fontSize: 12.5, fontWeight: 600 }}>Equal split</span>
            <div style={{ display: 'flex', gap: 4 }}>
              {[1, 2, 3, 4].map((w) => (
                <button key={w} className={`btn btn-sm ${splitWays === w ? 'btn-primary' : ''}`} onClick={() => setSplitWays(w)}>
                  ÷{w}
                </button>
              ))}
            </div>
          </div>

          <input
            className="input mono"
            placeholder="Gift Voucher Code (e.g. GIFT-2026-100)"
            value={voucherCode}
            onChange={(e) => setVoucherCode(e.target.value)}
          />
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
          <button
            className="btn btn-primary btn-lg"
            disabled={!activeTable || subtotal === 0}
            onClick={() => void checkout('card')}
          >
            <CreditCard size={16} /> {isPartialSplit ? 'Split Card' : 'Pay Card'}
          </button>
          <button
            className="btn btn-ok btn-lg"
            disabled={!activeTable || subtotal === 0}
            onClick={() => void checkout('cash')}
          >
            <Banknote size={16} /> {isPartialSplit ? 'Split Cash' : 'Pay Cash'}
          </button>
        </div>
      </div>
    </div>
  );
}

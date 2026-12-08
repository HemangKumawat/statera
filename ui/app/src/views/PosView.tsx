import { useMemo, useState } from 'react';
import {
  ArrowRightLeft,
  Award,
  Banknote,
  ChefHat,
  CheckCircle2,
  CreditCard,
  Flame,
  Gift,
  Minus,
  Plus,
  Receipt,
  ShieldCheck,
  Users,
  UtensilsCrossed,
} from 'lucide-react';
import type { BootstrapPayload, MenuItem, PosCheckItem, PosTable } from '../types';
import { fmtEur, parseEurToMinor, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosView({ data, selectedVenue, onRefresh, onNotify }: Props) {
  const [subTab, setSubTab] = useState<'floor' | 'kds' | 'sessions' | 'vouchers'>('floor');
  const floors = useMemo(() => {
    const tables =
      selectedVenue === 'ALL'
        ? data.pos_tables
        : data.pos_tables.filter((t) => t.venue_name === selectedVenue);
    return Array.from(new Set(tables.map((t) => `${t.venue_name} · ${t.floor_name}`)));
  }, [data.pos_tables, selectedVenue]);

  const [selectedFloor, setSelectedFloor] = useState<string>(floors[0] ?? '');
  const activeFloor = floors.includes(selectedFloor) ? selectedFloor : (floors[0] ?? '');

  const floorTables = useMemo(
    () => data.pos_tables.filter((t) => `${t.venue_name} · ${t.floor_name}` === activeFloor),
    [data.pos_tables, activeFloor]
  );

  const [selectedTableId, setSelectedTableId] = useState<number>(floorTables[0]?.id ?? data.pos_tables[0]?.id ?? 0);
  const activeTable: PosTable | undefined =
    floorTables.find((t) => t.id === selectedTableId) ?? floorTables[0];

  const [selectedItemIdx, setSelectedItemIdx] = useState<number[]>([]);
  const [splitWays, setSplitWays] = useState(1);
  const [tipPct, setTipPct] = useState(0);
  const [voucherCode, setVoucherCode] = useState('');
  const [catFilter, setCatFilter] = useState('ALL');
  const [kdsCourse, setKdsCourse] = useState('Hauptgang');
  const [kdsNote, setKdsNote] = useState('');
  const [transferToId, setTransferToId] = useState<number>(0);
  const [showAddMenu, setShowAddMenu] = useState(false);

  const [mVenue, setMVenue] = useState('Tegeler Seeterrassen');
  const [mCat, setMCat] = useState('Hauptgang');
  const [mName, setMName] = useState('');
  const [mPrice, setMPrice] = useState('24.90');
  const [mDining, setMDining] = useState<'dine_in' | 'takeaway'>('dine_in');

  const [tseReceipt, setTseReceipt] = useState<{
    amount_minor: number;
    method: string;
    tse_serial: string;
    tse_tx_number: number;
    tse_sig_value: string;
  } | null>(null);

  const [vCode, setVCode] = useState(`SODHI-${Math.floor(100 + Math.random() * 899)}`);
  const [vRecipient, setVRecipient] = useState('');
  const [vEur, setVEur] = useState('100.00');

  const menuCategories = useMemo(
    () => ['ALL', ...Array.from(new Set(data.menu_items.map((m) => m.category)))],
    [data.menu_items]
  );
  const visibleMenu = data.menu_items.filter((m) => catFilter === 'ALL' || m.category === catFilter);

  const updateCheck = async (table: PosTable, nextItems: PosCheckItem[]) => {
    try {
      await postJson(`/api/v2/pos/tables/${table.id}/check`, {
        guest_count: table.guest_count || Math.min(4, table.seats),
        note: table.check_note,
        items: nextItems,
      });
      setSelectedItemIdx([]);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const addItemToTable = (item: MenuItem) => {
    if (!activeTable) return;
    const existing = activeTable.items.find((i) => i.menu_item_id === item.id);
    const next = existing
      ? activeTable.items.map((i) => (i.menu_item_id === item.id ? { ...i, qty: i.qty + 1 } : i))
      : [
          ...activeTable.items,
          {
            menu_item_id: item.id,
            name: item.name,
            qty: 1,
            unit_minor: item.price_minor,
            vat_bps: item.vat_bps,
            course: item.category,
          },
        ];
    void updateCheck(activeTable, next);
  };

  const changeQty = (menuItemId: number, delta: number) => {
    if (!activeTable) return;
    const next = activeTable.items
      .map((i) => (i.menu_item_id === menuItemId ? { ...i, qty: i.qty + delta } : i))
      .filter((i) => i.qty > 0);
    void updateCheck(activeTable, next);
  };

  const toggleSplitItem = (idx: number) => {
    setSelectedItemIdx((cur) => (cur.includes(idx) ? cur.filter((x) => x !== idx) : [...cur, idx]));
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
      setSelectedTableId(transferToId);
      setTransferToId(0);
      setSelectedItemIdx([]);
      onNotify(`Transferred check to target table`);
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
      const res = await postJson<{
        receipt: {
          amount_minor: number;
          method: string;
          tse_serial: string;
          tse_tx_number: number;
          tse_sig_value: string;
        };
      }>(endpoint, payload);
      setTseReceipt(res.receipt);
      setVoucherCode('');
      setTipPct(0);
      setSplitWays(1);
      setSelectedItemIdx([]);
      onNotify(
        isPartialSplit
          ? `Settled selected items on ${activeTable.label} · remaining items stayed open`
          : `Table ${activeTable.label} settled (${method.toUpperCase()}) · BSI TSE signed`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const issueVoucher = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/vouchers/issue', {
        code: vCode.trim().toUpperCase(),
        recipient_name: vRecipient.trim(),
        amount_minor: parseEurToMinor(vEur),
      });
      setVRecipient('');
      setVCode(`SODHI-${Math.floor(100 + Math.random() * 899)}`);
      onNotify('Gift voucher issued & booked to SKR03 1718 deferred liability');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleAddMenu = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/menu', {
        venue_name: mVenue,
        category: mCat.trim(),
        name: mName.trim(),
        price_minor: parseEurToMinor(mPrice),
        dining_mode: mDining,
      });
      setMName('');
      setShowAddMenu(false);
      onNotify(`Added menu item '${mName.trim()}'`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const openKdsCount = (data.kitchen_tickets ?? []).filter((k) => k.status !== 'served').length;

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div className="tabs" style={{ marginBottom: 0, borderBottom: 0 }}>
          <button className={`tab-btn ${subTab === 'floor' ? 'active' : ''}`} onClick={() => setSubTab('floor')}>
            <UtensilsCrossed size={14} /> Floor Plan &amp; Order Pad
          </button>
          <button className={`tab-btn ${subTab === 'kds' ? 'active' : ''}`} onClick={() => setSubTab('kds')}>
            <ChefHat size={14} /> Kitchen Display (KDS · {openKdsCount})
          </button>
          <button className={`tab-btn ${subTab === 'sessions' ? 'active' : ''}`} onClick={() => setSubTab('sessions')}>
            <Receipt size={14} /> Z-Reports ({data.pos_sessions.length})
          </button>
          <button className={`tab-btn ${subTab === 'vouchers' ? 'active' : ''}`} onClick={() => setSubTab('vouchers')}>
            <Gift size={14} /> Vouchers &amp; Loyalty ({data.gift_vouchers.length})
          </button>
        </div>
        <button className="btn btn-sm" onClick={() => setShowAddMenu(true)}>
          <Plus size={13} /> Add Menu Dish
        </button>
      </div>

      <div style={{ borderTop: '1px solid var(--border)', paddingTop: 18 }}>
        {subTab === 'floor' && (
          <div className="pos-layout">
            <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
              <div className="card card-pad">
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                    {floors.map((fl) => (
                      <button
                        key={fl}
                        className={`btn btn-sm ${activeFloor === fl ? 'btn-primary' : ''}`}
                        onClick={() => setSelectedFloor(fl)}
                      >
                        {fl}
                      </button>
                    ))}
                  </div>
                  <span className="badge badge-ok">
                    <ShieldCheck size={12} /> KassenSichV BSI TSE Live
                  </span>
                </div>

                <div className="floor-canvas">
                  {floorTables.map((t) => {
                    const occ = t.items.length > 0 || t.status === 'occupied';
                    const sel = activeTable?.id === t.id;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        className={`floor-table ${t.shape === 'round' ? 'round' : ''} ${occ ? 'occupied' : ''} ${sel ? 'selected' : ''}`}
                        style={{ left: `${t.x_pct}%`, top: `${t.y_pct}%` }}
                        onClick={() => {
                          setSelectedTableId(t.id);
                          setSelectedItemIdx([]);
                        }}
                      >
                        <div style={{ fontWeight: 800, fontSize: 13 }}>{t.label}</div>
                        <div style={{ fontSize: 11, color: 'var(--ink-muted)', display: 'flex', alignItems: 'center', gap: 4, marginTop: 2 }}>
                          <Users size={11} /> {t.seats} seats
                        </div>
                        {t.check_total_minor > 0 && (
                          <div className="num" style={{ fontWeight: 700, fontSize: 12.5, color: 'var(--brand)', marginTop: 4 }}>
                            {fmtEur(t.check_total_minor)}
                          </div>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="card card-pad">
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
                  <h3 className="card-title">Tap Menu to Add to {activeTable?.label ?? 'Table'}</h3>
                  <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                    {menuCategories.map((c) => (
                      <button
                        key={c}
                        className={`btn btn-sm ${catFilter === c ? 'btn-primary' : ''}`}
                        onClick={() => setCatFilter(c)}
                      >
                        {c}
                      </button>
                    ))}
                  </div>
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(175px, 1fr))', gap: 10 }}>
                  {visibleMenu.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      className="btn"
                      style={{
                        height: 'auto',
                        flexDirection: 'column',
                        alignItems: 'flex-start',
                        padding: '10px 12px',
                        textAlign: 'left',
                      }}
                      onClick={() => addItemToTable(item)}
                    >
                      <div style={{ fontWeight: 700, fontSize: 13 }}>{item.name}</div>
                      <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%', marginTop: 6, alignItems: 'center' }}>
                        <strong className="num">{fmtEur(item.price_minor)}</strong>
                        <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>
                          {(item.vat_bps / 100).toFixed(0)}% MwSt
                        </span>
                      </div>
                    </button>
                  ))}
                </div>
              </div>
            </div>

            {/* Right: Table Check + Fire to KDS + Transfer + Per-Item Split Bill */}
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
                        onChange={() => toggleSplitItem(idx)}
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

                {/* Fire Course to Kitchen (KDS) & Table Transfer */}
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
                    placeholder="Gift Voucher Code (e.g. SODHI-SEE-150)"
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
          </div>
        )}

        {/* Kitchen Display System (KDS) Live Board */}
        {subTab === 'kds' && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(260px, 1fr))', gap: 14 }}>
            {[
              { status: 'new', label: 'New Tickets', badge: 'badge-brand', next: 'cooking', nextLabel: 'Start Cooking' },
              { status: 'cooking', label: 'On the Pass / Cooking', badge: 'badge-warn', next: 'ready', nextLabel: 'Mark Ready' },
              { status: 'ready', label: 'Ready for Runner', badge: 'badge-ok', next: 'served', nextLabel: 'Served' },
              { status: 'served', label: 'Served History', badge: 'badge-neutral', next: '', nextLabel: '' },
            ].map((col) => {
              const tickets = (data.kitchen_tickets ?? []).filter((t) => t.status === col.status);
              return (
                <div key={col.status} className="card" style={{ display: 'flex', flexDirection: 'column' }}>
                  <div className="card-head">
                    <span style={{ fontWeight: 700, fontSize: 13.5 }}>{col.label}</span>
                    <span className={`badge ${col.badge}`}>{tickets.length}</span>
                  </div>
                  <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                    {tickets.map((tk) => {
                      let items: PosCheckItem[] = [];
                      try {
                        items = JSON.parse(tk.items_json) as PosCheckItem[];
                      } catch {
                        items = [];
                      }
                      return (
                        <div key={tk.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                            <strong style={{ fontSize: 14 }}>{tk.table_label} · {tk.course}</strong>
                            <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>#{tk.id}</span>
                          </div>
                          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginBottom: 8 }}>{tk.venue_name}</div>
                          <ul style={{ margin: '0 0 8px', paddingLeft: 16, fontSize: 13 }}>
                            {items.map((it, i) => (
                              <li key={i}><strong>{it.qty}×</strong> {it.name}</li>
                            ))}
                          </ul>
                          {tk.notes && (
                            <div style={{ fontSize: 12, color: 'var(--warn)', fontWeight: 600, marginBottom: 8 }}>
                              Note: {tk.notes}
                            </div>
                          )}
                          {col.next && (
                            <button
                              className="btn btn-sm btn-primary"
                              style={{ width: '100%' }}
                              onClick={async () => {
                                try {
                                  await postJson(`/api/v2/pos/kds/${tk.id}/status`, { status: col.next });
                                  onNotify(`Ticket #${tk.id} → ${col.next}`);
                                  await onRefresh();
                                } catch (err) {
                                  onNotify(String(err), true);
                                }
                              }}
                            >
                              <CheckCircle2 size={13} /> {col.nextLabel}
                            </button>
                          )}
                        </div>
                      );
                    })}
                    {tickets.length === 0 && (
                      <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', textAlign: 'center', padding: 18 }}>
                        No tickets in {col.label.toLowerCase()}
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}

        {subTab === 'sessions' && (
          <div className="card">
            <div className="card-head">
              <h3 className="card-title">Cash Register Sessions (KassenSichV Z-Reports)</h3>
              <button
                className="btn btn-primary btn-sm"
                onClick={async () => {
                  try {
                    await postJson('/api/v2/pos/sessions/open', { opening_cash_minor: 25000 });
                    onNotify('New cash register session opened (€250.00 float)');
                    await onRefresh();
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                <Plus size={14} /> Open Register (€250 Float)
              </button>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Session</th>
                    <th>State</th>
                    <th>Opening Float</th>
                    <th>Cash Sales</th>
                    <th>Card Sales</th>
                    <th>Action</th>
                  </tr>
                </thead>
                <tbody>
                  {data.pos_sessions.map((s) => (
                    <tr key={s.id}>
                      <td className="mono" style={{ fontWeight: 700 }}>POS-{s.id}</td>
                      <td><span className={`badge ${s.state === 'opened' ? 'badge-ok' : 'badge-neutral'}`}>{s.state}</span></td>
                      <td className="num">{fmtEur(s.opening_cash_minor)}</td>
                      <td className="num">{fmtEur(s.cash_sales_minor)}</td>
                      <td className="num">{fmtEur(s.card_sales_minor)}</td>
                      <td>
                        {s.state === 'opened' && (
                          <button
                            className="btn btn-sm"
                            onClick={async () => {
                              try {
                                await postJson(`/api/v2/pos/sessions/${s.id}/close`);
                                onNotify(`POS-${s.id} closed & Z-Report posted to GL`);
                                await onRefresh();
                              } catch (err) {
                                onNotify(String(err), true);
                              }
                            }}
                          >
                            Close &amp; Post Z-Report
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

        {subTab === 'vouchers' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div className="kpi-grid">
              <div className="card card-pad col-4">
                <h3 className="card-title" style={{ marginBottom: 12 }}>Issue Gift Voucher (SKR03 1718)</h3>
                <form onSubmit={issueVoucher} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  <div>
                    <label className="field-label">Voucher code</label>
                    <input className="input mono" required value={vCode} onChange={(e) => setVCode(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Recipient name</label>
                    <input className="input" required placeholder="Guest name" value={vRecipient} onChange={(e) => setVRecipient(e.target.value)} />
                  </div>
                  <div>
                    <label className="field-label">Amount (EUR)</label>
                    <input className="input num" required value={vEur} onChange={(e) => setVEur(e.target.value)} />
                  </div>
                  <button type="submit" className="btn btn-primary">
                    <Gift size={14} /> Issue &amp; Post Liability
                  </button>
                </form>
              </div>
              <div className="card col-8">
                <div className="card-head">
                  <h3 className="card-title">Active Gift Vouchers (Zero SaaS Fee)</h3>
                </div>
                <div className="table-wrap">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>Code</th>
                        <th>Recipient</th>
                        <th>Initial</th>
                        <th>Remaining Balance</th>
                      </tr>
                    </thead>
                    <tbody>
                      {data.gift_vouchers.map((v) => (
                        <tr key={v.id}>
                          <td className="mono" style={{ fontWeight: 700 }}>{v.code}</td>
                          <td>{v.recipient_name}</td>
                          <td className="num">{fmtEur(v.initial_minor)}</td>
                          <td className="num" style={{ fontWeight: 700, color: v.balance_minor > 0 ? 'var(--ok)' : 'var(--ink-muted)' }}>
                            {fmtEur(v.balance_minor)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </div>

            {/* Guest Loyalty Stamp Wallet */}
            <div className="card">
              <div className="card-head">
                <h3 className="card-title">Guest Loyalty Stamp Wallet (Monotonic Non-Negative Points)</h3>
              </div>
              <div className="table-wrap">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Guest</th>
                      <th>Stamps</th>
                      <th>Points</th>
                      <th>Action</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(data.loyalty_accounts ?? []).map((acc) => {
                      const c = data.contacts.find((x) => x.id === acc.contact_id);
                      return (
                        <tr key={acc.contact_id}>
                          <td style={{ fontWeight: 700 }}>{c?.name ?? `Contact #${acc.contact_id}`}</td>
                          <td><span className="badge badge-warn"><Award size={11} /> {acc.stamps} stamps</span></td>
                          <td className="num" style={{ fontWeight: 700 }}>{acc.points} pts</td>
                          <td>
                            <button
                              className="btn btn-sm"
                              onClick={async () => {
                                try {
                                  await postJson('/api/v2/loyalty/award', { contact_id: acc.contact_id, stamps: 1, points: 50 });
                                  onNotify(`+1 stamp awarded`);
                                  await onRefresh();
                                } catch (err) {
                                  onNotify(String(err), true);
                                }
                              }}
                            >
                              +1 Stamp / +50pt
                            </button>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Add Menu Item Modal */}
      {showAddMenu && (
        <div className="modal-backdrop" onClick={() => setShowAddMenu(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Add Dish / Beverage to POS Menu</h3>
              <button className="btn btn-sm" onClick={() => setShowAddMenu(false)}>Close</button>
            </div>
            <form onSubmit={handleAddMenu} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={mVenue} onChange={(e) => setMVenue(e.target.value)}>
                    <option value="Tegeler Seeterrassen">Tegeler Seeterrassen</option>
                    <option value="Restaurant Neumanns">Restaurant Neumanns</option>
                    <option value="Neffes">Neffes</option>
                  </select>
                </div>
                <div>
                  <label className="field-label">Category</label>
                  <input className="input" required value={mCat} onChange={(e) => setMCat(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Dish / Drink Name</label>
                <input className="input" required placeholder="e.g. Zanderfilet auf Rieslingsauce" value={mName} onChange={(e) => setMName(e.target.value)} />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Gross Price (EUR)</label>
                  <input className="input num" required value={mPrice} onChange={(e) => setMPrice(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">German VAT Mode (Lean Proved)</label>
                  <select className="select" value={mDining} onChange={(e) => setMDining(e.target.value as 'dine_in' | 'takeaway')}>
                    <option value="dine_in">Dine-In (19% MwSt)</option>
                    <option value="takeaway">Takeaway Food (7% MwSt)</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowAddMenu(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Menu Item</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {tseReceipt && (
        <div className="modal-backdrop" onClick={() => setTseReceipt(null)}>
          <div className="modal-card" style={{ maxWidth: 420 }} onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">BSI TSE Fiscal Receipt</h3>
              <button className="btn btn-sm" onClick={() => setTseReceipt(null)}>Done</button>
            </div>
            <div className="card-pad mono" style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ textAlign: 'center', fontWeight: 800, fontSize: 14 }}>{data.company.name}</div>
              <div style={{ borderTop: '1px dashed var(--border-strong)', paddingTop: 8, display: 'flex', justifyContent: 'space-between' }}>
                <span>PAID ({tseReceipt.method.toUpperCase()})</span>
                <strong>{fmtEur(tseReceipt.amount_minor)}</strong>
              </div>
              <div style={{ borderTop: '1px dashed var(--border-strong)', paddingTop: 8, fontSize: 11, color: 'var(--ink-muted)', wordBreak: 'break-all' }}>
                <div>TSE Serial: {tseReceipt.tse_serial}</div>
                <div>TX #: {tseReceipt.tse_tx_number}</div>
                <div>Sig: {tseReceipt.tse_sig_value.slice(0, 36)}…</div>
                <div style={{ color: 'var(--ok)', fontWeight: 700, marginTop: 4 }}>✓ KassenSichV Certified &amp; Signed</div>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

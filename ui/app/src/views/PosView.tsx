import { useMemo, useState } from 'react';
import {
  ChefHat,
  Gift,
  Plus,
  Receipt,
  ShieldAlert,
  ShieldCheck,
  Users,
  UtensilsCrossed,
} from 'lucide-react';
import type { BootstrapPayload, MenuItem, PosCheckItem, PosTable } from '../types';
import { fmtEur, parseEurToMinor, postJson } from '../api';
import { PosCheckPane, type TseReceiptInfo } from './pos/PosCheckPane';
import { PosKdsVouchersTab } from './pos/PosKdsVouchersTab';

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

  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.venues.map((v) => v.venue_name).filter(Boolean)));
    return names.length > 0 ? names : ['Main Venue'];
  }, [data.venues]);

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
  const [catFilter, setCatFilter] = useState('ALL');
  const [showAddMenu, setShowAddMenu] = useState(false);

  const [mVenue, setMVenue] = useState(venueOptions[0]);
  const [mCat, setMCat] = useState('Hauptgang');
  const [mName, setMName] = useState('');
  const [mPrice, setMPrice] = useState('24.90');
  const [mDining, setMDining] = useState<'dine_in' | 'takeaway'>('dine_in');
  const [tseReceipt, setTseReceipt] = useState<TseReceiptInfo | null>(null);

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

  const toggleSplitItem = (idx: number) => {
    setSelectedItemIdx((cur) => (cur.includes(idx) ? cur.filter((x) => x !== idx) : [...cur, idx]));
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
  const isProdFiscal = (data.fiscal_mode ?? 'de_prod') === 'de_prod';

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
                  <span className={`badge ${isProdFiscal ? 'badge-ok' : 'badge-warn'}`}>
                    {isProdFiscal ? <ShieldCheck size={12} /> : <ShieldAlert size={12} />}
                    {isProdFiscal ? 'DE Prod (Certified TSE Required)' : 'Dev Sandbox (Uncertified TSE)'}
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

            <PosCheckPane
              activeTable={activeTable}
              floorTables={floorTables}
              selectedItemIdx={selectedItemIdx}
              onToggleSplitItem={toggleSplitItem}
              onClearSplit={() => setSelectedItemIdx([])}
              onSelectTable={setSelectedTableId}
              onUpdateCheck={updateCheck}
              onReceipt={setTseReceipt}
              onRefresh={onRefresh}
              onNotify={onNotify}
            />
          </div>
        )}

        {(subTab === 'kds' || subTab === 'sessions' || subTab === 'vouchers') && (
          <PosKdsVouchersTab mode={subTab} data={data} onRefresh={onRefresh} onNotify={onNotify} />
        )}
      </div>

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
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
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
              <h3 className="card-title">Fiscal Receipt (KassenSichV)</h3>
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
                <div style={{ color: tseReceipt.certified_bsi ? 'var(--ok)' : 'var(--warn)', fontWeight: 700, marginTop: 4 }}>
                  {tseReceipt.certified_bsi
                    ? '✓ Certified BSI TSE Signed'
                    : '⚠ Dev Sandbox — Uncertified TSE (Not Valid for DE Production)'}
                </div>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

import { useEffect, useMemo, useState } from 'react';
import { Bike, CalendarCheck2, ChefHat, Gift, Plus, Printer, Receipt, ShieldAlert, ShieldCheck, Users, UtensilsCrossed } from 'lucide-react';
import type { BootstrapPayload, MenuItem, PosCheckItem, PosTable } from '../types';
import { fmtEur, humanizeEnum, parseEurToMinor, postJson } from '../api';
import { useEscapeKey } from '../hooks/useEscapeKey';
import { PosAddTableModal } from './pos/PosAddTableModal';
import { PosCheckPane, type TseReceiptInfo } from './pos/PosCheckPane';
import { PosDeliveryTab } from './pos/PosDeliveryTab';
import { PosKdsVouchersTab } from './pos/PosKdsVouchersTab';
import { PosZCloseTab } from './pos/PosZCloseTab';
import { PosReservationsTab } from './pos/PosReservationsTab';

interface Props {
  data: BootstrapPayload;
  selectedVenue: string;
  initialTab?: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosView({ data, selectedVenue, initialTab, onRefresh, onNotify }: Props) {
  const role = data.session?.role ?? 'owner';
  const caps = data.capabilities;
  const enabledMods = data.modules?.enabled_ids;
  const hasPosMod = !enabledMods || enabledMods.includes('hospitality-pos');
  const hasReservationsMod = !enabledMods || enabledMods.includes('reservations-host');
  const hasDeliveryMod = !enabledMods || enabledMods.includes('delivery-aggregators');
  const canOrderRole = caps?.take_order ?? role !== 'host_desk';
  const canKdsRole = caps?.view_kds ?? role !== 'host_desk';
  const canTakeOrder = hasPosMod && canOrderRole;
  const canCheckout = hasPosMod && (caps?.ring_pos ?? !['order_taker', 'kitchen_kds', 'host_desk'].includes(role));
  const canVoid = hasPosMod && (caps?.void_pos_item ?? !['order_taker', 'kitchen_kds', 'host_desk'].includes(role));
  const canKds = hasPosMod && canKdsRole;
  const canMenu86 = hasPosMod && (caps?.manage_menu_86 ?? !['order_taker', 'host_desk'].includes(role));
  const canBookTable = hasReservationsMod && (caps?.book_table ?? role !== 'kitchen_kds');
  const canDelivery = hasDeliveryMod && (canOrderRole || canKdsRole);
  const canEditMenu = hasPosMod && (caps?.mutate_ledger ?? (role === 'owner' || role === 'manager'));
  const canEditShifts = hasReservationsMod && (caps?.mutate_ledger ?? (role === 'owner' || role === 'manager'));

  const defaultTab: 'floor' | 'reservations' | 'delivery' | 'kds' | 'sessions' | 'vouchers' =
    hasPosMod && role === 'kitchen_kds' ? 'kds' : hasPosMod && role !== 'host_desk' ? 'floor' : canBookTable ? 'reservations' : canDelivery ? 'delivery' : 'floor';
  const [subTab, setSubTab] = useState<'floor' | 'reservations' | 'delivery' | 'kds' | 'sessions' | 'vouchers'>(defaultTab);
  useEffect(() => {
    if (!initialTab) return;
    if (initialTab === 'reservations' && canBookTable) setSubTab('reservations');
    else if (initialTab === 'delivery' && canDelivery) setSubTab('delivery');
    else if (initialTab === 'kds' && canKds) setSubTab('kds');
    else if (initialTab === 'floor' && hasPosMod) setSubTab('floor');
  }, [initialTab, hasPosMod, canBookTable, canDelivery, canKds]);
  useEffect(() => {
    const ok = (subTab === 'floor' && hasPosMod) || (subTab === 'reservations' && canBookTable) || (subTab === 'delivery' && canDelivery) || (subTab === 'kds' && canKds) || (subTab === 'sessions' && canEditMenu) || (subTab === 'vouchers' && canCheckout);
    if (!ok) setSubTab(defaultTab);
  }, [subTab, defaultTab, hasPosMod, canBookTable, canDelivery, canKds, canEditMenu, canCheckout]);
  const floors = useMemo(() => {
    const tables = selectedVenue === 'ALL' ? data.pos_tables : data.pos_tables.filter((t) => t.venue_name === selectedVenue);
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
  const [activeSeat, setActiveSeat] = useState<number | null>(1);
  const [catFilter, setCatFilter] = useState('ALL');
  const [kds86Query, setKds86Query] = useState('');
  const [showAddMenu, setShowAddMenu] = useState(false);
  const [showAddTable, setShowAddTable] = useState(false);

  const [mVenue, setMVenue] = useState(venueOptions[0]);
  useEffect(() => {
    if (venueOptions.length > 0 && !venueOptions.includes(mVenue)) setMVenue(venueOptions[0]);
  }, [venueOptions, mVenue]);
  const [mCat, setMCat] = useState('Hauptgang');
  const [mName, setMName] = useState('');
  const [mPrice, setMPrice] = useState('24.90');
  const [mDining, setMDining] = useState<'dine_in' | 'takeaway'>('takeaway');
  const [tseReceipt, setTseReceipt] = useState<TseReceiptInfo | null>(null);
  useEscapeKey(showAddMenu || Boolean(tseReceipt), () => { setShowAddMenu(false); setTseReceipt(null); });

  const activeMenuVenue = activeTable?.venue_name || (selectedVenue !== 'ALL' ? selectedVenue : '');
  const venueMenu = useMemo(
    () => (activeMenuVenue ? data.menu_items.filter((m) => !m.venue_name || m.venue_name === 'ALL' || m.venue_name === activeMenuVenue) : data.menu_items),
    [data.menu_items, activeMenuVenue]
  );
  const menuCategories = useMemo(() => ['ALL', ...Array.from(new Set(venueMenu.map((m) => m.category)))], [venueMenu]);
  const visibleMenu = venueMenu.filter((m) => catFilter === 'ALL' || m.category === catFilter);
  const scopedTables = useMemo(
    () => (selectedVenue === 'ALL' ? data.pos_tables : data.pos_tables.filter((t) => t.venue_name === selectedVenue)),
    [data.pos_tables, selectedVenue]
  );
  const liveStats = useMemo(() => ({
    guestsInside: scopedTables.filter((t) => t.status === 'occupied').reduce((s, t) => s + t.guest_count, 0),
    totalSeats: scopedTables.reduce((s, t) => s + t.seats, 0),
    occupied: scopedTables.filter((t) => t.status === 'occupied').length,
    booked: scopedTables.filter((t) => t.status === 'reserved').length,
    empty: scopedTables.filter((t) => t.status === 'free').length,
  }), [scopedTables]);

  const updateCheck = async (table: PosTable, nextItems: PosCheckItem[], nextGuestCount?: number) => {
    try {
      const gc = nextGuestCount !== undefined ? nextGuestCount : nextItems.length === 0 ? table.guest_count : Math.max(1, table.guest_count || activeSeat || Math.min(2, table.seats));
      await postJson(`/api/v2/pos/tables/${table.id}/check`, { guest_count: gc, note: table.check_note, items: nextItems });
      setSelectedItemIdx([]);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const addItemToTable = (item: MenuItem) => {
    if (!activeTable) return;
    if (item.sold_out) return onNotify(`${item.name} is 86'd (Sold Out): kitchen must restore it first`, true);
    const targetSeat = activeSeat;
    const existingIdx = activeTable.items.findIndex((i) => i.menu_item_id === item.id && (i.seat_no ?? null) === targetSeat);
    const next = existingIdx >= 0
      ? activeTable.items.map((i, idx) => (idx === existingIdx ? { ...i, qty: i.qty + 1 } : i))
      : [...activeTable.items, { menu_item_id: item.id, name: item.name, qty: 1, unit_minor: item.price_minor, vat_bps: item.vat_bps, course: item.category, seat_no: targetSeat }];
    void updateCheck(activeTable, next, Math.max(activeTable.guest_count, targetSeat ?? 1));
  };

  const toggleMenu86 = async (item: MenuItem, e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await postJson(`/api/v2/menu/${item.id}/availability`, { sold_out: !item.sold_out });
      onNotify(`${item.name} ${item.sold_out ? 'restored on POS & Signage' : "marked 86'd (Sold Out) on POS & Signage"}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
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

  const openKdsCount = (data.kitchen_tickets ?? []).filter((k) => k.status !== 'served' && k.status !== 'closed').length;
  const isProdFiscal = (data.fiscal_mode ?? 'de_prod') === 'de_prod';

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div className="tabs" role="tablist" aria-label="POS workspace sections" style={{ marginBottom: 0, borderBottom: 0 }}>
          {hasPosMod && (canTakeOrder || canBookTable) && (
            <button type="button" role="tab" aria-selected={subTab === 'floor'} className={`tab-btn ${subTab === 'floor' ? 'active' : ''}`} onClick={() => setSubTab('floor')}>
              <UtensilsCrossed size={14} /> {canCheckout ? 'Floor Plan & POS' : canTakeOrder ? 'Order Pad & Tables' : 'Floor Plan'}
            </button>
          )}
          {canBookTable && (
            <button type="button" role="tab" aria-selected={subTab === 'reservations'} className={`tab-btn ${subTab === 'reservations' ? 'active' : ''}`} onClick={() => setSubTab('reservations')}>
              <CalendarCheck2 size={14} /> Reservations &amp; Host Desk
            </button>
          )}
          {canDelivery && (
            <button type="button" role="tab" aria-selected={subTab === 'delivery'} className={`tab-btn ${subTab === 'delivery' ? 'active' : ''}`} onClick={() => setSubTab('delivery')}>
              <Bike size={14} /> Delivery (Lieferando, Wolt, Uber)
            </button>
          )}
          {canKds && (
            <button type="button" role="tab" aria-selected={subTab === 'kds'} className={`tab-btn ${subTab === 'kds' ? 'active' : ''}`} onClick={() => setSubTab('kds')}>
              <ChefHat size={14} /> Kitchen Display (KDS · {openKdsCount})
            </button>
          )}
          {canEditMenu && (
            <button type="button" role="tab" aria-selected={subTab === 'sessions'} className={`tab-btn ${subTab === 'sessions' ? 'active' : ''}`} onClick={() => setSubTab('sessions')}>
              <Receipt size={14} /> Z-Reports ({data.pos_sessions.length})
            </button>
          )}
          {canCheckout && (
            <button type="button" role="tab" aria-selected={subTab === 'vouchers'} className={`tab-btn ${subTab === 'vouchers' ? 'active' : ''}`} onClick={() => setSubTab('vouchers')}>
              <Gift size={14} /> Vouchers &amp; Loyalty ({data.gift_vouchers.length})
            </button>
          )}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <span className="badge badge-info">{humanizeEnum(role)}</span>
          {canEditMenu && (
            <>
              <button type="button" className="btn btn-sm" onClick={() => setShowAddTable(true)}><Plus size={13} /> Add Table</button>
              <button type="button" className="btn btn-sm" onClick={() => setShowAddMenu(true)}><Plus size={13} /> Add Dish</button>
            </>
          )}
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border)', paddingTop: 18 }}>
        {hasPosMod && (
        <div className="card card-pad" style={{ marginBottom: 16, display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12, padding: '12px 16px' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Users size={18} style={{ color: 'var(--brand)' }} />
              <span style={{ fontSize: 13, fontWeight: 600, color: 'var(--ink-muted)' }}>Live Inside Restaurant:</span>
              <strong className="num" style={{ fontSize: 20, fontWeight: 800 }}>{liveStats.guestsInside} / {liveStats.totalSeats} guests</strong>
            </div>
            <span className="badge badge-brand">{liveStats.occupied} Seated</span>
            <span className="badge badge-warn">{liveStats.booked} Booked</span>
            <span className="badge badge-ok">{liveStats.empty} Empty</span>
          </div>
          {hasReservationsMod && <a className="btn btn-sm" href="/book" target="_blank" rel="noreferrer">Open Live /book Availability</a>}
        </div>
        )}

        {subTab === 'floor' && hasPosMod && (
          <div className="pos-layout">
            <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
              <div className="card card-pad">
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                    {floors.map((fl) => (
                      <button key={fl} type="button" aria-pressed={activeFloor === fl} className={`btn btn-sm ${activeFloor === fl ? 'btn-primary' : ''}`} onClick={() => setSelectedFloor(fl)}>{fl}</button>
                    ))}
                  </div>
                  <span className={`badge ${isProdFiscal ? 'badge-ok' : 'badge-warn'}`}>
                    {isProdFiscal ? <ShieldCheck size={12} /> : <ShieldAlert size={12} />}
                    {isProdFiscal ? 'DE Prod (Certified TSE Required)' : 'Dev Sandbox (Uncertified TSE)'}
                  </span>
                </div>

                <div className="floor-canvas-scroll">
                <div className="floor-canvas">
                  {floorTables.map((t) => {
                    const occ = t.status === 'occupied' || t.items.length > 0 || t.guest_count > 0;
                    const resv = !occ && t.status === 'reserved';
                    const sel = activeTable?.id === t.id;
                    const shownMinor = t.remaining_minor !== undefined && (t.paid_minor ?? 0) > 0 ? t.remaining_minor : t.check_total_minor;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        aria-pressed={sel}
                        className={`floor-table ${t.shape === 'round' ? 'round' : ''} ${occ ? 'occupied' : resv ? 'reserved' : ''} ${sel ? 'selected' : ''}`}
                        style={{ insetInlineStart: `${t.x_pct}%`, top: `${t.y_pct}%` }}
                        onClick={() => {
                          setSelectedTableId(t.id);
                          setSelectedItemIdx([]);
                          setActiveSeat(1);
                        }}
                      >
                        <div style={{ fontWeight: 800, fontSize: 13 }}>{t.label}</div>
                        <div style={{ fontSize: 11, color: 'var(--ink-muted)', display: 'flex', alignItems: 'center', gap: 4, marginTop: 2 }}>
                          <Users size={11} />{' '}
                          {occ ? `${t.guest_count}/${t.seats} inside` : `${t.seats} seats`}
                        </div>
                        {occ && t.check_total_minor > 0 && (
                          <div className="num" style={{ fontWeight: 700, fontSize: 12.5, color: 'var(--brand)', marginTop: 4 }}>
                            {fmtEur(shownMinor)}{(t.paid_minor ?? 0) > 0 && t.remaining_minor !== undefined ? ' left' : ''}
                          </div>
                        )}
                        {occ && t.check_total_minor === 0 && (
                          <div style={{ fontSize: 11, fontWeight: 700, color: 'var(--brand)', marginTop: 3 }}>
                            Seated
                          </div>
                        )}
                        {resv && (
                          <div style={{ fontSize: 10.5, fontWeight: 700, color: 'var(--warn)', marginTop: 3 }}>
                            Booked {t.active_reservation?.start_time ?? ''} ({t.active_reservation?.party_size ?? t.seats}p)
                          </div>
                        )}
                        {(t.active_reservation?.dietary_tags || t.check_note) && (
                          <div style={{ fontSize: 9.5, color: 'var(--danger)', fontWeight: 700, marginTop: 2, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: 110 }} title={t.active_reservation?.dietary_tags || t.check_note}>
                            {t.active_reservation?.dietary_tags || t.check_note}
                          </div>
                        )}
                      </button>
                    );
                  })}
                </div>
                </div>
              </div>

              {canTakeOrder && (
              <div className="card card-pad">
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
                  <h3 className="card-title">Tap Menu to Add to {activeTable?.label ?? 'Table'}</h3>
                  <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                    {menuCategories.map((c) => (
                      <button key={c} type="button" aria-pressed={catFilter === c} className={`btn btn-sm ${catFilter === c ? 'btn-primary' : ''}`} onClick={() => setCatFilter(c)}>{c}</button>
                    ))}
                  </div>
                </div>
                {activeTable && (
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap', marginBottom: 12, padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
                    <span style={{ fontSize: 12, fontWeight: 700, color: 'var(--ink-muted)', marginInlineEnd: 2 }}>Order for person:</span>
                    {Array.from({ length: Math.max(activeTable.seats, activeTable.guest_count, 2) }, (_, i) => i + 1).map((seat) => (
                      <button key={seat} type="button" aria-pressed={activeSeat === seat} className={`btn btn-sm ${activeSeat === seat ? 'btn-primary' : ''}`} onClick={() => setActiveSeat(seat)}>P{seat}</button>
                    ))}
                    <button type="button" aria-pressed={activeSeat === null} className={`btn btn-sm ${activeSeat === null ? 'btn-primary' : ''}`} onClick={() => setActiveSeat(null)}>Shared</button>
                  </div>
                )}
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(180px, 1fr))', gap: 10 }}>
                  {visibleMenu.map((item) => (
                    <div
                      key={item.id}
                      style={{
                        borderRadius: 'var(--radius-sm)', border: `1px solid ${item.sold_out ? 'var(--danger)' : 'var(--border)'}`,
                        background: item.sold_out ? 'var(--surface-2)' : 'var(--surface)', padding: '10px 12px',
                        opacity: item.sold_out ? 0.58 : 1, display: 'flex', alignItems: 'stretch', justifyContent: 'space-between', gap: 8,
                      }}
                    >
                      <button
                        type="button"
                        aria-disabled={item.sold_out}
                        onClick={() => addItemToTable(item)}
                        style={{ border: 0, background: 'transparent', padding: 0, textAlign: 'start', color: 'inherit', cursor: item.sold_out ? 'not-allowed' : 'pointer', flex: 1, display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 6, minWidth: 0 }}
                      >
                        <span style={{ fontWeight: 700, fontSize: 13, textDecoration: item.sold_out ? 'line-through' : 'none' }}>{item.name}</span>
                        <span style={{ display: 'flex', justifyContent: 'space-between', width: '100%', alignItems: 'center', gap: 6 }}>
                          <strong className="num">{fmtEur(item.price_minor)}</strong>
                          <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{item.sold_out ? 'Ausverkauft' : `${(item.vat_bps / 100).toFixed(0)}% MwSt`}</span>
                        </span>
                      </button>
                      {canMenu86 && (
                        <button type="button" aria-pressed={item.sold_out} aria-label={item.sold_out ? `Restore ${item.name} to menu` : `Mark ${item.name} sold out (86)`} className={`badge ${item.sold_out ? 'badge-danger' : 'badge-neutral'}`} style={{ border: 0, cursor: 'pointer', fontSize: 10, flexShrink: 0, alignSelf: 'flex-start' }} title="Toggle Auto-86 Sold Out" onClick={(e) => void toggleMenu86(item, e)}>
                          {item.sold_out ? '86 · Back' : '86'}
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              </div>
              )}
            </div>

            <PosCheckPane
              activeTable={activeTable}
              floorTables={floorTables}
              selectedItemIdx={selectedItemIdx}
              soldOutMenuIds={new Set(data.menu_items.filter((m) => m.sold_out).map((m) => m.id))}
              canTakeOrder={canTakeOrder}
              canCheckout={canCheckout}
              canVoid={canVoid}
              onToggleSplitItem={toggleSplitItem}
              onSelectSplitIndices={setSelectedItemIdx}
              onClearSplit={() => setSelectedItemIdx([])}
              onSelectTable={setSelectedTableId}
              onUpdateCheck={updateCheck}
              onReceipt={setTseReceipt}
              onRefresh={onRefresh}
              onNotify={onNotify}
            />
          </div>
        )}

        {subTab === 'reservations' && canBookTable && (
          <PosReservationsTab
            data={data}
            selectedVenue={selectedVenue}
            canEditShifts={canEditShifts}
            onOpenTable={hasPosMod ? (tableId) => {
              const target = data.pos_tables.find((t) => t.id === tableId);
              if (target) setSelectedFloor(`${target.venue_name} · ${target.floor_name}`);
              setSelectedTableId(tableId);
              setSubTab('floor');
            } : undefined}
            onRefresh={onRefresh}
            onNotify={onNotify}
          />
        )}

        {subTab === 'delivery' && canDelivery && (
          <PosDeliveryTab selectedVenue={selectedVenue} venueOptions={venueOptions} onRefresh={onRefresh} onNotify={onNotify} />
        )}

        {subTab === 'sessions' && canEditMenu && (
          <PosZCloseTab data={data} onRefresh={onRefresh} onNotify={onNotify} />
        )}

        {subTab === 'kds' && canKds && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            {canMenu86 && (
              <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
                  <strong style={{ fontSize: 12.5 }}>Kitchen Auto-86 (Sold-Out Lock · {data.menu_items.length} dishes):</strong>
                  <input className="input" style={{ maxWidth: 220 }} aria-label="Filter dish name" placeholder="Filter dish name…" value={kds86Query} onChange={(e) => setKds86Query(e.target.value)} />
                </div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', maxHeight: 140, overflowY: 'auto' }}>
                  {data.menu_items
                    .filter((item) => !kds86Query.trim() || item.name.toLowerCase().includes(kds86Query.trim().toLowerCase()))
                    .map((item) => (
                      <button
                        key={item.id}
                        type="button"
                        aria-pressed={item.sold_out}
                        className={`btn btn-sm ${item.sold_out ? 'btn-primary' : ''}`}
                        style={item.sold_out ? { background: 'var(--danger)', borderColor: 'var(--danger)' } : undefined}
                        onClick={(e) => void toggleMenu86(item, e)}
                      >
                        {item.sold_out ? `86'd: ${item.name}` : item.name}
                      </button>
                    ))}
                </div>
              </div>
            )}
            <PosKdsVouchersTab mode="kds" data={data} onRefresh={onRefresh} onNotify={onNotify} />
          </div>
        )}

        {subTab === 'vouchers' && canCheckout && (
          <PosKdsVouchersTab mode="vouchers" data={data} onRefresh={onRefresh} onNotify={onNotify} />
        )}
      </div>

      {showAddMenu && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add Dish or Beverage to POS Menu">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowAddMenu(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Add Dish / Beverage to POS Menu</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowAddMenu(false)}>Close</button>
            </div>
            <form onSubmit={handleAddMenu} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div><label className="field-label">Venue</label><select className="select" aria-label="Menu item venue" value={mVenue} onChange={(e) => setMVenue(e.target.value)}>{venueOptions.map((vn) => <option key={vn} value={vn}>{vn}</option>)}</select></div>
                <div><label className="field-label">Category</label><input className="input" aria-label="Menu item category" required value={mCat} onChange={(e) => setMCat(e.target.value)} /></div>
              </div>
              <div><label className="field-label">Dish / Drink Name</label><input className="input" required aria-label="Dish or drink name" placeholder="e.g. Zanderfilet auf Rieslingsauce" value={mName} onChange={(e) => setMName(e.target.value)} /></div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div><label className="field-label">Gross Price (EUR)</label><input className="input num" aria-label="Gross price EUR" required value={mPrice} onChange={(e) => setMPrice(e.target.value)} /></div>
                <div><label className="field-label">German VAT Tier (§ 12 Abs. 2 Nr. 15 UStG)</label><select className="select" aria-label="German VAT tier" value={mDining} onChange={(e) => setMDining(e.target.value as 'dine_in' | 'takeaway')}><option value="takeaway">Food (7% MwSt: Dine-In &amp; Takeaway)</option><option value="dine_in">Beverages / Standard (19% MwSt)</option></select></div>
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
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Fiscal Receipt">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setTseReceipt(null)} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 420 }}>
            <div className="card-head">
              <h3 className="card-title">Fiscal Receipt (KassenSichV)</h3>
              <div style={{ display: 'flex', gap: 6 }}>
                <a className="btn btn-sm btn-primary" href={`/api/v3/pos/receipts/${tseReceipt.id ?? tseReceipt.receipt_id ?? 'latest'}/print.html`} target="_blank" rel="noreferrer"><Printer size={12} /> Print 80mm</a>
                <button type="button" className="btn btn-sm" onClick={() => setTseReceipt(null)}>Done</button>
              </div>
            </div>
            <div className="card-pad mono" style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ textAlign: 'center', fontWeight: 800, fontSize: 14 }}>{data.company.name}</div>
              <div style={{ borderTop: '1px dashed var(--border-strong)', paddingTop: 8, display: 'flex', justifyContent: 'space-between' }}>
                <span>PAID ({tseReceipt.method.toUpperCase()})</span><strong>{fmtEur(tseReceipt.amount_minor)}</strong>
              </div>
              <div style={{ borderTop: '1px dashed var(--border-strong)', paddingTop: 8, fontSize: 11, color: 'var(--ink-muted)', wordBreak: 'break-all' }}>
                <div>TSE Serial: {tseReceipt.tse_serial} · TX #{tseReceipt.tse_tx_number}</div>
                <div>Sig: {tseReceipt.tse_sig_value.slice(0, 36)}…</div>
                <div style={{ color: tseReceipt.certified_bsi ? 'var(--ok)' : 'var(--warn)', fontWeight: 700, marginTop: 4 }}>
                  {tseReceipt.certified_bsi ? '✓ Certified BSI TSE Signed' : '⚠ Dev Sandbox — Uncertified TSE (Not Valid for DE Production)'}
                </div>
              </div>
            </div>
          </div>
        </div>
      )}
      <PosAddTableModal open={showAddTable} defaultVenue={venueOptions[0]} onClose={() => setShowAddTable(false)} onRefresh={onRefresh} onNotify={onNotify} />
    </div>
  );
}

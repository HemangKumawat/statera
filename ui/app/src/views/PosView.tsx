import { useMemo, useState } from 'react';
import {
  Banknote,
  CreditCard,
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
  const [subTab, setSubTab] = useState<'floor' | 'sessions' | 'vouchers'>('floor');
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

  const [splitWays, setSplitWays] = useState(1);
  const [tipPct, setTipPct] = useState(0);
  const [voucherCode, setVoucherCode] = useState('');
  const [catFilter, setCatFilter] = useState('ALL');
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

  const checkout = async (method: 'card' | 'cash') => {
    if (!activeTable) return;
    const tipMinor = Math.round((activeTable.check_total_minor * tipPct) / 100);
    try {
      const res = await postJson<{
        receipt: {
          amount_minor: number;
          method: string;
          tse_serial: string;
          tse_tx_number: number;
          tse_sig_value: string;
        };
      }>(`/api/v2/pos/tables/${activeTable.id}/checkout`, {
        method,
        tip_minor: tipMinor,
        voucher_code: voucherCode.trim() || null,
      });
      setTseReceipt(res.receipt);
      setVoucherCode('');
      setTipPct(0);
      setSplitWays(1);
      onNotify(`Table ${activeTable.label} settled (${method.toUpperCase()}) · BSI TSE signed`);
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

  const subtotal = activeTable?.check_total_minor ?? 0;
  const tipMinor = Math.round((subtotal * tipPct) / 100);
  const grandTotal = subtotal + tipMinor;

  return (
    <div>
      <div className="tabs">
        <button className={`tab-btn ${subTab === 'floor' ? 'active' : ''}`} onClick={() => setSubTab('floor')}>
          <UtensilsCrossed size={14} /> Floor Plan &amp; Order Pad
        </button>
        <button className={`tab-btn ${subTab === 'sessions' ? 'active' : ''}`} onClick={() => setSubTab('sessions')}>
          <Receipt size={14} /> Register Z-Reports ({data.pos_sessions.length})
        </button>
        <button className={`tab-btn ${subTab === 'vouchers' ? 'active' : ''}`} onClick={() => setSubTab('vouchers')}>
          <Gift size={14} /> Gift Vouchers &amp; Wallet ({data.gift_vouchers.length})
        </button>
      </div>

      {subTab === 'floor' && (
        <div className="pos-layout">
          {/* Left: Visual Floor Plan + Touch Menu */}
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
                      onClick={() => setSelectedTableId(t.id)}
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

            {/* Touch Menu Grid (Automatic 19% Dine-In / 7% Takeaway German VAT) */}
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
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(180px, 1fr))', gap: 10 }}>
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

          {/* Right: Open Table Check, Split Bill & Checkout */}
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

            <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              {activeTable && activeTable.items.length === 0 && (
                <div style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: '24px 0', fontSize: 13 }}>
                  Tap any dish or drink on the left to open this table&rsquo;s check.
                </div>
              )}

              {activeTable?.items.map((line) => (
                <div
                  key={line.menu_item_id}
                  style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, paddingBottom: 8, borderBottom: '1px solid var(--border)' }}
                >
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontWeight: 600, fontSize: 13 }}>{line.name}</div>
                    <div className="num" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {fmtEur(line.unit_minor)} × {line.qty} · {(line.vat_bps / 100).toFixed(0)}%
                    </div>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                    <button className="btn btn-sm btn-icon" onClick={() => changeQty(line.menu_item_id, -1)}>
                      <Minus size={12} />
                    </button>
                    <span className="num" style={{ minWidth: 18, textAlign: 'center', fontWeight: 700 }}>{line.qty}</span>
                    <button className="btn btn-sm btn-icon" onClick={() => changeQty(line.menu_item_id, 1)}>
                      <Plus size={12} />
                    </button>
                    <strong className="num" style={{ minWidth: 64, textAlign: 'right' }}>
                      {fmtEur(line.unit_minor * line.qty)}
                    </strong>
                  </div>
                </div>
              ))}

              {/* Tip + Split Bill + Voucher */}
              <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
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
                  <span style={{ fontSize: 12.5, fontWeight: 600 }}>Split bill</span>
                  <div style={{ display: 'flex', gap: 4 }}>
                    {[1, 2, 3, 4].map((w) => (
                      <button key={w} className={`btn btn-sm ${splitWays === w ? 'btn-primary' : ''}`} onClick={() => setSplitWays(w)}>
                        ÷{w}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <label className="field-label">Gift Voucher Code (SKR03 1718)</label>
                  <input
                    className="input mono"
                    placeholder="e.g. SODHI-SEE-150"
                    value={voucherCode}
                    onChange={(e) => setVoucherCode(e.target.value)}
                  />
                </div>
              </div>

              {/* Totals & Checkout Buttons */}
              <div style={{ padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12.5, color: 'var(--ink-muted)' }}>
                  <span>Subtotal + Tip ({tipPct}%)</span>
                  <span className="num">{fmtEur(subtotal)} + {fmtEur(tipMinor)}</span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 18, fontWeight: 800, marginTop: 4 }}>
                  <span>Total</span>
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
                  <CreditCard size={16} /> Pay Card
                </button>
                <button
                  className="btn btn-ok btn-lg"
                  disabled={!activeTable || subtotal === 0}
                  onClick={() => void checkout('cash')}
                >
                  <Banknote size={16} /> Pay Cash
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Register Sessions / Z-Reports */}
      {subTab === 'sessions' && (
        <div className="card">
          <div className="card-head">
            <h3 className="card-title">Cash Register Sessions (KassenSichV Z-Reports)</h3>
            <button
              className="btn btn-primary btn-sm"
              onClick={async () => {
                await postJson('/api/v2/pos/sessions/open', { opening_cash_minor: 25000 });
                onNotify('New cash register session opened (€250.00 float)');
                await onRefresh();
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
                            await postJson(`/api/v2/pos/sessions/${s.id}/close`);
                            onNotify(`POS-${s.id} closed & Z-Report posted to GL`);
                            await onRefresh();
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

      {/* Digital Gift Vouchers & Wallet */}
      {subTab === 'vouchers' && (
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
      )}

      {/* BSI TSE Cryptographic Receipt Modal */}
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

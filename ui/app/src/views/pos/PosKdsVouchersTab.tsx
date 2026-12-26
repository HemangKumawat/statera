import { useState } from 'react';
import { Award, CheckCircle2, Gift, Plus } from 'lucide-react';
import type { BootstrapPayload, PosCheckItem } from '../../types';
import { fmtEur, humanizeEnum, parseEurToMinor, postJson } from '../../api';

interface Props {
  mode: 'kds' | 'sessions' | 'vouchers';
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosKdsVouchersTab({ mode, data, onRefresh, onNotify }: Props) {
  const [vCode, setVCode] = useState(`GIFT-${Math.floor(100 + Math.random() * 899)}`);
  const [vRecipient, setVRecipient] = useState('');
  const [vEur, setVEur] = useState('100.00');
  const [rCode, setRCode] = useState('');
  const [rFoodEur, setRFoodEur] = useState('0.00');
  const [rDrinkEur, setRDrinkEur] = useState('0.00');

  const redeemSplit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ result: { remaining_minor: number } }>('/api/v3/gutschein/redeem-split', {
        code: rCode.trim().toUpperCase(),
        food_7_minor: parseEurToMinor(rFoodEur),
        drink_19_minor: parseEurToMinor(rDrinkEur),
      });
      setRCode('');
      onNotify(`Voucher redeemed (7%/19% split) · remaining ${fmtEur(res.result.remaining_minor)}`);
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
      setVCode(`GIFT-${Math.floor(100 + Math.random() * 899)}`);
      onNotify('Gift voucher issued & booked to SKR03 1718 deferred liability');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  if (mode === 'kds') {
    return (
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(260px, 1fr))', gap: 14 }}>
        {[
          { status: 'held', label: 'Held Courses (Wait)', badge: 'badge-warn', next: 'new', nextLabel: 'Fire Now → Kitchen' },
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
                  const bySeat = new Map<string, PosCheckItem[]>();
                  for (const it of items) {
                    const key = it.seat_no ? `Person ${it.seat_no}` : 'Table / Shared';
                    const arr = bySeat.get(key) ?? [];
                    arr.push(it);
                    bySeat.set(key, arr);
                  }
                  const seatGroups = Array.from(bySeat.entries()).sort(([a], [b]) => {
                    if (a === 'Table / Shared') return 1;
                    if (b === 'Table / Shared') return -1;
                    return a.localeCompare(b, undefined, { numeric: true });
                  });
                  return (
                    <div key={tk.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                        <strong style={{ fontSize: 14 }}>{tk.table_label} · {tk.course}</strong>
                        <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                          {tk.guest_count ? `${tk.guest_count} guests · ` : ''}#{tk.id}
                        </span>
                      </div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginBottom: 8 }}>{tk.venue_name}</div>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 8 }}>
                        {seatGroups.map(([seatLabel, group]) => (
                          <div key={seatLabel} style={{ padding: '5px 8px', borderRadius: 6, background: 'var(--surface)', border: '1px solid var(--border)' }}>
                            <div style={{ fontSize: 11, fontWeight: 700, color: seatLabel === 'Table / Shared' ? 'var(--ink-muted)' : 'var(--brand)', marginBottom: 2 }}>
                              {seatLabel}
                            </div>
                            <ul style={{ margin: 0, paddingInlineStart: 16, fontSize: 12.5 }}>
                              {group.map((it, i) => (
                                <li key={i}><strong>{it.qty}×</strong> {it.name}</li>
                              ))}
                            </ul>
                          </div>
                        ))}
                      </div>
                      {tk.notes && (
                        <div style={{ fontSize: 12, color: 'var(--warn)', fontWeight: 600, marginBottom: 8 }}>
                          Note: {tk.notes}
                        </div>
                      )}
                      {col.next && (
                        <button type="button"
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
    );
  }

  if (mode === 'sessions') {
    return (
      <div className="card">
        <div className="card-head">
          <h3 className="card-title">Cash Register Sessions (KassenSichV Z-Reports)</h3>
          <button type="button"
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
                  <td><span className={`badge ${s.state === 'opened' ? 'badge-ok' : s.state === 'opening_control' ? 'badge-warn' : 'badge-neutral'}`}>{humanizeEnum(s.state)}</span></td>
                  <td className="num">{fmtEur(s.opening_cash_minor)}</td>
                  <td className="num">{fmtEur(s.cash_sales_minor)}</td>
                  <td className="num">{fmtEur(s.card_sales_minor)}</td>
                  <td>
                    {s.state === 'opened' && (
                      <button type="button"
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
        {(data.pos_voids?.length ?? 0) > 0 && (
          <div style={{ borderTop: '1px solid var(--border)', padding: 14 }}>
            <h4 style={{ margin: '0 0 8px', fontSize: 13 }}>GoBD / KassenSichV Immutable Storno Void Log ({data.pos_voids?.length})</h4>
            <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr><th>Table</th><th>Item</th><th>Code &amp; Reason</th><th>Amount</th><th>Actor</th></tr>
              </thead>
              <tbody>
                {(data.pos_voids ?? []).slice(0, 12).map((v) => (
                  <tr key={v.id}>
                    <td style={{ fontWeight: 700 }}>{v.table_label}{v.seat_no ? ` · P${v.seat_no}` : ''}</td>
                    <td>{v.qty}× {v.item_name}</td>
                    <td><span className="badge badge-warn mono">{v.reason_code}</span> {v.reason_text}</td>
                    <td className="num">{fmtEur(v.amount_minor)}</td>
                    <td className="mono" style={{ fontSize: 11.5 }}>{v.actor_email}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            </div>
          </div>
        )}
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="kpi-grid">
        <div className="card card-pad col-4">
          <h3 className="card-title" style={{ marginBottom: 12 }}>Issue Gift Voucher (SKR03 1718)</h3>
          <form onSubmit={issueVoucher} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div>
              <label htmlFor="voucher-code" className="field-label">Voucher code</label>
              <input id="voucher-code" className="input mono" required value={vCode} onChange={(e) => setVCode(e.target.value)} />
            </div>
            <div>
              <label className="field-label">Recipient name</label>
              <input className="input" required aria-label="Guest name" placeholder="Guest name" value={vRecipient} onChange={(e) => setVRecipient(e.target.value)} />
            </div>
            <div>
              <label htmlFor="voucher-amount" className="field-label">Amount (EUR)</label>
              <input id="voucher-amount" className="input num" required value={vEur} onChange={(e) => setVEur(e.target.value)} />
            </div>
            <button type="submit" className="btn btn-primary">
              <Gift size={14} /> Issue &amp; Post Liability
            </button>
          </form>
        </div>
        <div className="card col-8">
          <div className="card-head" style={{ flexWrap: 'wrap', gap: 8 }}>
            <h3 className="card-title">Active Gift Vouchers (0% SaaS Fee)</h3>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <a className="btn btn-sm btn-primary" href="/gutschein" target="_blank" rel="noopener noreferrer">
                Open Online Gutschein Shop
              </a>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  void navigator.clipboard?.writeText(`<script src="${window.location.origin}/gutschein.js" async></script>`);
                  onNotify('Copied 1-line /gutschein.js embed tag');
                }}
              >
                Copy Embed Tag
              </button>
            </div>
          </div>
          <form onSubmit={(e) => void redeemSplit(e)} style={{ display: 'flex', flexWrap: 'wrap', gap: 8, padding: '10px 14px', borderBottom: '1px solid var(--border)', background: 'var(--surface-2)', alignItems: 'center' }}>
            <input className="input mono" style={{ flex: '1 1 130px' }} aria-label="Voucher code to redeem" placeholder="Scan/enter code" value={rCode} onChange={(e) => setRCode(e.target.value)} required />
            <input className="input num" style={{ width: 110 }} placeholder="Food 7% €" value={rFoodEur} onChange={(e) => setRFoodEur(e.target.value)} aria-label="Food 7% EUR" />
            <input className="input num" style={{ width: 110 }} placeholder="Drinks 19% €" value={rDrinkEur} onChange={(e) => setRDrinkEur(e.target.value)} aria-label="Drinks 19% EUR" />
            <button type="submit" className="btn btn-sm btn-primary">Redeem 7%/19%</button>
          </form>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Code</th>
                  <th>Recipient</th>
                  <th>Initial</th>
                  <th>Remaining Balance</th>
                  <th>PDF</th>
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
                    <td>
                      <a className="btn btn-sm" href={`/api/v3/public/gutschein/${encodeURIComponent(v.code)}/voucher.pdf`} target="_blank" rel="noopener noreferrer">
                        PDF
                      </a>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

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
                      <button type="button"
                        className="btn btn-sm"
                        onClick={async () => {
                          try {
                            await postJson('/api/v2/loyalty/award', { contact_id: acc.contact_id, stamps: 1, points: 50 });
                            onNotify('+1 stamp awarded');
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
  );
}

import { useEffect, useMemo, useState } from 'react';
import { Bike, CheckCircle2, Minus, Plus, ShieldCheck, ShoppingBag, Store } from 'lucide-react';
import { fmtEur, postPublicJson } from '../api';
import { PublicLegalFooter } from '../components/PublicLegalFooter';

interface PublicMenuItem {
  id: number;
  venue_name: string;
  category: string;
  name: string;
  price_minor: number;
  vat_bps: number;
  allergens: string;
  sold_out: boolean;
}

interface MenuResponse {
  company_name: string;
  venues: string[];
  items: PublicMenuItem[];
  paused: boolean;
  pause_reason: string;
  default_prep_mins: number;
}

interface PlacedOrder {
  display_code: string;
  status: string;
  gross_total_minor: number;
  food_7pct_minor: number;
  drinks_19pct_minor: number;
  delivery_fee_minor: number;
  prep_mins: number;
  fulfillment_type: string;
}

export function PublicOrderView() {
  const qs = new URLSearchParams(window.location.search);
  const embed = qs.get('embed') === '1';
  const initVenue = qs.get('venue') || '';

  const [menu, setMenu] = useState<MenuResponse | null>(null);
  const [venue, setVenue] = useState(initVenue);
  const [fulfillment, setFulfillment] = useState<'pickup' | 'own_driver'>('pickup');
  const [cart, setCart] = useState<Record<number, number>>({});
  const [name, setName] = useState('');
  const [phone, setPhone] = useState('');
  const [address, setAddress] = useState('');
  const [allergy, setAllergy] = useState('');
  const [cutlery, setCutlery] = useState(false);
  const [packagingMode, setPackagingMode] = useState<'disposable' | 'reusable_pfand' | 'own_container'>('disposable');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const [placed, setPlaced] = useState<{ order: PlacedOrder; saved: number } | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setMenu(null);
    setCart({});
    setError('');
    const q = venue ? `?venue=${encodeURIComponent(venue)}` : '';
    void fetch(`/api/v3/public/order/menu${q}`, { signal: controller.signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: MenuResponse) => {
        if (controller.signal.aborted) return;
        setMenu(d);
        if (!venue && d.venues.length > 0) setVenue(d.venues[0]);
      })
      .catch(() => {
        if (!controller.signal.aborted) setError('Could not load restaurant menu');
      });
    return () => controller.abort();
  }, [venue]);

  const grouped = useMemo(() => {
    const map = new Map<string, PublicMenuItem[]>();
    for (const it of menu?.items ?? []) {
      const list = map.get(it.category) ?? [];
      list.push(it);
      map.set(it.category, list);
    }
    return Array.from(map.entries());
  }, [menu]);

  const cartLines = useMemo(() => {
    const items = menu?.items ?? [];
    return Object.entries(cart)
      .filter(([, q]) => q > 0)
      .map(([id, qty]) => ({ item: items.find((m) => m.id === Number(id)), qty }))
      .filter((x): x is { item: PublicMenuItem; qty: number } => Boolean(x.item));
  }, [cart, menu]);

  const subtotal = cartLines.reduce((s, l) => s + l.item.price_minor * l.qty, 0);
  const foodQty = cartLines.reduce((s, l) => s + (l.item.vat_bps === 700 ? l.qty : 0), 0);
  const pfandFee = packagingMode === 'reusable_pfand' ? foodQty * 100 : 0;
  const deliveryFee = fulfillment === 'own_driver' && cartLines.length > 0 ? 250 : 0;
  const total = subtotal + deliveryFee + pfandFee;

  const setQty = (id: number, delta: number) => {
    setCart((c) => {
      const next = Math.max(0, (c[id] ?? 0) + delta);
      if (next === 0) {
        const copy = { ...c };
        delete copy[id];
        return copy;
      }
      return { ...c, [id]: next };
    });
  };

  const handleOrder = async (e: React.FormEvent) => {
    e.preventDefault();
    if (cartLines.length === 0) return;
    setSubmitting(true);
    setError('');
    try {
      const res = await postPublicJson<{ order: PlacedOrder; commission_saved_minor: number }>(
        '/api/v3/public/order/place',
        {
          venue_name: venue,
          fulfillment,
          customer_name: name.trim(),
          customer_phone: phone.trim(),
          delivery_address: fulfillment === 'own_driver' ? address.trim() : '',
          allergy_note: allergy.trim(),
          cutlery_requested: cutlery,
          packaging_mode: packagingMode,
          items: cartLines.map((l) => ({ menu_item_id: l.item.id, qty: l.qty })),
        }
      );
      setPlaced({ order: res.order, saved: res.commission_saved_minor });
      setCart({});
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <main style={{ minHeight: embed ? 'auto' : '100vh', background: 'var(--bg)', padding: embed ? 12 : '28px 16px' }}>
      <div style={{ maxWidth: 1040, margin: '0 auto' }}>
        <div className="card card-pad" style={{ marginBottom: 16, display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 12 }}>
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <ShoppingBag size={20} style={{ color: 'var(--brand)' }} />
              <h1 style={{ margin: 0, fontSize: 20 }}>{menu?.company_name ?? 'Direct Online Ordering'}</h1>
              <span className="badge badge-ok">0% Commission · Direct to Kitchen</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
              No third-party delivery markup: live synced with kitchen availability &amp; instant fiscal receipt.
            </div>
          </div>
          {menu && menu.venues.length > 1 && (
            <select className="input" aria-label="Select ordering location" style={{ width: 'auto' }} value={venue} onChange={(e) => setVenue(e.target.value)}>
              {menu.venues.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
          )}
        </div>

        {menu?.paused && (
          <div className="card card-pad" style={{ marginBottom: 16, borderColor: 'var(--warn)', color: 'var(--warn)' }}>
            Online ordering is temporarily paused: {menu.pause_reason || 'Kitchen is at peak capacity'}.
          </div>
        )}

        {placed ? (
          <div className="card card-pad" style={{ textAlign: 'center', padding: 32 }}>
            <CheckCircle2 size={44} style={{ color: 'var(--ok)', margin: '0 auto 12px' }} />
            <h2 style={{ margin: '0 0 8px' }}>Order Sent Directly to the Kitchen!</h2>
            <div className="mono" style={{ fontSize: 24, fontWeight: 800, marginBottom: 8 }}>{placed.order.display_code}</div>
            <p style={{ color: 'var(--ink-muted)', margin: '0 0 14px' }}>
              Estimated ready time: <strong>{placed.order.prep_mins} min</strong> · Total <strong>{fmtEur(placed.order.gross_total_minor)}</strong>
            </p>
            <span className="badge badge-ok" style={{ fontSize: 12.5 }}>
              <ShieldCheck size={13} /> Direct order saved the restaurant ~{fmtEur(placed.saved)} in app commissions
            </span>
            <div style={{ marginTop: 18 }}>
              <button type="button" className="btn btn-primary" onClick={() => setPlaced(null)}>Order Again</button>
            </div>
          </div>
        ) : !menu && error ? (
          <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10, borderColor: 'var(--danger)' }}>
            <div style={{ color: 'var(--danger)', fontWeight: 600 }}>{error}</div>
            <div>
              <button type="button" className="btn btn-sm" onClick={() => window.location.reload()}>Retry</button>
            </div>
          </div>
        ) : !menu ? (
          <div className="kpi-grid">
            <div className="skeleton col-8" style={{ height: 320 }} />
            <div className="skeleton col-4" style={{ height: 320 }} />
          </div>
        ) : (
          <div className="kpi-grid" style={{ alignItems: 'start' }}>
            <div className="col-7" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              {grouped.map(([cat, items]) => (
                <div key={cat} className="card card-pad">
                  <h3 className="card-title" style={{ marginBottom: 10 }}>{cat}</h3>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                    {items.map((it) => {
                      const q = cart[it.id] ?? 0;
                      return (
                        <div key={it.id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 10px', borderRadius: 8, border: '1px solid var(--border)', opacity: it.sold_out ? 0.5 : 1 }}>
                          <div>
                            <div style={{ fontWeight: 600, fontSize: 13.5 }}>
                              {it.name}
                              {it.sold_out && <span className="badge badge-warn" style={{ marginInlineStart: 8 }}>Sold Out (86)</span>}
                            </div>
                            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                              <strong className="num">{fmtEur(it.price_minor)}</strong> · {it.vat_bps / 100}% MwSt
                              {it.allergens && ` · ${it.allergens}`}
                            </div>
                          </div>
                          {!it.sold_out && (
                            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                              {q > 0 && (
                                <button type="button" className="btn btn-sm" aria-label={`Decrease quantity for ${it.name}`} onClick={() => setQty(it.id, -1)}><Minus size={12} /></button>
                              )}
                              {q > 0 && <strong className="num" style={{ minWidth: 18, textAlign: 'center' }}>{q}</strong>}
                              <button type="button" className="btn btn-sm btn-primary" aria-label={`Add ${it.name} to basket`} onClick={() => setQty(it.id, 1)}><Plus size={12} /></button>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              ))}
            </div>

            <form className="card card-pad col-5" onSubmit={(e) => void handleOrder(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <h3 className="card-title" style={{ margin: 0 }}>Your Direct Basket</h3>
              <div role="group" aria-label="Fulfillment method" style={{ display: 'flex', gap: 6 }}>
                <button type="button" aria-pressed={fulfillment === 'pickup'} className={`btn btn-sm ${fulfillment === 'pickup' ? 'btn-primary' : ''}`} style={{ flex: 1 }} onClick={() => setFulfillment('pickup')}>
                  <Store size={13} /> Pickup (€0)
                </button>
                <button type="button" aria-pressed={fulfillment === 'own_driver'} className={`btn btn-sm ${fulfillment === 'own_driver' ? 'btn-primary' : ''}`} style={{ flex: 1 }} onClick={() => setFulfillment('own_driver')}>
                  <Bike size={13} /> Delivery (€2.50)
                </button>
              </div>

              {cartLines.length === 0 ? (
                <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', padding: '12px 0' }}>Add dishes from the menu to place a €0-commission direct order.</div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4, borderBottom: '1px solid var(--border)', paddingBottom: 8 }}>
                  {cartLines.map((l) => (
                    <div key={l.item.id} style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12.5 }}>
                      <span>{l.qty}× {l.item.name}</span>
                      <span className="num">{fmtEur(l.item.price_minor * l.qty)}</span>
                    </div>
                  ))}
                  {deliveryFee > 0 && (
                    <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12, color: 'var(--ink-muted)' }}>
                      <span>Own-Driver Delivery</span><span className="num">{fmtEur(deliveryFee)}</span>
                    </div>
                  )}
                  {pfandFee > 0 && (
                    <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12, color: 'var(--ink-muted)' }}>
                      <span>Mehrweg-Pfand (0% MwSt, rückzahlbar)</span><span className="num">{fmtEur(pfandFee)}</span>
                    </div>
                  )}
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontWeight: 700, fontSize: 14, marginTop: 4 }}>
                    <span>Total</span><span className="num">{fmtEur(total)}</span>
                  </div>
                </div>
              )}

              <input className="input" aria-label="Your Name *" placeholder="Your Name *" value={name} onChange={(e) => setName(e.target.value)} required />
              <input className="input" aria-label="Phone (for pickup/courier updates)" placeholder="Phone (for pickup/courier updates)" value={phone} onChange={(e) => setPhone(e.target.value)} />
              {fulfillment === 'own_driver' && (
                <input className="input" aria-label="Delivery Street, House No., Floor *" placeholder="Delivery Street, House No., Floor *" value={address} onChange={(e) => setAddress(e.target.value)} required />
              )}
              <input className="input" aria-label="Allergies / Kitchen Note (optional)" placeholder="Allergies / Kitchen Note (optional)" value={allergy} onChange={(e) => setAllergy(e.target.value)} />
              <div>
                <label htmlFor="ord-pack" style={{ display: 'block', fontSize: 11.5, color: 'var(--ink-muted)', marginBottom: 4 }}>
                  Verpackung (VerpackDG / EU PPWR)
                </label>
                <select
                  id="ord-pack"
                  className="select"
                  value={packagingMode}
                  onChange={(e) => setPackagingMode(e.target.value as 'disposable' | 'reusable_pfand' | 'own_container')}
                >
                  <option value="disposable">Standard-Verpackung</option>
                  <option value="reusable_pfand">Mehrweg-Box (+€1,00 Pfand pro Gericht)</option>
                  <option value="own_container">Eigener Behälter bei Abholung (PPWR, €0)</option>
                </select>
              </div>
              <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                <input type="checkbox" checked={cutlery} onChange={(e) => setCutlery(e.target.checked)} /> Include cutlery / Besteck
              </label>
              {error && <div role="alert" style={{ color: 'var(--danger)', fontSize: 12 }}>{error}</div>}
              <button type="submit" className="btn btn-primary" disabled={submitting || cartLines.length === 0 || menu.paused}>
                {submitting ? 'Sending to Kitchen…' : `Place Direct Order · ${fmtEur(total)}`}
              </button>
            </form>
          </div>
        )}
        <PublicLegalFooter />
      </div>
    </main>
  );
}

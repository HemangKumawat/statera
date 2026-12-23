import { useEffect, useState } from 'react';
import { CheckCircle2, Download, Gift, Search, ShieldCheck } from 'lucide-react';
import { fmtEur, postPublicJson } from '../api';
import { PublicLegalFooter } from '../components/PublicLegalFooter';

interface VoucherProduct {
  id: number;
  slug: string;
  title: string;
  description: string;
  kind: string;
  price_minor: number;
  min_custom_minor: number;
  max_custom_minor: number;
  allow_custom_amount: boolean;
  featured: boolean;
}

interface CatalogRes {
  company_name: string;
  fiscal_mode: string;
  products: VoucherProduct[];
}

interface FulfilledOrder {
  order_ref: string;
  voucher_code: string;
  product_title: string;
  amount_minor: number;
  recipient_name: string;
  expires_on: string;
}

interface BalanceResult {
  code: string;
  title: string;
  initial_minor: number;
  balance_minor: number;
  expires_on: string;
  active: boolean;
  pdf_url: string;
}

const VALUE_PRESETS = [2500, 5000, 7500, 10000, 15000];

export function PublicGutscheinView() {
  const qs = new URLSearchParams(window.location.search);
  const embed = qs.get('embed') === '1';
  const initCode = qs.get('code') ?? '';
  const initialSandboxParam = qs.get('sandbox_pay') ?? '';

  const [tab, setTab] = useState<'buy' | 'check'>(initCode ? 'check' : 'buy');
  const [catalog, setCatalog] = useState<CatalogRes | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [customEur, setCustomEur] = useState('50');
  const [buyerName, setBuyerName] = useState('');
  const [buyerEmail, setBuyerEmail] = useState('');
  const [recipientName, setRecipientName] = useState('');
  const [recipientEmail, setRecipientEmail] = useState('');
  const [greeting, setGreeting] = useState('');
  const [sendAtDate, setSendAtDate] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const [pendingSandboxRef, setPendingSandboxRef] = useState('');
  const [paidReturnRef, setPaidReturnRef] = useState(qs.get('paid') ?? '');
  const [fulfilled, setFulfilled] = useState<{ order: FulfilledOrder; pdfUrl: string } | null>(null);

  const [checkCode, setCheckCode] = useState(initCode);
  const [balance, setBalance] = useState<BalanceResult | null>(null);
  const [checkErr, setCheckErr] = useState('');

  const loadCatalog = (signal?: AbortSignal) => {
    setError('');
    void fetch('/api/v3/public/gutschein/catalog', { signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: CatalogRes & { ok?: boolean }) => {
        if (signal?.aborted) return;
        if (d.ok) {
          setCatalog(d);
          if (d.products.length > 0) setSelectedId(d.products[0].id);
          if (initialSandboxParam && d.fiscal_mode === 'dev_sandbox') {
            setPendingSandboxRef(initialSandboxParam);
          }
        } else {
          setError('Gutschein-Katalog ist derzeit nicht verfügbar.');
        }
      })
      .catch(() => {
        if (!signal?.aborted) setError('Gutschein-Katalog konnte nicht geladen werden.');
      });
  };

  useEffect(() => {
    const controller = new AbortController();
    loadCatalog(controller.signal);
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const selected = catalog?.products.find((p) => p.id === selectedId) ?? catalog?.products[0] ?? null;
  const effectiveMinor = selected?.allow_custom_amount
    ? Math.round(Math.max(15, Math.min(500, Number.parseFloat(customEur.replace(',', '.')) || 50)) * 100)
    : (selected?.price_minor ?? 5000);

  const handleCheckout = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selected) return;
    setSubmitting(true);
    setError('');
    try {
      const res = await postPublicJson<{
        ok: boolean;
        order: { order_ref: string };
        checkout_url: string;
        live_psp: boolean;
      }>('/api/v3/public/gutschein/checkout', {
        product_id: selected.id,
        custom_amount_minor: selected.allow_custom_amount ? effectiveMinor : undefined,
        buyer_name: buyerName.trim(),
        buyer_email: buyerEmail.trim(),
        recipient_name: recipientName.trim(),
        recipient_email: recipientEmail.trim(),
        greeting_message: greeting.trim(),
        send_at_date: sendAtDate.trim(),
      });
      if (res.live_psp && res.checkout_url.startsWith('https://')) {
        window.location.href = res.checkout_url;
      } else if (catalog?.fiscal_mode === 'dev_sandbox') {
        setPendingSandboxRef(res.order.order_ref);
      } else {
        setError('Online-Zahlung (Stripe/Mollie) ist noch nicht eingerichtet. Bitte kontaktieren Sie uns direkt.');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const completeSandbox = async () => {
    if (!pendingSandboxRef) return;
    setSubmitting(true);
    setError('');
    try {
      const res = await postPublicJson<{ ok: boolean; order: FulfilledOrder; pdf_url: string }>(
        '/api/v3/public/gutschein/sandbox-complete',
        { order_ref: pendingSandboxRef }
      );
      setFulfilled({ order: res.order, pdfUrl: res.pdf_url });
      setPendingSandboxRef('');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const lookupBalance = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!checkCode.trim()) return;
    setCheckErr('');
    setBalance(null);
    try {
      const r = await fetch(`/api/v3/public/gutschein/check/${encodeURIComponent(checkCode.trim().toUpperCase())}`);
      const j = (await r.json()) as { ok?: boolean; voucher?: BalanceResult; error?: string };
      if (!r.ok || !j.voucher) {
        setCheckErr(j.error || 'Gutschein-Code nicht gefunden.');
      } else {
        setBalance(j.voucher);
      }
    } catch {
      setCheckErr('Prüfung derzeit nicht erreichbar.');
    }
  };

  return (
    <main style={{ maxWidth: 920, margin: embed ? '8px auto' : '32px auto', padding: '0 16px 40px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)', flexWrap: 'wrap', gap: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <Gift size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 19, fontWeight: 700 }}>
                {catalog?.company_name ? `${catalog.company_name} Gutschein-Shop` : 'Online Gutschein-Shop'}
              </h1>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                Sofort als druckbares PDF mit QR-Code, 3 Jahre gültig (§ 195/199 BGB), 0% Provision
              </div>
            </div>
          </div>
          <div className="seg-toggle" role="tablist" aria-label="Gutschein Modus">
            <button type="button" role="tab" aria-selected={tab === 'buy'} className={`seg-btn ${tab === 'buy' ? 'active' : ''}`} onClick={() => setTab('buy')}>
              <Gift size={13} /> Gutschein schenken
            </button>
            <button type="button" role="tab" aria-selected={tab === 'check'} className={`seg-btn ${tab === 'check' ? 'active' : ''}`} onClick={() => setTab('check')}>
              <Search size={13} /> Guthaben prüfen
            </button>
          </div>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          {tab === 'check' ? (
            <form onSubmit={(e) => void lookupBalance(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12, maxWidth: 480 }}>
              <label htmlFor="chk-code" className="field-label">Gutschein-Code eingeben oder scannen</label>
              <div style={{ display: 'flex', gap: 8 }}>
                <input id="chk-code" className="input mono" placeholder="z.B. GUT-4F9A21C0" value={checkCode} onChange={(e) => setCheckCode(e.target.value)} required />
                <button type="submit" className="btn btn-primary">Prüfen</button>
              </div>
              {checkErr && <div role="alert" className="badge badge-danger">{checkErr}</div>}
              {balance && (
                <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 6 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <strong className="mono">{balance.code}</strong>
                    <span className={`badge ${balance.active ? 'badge-ok' : 'badge-neutral'}`}>{balance.active ? 'Einlösbar' : 'Eingelöst'}</span>
                  </div>
                  <div style={{ fontSize: 13 }}>{balance.title}</div>
                  <div style={{ fontSize: 20, fontWeight: 700 }} className="num">Restguthaben: {fmtEur(balance.balance_minor)}</div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Ursprungswert {fmtEur(balance.initial_minor)}, gültig bis {balance.expires_on}</div>
                  <a className="btn btn-sm" href={balance.pdf_url} target="_blank" rel="noopener noreferrer" style={{ alignSelf: 'flex-start', marginTop: 4 }}>
                    <Download size={13} /> PDF-Gutschein laden
                  </a>
                </div>
              )}
            </form>
          ) : fulfilled ? (
            <div style={{ textAlign: 'center', padding: '20px 10px', display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center' }}>
              <CheckCircle2 size={44} style={{ color: 'var(--ok)' }} />
              <h2 style={{ margin: 0 }}>Ihr Gutschein ist fertig!</h2>
              <div className="mono" style={{ fontSize: 22, fontWeight: 700 }}>{fulfilled.order.voucher_code}</div>
              <p style={{ margin: 0, color: 'var(--ink-muted)', fontSize: 13 }}>
                {fulfilled.order.product_title} ({fmtEur(fulfilled.order.amount_minor)}) für <strong>{fulfilled.order.recipient_name}</strong>, gültig bis {fulfilled.order.expires_on}.
              </p>
              <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', marginTop: 6 }}>
                <a className="btn btn-primary" href={fulfilled.pdfUrl} target="_blank" rel="noopener noreferrer">
                  <Download size={14} /> Druckbares PDF mit QR-Code laden
                </a>
                <button type="button" className="btn" onClick={() => setFulfilled(null)}>Weiteren Gutschein kaufen</button>
              </div>
            </div>
          ) : paidReturnRef ? (
            <div style={{ textAlign: 'center', padding: '20px 10px', display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center' }}>
              <CheckCircle2 size={44} style={{ color: 'var(--ok)' }} />
              <h2 style={{ margin: 0 }}>Vielen Dank: Zahlung eingegangen!</h2>
              <div className="mono" style={{ fontSize: 16, fontWeight: 700 }}>Bestellnummer: {paidReturnRef}</div>
              <p style={{ margin: 0, color: 'var(--ink-muted)', fontSize: 13, maxWidth: 500 }}>
                Ihr Gutschein wird nach Zahlungsbestätigung automatisch per E-Mail als druckbares PDF mit QR-Code zugestellt. Sie können Ihren Gutschein-Code jederzeit unter &bdquo;Guthaben prüfen&ldquo; abrufen.
              </p>
              <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', marginTop: 6 }}>
                <button type="button" className="btn btn-primary" onClick={() => { setPaidReturnRef(''); setTab('check'); }}>
                  <Search size={14} /> Guthaben &amp; PDF prüfen
                </button>
                <button type="button" className="btn" onClick={() => setPaidReturnRef('')}>Weiteren Gutschein kaufen</button>
              </div>
            </div>
          ) : pendingSandboxRef && catalog?.fiscal_mode === 'dev_sandbox' ? (
            <div style={{ padding: 20, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--brand)', display: 'flex', flexDirection: 'column', gap: 10 }}>
              <strong>Vorschau-Checkout (Sandbox): Bestellung {pendingSandboxRef}</strong>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>
                Im Live-Betrieb erfolgt hier die Weiterleitung zu Stripe oder Mollie. In der Vorschau können Sie die Zahlung sofort abschließen, um PDF &amp; QR-Code zu testen.
              </p>
              {error && <div role="alert" className="badge badge-danger">{error}</div>}
              <div style={{ display: 'flex', gap: 8 }}>
                <button type="button" className="btn btn-primary" disabled={submitting} onClick={() => void completeSandbox()}>
                  <ShieldCheck size={14} /> {submitting ? 'Wird ausgestellt…' : 'Zahlung bestätigen & PDF-Gutschein erstellen'}
                </button>
                <button type="button" className="btn" onClick={() => setPendingSandboxRef('')}>Abbrechen</button>
              </div>
            </div>
          ) : !catalog && error ? (
            <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10, borderColor: 'var(--danger)' }}>
              <div style={{ color: 'var(--danger)', fontWeight: 600 }}>{error}</div>
              <div>
                <button type="button" className="btn btn-sm" onClick={() => loadCatalog()}>Erneut versuchen</button>
              </div>
            </div>
          ) : !catalog ? (
            <div className="kpi-grid"><div className="skeleton col-6" style={{ height: 140 }} /><div className="skeleton col-6" style={{ height: 140 }} /></div>
          ) : (
            <>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(210px, 1fr))', gap: 10 }}>
                {catalog.products.map((p) => {
                  const active = selected?.id === p.id;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      aria-pressed={active}
                      onClick={() => setSelectedId(p.id)}
                      className="card card-pad"
                      style={{
                        textAlign: 'start',
                        cursor: 'pointer',
                        borderColor: active ? 'var(--brand)' : 'var(--border)',
                        background: active ? 'var(--brand-soft)' : 'var(--surface)',
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 6, marginBottom: 4 }}>
                        <strong style={{ fontSize: 14 }}>{p.title}</strong>
                        <span className="badge badge-ok num">{p.allow_custom_amount ? 'Frei' : fmtEur(p.price_minor)}</span>
                      </div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{p.description}</div>
                    </button>
                  );
                })}
              </div>

              {selected && (
                <form onSubmit={(e) => void handleCheckout(e)} style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                  {selected.allow_custom_amount && (
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
                      <span style={{ fontSize: 12.5, fontWeight: 600 }}>Betrag wählen:</span>
                      {VALUE_PRESETS.map((m) => (
                        <button key={m} type="button" aria-pressed={effectiveMinor === m} className={`btn btn-sm ${effectiveMinor === m ? 'btn-primary' : ''}`} onClick={() => setCustomEur(String(m / 100))}>
                          {fmtEur(m)}
                        </button>
                      ))}
                      <input className="input num" style={{ width: 96 }} type="number" min={15} max={500} step="5" value={customEur} onChange={(e) => setCustomEur(e.target.value)} aria-label="Eigener Betrag in EUR" />
                    </div>
                  )}
                  <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(210px, 1fr))', gap: 10 }}>
                    <input className="input" required placeholder="Name des Beschenkten *" aria-label="Name des Beschenkten" value={recipientName} onChange={(e) => setRecipientName(e.target.value)} />
                    <input className="input" type="email" placeholder="E-Mail des Beschenkten (optional)" aria-label="E-Mail des Beschenkten" value={recipientEmail} onChange={(e) => setRecipientEmail(e.target.value)} />
                    <input className="input" required placeholder="Ihr Name (Schenkende/r) *" aria-label="Ihr Name" value={buyerName} onChange={(e) => setBuyerName(e.target.value)} />
                    <input className="input" type="email" required placeholder="Ihre E-Mail für Rechnung & PDF *" aria-label="Ihre E-Mail" value={buyerEmail} onChange={(e) => setBuyerEmail(e.target.value)} />
                  </div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 190px', gap: 10 }}>
                    <input className="input" placeholder="Persönliche Grußnachricht (erscheint auf dem PDF)" aria-label="Grußnachricht" value={greeting} onChange={(e) => setGreeting(e.target.value)} />
                    <input className="input" type="date" aria-label="Wunsch-Versanddatum" title="Optionales Versanddatum" value={sendAtDate} onChange={(e) => setSendAtDate(e.target.value)} />
                  </div>
                  {error && <div role="alert" className="badge badge-danger">{error}</div>}
                  <button type="submit" className="btn btn-primary btn-lg" disabled={submitting}>
                    <Gift size={15} /> {submitting ? 'Checkout wird vorbereitet…' : `Gutschein kaufen (${fmtEur(effectiveMinor)})`}
                  </button>
                </form>
              )}
            </>
          )}
        </div>
      </div>

      <PublicLegalFooter />
    </main>
  );
}

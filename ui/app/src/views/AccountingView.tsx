import { useMemo, useState } from 'react';
import {
  ArrowLeftRight,
  BookOpen,
  Building2,
  Download,
  FileSpreadsheet,
  Landmark,
  Plus,
  QrCode,
  Trash2,
  TrendingUp,
} from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtEur, parseEurToMinor, postJson } from '../api';
import { BankReconcileTab } from './accounting/BankReconcileTab';
import { BankDriversTab } from './accounting/BankDriversTab';
import { InvoicesBillsTab } from './accounting/InvoicesBillsTab';
import { AssetsReportsTab } from './accounting/AssetsReportsTab';
import { TaxFilingTab } from './accounting/TaxFilingTab';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface DraftLine {
  description: string;
  qty: number;
  unit_net_eur: string;
  vat_rate_bps: number;
  discount_pct: number;
}

export function AccountingView({ data, onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<'reconcile' | 'drivers' | 'tax' | 'invoices' | 'bills' | 'assets' | 'reports' | 'ledger'>('reconcile');
  const [showNewOrder, setShowNewOrder] = useState(false);
  const [showNewBill, setShowNewBill] = useState(false);
  const [showCamtModal, setShowCamtModal] = useState(false);
  const canMutate = Boolean(data.capabilities?.mutate_ledger);

  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.venues.map((v) => v.venue_name).filter(Boolean)));
    return names.length > 0 ? names : ['Main Venue'];
  }, [data.venues]);

  const [ordRef, setOrdRef] = useState(`QT-2026-${String(data.orders.length + 20).padStart(3, '0')}`);
  const [ordBuyer, setOrdBuyer] = useState('');
  const [ordVatId, setOrdVatId] = useState('');
  const [draftLines, setDraftLines] = useState<DraftLine[]>([
    { description: 'Saalmiete & Technik', qty: 1, unit_net_eur: '1800.00', vat_rate_bps: 1900, discount_pct: 0 },
    { description: '3-Gang-Bankettmenü pro Gast (§ 12 Abs. 2 Nr. 15 UStG)', qty: 80, unit_net_eur: '65.00', vat_rate_bps: 700, discount_pct: 5 },
    { description: 'Mitternachtssnack Takeaway-Box', qty: 40, unit_net_eur: '12.50', vat_rate_bps: 700, discount_pct: 0 },
  ]);

  const [billRef, setBillRef] = useState(`ER-2026-${String((data.vendor_bills?.length ?? 0) + 101)}`);
  const [billSupplier, setBillSupplier] = useState('');
  const [billVenue, setBillVenue] = useState(venueOptions[0]);
  const [billNet, setBillNet] = useState('840.00');
  const [billVat, setBillVat] = useState('1900');
  const [camtXml, setCamtXml] = useState('');

  const computeLine = (l: DraftLine) => {
    const base = parseEurToMinor(l.unit_net_eur) * Math.max(1, l.qty);
    const disc = Math.round((base * Math.min(100, Math.max(0, l.discount_pct))) / 100);
    const net = base - disc;
    const vat = Math.round((net * l.vat_rate_bps) / 10000);
    return { net, vat, gross: net + vat };
  };

  const draftTotals = draftLines.reduce(
    (acc, l) => {
      const c = computeLine(l);
      return { net: acc.net + c.net, vat: acc.vat + c.vat, gross: acc.gross + c.gross };
    },
    { net: 0, vat: 0, gross: 0 }
  );

  const handleCreateMultiLineOrder = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/orders/multiline', {
        reference: ordRef.trim(),
        buyer_name: ordBuyer.trim(),
        buyer_vat: ordVatId.trim(),
        lines: draftLines.map((l) => ({
          description: l.description.trim() || 'Service Line',
          qty: Math.max(1, l.qty),
          unit_net_minor: parseEurToMinor(l.unit_net_eur),
          vat_rate_bps: l.vat_rate_bps,
          discount_bps: Math.round(l.discount_pct * 100),
        })),
      });
      setShowNewOrder(false);
      setOrdBuyer('');
      setOrdRef(`QT-2026-${String(data.orders.length + 21).padStart(3, '0')}`);
      onNotify(`Multi-line order ${ordRef} created (${draftLines.length} lines, ${fmtEur(draftTotals.gross)})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleCreateVendorBill = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/vendor-bills', {
        reference: billRef.trim(),
        supplier_name: billSupplier.trim(),
        venue_name: billVenue,
        net_minor: parseEurToMinor(billNet),
        vat_rate_bps: Number.parseInt(billVat, 10) || 1900,
      });
      setShowNewBill(false);
      setBillSupplier('');
      onNotify(`Vendor bill ${billRef} recorded`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleImportCamt = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ report?: { imported: number; matched_invoices: number } }>(
        '/api/v2/bank/import-camt',
        { bank_account: data.company.iban, camt_xml: camtXml }
      );
      setShowCamtModal(false);
      setCamtXml('');
      onNotify(
        `CAMT.053 imported: ${res.report?.imported ?? 0} new, ${res.report?.matched_invoices ?? 0} auto-matched`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div className="tabs" style={{ marginBottom: 0, borderBottom: 0, flexWrap: 'wrap' }}>
          <button className={`tab-btn ${tab === 'reconcile' ? 'active' : ''}`} onClick={() => setTab('reconcile')}>
            <ArrowLeftRight size={14} /> Bank ({data.kpis.unmatched_bank_count})
          </button>
          {canMutate && (
            <button className={`tab-btn ${tab === 'drivers' ? 'active' : ''}`} onClick={() => setTab('drivers')}>
              <Landmark size={14} /> Bank Drivers ({(data.bank_rails ?? []).length})
            </button>
          )}
          <button className={`tab-btn ${tab === 'invoices' ? 'active' : ''}`} onClick={() => setTab('invoices')}>
            <QrCode size={14} /> Invoices ({data.orders.length})
          </button>
          <button className={`tab-btn ${tab === 'bills' ? 'active' : ''}`} onClick={() => setTab('bills')}>
            <FileSpreadsheet size={14} /> Vendor Bills ({data.vendor_bills?.length ?? 0})
          </button>
          <button className={`tab-btn ${tab === 'assets' ? 'active' : ''}`} onClick={() => setTab('assets')}>
            <Building2 size={14} /> Assets, Subs &amp; Approvals
          </button>
          <button className={`tab-btn ${tab === 'reports' ? 'active' : ''}`} onClick={() => setTab('reports')}>
            <TrendingUp size={14} /> BWA / UStVA
          </button>
          <button className={`tab-btn ${tab === 'tax' ? 'active' : ''}`} onClick={() => setTab('tax')}>
            <Landmark size={14} /> Tax Filing &amp; ELSTER
          </button>
          <button className={`tab-btn ${tab === 'ledger' ? 'active' : ''}`} onClick={() => setTab('ledger')}>
            <BookOpen size={14} /> Journal ({data.journal_moves.length})
          </button>
        </div>

        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
          {Boolean(data.capabilities?.mutate_ledger) && (
            <select
              className="select"
              style={{ width: 148, minHeight: 30, fontSize: 12 }}
              aria-label="Chart of Accounts Preset"
              value={data.company.preset ?? 'de_skr03'}
              onChange={async (e) => {
                const preset = e.target.value;
                try {
                  await postJson('/api/v3/accounts/chart-preset', { preset });
                  onNotify(`Chart of Accounts updated to ${preset.replace('de_', '').toUpperCase()}`);
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
              }}
            >
              <option value="de_skr03">Chart: SKR03</option>
              <option value="de_skr04">Chart: SKR04</option>
              <option value="de_skr42">Chart: SKR42 (NGO)</option>
              <option value="de_uni_drittmittel">Chart: Drittmittel (Uni)</option>
            </select>
          )}
          {data.session?.role !== 'ai_agent' && (
            <>
              <a className="btn btn-sm" href="/api/v3/tax/steuerberater-pack.zip">
                <Download size={13} /> Steuerberater Pack
              </a>
              <a className="btn btn-sm" href="/api/v1/export/datev.csv">
                <Download size={13} /> DATEV EXTF
              </a>
              <a className="btn btn-sm" href="/api/v2/export/gobd-bundle.json">
                <Download size={13} /> GoBD Bundle
              </a>
            </>
          )}
          {Boolean(data.capabilities?.mutate_ledger) && (
            <>
              <button className="btn btn-sm" onClick={() => setShowNewBill(true)}>
                <Plus size={14} /> Vendor Bill
              </button>
              <button className="btn btn-sm btn-primary" onClick={() => setShowNewOrder(true)}>
                <Plus size={14} /> Multi-Line Quote/Invoice
              </button>
            </>
          )}
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border)', paddingTop: 18 }}>
        {tab === 'reconcile' && (
          <BankReconcileTab
            data={data}
            onRefresh={onRefresh}
            onNotify={onNotify}
            onOpenCamt={() => setShowCamtModal(true)}
          />
        )}
        {tab === 'drivers' && canMutate && (
          <BankDriversTab data={data} onRefresh={onRefresh} onNotify={onNotify} />
        )}
        {tab === 'tax' && (
          <TaxFilingTab data={data} onRefresh={onRefresh} onNotify={onNotify} />
        )}
        {(tab === 'invoices' || tab === 'bills') && (
          <InvoicesBillsTab
            mode={tab}
            data={data}
            onRefresh={onRefresh}
            onNotify={onNotify}
            onOpenNewBill={() => setShowNewBill(true)}
          />
        )}
        {(tab === 'assets' || tab === 'reports' || tab === 'ledger') && (
          <AssetsReportsTab mode={tab} data={data} onRefresh={onRefresh} onNotify={onNotify} />
        )}
      </div>

      {showNewOrder && (
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewOrder(false)} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 860 }}>
            <div className="card-head">
              <h3 className="card-title">Multi-Line Quote / Invoice Builder (19% &amp; 7% Mixed VAT)</h3>
              <button className="btn btn-sm" onClick={() => setShowNewOrder(false)}>Close</button>
            </div>
            <form onSubmit={handleCreateMultiLineOrder} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.6fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Reference</label>
                  <input className="input mono" required value={ordRef} onChange={(e) => setOrdRef(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Customer / Buyer</label>
                  <input className="input" required aria-label="Company or Guest Name" placeholder="Company or Guest Name" value={ordBuyer} onChange={(e) => setOrdBuyer(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Buyer VAT ID (optional)</label>
                  <input className="input mono" aria-label="DE" placeholder="DE..." value={ordVatId} onChange={(e) => setOrdVatId(e.target.value)} />
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'grid', gridTemplateColumns: 'minmax(200px, 2.6fr) 60px 92px 84px 62px 96px 32px', gap: 6, fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)', padding: '0 2px' }}>
                  <span>Line Description</span>
                  <span>Qty</span>
                  <span>Unit Net €</span>
                  <span>VAT</span>
                  <span>Disc %</span>
                  <span style={{ textAlign: 'right' }}>Gross</span>
                  <span />
                </div>
                {draftLines.map((line, idx) => {
                  const calc = computeLine(line);
                  return (
                    <div key={idx} style={{ display: 'grid', gridTemplateColumns: 'minmax(200px, 2.6fr) 60px 92px 84px 62px 96px 32px', gap: 6, alignItems: 'center' }}>
                      <input
                        className="input"
                        placeholder="Line description"
                        value={line.description}
                        onChange={(e) => {
                          const next = [...draftLines];
                          next[idx] = { ...line, description: e.target.value };
                          setDraftLines(next);
                        }}
                      />
                      <input
                        className="input num"
                        type="number"
                        min={1}
                        value={line.qty}
                        onChange={(e) => {
                          const next = [...draftLines];
                          next[idx] = { ...line, qty: Number.parseInt(e.target.value, 10) || 1 };
                          setDraftLines(next);
                        }}
                      />
                      <input
                        className="input num"
                        value={line.unit_net_eur}
                        onChange={(e) => {
                          const next = [...draftLines];
                          next[idx] = { ...line, unit_net_eur: e.target.value };
                          setDraftLines(next);
                        }}
                      />
                      <select
                        className="select"
                        value={line.vat_rate_bps}
                        onChange={(e) => {
                          const next = [...draftLines];
                          next[idx] = { ...line, vat_rate_bps: Number(e.target.value) };
                          setDraftLines(next);
                        }}
                      >
                        <option value={1900}>19%</option>
                        <option value={700}>7%</option>
                        <option value={0}>0%</option>
                      </select>
                      <input
                        className="input num"
                        type="number"
                        min={0}
                        max={100}
                        value={line.discount_pct}
                        title="Discount %"
                        onChange={(e) => {
                          const next = [...draftLines];
                          next[idx] = { ...line, discount_pct: Number(e.target.value) || 0 };
                          setDraftLines(next);
                        }}
                      />
                      <div className="num" style={{ textAlign: 'right', fontWeight: 700, fontSize: 12.5 }}>
                        {fmtEur(calc.gross)}
                      </div>
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={draftLines.length <= 1}
                        onClick={() => setDraftLines(draftLines.filter((_, i) => i !== idx))}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  );
                })}
                <button
                  type="button"
                  className="btn btn-sm"
                  style={{ width: 'fit-content' }}
                  onClick={() =>
                    setDraftLines([
                      ...draftLines,
                      { description: 'Getränkepauschale', qty: 1, unit_net_eur: '450.00', vat_rate_bps: 1900, discount_pct: 0 },
                    ])
                  }
                >
                  <Plus size={12} /> Add Line Item
                </button>
              </div>

              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                  Net <strong className="num">{fmtEur(draftTotals.net)}</strong> · VAT <strong className="num">{fmtEur(draftTotals.vat)}</strong>
                </div>
                <div style={{ fontSize: 16, fontWeight: 800 }} className="num">
                  Total Gross: {fmtEur(draftTotals.gross)}
                </div>
              </div>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewOrder(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Create Multi-Line Order</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {showNewBill && (
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewBill(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">New Vendor Bill (Eingangsrechnung)</h3>
              <button className="btn btn-sm" onClick={() => setShowNewBill(false)}>Close</button>
            </div>
            <form onSubmit={handleCreateVendorBill} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 10 }}>
                <div>
                  <label className="field-label">Bill Reference</label>
                  <input className="input mono" required value={billRef} onChange={(e) => setBillRef(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Supplier</label>
                  <input className="input" required aria-label="e.g. Wholesale Foods GmbH" placeholder="e.g. Wholesale Foods GmbH" value={billSupplier} onChange={(e) => setBillSupplier(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1.2fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={billVenue} onChange={(e) => setBillVenue(e.target.value)}>
                    {venueOptions.map((vn) => (
                      <option key={vn} value={vn}>{vn}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Net Amount (EUR)</label>
                  <input className="input num" required value={billNet} onChange={(e) => setBillNet(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Input VAT</label>
                  <select className="select" value={billVat} onChange={(e) => setBillVat(e.target.value)}>
                    <option value="1900">19% (Vorsteuer 1576)</option>
                    <option value="700">7% (Vorsteuer 1571)</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewBill(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Vendor Bill</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {showCamtModal && (
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowCamtModal(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Import ISO 20022 CAMT.053 Bank Statement</h3>
              <button className="btn btn-sm" onClick={() => setShowCamtModal(false)}>Close</button>
            </div>
            <form onSubmit={handleImportCamt} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <textarea
                className="textarea mono"
                style={{ minHeight: 160 }}
                required
                aria-label="Paste ISO 20022 camt.053 XML" placeholder="Paste ISO 20022 camt.053 XML..."
                value={camtXml}
                onChange={(e) => setCamtXml(e.target.value)}
              />
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowCamtModal(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Import &amp; Auto-Match</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}

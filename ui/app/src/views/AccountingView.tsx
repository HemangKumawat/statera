import { useState } from 'react';
import {
  ArrowLeftRight,
  BookOpen,
  Building2,
  CheckCircle2,
  Download,
  FileCode2,
  FileDown,
  FileSpreadsheet,
  Landmark,
  Plus,
  QrCode,
  RefreshCw,
  RotateCcw,
  Send,
  Trash2,
  TrendingUp,
} from 'lucide-react';
import type { BankTransaction, BootstrapPayload, SalesOrder } from '../types';
import { fmtEur, fmtShortDate, parseEurToMinor, postJson } from '../api';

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
  const [tab, setTab] = useState<'reconcile' | 'invoices' | 'bills' | 'assets' | 'reports' | 'ledger'>('reconcile');
  const [selectedTxId, setSelectedTxId] = useState<number>(
    data.bank_transactions.find((t) => !t.matched_ref)?.id ?? data.bank_transactions[0]?.id ?? 0
  );
  const [previewOrder, setPreviewOrder] = useState<SalesOrder | null>(null);
  const [showNewOrder, setShowNewOrder] = useState(false);
  const [showNewBill, setShowNewBill] = useState(false);
  const [showCamtModal, setShowCamtModal] = useState(false);

  // Multi-line Quote / Invoice Builder
  const [ordRef, setOrdRef] = useState(`QT-2026-${String(data.orders.length + 20).padStart(3, '0')}`);
  const [ordBuyer, setOrdBuyer] = useState('');
  const [ordVatId, setOrdVatId] = useState('');
  const [draftLines, setDraftLines] = useState<DraftLine[]>([
    { description: 'Saalmiete Palais & Technik', qty: 1, unit_net_eur: '1800.00', vat_rate_bps: 1900, discount_pct: 0 },
    { description: '3-Gang-Bankettmenü pro Gast', qty: 80, unit_net_eur: '65.00', vat_rate_bps: 1900, discount_pct: 5 },
    { description: 'Mitternachtssnack Takeaway-Box', qty: 40, unit_net_eur: '12.50', vat_rate_bps: 700, discount_pct: 0 },
  ]);

  // Vendor Bill form
  const [billRef, setBillRef] = useState(`ER-2026-${String((data.vendor_bills?.length ?? 0) + 101)}`);
  const [billSupplier, setBillSupplier] = useState('');
  const [billVenue, setBillVenue] = useState('Tegeler Seeterrassen');
  const [billNet, setBillNet] = useState('840.00');
  const [billVat, setBillVat] = useState('1900');

  // Asset & Subscription forms
  const [assetName, setAssetName] = useState('');
  const [assetAcq, setAssetAcq] = useState('12000.00');
  const [assetPeriods, setAssetPeriods] = useState('60');
  const [subCust, setSubCust] = useState('');
  const [subPlan, setSubPlan] = useState('');
  const [subPrice, setSubPrice] = useState('950.00');

  const [camtXml, setCamtXml] = useState('');
  const [sepaCreditor, setSepaCreditor] = useState('');
  const [sepaIban, setSepaIban] = useState('DE44500105175407324931');
  const [sepaEur, setSepaEur] = useState('1420.50');
  const [sepaCosign, setSepaCosign] = useState(true);

  const activeTx: BankTransaction | undefined =
    data.bank_transactions.find((t) => t.id === selectedTxId) ?? data.bank_transactions[0];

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

  const reconcileWith = async (tx: BankTransaction, matchedRef: string) => {
    try {
      const res = await postJson<{ move_id?: number }>(`/api/v2/bank/transactions/${tx.id}/reconcile`, {
        matched_ref: matchedRef,
      });
      onNotify(`Reconciled ${fmtEur(tx.amount_minor)} → ${matchedRef} (SKR03 Move #${res.move_id ?? ''})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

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

  const handleSepaBatch = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ batch?: { outcome: string; msg_id: string } }>('/api/v2/bank/sepa-batch', {
        msg_id: `PAIN-${Date.now().toString().slice(-6)}`,
        creditor_name: sepaCreditor.trim(),
        creditor_iban: sepaIban.trim(),
        amount_minor: parseEurToMinor(sepaEur),
        remittance: `Payment ${sepaCreditor.trim()}`,
        passkey_cosigned: sepaCosign,
      });
      setSepaCreditor('');
      onNotify(`SEPA pain.001 ${res.batch?.msg_id ?? ''}: ${res.batch?.outcome ?? 'ok'}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const totalRevenue = data.trial_balance
    .filter((a) => a.code >= 8000 && a.code < 9000)
    .reduce((s, a) => s + Math.max(0, a.credit_minor - a.debit_minor), 0);
  const totalVatOut = data.trial_balance
    .filter((a) => a.code === 1776 || a.code === 1771)
    .reduce((s, a) => s + Math.max(0, a.credit_minor - a.debit_minor), 0);
  const totalBankCash = data.trial_balance
    .filter((a) => a.code === 1000 || a.code === 1200)
    .reduce((s, a) => s + Math.max(0, a.debit_minor - a.credit_minor), 0);
  const totalAr = data.trial_balance
    .filter((a) => a.code === 1400)
    .reduce((s, a) => s + Math.max(0, a.debit_minor - a.credit_minor), 0);

  const previewLines = previewOrder
    ? (data.order_lines ?? []).filter((l) => l.order_id === previewOrder.id)
    : [];

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div className="tabs" style={{ marginBottom: 0, borderBottom: 0, flexWrap: 'wrap' }}>
          <button className={`tab-btn ${tab === 'reconcile' ? 'active' : ''}`} onClick={() => setTab('reconcile')}>
            <ArrowLeftRight size={14} /> Bank ({data.kpis.unmatched_bank_count})
          </button>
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
          <button className={`tab-btn ${tab === 'ledger' ? 'active' : ''}`} onClick={() => setTab('ledger')}>
            <BookOpen size={14} /> Journal ({data.journal_moves.length})
          </button>
        </div>

        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <a className="btn btn-sm" href="/api/v1/export/datev.csv">
            <Download size={13} /> DATEV EXTF
          </a>
          <a className="btn btn-sm" href="/api/v2/export/gobd-bundle.json">
            <Download size={13} /> GoBD Bundle
          </a>
          <button className="btn btn-sm" onClick={() => setShowNewBill(true)}>
            <Plus size={14} /> Vendor Bill
          </button>
          <button className="btn btn-sm btn-primary" onClick={() => setShowNewOrder(true)}>
            <Plus size={14} /> Multi-Line Quote/Invoice
          </button>
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border)', paddingTop: 18 }}>
        {/* TAB 1: Bank Reconciliation */}
        {tab === 'reconcile' && (
          <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1.15fr) minmax(0, 0.85fr)', gap: 16 }}>
            <div className="card">
              <div className="card-head">
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <Landmark size={16} style={{ color: 'var(--brand)' }} />
                  <h3 className="card-title">Bank Statement Lines (CAMT.053 / EBICS)</h3>
                </div>
                <button className="btn btn-sm" onClick={() => setShowCamtModal(true)}>
                  Import CAMT.053 XML
                </button>
              </div>
              <div className="table-wrap">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Date</th>
                      <th>Remittance</th>
                      <th>Amount</th>
                      <th>Status</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.bank_transactions.map((tx) => {
                      const matched = Boolean(tx.matched_ref);
                      return (
                        <tr
                          key={tx.id}
                          onClick={() => setSelectedTxId(tx.id)}
                          style={{
                            cursor: 'pointer',
                            background: activeTx?.id === tx.id ? 'var(--brand-soft)' : undefined,
                          }}
                        >
                          <td className="num" style={{ fontSize: 12.5 }}>{fmtShortDate(tx.booking_date)}</td>
                          <td>
                            <div style={{ fontWeight: 600, fontSize: 13 }}>{tx.remittance_info || tx.bank_tx_id}</div>
                            <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{tx.bank_tx_id}</div>
                          </td>
                          <td className="num" style={{ fontWeight: 700, color: tx.is_credit ? 'var(--ok)' : 'var(--danger)' }}>
                            {tx.is_credit ? '+' : '−'}
                            {fmtEur(tx.amount_minor)}
                          </td>
                          <td>
                            {matched ? (
                              <span className="badge badge-ok">
                                <CheckCircle2 size={11} /> {tx.matched_ref}
                              </span>
                            ) : (
                              <span className="badge badge-warn">Unmatched</span>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
              <div className="card card-pad">
                <h3 className="card-title" style={{ marginBottom: 12 }}>Reconcile Selected Line</h3>
                {activeTx ? (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                    <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                        <span style={{ fontWeight: 700 }}>{activeTx.remittance_info}</span>
                        <strong className="num" style={{ color: activeTx.is_credit ? 'var(--ok)' : 'var(--danger)' }}>
                          {activeTx.is_credit ? '+' : '−'}
                          {fmtEur(activeTx.amount_minor)}
                        </strong>
                      </div>
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>
                        Booked {fmtShortDate(activeTx.booking_date)} · IBAN {activeTx.bank_account}
                      </div>
                    </div>

                    {activeTx.matched_ref ? (
                      <div className="badge badge-ok" style={{ padding: '8px 12px' }}>
                        <CheckCircle2 size={14} /> Matched to {activeTx.matched_ref} (GL Move #{activeTx.move_id ?? 'posted'})
                      </div>
                    ) : (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                        {data.orders.map((ord) => (
                          <div
                            key={ord.id}
                            style={{
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'space-between',
                              padding: '8px 10px',
                              border: '1px solid var(--border)',
                              borderRadius: 'var(--radius-sm)',
                            }}
                          >
                            <div>
                              <div style={{ fontWeight: 600, fontSize: 13 }}>{ord.reference} · {ord.buyer_name}</div>
                              <div className="num" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                                {fmtEur(ord.gross_total_minor)} ({ord.state})
                              </div>
                            </div>
                            <button className="btn btn-sm btn-ok" onClick={() => void reconcileWith(activeTx, ord.reference)}>
                              Match
                            </button>
                          </div>
                        ))}
                        <button
                          className="btn btn-sm"
                          onClick={() => void reconcileWith(activeTx, `DIRECT-${activeTx.bank_tx_id}`)}
                        >
                          Post Direct Bank Settlement (SKR03 1200)
                        </button>
                      </div>
                    )}
                  </div>
                ) : (
                  <div style={{ color: 'var(--ink-muted)', fontSize: 13 }}>Select a bank line on the left.</div>
                )}
              </div>

              <div className="card card-pad">
                <h3 className="card-title" style={{ marginBottom: 10 }}>
                  Outbound SEPA Transfer (pain.001 · Passkey Dual-Control)
                </h3>
                <form onSubmit={handleSepaBatch} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <input
                    className="input"
                    required
                    placeholder="Supplier / Creditor name (e.g. Metro Cash & Carry)"
                    value={sepaCreditor}
                    onChange={(e) => setSepaCreditor(e.target.value)}
                  />
                  <div style={{ display: 'grid', gridTemplateColumns: '1.5fr 1fr', gap: 8 }}>
                    <input className="input mono" required value={sepaIban} onChange={(e) => setSepaIban(e.target.value)} />
                    <input className="input num" required value={sepaEur} onChange={(e) => setSepaEur(e.target.value)} />
                  </div>
                  <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12.5 }}>
                    <input type="checkbox" checked={sepaCosign} onChange={(e) => setSepaCosign(e.target.checked)} />
                    Passkey dual-control verified (required ≥ €1,000 by Lean 4 theorem)
                  </label>
                  <button type="submit" className="btn btn-primary btn-sm">
                    <Send size={13} /> Sign &amp; Queue SEPA Batch (ML-DSA-65)
                  </button>
                </form>
              </div>
            </div>
          </div>
        )}

        {/* TAB 2: Multi-Line Invoices, DIN 5008 PDF, XRechnung & Storno Credit Notes */}
        {tab === 'invoices' && (
          <div className="card">
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Reference</th>
                    <th>Customer</th>
                    <th>Lines / VAT</th>
                    <th>Gross Total</th>
                    <th>Status</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {data.orders.map((ord) => {
                    const lineCount = (data.order_lines ?? []).filter((l) => l.order_id === ord.id).length;
                    return (
                      <tr key={ord.id}>
                        <td className="mono" style={{ fontWeight: 700 }}>{ord.reference}</td>
                        <td>{ord.buyer_name}</td>
                        <td className="num">
                          {lineCount > 0 ? `${lineCount} lines` : `${ord.qty}×`} · {(ord.vat_rate_bps / 100).toFixed(0)}%
                        </td>
                        <td className="num" style={{ fontWeight: 700 }}>{fmtEur(ord.gross_total_minor)}</td>
                        <td>
                          <span className={`badge ${ord.invoiced ? 'badge-ok' : ord.state === 'confirmed' ? 'badge-info' : 'badge-neutral'}`}>
                            {ord.invoiced ? 'Invoiced (EN 16931)' : ord.state}
                          </span>
                        </td>
                        <td style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                          {ord.state === 'draft' && (
                            <button
                              className="btn btn-sm"
                              onClick={async () => {
                                try {
                                  await postJson(`/api/v2/orders/${ord.id}/confirm`);
                                  onNotify(`Order ${ord.reference} confirmed`);
                                  await onRefresh();
                                } catch (err) {
                                  onNotify(String(err), true);
                                }
                              }}
                            >
                              Confirm
                            </button>
                          )}
                          {!ord.invoiced && ord.state !== 'draft' && (
                            <button
                              className="btn btn-sm btn-ok"
                              onClick={async () => {
                                try {
                                  await postJson(`/api/v2/orders/${ord.id}/invoice`);
                                  onNotify(`EN 16931 invoice posted for ${ord.reference}`);
                                  await onRefresh();
                                } catch (err) {
                                  onNotify(String(err), true);
                                }
                              }}
                            >
                              Post Invoice
                            </button>
                          )}
                          {ord.invoiced && (
                            <button
                              className="btn btn-sm"
                              onClick={async () => {
                                try {
                                  const res = await postJson<{ credit_note_ref?: string }>(`/api/v2/orders/${ord.id}/credit-note`, {
                                    reason: `Storno for ${ord.reference}`,
                                  });
                                  onNotify(`Issued German Storno / Credit Note ${res.credit_note_ref ?? ''}`);
                                  await onRefresh();
                                } catch (err) {
                                  onNotify(String(err), true);
                                }
                              }}
                            >
                              <RotateCcw size={12} /> Storno
                            </button>
                          )}
                          <button className="btn btn-sm" onClick={() => setPreviewOrder(ord)}>
                            <QrCode size={13} /> Preview
                          </button>
                          <a className="btn btn-sm" href={`/api/v2/orders/${ord.id}/invoice.pdf`} target="_blank" rel="noreferrer">
                            <FileDown size={13} /> PDF
                          </a>
                          <a className="btn btn-sm" href={`/api/v2/orders/${ord.id}/xrechnung.xml`}>
                            <FileCode2 size={13} /> XML
                          </a>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* TAB 3: Vendor Bills (Eingangsrechnungen -> SKR03 3400 / 1576 / 1600) */}
        {tab === 'bills' && (
          <div className="card">
            <div className="card-head">
              <h3 className="card-title">Vendor Bills (Eingangsrechnungen · SKR03 3400 / 1576 / 1600)</h3>
              <button className="btn btn-primary btn-sm" onClick={() => setShowNewBill(true)}>
                <Plus size={13} /> New Vendor Bill
              </button>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Reference</th>
                    <th>Supplier &amp; Venue</th>
                    <th>Dates</th>
                    <th>Net / VAT</th>
                    <th>Gross</th>
                    <th>State / Action</th>
                  </tr>
                </thead>
                <tbody>
                  {(data.vendor_bills ?? []).map((b) => (
                    <tr key={b.id}>
                      <td className="mono" style={{ fontWeight: 700 }}>{b.reference}</td>
                      <td>
                        <div style={{ fontWeight: 600 }}>{b.supplier_name}</div>
                        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{b.venue_name}</div>
                      </td>
                      <td className="num" style={{ fontSize: 12 }}>
                        {fmtShortDate(b.bill_date)} · Due {fmtShortDate(b.due_date)}
                      </td>
                      <td className="num" style={{ fontSize: 12 }}>
                        {fmtEur(b.net_minor)} ({(b.vat_rate_bps / 100).toFixed(0)}%)
                      </td>
                      <td className="num" style={{ fontWeight: 700 }}>{fmtEur(b.gross_minor)}</td>
                      <td>
                        {b.state === 'posted' ? (
                          <span className="badge badge-ok">
                            <CheckCircle2 size={11} /> Posted GL #{b.move_id}
                          </span>
                        ) : (
                          <button
                            className="btn btn-sm btn-ok"
                            onClick={async () => {
                              try {
                                await postJson(`/api/v2/vendor-bills/${b.id}/post`);
                                onNotify(`Posted vendor bill ${b.reference} to SKR03`);
                                await onRefresh();
                              } catch (err) {
                                onNotify(String(err), true);
                              }
                            }}
                          >
                            Post to SKR03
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

        {/* TAB 4: Fixed Assets (AfA), Subscriptions & Approvals Queue */}
        {tab === 'assets' && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(340px, 1fr))', gap: 16 }}>
            {/* Fixed Assets */}
            <div className="card">
              <div className="card-head">
                <h3 className="card-title">Fixed Assets &amp; AfA Depreciation (SKR03 4830/200)</h3>
              </div>
              <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                {(data.fixed_assets ?? []).map((a) => (
                  <div key={a.id} style={{ padding: 10, border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)' }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                      <strong>{a.name}</strong>
                      <span className="badge badge-info">{a.periods_posted}/{a.periods_total} mo</span>
                    </div>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 6 }}>
                      <span className="num" style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                        Acq {fmtEur(a.acquisition_minor)} · Monthly {fmtEur(a.schedule_minor[a.periods_posted] ?? 0)}
                      </span>
                      <button
                        className="btn btn-sm"
                        onClick={async () => {
                          try {
                            await postJson(`/api/v2/assets/${a.id}/depreciate`);
                            onNotify(`Posted monthly AfA depreciation for ${a.name}`);
                            await onRefresh();
                          } catch (err) {
                            onNotify(String(err), true);
                          }
                        }}
                      >
                        Post Monthly AfA
                      </button>
                    </div>
                  </div>
                ))}
                <form
                  onSubmit={async (e) => {
                    e.preventDefault();
                    try {
                      await postJson('/api/v2/assets', {
                        name: assetName.trim(),
                        acquisition_minor: parseEurToMinor(assetAcq),
                        periods_total: Number.parseInt(assetPeriods, 10) || 60,
                      });
                      setAssetName('');
                      onNotify(`Registered asset '${assetName.trim()}'`);
                      await onRefresh();
                    } catch (err) {
                      onNotify(String(err), true);
                    }
                  }}
                  style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}
                >
                  <input className="input" style={{ flex: 2, minWidth: 140 }} required placeholder="New kitchen equipment..." value={assetName} onChange={(e) => setAssetName(e.target.value)} />
                  <input className="input num" style={{ width: 95 }} value={assetAcq} onChange={(e) => setAssetAcq(e.target.value)} />
                  <input className="input num" style={{ width: 65 }} value={assetPeriods} onChange={(e) => setAssetPeriods(e.target.value)} title="Months" />
                  <button type="submit" className="btn btn-primary btn-sm">Add Asset</button>
                </form>
              </div>
            </div>

            {/* Recurring Subscriptions */}
            <div className="card">
              <div className="card-head">
                <h3 className="card-title">Recurring Retainers &amp; Catering Contracts</h3>
              </div>
              <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                {(data.subscriptions ?? []).map((s) => (
                  <div key={s.id} style={{ padding: 10, border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)' }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                      <strong>{s.plan_name}</strong>
                      <span className="num" style={{ fontWeight: 700 }}>{fmtEur(s.recurring_minor)}/mo</span>
                    </div>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 6 }}>
                      <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                        {s.customer_name} · Billed: {s.billed_periods.join(', ') || 'none'}
                      </span>
                      <button
                        className="btn btn-sm btn-ok"
                        onClick={async () => {
                          try {
                            const nextPeriod = s.billed_periods.includes(202612) ? 202701 : 202612;
                            await postJson(`/api/v2/subscriptions/${s.id}/bill`, { period_id: nextPeriod });
                            onNotify(`Billed ${s.plan_name} for ${nextPeriod}`);
                            await onRefresh();
                          } catch (err) {
                            onNotify(String(err), true);
                          }
                        }}
                      >
                        <RefreshCw size={12} /> Bill Period
                      </button>
                    </div>
                  </div>
                ))}
                <form
                  onSubmit={async (e) => {
                    e.preventDefault();
                    try {
                      await postJson('/api/v2/subscriptions', {
                        customer_name: subCust.trim(),
                        plan_name: subPlan.trim(),
                        recurring_minor: parseEurToMinor(subPrice),
                      });
                      setSubCust('');
                      setSubPlan('');
                      onNotify('Created recurring contract');
                      await onRefresh();
                    } catch (err) {
                      onNotify(String(err), true);
                    }
                  }}
                  style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}
                >
                  <input className="input" style={{ flex: 1, minWidth: 110 }} required placeholder="Client" value={subCust} onChange={(e) => setSubCust(e.target.value)} />
                  <input className="input" style={{ flex: 1, minWidth: 120 }} required placeholder="Plan name" value={subPlan} onChange={(e) => setSubPlan(e.target.value)} />
                  <input className="input num" style={{ width: 85 }} value={subPrice} onChange={(e) => setSubPrice(e.target.value)} />
                  <button type="submit" className="btn btn-primary btn-sm">Add</button>
                </form>
              </div>
            </div>

            {/* Approvals Queue */}
            <div className="card">
              <div className="card-head">
                <h3 className="card-title">Draft Proposals &amp; Approvals Queue</h3>
              </div>
              <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {(data.approvals ?? []).map((p) => (
                  <div key={p.id} style={{ padding: 10, border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
                    <div>
                      <div style={{ fontWeight: 600, fontSize: 13 }}>{p.summary}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{p.agent_name} · {p.kind}</div>
                    </div>
                    {p.status === 'approved' ? (
                      <span className="badge badge-ok">Approved</span>
                    ) : (
                      <button
                        className="btn btn-sm btn-primary"
                        onClick={async () => {
                          try {
                            await postJson(`/api/v2/approvals/${p.id}/approve`);
                            onNotify(`Approved proposal #${p.id}`);
                            await onRefresh();
                          } catch (err) {
                            onNotify(String(err), true);
                          }
                        }}
                      >
                        Approve
                      </button>
                    )}
                  </div>
                ))}
                {(data.approvals ?? []).length === 0 && (
                  <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                    All draft agent/manager proposals are cleared.
                  </div>
                )}
              </div>
            </div>
          </div>
        )}

        {/* TAB 5: BWA / UStVA / Trial Balance */}
        {tab === 'reports' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div className="kpi-grid">
              {[
                { label: 'Net Revenue (SKR03 8xxx)', val: totalRevenue },
                { label: 'Bank & Cash (1000 / 1200)', val: totalBankCash },
                { label: 'Accounts Receivable (1400)', val: totalAr },
                { label: 'VAT Output Liability (UStVA)', val: totalVatOut },
              ].map((m) => (
                <div key={m.label} className="card card-pad col-3">
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>{m.label}</div>
                  <div className="num" style={{ fontSize: 22, fontWeight: 800, marginTop: 6 }}>{fmtEur(m.val)}</div>
                </div>
              ))}
            </div>

            <div className="card">
              <div className="card-head">
                <h3 className="card-title">SKR03 Trial Balance (Summen- und Saldenliste)</h3>
                <span className="badge badge-ok">
                  Balanced: Debit {fmtEur(data.verification?.total_debit_minor ?? 0)} = Credit {fmtEur(data.verification?.total_credit_minor ?? 0)}
                </span>
              </div>
              <div className="table-wrap">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Account</th>
                      <th>Name</th>
                      <th style={{ textAlign: 'right' }}>Debit (Soll)</th>
                      <th style={{ textAlign: 'right' }}>Credit (Haben)</th>
                      <th style={{ textAlign: 'right' }}>Net Balance</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.trial_balance.map((r) => (
                      <tr key={r.account_id}>
                        <td className="mono" style={{ fontWeight: 700 }}>{r.code}</td>
                        <td>{r.name}</td>
                        <td className="num" style={{ textAlign: 'right' }}>{fmtEur(r.debit_minor)}</td>
                        <td className="num" style={{ textAlign: 'right' }}>{fmtEur(r.credit_minor)}</td>
                        <td className="num" style={{ textAlign: 'right', fontWeight: 700 }}>
                          {fmtEur(Math.abs(r.debit_minor - r.credit_minor))} {r.debit_minor >= r.credit_minor ? 'S' : 'H'}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        )}

        {/* TAB 6: Double-Entry Journal */}
        {tab === 'ledger' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            {data.journal_moves.map((mv) => (
              <div key={mv.id} className="card">
                <div className="card-head" style={{ padding: '10px 16px' }}>
                  <div>
                    <strong className="mono">#{mv.id} · {mv.reference}</strong>
                    <span className="badge badge-ok" style={{ marginLeft: 8 }}>{mv.state}</span>
                  </div>
                  <span className="num" style={{ fontWeight: 700 }}>
                    {fmtEur(mv.total_debit_minor)} = {fmtEur(mv.total_credit_minor)}
                  </span>
                </div>
                <table className="data-table">
                  <tbody>
                    {mv.lines.map((l, idx) => (
                      <tr key={idx}>
                        <td className="mono" style={{ width: 90 }}>{l.account_code}</td>
                        <td>{l.account_name}</td>
                        <td className="num" style={{ textAlign: 'right', width: 130 }}>
                          {l.debit_minor > 0 ? fmtEur(l.debit_minor) : ''}
                        </td>
                        <td className="num" style={{ textAlign: 'right', width: 130 }}>
                          {l.credit_minor > 0 ? fmtEur(l.credit_minor) : ''}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* DIN 5008 Multi-Line Invoice & SEPA GiroCode Preview Modal */}
      {previewOrder && (
        <div className="modal-backdrop" onClick={() => setPreviewOrder(null)}>
          <div className="modal-card" style={{ maxWidth: 720 }} onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">DIN 5008 Invoice Preview · {previewOrder.reference}</h3>
              <button className="btn btn-sm" onClick={() => setPreviewOrder(null)}>Close</button>
            </div>
            <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', borderBottom: '2px solid var(--ink)', paddingBottom: 14 }}>
                <div>
                  <div style={{ fontWeight: 800, fontSize: 18 }}>{data.company.name}</div>
                  <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                    IBAN {data.company.iban} · BIC {data.company.bic}
                  </div>
                </div>
                <div style={{ textAlign: 'right' }}>
                  <div className="mono" style={{ fontWeight: 700, fontSize: 15 }}>{previewOrder.reference}</div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Rechnungsdatum: 08.12.2026</div>
                </div>
              </div>

              {previewLines.length > 0 && (
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Position</th>
                      <th style={{ textAlign: 'right' }}>Menge</th>
                      <th style={{ textAlign: 'right' }}>MwSt</th>
                      <th style={{ textAlign: 'right' }}>Brutto</th>
                    </tr>
                  </thead>
                  <tbody>
                    {previewLines.map((l) => (
                      <tr key={l.id}>
                        <td>{l.description}{l.discount_bps > 0 ? ` (−${l.discount_bps / 100}%)` : ''}</td>
                        <td className="num" style={{ textAlign: 'right' }}>{l.qty}</td>
                        <td className="num" style={{ textAlign: 'right' }}>{l.vat_rate_bps / 100}%</td>
                        <td className="num" style={{ textAlign: 'right', fontWeight: 600 }}>{fmtEur(l.line_gross_minor)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}

              <div style={{ display: 'grid', gridTemplateColumns: '1fr auto', gap: 18, alignItems: 'center' }}>
                <div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Rechnungsempfänger</div>
                  <div style={{ fontSize: 16, fontWeight: 700, marginBottom: 8 }}>{previewOrder.buyer_name}</div>
                  <div style={{ fontSize: 14 }}>
                    <strong>Gesamtbetrag Brutto: {fmtEur(previewOrder.gross_total_minor)}</strong>
                  </div>
                  <div style={{ marginTop: 14, display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                    <a className="btn btn-sm btn-primary" href={`/api/v2/orders/${previewOrder.id}/invoice.pdf`} target="_blank" rel="noreferrer">
                      <FileDown size={13} /> Download DIN 5008 PDF
                    </a>
                    <a className="btn btn-sm" href={`/api/v2/orders/${previewOrder.id}/xrechnung.xml`}>
                      <FileCode2 size={13} /> XRechnung 3.0 XML
                    </a>
                  </div>
                </div>

                <div style={{ textAlign: 'center', padding: 10, background: '#ffffff', borderRadius: 10, border: '1px solid var(--border)' }}>
                  <img
                    src={`/ui/orders/${previewOrder.id}/girocode.svg`}
                    alt="SEPA GiroCode QR"
                    style={{ width: 140, height: 140, display: 'block' }}
                  />
                  <div style={{ fontSize: 11, fontWeight: 700, color: '#111214', marginTop: 4 }}>
                    0%-Fee SEPA GiroCode
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Multi-Line Quote / Invoice Builder Modal */}
      {showNewOrder && (
        <div className="modal-backdrop" onClick={() => setShowNewOrder(false)}>
          <div className="modal-card" style={{ maxWidth: 860 }} onClick={(e) => e.stopPropagation()}>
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
                  <input className="input" required placeholder="Company or Guest Name" value={ordBuyer} onChange={(e) => setOrdBuyer(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Buyer VAT ID (optional)</label>
                  <input className="input mono" placeholder="DE..." value={ordVatId} onChange={(e) => setOrdVatId(e.target.value)} />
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

      {/* New Vendor Bill Modal */}
      {showNewBill && (
        <div className="modal-backdrop" onClick={() => setShowNewBill(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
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
                  <input className="input" required placeholder="e.g. Metro Cash & Carry" value={billSupplier} onChange={(e) => setBillSupplier(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1.2fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Venue</label>
                  <select className="select" value={billVenue} onChange={(e) => setBillVenue(e.target.value)}>
                    <option value="Tegeler Seeterrassen">Tegeler Seeterrassen</option>
                    <option value="Restaurant Neumanns">Restaurant Neumanns</option>
                    <option value="Neffes">Neffes</option>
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
                    <option value="700">7% (Food Supplies)</option>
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

      {/* CAMT.053 Import Modal */}
      {showCamtModal && (
        <div className="modal-backdrop" onClick={() => setShowCamtModal(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Import ISO 20022 CAMT.053 Bank Statement</h3>
              <button className="btn btn-sm" onClick={() => setShowCamtModal(false)}>Close</button>
            </div>
            <form onSubmit={handleImportCamt} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <textarea
                className="textarea mono"
                style={{ minHeight: 160 }}
                required
                placeholder="Paste ISO 20022 camt.053 XML..."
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

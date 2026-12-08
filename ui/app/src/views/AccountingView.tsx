import { useState } from 'react';
import {
  ArrowLeftRight,
  BookOpen,
  CheckCircle2,
  Download,
  FileCode2,
  Landmark,
  Plus,
  QrCode,
  Send,
  TrendingUp,
} from 'lucide-react';
import type { BankTransaction, BootstrapPayload, SalesOrder } from '../types';
import { fmtEur, fmtShortDate, parseEurToMinor, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AccountingView({ data, onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<'reconcile' | 'invoices' | 'reports' | 'ledger'>('reconcile');
  const [selectedTxId, setSelectedTxId] = useState<number>(
    data.bank_transactions.find((t) => !t.matched_ref)?.id ?? data.bank_transactions[0]?.id ?? 0
  );
  const [previewOrder, setPreviewOrder] = useState<SalesOrder | null>(null);
  const [showNewOrder, setShowNewOrder] = useState(false);
  const [showCamtModal, setShowCamtModal] = useState(false);

  const [ordRef, setOrdRef] = useState(`SO-2026-${String(data.orders.length + 10).padStart(3, '0')}`);
  const [ordBuyer, setOrdBuyer] = useState('');
  const [ordQty, setOrdQty] = useState('1');
  const [ordNet, setOrdNet] = useState('1500.00');
  const [ordVat, setOrdVat] = useState('1900');

  const [camtXml, setCamtXml] = useState('');
  const [sepaCreditor, setSepaCreditor] = useState('');
  const [sepaIban, setSepaIban] = useState('DE44500105175407324931');
  const [sepaEur, setSepaEur] = useState('1420.50');
  const [sepaCosign, setSepaCosign] = useState(true);

  const activeTx: BankTransaction | undefined =
    data.bank_transactions.find((t) => t.id === selectedTxId) ?? data.bank_transactions[0];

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

  const handleCreateOrder = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/orders', {
        reference: ordRef.trim(),
        buyer_name: ordBuyer.trim(),
        qty: Number.parseInt(ordQty, 10) || 1,
        unit_net_minor: parseEurToMinor(ordNet),
        vat_rate_bps: Number.parseInt(ordVat, 10) || 1900,
      });
      setShowNewOrder(false);
      setOrdBuyer('');
      onNotify(`Sales order ${ordRef} created`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleImportCamt = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ report?: { imported: number; duplicates: number; matched_invoices: number } }>(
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

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div className="tabs" style={{ marginBottom: 0, borderBottom: 0 }}>
          <button className={`tab-btn ${tab === 'reconcile' ? 'active' : ''}`} onClick={() => setTab('reconcile')}>
            <ArrowLeftRight size={14} /> Bank Reconciliation ({data.kpis.unmatched_bank_count})
          </button>
          <button className={`tab-btn ${tab === 'invoices' ? 'active' : ''}`} onClick={() => setTab('invoices')}>
            <QrCode size={14} /> Invoices &amp; GiroCode ({data.orders.length})
          </button>
          <button className={`tab-btn ${tab === 'reports' ? 'active' : ''}`} onClick={() => setTab('reports')}>
            <TrendingUp size={14} /> BWA / UStVA / Trial Balance
          </button>
          <button className={`tab-btn ${tab === 'ledger' ? 'active' : ''}`} onClick={() => setTab('ledger')}>
            <BookOpen size={14} /> Journal Entries ({data.journal_moves.length})
          </button>
        </div>

        <div style={{ display: 'flex', gap: 8 }}>
          <a className="btn btn-sm" href="/api/v1/export/datev.csv">
            <Download size={13} /> DATEV EXTF CSV
          </a>
          <button className="btn btn-sm btn-primary" onClick={() => setShowNewOrder(true)}>
            <Plus size={14} /> New Invoice / Order
          </button>
        </div>
      </div>

      <div style={{ borderTop: '1px solid var(--border)', paddingTop: 18 }}>
        {/* TAB 1: Odoo Enterprise Split-Screen Bank Reconciliation */}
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
                          <td
                            className="num"
                            style={{ fontWeight: 700, color: tx.is_credit ? 'var(--ok)' : 'var(--danger)' }}
                          >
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
                    {data.bank_transactions.length === 0 && (
                      <tr>
                        <td colSpan={4} style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 28 }}>
                          No bank transactions imported yet. Click &ldquo;Import CAMT.053 XML&rdquo;.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </div>

            {/* Right-Hand Reconciliation Workbench + SEPA pain.001 */}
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
                        <CheckCircle2 size={14} /> Matched to {activeTx.matched_ref} (Journal Move #{activeTx.move_id ?? 'posted'})
                      </div>
                    ) : (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                        <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--ink-muted)' }}>
                          Suggested Open Invoices / Orders
                        </div>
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
                            <button
                              className="btn btn-sm btn-ok"
                              onClick={() => void reconcileWith(activeTx, ord.reference)}
                            >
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

              {/* Outbound SEPA pain.001 Dual-Control Batch */}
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
                {data.sepa_batches.length > 0 && (
                  <div style={{ marginTop: 10, display: 'flex', flexDirection: 'column', gap: 4 }}>
                    {data.sepa_batches.slice(0, 3).map((b) => (
                      <div key={b.id} style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12, padding: '4px 0', borderTop: '1px solid var(--border)' }}>
                        <span>{b.creditor_name}</span>
                        <span className="num">{fmtEur(b.amount_minor)} · <strong>{b.outcome}</strong></span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>
        )}

        {/* TAB 2: Invoices & Live DIN 5008 + SEPA GiroCode Preview */}
        {tab === 'invoices' && (
          <div className="card">
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Reference</th>
                    <th>Customer</th>
                    <th>VAT</th>
                    <th>Gross Total</th>
                    <th>Status</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {data.orders.map((ord) => (
                    <tr key={ord.id}>
                      <td className="mono" style={{ fontWeight: 700 }}>{ord.reference}</td>
                      <td>{ord.buyer_name}</td>
                      <td className="num">{(ord.vat_rate_bps / 100).toFixed(0)}%</td>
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
                              await postJson(`/api/v2/orders/${ord.id}/confirm`);
                              onNotify(`Order ${ord.reference} confirmed`);
                              await onRefresh();
                            }}
                          >
                            Confirm
                          </button>
                        )}
                        {!ord.invoiced && ord.state !== 'draft' && (
                          <button
                            className="btn btn-sm btn-ok"
                            onClick={async () => {
                              await postJson(`/api/v2/orders/${ord.id}/invoice`);
                              onNotify(`EN 16931 invoice posted for ${ord.reference}`);
                              await onRefresh();
                            }}
                          >
                            Post Invoice
                          </button>
                        )}
                        <button className="btn btn-sm" onClick={() => setPreviewOrder(ord)}>
                          <QrCode size={13} /> DIN 5008 + GiroCode
                        </button>
                        <a className="btn btn-sm" href={`/api/v2/orders/${ord.id}/xrechnung.xml`}>
                          <FileCode2 size={13} /> XRechnung
                        </a>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* TAB 3: BWA / P&L / UStVA / SKR03 Trial Balance */}
        {tab === 'reports' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div className="kpi-grid">
              {[
                { label: 'Net Revenue (SKR03 8xxx)', val: totalRevenue, cls: 'ok' },
                { label: 'Bank & Cash (1000 / 1200)', val: totalBankCash, cls: 'info' },
                { label: 'Accounts Receivable (1400)', val: totalAr, cls: 'warn' },
                { label: 'VAT Output Liability (UStVA)', val: totalVatOut, cls: '' },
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

        {/* TAB 4: Double-Entry Journal Entries */}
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

      {/* DIN 5008 Invoice & Scannable SEPA GiroCode Preview Modal */}
      {previewOrder && (
        <div className="modal-backdrop" onClick={() => setPreviewOrder(null)}>
          <div className="modal-card" style={{ maxWidth: 680 }} onClick={(e) => e.stopPropagation()}>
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

              <div style={{ display: 'grid', gridTemplateColumns: '1fr auto', gap: 18, alignItems: 'center' }}>
                <div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Rechnungsempfänger</div>
                  <div style={{ fontSize: 16, fontWeight: 700, marginBottom: 12 }}>{previewOrder.buyer_name}</div>
                  <div style={{ fontSize: 13 }}>
                    Leistung: Bankett- &amp; Gastronomieleistungen ({previewOrder.qty}× à {fmtEur(previewOrder.unit_net_minor)} netto)
                  </div>
                  <div style={{ fontSize: 13, color: 'var(--ink-muted)', marginTop: 4 }}>
                    zzgl. {(previewOrder.vat_rate_bps / 100).toFixed(0)}% MwSt · <strong>Gesamtbetrag: {fmtEur(previewOrder.gross_total_minor)}</strong>
                  </div>
                  <div style={{ marginTop: 14, display: 'flex', gap: 8 }}>
                    <a className="btn btn-sm btn-primary" href={`/api/v2/orders/${previewOrder.id}/xrechnung.xml`}>
                      <FileCode2 size={13} /> Download XRechnung 3.0 XML
                    </a>
                    <button className="btn btn-sm" onClick={() => window.print()}>
                      Print / Save PDF
                    </button>
                  </div>
                </div>

                <div style={{ textAlign: 'center', padding: 10, background: '#ffffff', borderRadius: 10, border: '1px solid var(--border)' }}>
                  <img
                    src={`/ui/orders/${previewOrder.id}/girocode.svg`}
                    alt="SEPA GiroCode QR"
                    style={{ width: 148, height: 148, display: 'block' }}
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

      {/* New Invoice Modal */}
      {showNewOrder && (
        <div className="modal-backdrop" onClick={() => setShowNewOrder(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Create Sales Order / Invoice</h3>
              <button className="btn btn-sm" onClick={() => setShowNewOrder(false)}>Close</button>
            </div>
            <form onSubmit={handleCreateOrder} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 12 }}>
                <div>
                  <label className="field-label">Reference</label>
                  <input className="input mono" required value={ordRef} onChange={(e) => setOrdRef(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Customer / Buyer</label>
                  <input className="input" required placeholder="Company or Guest Name" value={ordBuyer} onChange={(e) => setOrdBuyer(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '80px 1fr 1fr', gap: 12 }}>
                <div>
                  <label className="field-label">Qty</label>
                  <input className="input num" type="number" min={1} value={ordQty} onChange={(e) => setOrdQty(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Unit Net (EUR)</label>
                  <input className="input num" value={ordNet} onChange={(e) => setOrdNet(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">German VAT</label>
                  <select className="select" value={ordVat} onChange={(e) => setOrdVat(e.target.value)}>
                    <option value="1900">19% (Dine-In / Banquet)</option>
                    <option value="700">7% (Takeaway Food)</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewOrder(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Create Order</button>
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

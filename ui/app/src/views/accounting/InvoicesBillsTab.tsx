import { useState } from 'react';
import { CheckCircle2, FileCode2, FileDown, Plus, QrCode, RotateCcw } from 'lucide-react';
import type { BootstrapPayload, SalesOrder } from '../../types';
import { fmtEur, fmtShortDate, humanizeEnum, postJson } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';

interface Props {
  mode: 'invoices' | 'bills';
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onOpenNewBill: () => void;
}

export function InvoicesBillsTab({ mode, data, onRefresh, onNotify, onOpenNewBill }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const presetLower = (data.company?.preset ?? '').toLowerCase();
  const isSkr04Like = ['skr04', 'gmbh_skr04', 'skr42', 'ngo_skr42', 'de_skr04', 'de_skr42', 'de_uni_drittmittel'].includes(presetLower);
  const chartLabel = presetLower.includes('skr42') || presetLower.includes('ngo') ? 'SKR42' : presetLower.includes('drittmittel') ? 'Drittmittel' : isSkr04Like ? 'SKR04' : 'SKR03';
  const isHospitality = Boolean(data.modules?.allowed_routes?.includes('pos') || data.modules?.allowed_routes?.includes('banquet'));
  const [previewOrder, setPreviewOrder] = useState<SalesOrder | null>(null);
  useEscapeKey(Boolean(previewOrder), () => setPreviewOrder(null));
  const previewLines = previewOrder
    ? (data.order_lines ?? []).filter((l) => l.order_id === previewOrder.id)
    : [];

  return (
    <>
      {mode === 'invoices' ? (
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
                        {canMutate && ord.state === 'draft' && (
                          <button type="button"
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
                        {canMutate && !ord.invoiced && ord.state !== 'draft' && (
                          <button type="button"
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
                        {canMutate && ord.invoiced && (
                          <button type="button"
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
                        <button type="button" className="btn btn-sm" onClick={() => setPreviewOrder(ord)}>
                          <QrCode size={13} /> Preview
                        </button>
                        <a className="btn btn-sm" href={`/api/v2/orders/${ord.id}/invoice.pdf`} target="_blank" rel="noreferrer">
                          <FileDown size={13} /> PDF
                        </a>
                        <a className="btn btn-sm" href={`/api/v3/orders/${ord.id}/zugferd.pdf`} target="_blank" rel="noreferrer" title="Hybrid EN 16931 ZUGFeRD 2.3 PDF/A-3">
                          <FileDown size={13} /> ZUGFeRD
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
      ) : (
        <div className="card">
          <div className="card-head">
            <h3 className="card-title">Vendor Bills (Eingangsrechnungen · {chartLabel})</h3>
            {canMutate && (
              <button type="button" className="btn btn-primary btn-sm" onClick={onOpenNewBill}>
                <Plus size={13} /> New Vendor Bill
              </button>
            )}
          </div>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Reference</th>
                  <th>Supplier &amp; {isHospitality ? 'Venue' : 'Location'}</th>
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
                      ) : canMutate ? (
                        <button type="button"
                          className="btn btn-sm btn-ok"
                          onClick={async () => {
                            try {
                              await postJson(`/api/v2/vendor-bills/${b.id}/post`);
                              onNotify(`Posted vendor bill ${b.reference} to ${chartLabel}`);
                              await onRefresh();
                            } catch (err) {
                              onNotify(String(err), true);
                            }
                          }}
                        >
                          Post to {chartLabel}
                        </button>
                      ) : (
                        <span className="badge badge-neutral">{humanizeEnum(b.state)}</span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {previewOrder && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={`DIN 5008 Invoice Preview ${previewOrder.reference}`}>
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setPreviewOrder(null)} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 720 }}>
            <div className="card-head">
              <h3 className="card-title">DIN 5008 Invoice Preview · {previewOrder.reference}</h3>
              <button type="button" className="btn btn-sm" onClick={() => setPreviewOrder(null)}>Close</button>
            </div>
            <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', borderBottom: '2px solid var(--ink)', paddingBottom: 14 }}>
                <div>
                  <div style={{ fontWeight: 800, fontSize: 18 }}>{data.company.name}</div>
                  <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                    IBAN {data.company.iban} · BIC {data.company.bic}
                  </div>
                </div>
                <div style={{ textAlign: 'end' }}>
                  <div className="mono" style={{ fontWeight: 700, fontSize: 15 }}>{previewOrder.reference}</div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                    Rechnungsdatum: {new Date().toLocaleDateString('de-DE')}
                  </div>
                </div>
              </div>

              {previewLines.length > 0 && (
                <div className="table-wrap">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Position</th>
                      <th style={{ textAlign: 'end' }}>Menge</th>
                      <th style={{ textAlign: 'end' }}>MwSt</th>
                      <th style={{ textAlign: 'end' }}>Brutto</th>
                    </tr>
                  </thead>
                  <tbody>
                    {previewLines.map((l) => (
                      <tr key={l.id}>
                        <td>{l.description}{l.discount_bps > 0 ? ` (−${l.discount_bps / 100}%)` : ''}</td>
                        <td className="num" style={{ textAlign: 'end' }}>{l.qty}</td>
                        <td className="num" style={{ textAlign: 'end' }}>{l.vat_rate_bps / 100}%</td>
                        <td className="num" style={{ textAlign: 'end', fontWeight: 600 }}>{fmtEur(l.line_gross_minor)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                </div>
              )}

              <div className="form-grid-2" style={{ alignItems: 'center' }}>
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
                    src={`/api/v2/orders/${previewOrder.id}/girocode.svg`}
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
    </>
  );
}

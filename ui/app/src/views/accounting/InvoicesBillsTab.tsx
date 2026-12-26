import { useRef, useState } from 'react';
import { BellRing, CheckCircle2, FileCode2, FileDown, Landmark, Plus, QrCode, RotateCcw, Upload } from 'lucide-react';
import type { BootstrapPayload, SalesOrder, VendorBill } from '../../types';
import { fmtEur, fmtShortDate, getJson, humanizeEnum, postJson, uploadBinaryWithGuard } from '../../api';
import { Modal } from '../../components/Modal';

interface MahnungHistoryRow {
  id: number;
  stage: number;
  principal_minor: number;
  fee_minor: number;
  interest_minor: number;
  total_due_minor: number;
  due_date: string;
  doc_vault_id?: number | null;
  created_at: string;
}

interface Props {
  mode: 'invoices' | 'bills';
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onOpenNewBill: () => void;
  onPrepareSepa?: (prefill: { creditor: string; iban: string; amountEur: string }) => void;
}

export function InvoicesBillsTab({ mode, data, onRefresh, onNotify, onOpenNewBill, onPrepareSepa }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const presetLower = (data.company?.preset ?? '').toLowerCase();
  const isSkr04Like = ['skr04', 'gmbh_skr04', 'skr42', 'ngo_skr42', 'de_skr04', 'de_skr42', 'de_uni_drittmittel'].includes(presetLower);
  const chartLabel = presetLower.includes('skr42') || presetLower.includes('ngo') ? 'SKR42' : presetLower.includes('drittmittel') ? 'Drittmittel' : isSkr04Like ? 'SKR04' : 'SKR03';
  const isHospitality = Boolean(data.modules?.allowed_routes?.includes('pos') || data.modules?.allowed_routes?.includes('banquet'));
  const [previewOrder, setPreviewOrder] = useState<SalesOrder | null>(null);
  const [mahnungOrder, setMahnungOrder] = useState<SalesOrder | null>(null);
  const [mahnungStage, setMahnungStage] = useState<1 | 2 | 3>(1);
  const [mahnungOverdueDays, setMahnungOverdueDays] = useState('14');
  const [mahnungNote, setMahnungNote] = useState('');
  const [mahnungHistory, setMahnungHistory] = useState<MahnungHistoryRow[]>([]);
  const [mahnungBusy, setMahnungBusy] = useState(false);
  const [mahnungErr, setMahnungErr] = useState('');
  const [importingEinvoice, setImportingEinvoice] = useState(false);
  const einvoiceInputRef = useRef<HTMLInputElement | null>(null);
  const mahnungReqRef = useRef(0);

  const previewLines = previewOrder ? (data.order_lines ?? []).filter((l) => l.order_id === previewOrder.id) : [];

  const openMahnungModal = async (ord: SalesOrder) => {
    const reqId = ++mahnungReqRef.current;
    setMahnungOrder(ord);
    setMahnungNote('');
    setMahnungErr('');
    setMahnungHistory([]);
    try {
      const res = await getJson<{ mahnungen?: MahnungHistoryRow[] }>(`/api/v3/accounting/orders/${ord.id}/mahnungen`);
      if (reqId !== mahnungReqRef.current) return;
      const list = Array.isArray(res.mahnungen) ? res.mahnungen : [];
      setMahnungHistory(list);
      const maxStage = list.reduce((m, r) => Math.max(m, r.stage), 0);
      setMahnungStage((Math.min(3, maxStage + 1) || 1) as 1 | 2 | 3);
    } catch {
      if (reqId === mahnungReqRef.current) setMahnungStage(1);
    }
  };

  const issueMahnung = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!mahnungOrder) return;
    setMahnungBusy(true);
    setMahnungErr('');
    try {
      const overdueDays = Math.max(0, Number.parseInt(mahnungOverdueDays, 10) || 0);
      const res = await postJson<{
        result?: { doc_filename?: string; mahnung?: { stage: number; total_due_minor: number } };
      }>(`/api/v3/accounting/orders/${mahnungOrder.id}/mahnung`, {
        stage: mahnungStage,
        overdue_days: overdueDays,
        note: mahnungNote.trim(),
      });
      const label = mahnungStage === 1 ? 'Zahlungserinnerung' : mahnungStage === 2 ? '1. Mahnung' : '2. Mahnung';
      onNotify(`${label} issued & archived (${res.result?.doc_filename ?? 'PDF'}) · Total ${fmtEur(res.result?.mahnung?.total_due_minor ?? mahnungOrder.gross_total_minor)}`);
      setMahnungOrder(null);
      await onRefresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setMahnungErr(msg);
      onNotify(msg, true);
    } finally {
      setMahnungBusy(false);
    }
  };

  const handleImportEinvoice = async (file?: File) => {
    if (!file) return;
    setImportingEinvoice(true);
    try {
      const buf = await file.arrayBuffer();
      const j = await uploadBinaryWithGuard<{
        ok?: boolean;
        created_new?: boolean;
        bill?: VendorBill;
      }>(
        `/api/v3/accounting/einvoice-import?filename=${encodeURIComponent(file.name)}`,
        buf,
        file.type || 'application/octet-stream',
      );
      onNotify(
        j.created_new
          ? `E-Rechnung auto-drafted: ${j.bill?.supplier_name ?? ''} (${fmtEur(j.bill?.gross_minor ?? 0)})`
          : `E-Rechnung archived (existing bill ${j.bill?.reference ?? ''} linked)`,
      );
      await onRefresh();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setMahnungErr(msg);
      onNotify(msg, true);
    } finally {
      setImportingEinvoice(false);
      if (einvoiceInputRef.current) einvoiceInputRef.current.value = '';
    }
  };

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
                          <button type="button" className="btn btn-sm" onClick={async () => {
                            try { await postJson(`/api/v2/orders/${ord.id}/confirm`); onNotify(`Order ${ord.reference} confirmed`); await onRefresh(); }
                            catch (err) { onNotify(String(err), true); }
                          }}>
                            Confirm
                          </button>
                        )}
                        {canMutate && !ord.invoiced && ord.state !== 'draft' && (
                          <button type="button" className="btn btn-sm btn-ok" onClick={async () => {
                            try { await postJson(`/api/v2/orders/${ord.id}/invoice`); onNotify(`EN 16931 invoice posted for ${ord.reference}`); await onRefresh(); }
                            catch (err) { onNotify(String(err), true); }
                          }}>
                            Post Invoice
                          </button>
                        )}
                        {canMutate && ord.invoiced && ord.state !== 'cancelled' && (
                          <>
                            {ord.state !== 'paid' && (
                              <button type="button" className="btn btn-sm" onClick={() => void openMahnungModal(ord)} data-testid={`mahnung-btn-${ord.id}`}>
                                <BellRing size={12} /> Mahnung
                              </button>
                            )}
                            <button type="button" className="btn btn-sm" onClick={async () => {
                              try {
                                const res = await postJson<{ credit_note_ref?: string }>(`/api/v2/orders/${ord.id}/credit-note`, { reason: `Storno for ${ord.reference}` });
                                onNotify(`Issued German Storno / Credit Note ${res.credit_note_ref ?? ''}`);
                                await onRefresh();
                              } catch (err) { onNotify(String(err), true); }
                            }}>
                              <RotateCcw size={12} /> Storno
                            </button>
                          </>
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
          <div className="card-head" style={{ flexWrap: 'wrap', gap: 8 }}>
            <h3 className="card-title">Vendor Bills (Eingangsrechnungen · {chartLabel})</h3>
            {canMutate && (
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <input
                  ref={einvoiceInputRef}
                  type="file"
                  aria-label="Upload E-Rechnung XML or ZUGFeRD PDF"
                  accept=".xml,.pdf,application/xml,text/xml,application/pdf"
                  hidden
                  onChange={(e) => void handleImportEinvoice(e.target.files?.[0])}
                  data-testid="einvoice-upload-input"
                />
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={importingEinvoice}
                  onClick={() => einvoiceInputRef.current?.click()}
                  data-testid="einvoice-import-btn"
                >
                  <Upload size={13} /> {importingEinvoice ? 'Parsing…' : 'Import E-Rechnung (.xml / .pdf)'}
                </button>
                <button type="button" className="btn btn-primary btn-sm" onClick={onOpenNewBill}>
                  <Plus size={13} /> New Vendor Bill
                </button>
              </div>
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
                    <td className="mono" style={{ fontWeight: 700 }}>
                      <div>{b.reference}</div>
                      {b.einvoice_format && (
                        <span className="badge badge-info" style={{ fontSize: 10.5, marginTop: 3 }}>
                          {b.einvoice_format.includes('zugferd') ? 'ZUGFeRD' : 'XRechnung'}
                        </span>
                      )}
                    </td>
                    <td>
                      <div style={{ fontWeight: 600 }}>{b.supplier_name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {b.venue_name}
                        {b.supplier_iban ? ` · ${b.supplier_iban}` : ''}
                      </div>
                    </td>
                    <td className="num" style={{ fontSize: 12 }}>
                      {fmtShortDate(b.bill_date)} · Due {fmtShortDate(b.due_date)}
                    </td>
                    <td className="num" style={{ fontSize: 12 }}>
                      {fmtEur(b.net_minor)} ({(b.vat_rate_bps / 100).toFixed(0)}%)
                    </td>
                    <td className="num" style={{ fontWeight: 700 }}>{fmtEur(b.gross_minor)}</td>
                    <td style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                      {b.state === 'posted' ? (
                        <span className="badge badge-ok">
                          <CheckCircle2 size={11} /> Posted GL #{b.move_id}
                        </span>
                      ) : canMutate ? (
                        <button type="button" className="btn btn-sm btn-ok" onClick={async () => {
                          try { await postJson(`/api/v2/vendor-bills/${b.id}/post`); onNotify(`Posted vendor bill ${b.reference} to ${chartLabel}`); await onRefresh(); }
                          catch (err) { onNotify(String(err), true); }
                        }}>
                          Post to {chartLabel}
                        </button>
                      ) : (
                        <span className="badge badge-neutral">{humanizeEnum(b.state)}</span>
                      )}
                      {canMutate && b.supplier_iban && onPrepareSepa && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => onPrepareSepa({
                            creditor: b.supplier_name,
                            iban: b.supplier_iban ?? '',
                            amountEur: (b.gross_minor / 100).toFixed(2),
                          })}
                          data-testid={`prepare-sepa-btn-${b.id}`}
                        >
                          <Landmark size={12} /> Prepare SEPA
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

      <Modal
        open={Boolean(previewOrder)}
        onClose={() => setPreviewOrder(null)}
        ariaLabel={`DIN 5008 Invoice Preview ${previewOrder?.reference ?? ''}`}
        title={`DIN 5008 Invoice Preview · ${previewOrder?.reference ?? ''}`}
        maxWidth={720}
      >
        {previewOrder && (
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
                  Rechnungsdatum: {fmtShortDate(previewOrder.issued_at || previewOrder.created_at || new Date().toISOString())}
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
                <img src={`/api/v2/orders/${previewOrder.id}/girocode.svg`} alt="SEPA GiroCode QR" style={{ width: 140, height: 140, display: 'block', margin: '0 auto' }} />
                <div style={{ fontSize: 11, fontWeight: 700, color: '#111214', marginTop: 4 }}>0%-Fee SEPA GiroCode</div>
              </div>
            </div>
          </div>
        )}
      </Modal>

      <Modal
        open={Boolean(mahnungOrder)}
        onClose={() => setMahnungOrder(null)}
        ariaLabel="Issue German Mahnung"
        title={`German Mahnung (Dunning) · ${mahnungOrder?.reference ?? ''}`}
        subtitle="Generates a DIN 5008 PDF with SEPA GiroCode QR, archives it in GoBD Vault, and stages a safe email draft"
        maxWidth={560}
        testId="mahnung-modal"
      >
        {mahnungOrder && (
          <form onSubmit={issueMahnung} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 13 }}>
              <strong>{mahnungOrder.buyer_name}</strong> · Principal <span className="num">{fmtEur(mahnungOrder.gross_total_minor)}</span>
            </div>
            {mahnungErr && (
              <div role="alert" className="consequence-strip blocked">{mahnungErr}</div>
            )}
            <div className="form-grid-2">
              <label style={{ display: 'block' }}>
                <span className="field-label">Dunning Stage (Mahnstufe)</span>
                <select className="select" value={mahnungStage} onChange={(e) => setMahnungStage(Number(e.target.value) as 1 | 2 | 3)}>
                  <option value={1}>Stage 1: Zahlungserinnerung (€0 fee)</option>
                  <option value={2}>Stage 2: 1. Mahnung (€5 fee + § 288 BGB)</option>
                  <option value={3}>Stage 3: 2. Mahnung / Letzte Frist (€10 fee)</option>
                </select>
              </label>
              <label style={{ display: 'block' }}>
                <span className="field-label">Days Overdue (Verzugstage)</span>
                <input className="input num" type="number" min={0} max={3650} value={mahnungOverdueDays} onChange={(e) => setMahnungOverdueDays(e.target.value)} />
              </label>
            </div>
            <label style={{ display: 'block' }}>
              <span className="field-label">Optional Note on PDF</span>
              <input className="input" placeholder="e.g. Bitte überweisen Sie unter Angabe der Rechnungsnummer" value={mahnungNote} onChange={(e) => setMahnungNote(e.target.value)} />
            </label>
            {mahnungHistory.length > 0 && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <span className="field-label">Previously Issued ({mahnungHistory.length})</span>
                {mahnungHistory.map((m) => (
                  <div key={m.id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12, padding: '6px 8px', borderRadius: 6, background: 'var(--surface-2)' }}>
                    <span>Stage {m.stage} · Due {fmtShortDate(m.due_date)} · <strong className="num">{fmtEur(m.total_due_minor)}</strong></span>
                    {m.doc_vault_id && (
                      <a className="btn btn-sm" href={`/api/v2/docs/${m.doc_vault_id}/file`} target="_blank" rel="noreferrer">PDF</a>
                    )}
                  </div>
                ))}
              </div>
            )}
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
              <button type="button" className="btn" onClick={() => setMahnungOrder(null)}>Cancel</button>
              <button type="submit" className="btn btn-primary" disabled={mahnungBusy} data-testid="mahnung-submit-btn">
                {mahnungBusy ? 'Issuing…' : 'Issue DIN 5008 Mahnung PDF'}
              </button>
            </div>
          </form>
        )}
      </Modal>
    </>
  );
}

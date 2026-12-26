import { useEffect, useMemo, useRef, useState } from 'react';
import { Download, ExternalLink, FileSpreadsheet, FileText, Folder, Lock, Pencil, Receipt, Save, Search, ShieldCheck, UploadCloud } from 'lucide-react';
import type { BootstrapPayload, DocVaultRow } from '../types';
import { downloadWithRole, fetchDocDetail, fmtEur, parseEurToMinor, postJson, uploadDocumentFile } from '../api';
import { IntakeQueuePanel } from '../components/IntakeQueuePanel';

interface Props {
  data: BootstrapPayload;
  focusId?: number | null;
  onClearFocus?: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const FOLDER_LABELS: Record<string, string> = {
  '01_Eingangsrechnungen': '01 Eingangsrechnungen',
  '02_Ausgangsrechnungen': '02 Ausgangsrechnungen',
  '03_Kontoauszuege': '03 Kontoauszüge',
  '04_Steuer_Finanzamt_DATEV': '04 Steuer & DATEV',
  '05_Vertraege_Miete': '05 Verträge & Miete',
  '06_Personal_Lohn': '06 Personal & Lohn',
  '07_Events_Bankett': '07 Events & Bankett',
  '08_Kasse_POS_TSE': '08 Kasse & TSE',
  '09_Sonstiges': '09 Sonstiges',
};

const GOBD_FOLDERS = Object.keys(FOLDER_LABELS);

export function DocumentsView({ data, focusId, onClearFocus, onRefresh, onNotify }: Props) {
  const hasPos = Boolean(data.modules?.enabled_ids?.includes('hospitality-pos'));
  const hasBanquet = Boolean(data.modules?.enabled_ids?.includes('banquet-events'));
  const isHospitality = hasPos || hasBanquet;
  const visibleFolders = GOBD_FOLDERS.filter((f) => {
    const hasDocs = data.documents.some((d) => d.folder === f);
    if (f === '08_Kasse_POS_TSE' && !hasPos && !hasDocs) return false;
    if (f === '07_Events_Bankett' && !hasBanquet && !hasDocs) return false;
    return true;
  });
  const [selectedFolder, setSelectedFolder] = useState<string>('ALL');
  const [search, setSearch] = useState('');
  const [selectedDocId, setSelectedDocId] = useState<number>(data.documents[0]?.id ?? 0);
  const [detailText, setDetailText] = useState<string>('');
  const [dragOver, setDragOver] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [editing, setEditing] = useState(false);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const [edFolder, setEdFolder] = useState('');
  const [edVenue, setEdVenue] = useState('');
  const [edCounterparty, setEdCounterparty] = useState('');
  const [edDate, setEdDate] = useState('');
  const [edRef, setEdRef] = useState('');
  const [edAmount, setEdAmount] = useState('');
  const [edSummary, setEdSummary] = useState('');

  useEffect(() => {
    if (focusId) {
      setSelectedDocId(focusId);
      setSelectedFolder('ALL');
      onClearFocus?.();
    }
  }, [focusId, onClearFocus]);

  const filtered = useMemo(() => {
    const s = search.trim().toLowerCase();
    return data.documents.filter((d) => {
      if (selectedFolder !== 'ALL' && d.folder !== selectedFolder) return false;
      if (!s) return true;
      return (
        d.canonical_rel_path.toLowerCase().includes(s) ||
        d.original_name.toLowerCase().includes(s) ||
        d.counterparty.toLowerCase().includes(s) ||
        d.venue.toLowerCase().includes(s) ||
        d.summary.toLowerCase().includes(s)
      );
    });
  }, [data.documents, selectedFolder, search]);

  const activeDoc: DocVaultRow | undefined =
    filtered.find((d) => d.id === selectedDocId) ?? data.documents.find((d) => d.id === selectedDocId) ?? filtered[0];

  useEffect(() => {
    if (!activeDoc) { setDetailText(''); return; }
    let active = true;
    setDetailText('');
    setEditing(false); setEdFolder(activeDoc.folder); setEdVenue(activeDoc.venue); setEdCounterparty(activeDoc.counterparty);
    setEdDate(activeDoc.doc_date); setEdRef(activeDoc.doc_ref); setEdAmount((activeDoc.amount_minor / 100).toFixed(2)); setEdSummary(activeDoc.summary);
    void fetchDocDetail(activeDoc.id)
      .then((res) => { if (active) setDetailText(res.extracted_text); })
      .catch((err: unknown) => { if (active) { setDetailText(''); onNotify(err instanceof Error ? err.message : String(err), true); } });
    return () => { active = false; };
  }, [activeDoc?.id, onNotify]);

  const handleFiles = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    setUploading(true);
    try {
      let lastId = selectedDocId;
      for (const file of Array.from(files)) {
        const res = await uploadDocumentFile(file);
        lastId = res.result.document.id;
        onNotify(`Auto-sorted '${file.name}' → ${res.result.document.canonical_rel_path}`);
      }
      await onRefresh();
      setSelectedDocId(lastId);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setUploading(false);
    }
  };

  const handleSaveMeta = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeDoc) return;
    try {
      await postJson(`/api/v2/docs/${activeDoc.id}/edit`, {
        folder: edFolder,
        venue: edVenue.trim(),
        counterparty: edCounterparty.trim(),
        doc_date: edDate.trim(),
        doc_ref: edRef.trim(),
        amount_minor: parseEurToMinor(edAmount),
        summary: edSummary.trim(),
      });
      setEditing(false);
      onNotify(`Re-filed document into ${edFolder}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const createVendorBill = async (doc: DocVaultRow) => {
    try {
      const res = await postJson<{ bill?: { reference: string } }>(`/api/v2/docs/${doc.id}/to-vendor-bill`);
      onNotify(`Created Vendor Bill ${res.bill?.reference ?? ''} in Accounting`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const createDraftOrder = async (doc: DocVaultRow) => {
    try {
      const res = await postJson<{ order?: { reference: string } }>(`/api/v2/docs/${doc.id}/to-order`);
      onNotify(`Created draft Sales Order ${res.order?.reference ?? ''}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const isPdf = activeDoc?.canonical_filename.toLowerCase().endsWith('.pdf');
  const isImage = activeDoc && /\.(png|jpe?g)$/i.test(activeDoc.canonical_filename);

  return (
    <div className="docs-grid">
      <div className="card" style={{ padding: 12 }}>
        <div style={{ fontWeight: 700, fontSize: 13, padding: '4px 8px 10px' }}>GoBD Vault Folders</div>
        <button
          type="button"
          aria-pressed={selectedFolder === 'ALL'}
          className={`nav-item ${selectedFolder === 'ALL' ? 'active' : ''}`}
          onClick={() => setSelectedFolder('ALL')}
        >
          <Folder size={15} />
          <span>All Documents</span>
          <span className="nav-badge">{data.documents.length}</span>
        </button>
        {visibleFolders.map((folder) => {
          const count = data.documents.filter((d) => d.folder === folder).length;
          return (
            <button
              key={folder}
              type="button"
              aria-pressed={selectedFolder === folder}
              className={`nav-item ${selectedFolder === folder ? 'active' : ''}`}
              onClick={() => setSelectedFolder(folder)}
            >
              <Folder size={15} style={{ flexShrink: 0 }} />
              <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', fontSize: 12.5 }}>
                {FOLDER_LABELS[folder] ?? folder}
              </span>
              <span className="nav-badge">{count}</span>
            </button>
          );
        })}

        {data.session?.role !== 'ai_agent' && (
          <div style={{ borderTop: '1px solid var(--border)', marginTop: 12, paddingTop: 12 }}>
            <button
              type="button"
              className="btn btn-sm"
              style={{ width: '100%' }}
              onClick={() =>
                void downloadWithRole('/api/v2/export/gobd-bundle.json', 'statera-gobd-bundle.json').catch((err) =>
                  onNotify(err instanceof Error ? err.message : String(err), true)
                )
              }
            >
              <Download size={13} /> Steuerberater GoBD Export
            </button>
          </div>
        )}
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 14, minWidth: 0 }}>
        <IntakeQueuePanel data={data} onRefresh={onRefresh} onNotify={onNotify} />

        {Boolean(data.capabilities?.mutate_ledger) && (
        <>
          <input
            ref={fileRef}
            type="file"
            multiple
            accept=".pdf,.png,.jpg,.jpeg,.txt,.xml,.csv"
            style={{ display: 'none' }}
            aria-label="Upload documents"
            onChange={(e) => void handleFiles(e.target.files)}
          />
          <button
            type="button"
            className={`dropzone ${dragOver ? 'active' : ''}`}
            style={{ width: '100%', font: 'inherit', color: 'inherit', padding: '14px 18px', display: 'flex', alignItems: 'center', gap: 14, textAlign: 'start' }}
            onDragOver={(e) => {
              e.preventDefault();
              setDragOver(true);
            }}
            onDragLeave={() => setDragOver(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragOver(false);
              void handleFiles(e.dataTransfer.files);
            }}
            onClick={() => fileRef.current?.click()}
          >
            <UploadCloud size={22} style={{ color: 'var(--brand)', flexShrink: 0 }} />
            <div>
              <div style={{ fontWeight: 700, fontSize: 13.5 }}>
                {uploading ? 'Reading text, sorting & filing safely…' : 'Drop invoices, PDFs, scans, bank statements or contracts'}
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                Reads PDFs and scans automatically and files them into the right GoBD folder.
              </div>
            </div>
          </button>
        </>
        )}

        <div className="card">
          <div className="card-head">
            <div style={{ position: 'relative', flex: 1, maxWidth: 340 }}>
              <Search size={14} style={{ position: 'absolute', insetInlineStart: 10, top: 11, color: 'var(--ink-muted)' }} />
              <input
                className="input"
                aria-label={isHospitality ? 'Search documents, suppliers, venues, or invoice numbers' : 'Search documents, suppliers, units, or invoice numbers'}
                style={{ paddingInlineStart: 32 }}
                placeholder={isHospitality ? 'Search inside PDFs, suppliers, venues or invoice #…' : 'Search inside PDFs, suppliers, units or invoice #…'}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
            <span className="badge badge-ok">
              <Lock size={11} /> GoBD Immutable
            </span>
          </div>

          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Document</th>
                  <th>Counterparty &amp; {isHospitality ? 'Venue' : 'Unit'}</th>
                  <th style={{ textAlign: 'end' }}>Amount</th>
                </tr>
              </thead>
              <tbody>
                {filtered.map((doc) => {
                  const selected = activeDoc?.id === doc.id;
                  return (
                    <tr
                      key={doc.id}
                      onClick={() => setSelectedDocId(doc.id)}
                      style={{
                        cursor: 'pointer',
                        background: selected ? 'var(--brand-soft)' : undefined,
                      }}
                    >
                      <td style={{ maxWidth: 220 }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                          <FileText size={15} style={{ color: 'var(--brand)', flexShrink: 0 }} />
                          <div style={{ minWidth: 0, overflow: 'hidden' }}>
                            <button
                              type="button"
                              className="row-link-btn"
                              style={{ fontWeight: 600, fontSize: 13, maxWidth: '100%', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                              title={doc.canonical_filename}
                              onClick={(e) => { e.stopPropagation(); setSelectedDocId(doc.id); }}
                            >
                              {doc.doc_ref || doc.original_name || doc.canonical_filename}
                            </button>
                            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                              {(FOLDER_LABELS[doc.folder] ?? doc.folder).replace(/^\d+\s+/, '')}, {doc.doc_date}
                            </div>
                          </div>
                        </div>
                      </td>
                      <td style={{ maxWidth: 185, overflow: 'hidden' }}>
                        <div style={{ fontWeight: 600, fontSize: 12.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={doc.counterparty}>
                          {doc.counterparty.replace(/-/g, ' ')}
                        </div>
                        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={doc.venue}>
                          {doc.venue.replace(/-/g, ' ')}
                        </div>
                      </td>
                      <td className="num" style={{ fontWeight: 600, textAlign: 'end', whiteSpace: 'nowrap' }}>
                        {doc.amount_minor > 0 ? fmtEur(doc.amount_minor) : '—'}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      {/* Column 3: Live Document Previewer, Metadata Editor & Vendor Bill Action */}
      <div className="card" style={{ position: 'sticky', top: 72 }}>
        {activeDoc ? (
          <>
            <div className="card-head">
              <div style={{ minWidth: 0 }}>
                <div style={{ fontWeight: 700, fontSize: 13.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {activeDoc.canonical_filename}
                </div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{FOLDER_LABELS[activeDoc.folder] ?? activeDoc.folder}</div>
              </div>
              <div style={{ display: 'flex', gap: 6 }}>
                {Boolean(data.capabilities?.mutate_ledger) && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => setEditing((v) => !v)}
                    title="Edit metadata / re-file"
                    aria-label="Edit document metadata"
                  >
                    <Pencil size={13} />
                  </button>
                )}
                <a
                  className="btn btn-sm"
                  href={`/api/v2/docs/${activeDoc.id}/file`}
                  target="_blank"
                  rel="noreferrer"
                  title="Open raw file"
                  aria-label="Open raw document file"
                >
                  <ExternalLink size={13} />
                </a>
              </div>
            </div>

            <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              <div style={{ border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', overflow: 'hidden', background: 'var(--surface-2)' }}>
                {isPdf ? (
                  <iframe
                    src={`/api/v2/docs/${activeDoc.id}/file`}
                    title={activeDoc.canonical_filename}
                    style={{ width: '100%', height: 220, border: 0 }}
                  />
                ) : isImage ? (
                  <img
                    src={`/api/v2/docs/${activeDoc.id}/file`}
                    alt={activeDoc.canonical_filename}
                    style={{ width: '100%', maxHeight: 220, objectFit: 'contain', display: 'block' }}
                  />
                ) : (
                  <pre
                    className="mono"
                    style={{
                      margin: 0,
                      padding: 12,
                      maxHeight: 190,
                      overflow: 'auto',
                      whiteSpace: 'pre-wrap',
                      fontSize: 11.5,
                      color: 'var(--ink-secondary)',
                    }}
                  >
                    {detailText || activeDoc.summary}
                  </pre>
                )}
              </div>

              {editing ? (
                <form onSubmit={handleSaveMeta} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <div>
                    <label htmlFor="doc-ed-folder" className="field-label">GoBD Folder</label>
                    <select id="doc-ed-folder" className="select" aria-label="GoBD document folder" value={edFolder} onChange={(e) => setEdFolder(e.target.value)}>
                      {(edFolder && !visibleFolders.includes(edFolder) ? [edFolder, ...visibleFolders] : visibleFolders).map((f) => (
                        <option key={f} value={f}>{FOLDER_LABELS[f] ?? f}</option>
                      ))}
                    </select>
                  </div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                    <div>
                      <label htmlFor="doc-ed-counterparty" className="field-label">Counterparty</label>
                      <input id="doc-ed-counterparty" className="input" aria-label="Counterparty" value={edCounterparty} onChange={(e) => setEdCounterparty(e.target.value)} />
                    </div>
                    <div>
                      <label htmlFor="doc-ed-venue" className="field-label">{isHospitality ? 'Venue' : 'Unit / Location'}</label>
                      <input id="doc-ed-venue" className="input" aria-label={isHospitality ? 'Venue' : 'Unit / Location'} value={edVenue} onChange={(e) => setEdVenue(e.target.value)} />
                    </div>
                  </div>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                    <div>
                      <label htmlFor="doc-ed-date" className="field-label">Date</label>
                      <input id="doc-ed-date" className="input num" aria-label="Document date" value={edDate} onChange={(e) => setEdDate(e.target.value)} />
                    </div>
                    <div>
                      <label htmlFor="doc-ed-amount" className="field-label">Amount (EUR)</label>
                      <input id="doc-ed-amount" className="input num" aria-label="Amount in EUR" value={edAmount} onChange={(e) => setEdAmount(e.target.value)} />
                    </div>
                  </div>
                  <input className="input" aria-label="Reference" placeholder="Reference" value={edRef} onChange={(e) => setEdRef(e.target.value)} />
                  <button type="submit" className="btn btn-primary btn-sm">
                    <Save size={13} /> Save &amp; Re-File (Audited)
                  </button>
                </form>
              ) : (
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, fontSize: 12.5 }}>
                  <div>
                    <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Counterparty</div>
                    <strong>{activeDoc.counterparty}</strong>
                  </div>
                  <div>
                    <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>{isHospitality ? 'Venue' : 'Unit / Location'}</div>
                    <strong>{activeDoc.venue}</strong>
                  </div>
                  <div>
                    <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Document Date</div>
                    <strong className="num">{activeDoc.doc_date}</strong>
                  </div>
                  <div>
                    <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Gross Amount</div>
                    <strong className="num">{activeDoc.amount_minor > 0 ? fmtEur(activeDoc.amount_minor) : '—'}</strong>
                  </div>
                </div>
              )}

              <div style={{ padding: 11, borderRadius: 'var(--radius-sm)', background: 'var(--ok-soft)', color: 'var(--ok)', fontSize: 12 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600 }}>
                  <ShieldCheck size={14} /> Tamper-evident archive ({activeDoc.retention_years}-year retention)
                </div>
                <details style={{ marginTop: 4, fontSize: 11.5, color: 'var(--ink-secondary)' }}>
                  <summary style={{ cursor: 'pointer', minHeight: 26, display: 'inline-flex', alignItems: 'center' }}>
                    Cryptographic proof &amp; canonical filename
                  </summary>
                  <div className="mono" style={{ marginTop: 4, fontSize: 10.5, wordBreak: 'break-all' }}>
                    Fingerprint: {activeDoc.sha3_256.slice(0, 36)}…<br />
                    File: {activeDoc.canonical_filename}
                  </div>
                </details>
              </div>

              {Boolean(data.capabilities?.mutate_ledger) && (
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  <button type="button"
                    className="btn btn-primary btn-sm"
                    onClick={() => void createVendorBill(activeDoc)}
                    title="Creates a draft vendor bill in Accounting: review before posting or paying"
                  >
                    <FileSpreadsheet size={13} /> Draft Bill
                  </button>
                  <button type="button"
                    className="btn btn-sm"
                    onClick={() => void createDraftOrder(activeDoc)}
                    title="Creates a draft sales order: review before sending"
                  >
                    <Receipt size={13} /> Draft Order
                  </button>
                </div>
              )}
            </div>
          </>
        ) : (
          <div className="card-pad" style={{ textAlign: 'center', color: 'var(--ink-muted)' }}>
            Select a document to inspect and preview.
          </div>
        )}
      </div>
    </div>
  );
}

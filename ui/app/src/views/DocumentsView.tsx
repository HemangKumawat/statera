import { useEffect, useMemo, useRef, useState } from 'react';
import {
  ExternalLink,
  FileText,
  Folder,
  Lock,
  Receipt,
  Search,
  ShieldCheck,
  UploadCloud,
} from 'lucide-react';
import type { BootstrapPayload, DocVaultRow } from '../types';
import { fetchDocDetail, fmtEur, postJson, uploadDocumentFile } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const GOBD_FOLDERS = [
  '01_Eingangsrechnungen',
  '02_Ausgangsrechnungen',
  '03_Kontoauszuege',
  '04_Steuer_Finanzamt_DATEV',
  '05_Vertraege_Miete',
  '06_Personal_Lohn',
  '07_Events_Bankett',
  '08_Kasse_POS_TSE',
  '09_Sonstiges',
];

export function DocumentsView({ data, onRefresh, onNotify }: Props) {
  const [selectedFolder, setSelectedFolder] = useState<string>('ALL');
  const [search, setSearch] = useState('');
  const [selectedDocId, setSelectedDocId] = useState<number>(data.documents[0]?.id ?? 0);
  const [detailText, setDetailText] = useState<string>('');
  const [dragOver, setDragOver] = useState(false);
  const [uploading, setUploading] = useState(false);
  const fileRef = useRef<HTMLInputElement | null>(null);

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
    if (!activeDoc) {
      setDetailText('');
      return;
    }
    void fetchDocDetail(activeDoc.id)
      .then((res) => setDetailText(res.extracted_text))
      .catch(() => setDetailText(''));
  }, [activeDoc?.id]);

  const handleFiles = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    setUploading(true);
    try {
      let lastId = selectedDocId;
      for (const file of Array.from(files)) {
        const res = await uploadDocumentFile(file);
        lastId = res.result.document.id;
        onNotify(
          `Auto-sorted '${file.name}' → ${res.result.document.canonical_rel_path}`
        );
      }
      await onRefresh();
      setSelectedDocId(lastId);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setUploading(false);
    }
  };

  const createDraftOrder = async (doc: DocVaultRow) => {
    try {
      const res = await postJson<{ order?: { reference: string } }>(`/api/v2/docs/${doc.id}/to-order`);
      onNotify(`Created draft order/bill ${res.order?.reference ?? ''} from document`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const isPdf = activeDoc?.canonical_filename.toLowerCase().endsWith('.pdf');
  const isImage = activeDoc && /\.(png|jpe?g)$/i.test(activeDoc.canonical_filename);

  return (
    <div className="docs-grid">
      {/* Column 1: GoBD 9-Folder Tree */}
      <div className="card" style={{ padding: 12 }}>
        <div style={{ fontWeight: 700, fontSize: 13, padding: '4px 8px 10px' }}>GoBD Vault Folders</div>
        <button
          className={`nav-item ${selectedFolder === 'ALL' ? 'active' : ''}`}
          onClick={() => setSelectedFolder('ALL')}
        >
          <Folder size={15} />
          <span>All Documents</span>
          <span className="nav-badge">{data.documents.length}</span>
        </button>
        {GOBD_FOLDERS.map((folder) => {
          const count = data.documents.filter((d) => d.folder === folder).length;
          return (
            <button
              key={folder}
              className={`nav-item ${selectedFolder === folder ? 'active' : ''}`}
              onClick={() => setSelectedFolder(folder)}
            >
              <Folder size={15} />
              <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', fontSize: 12.5 }}>
                {folder}
              </span>
              <span className="nav-badge">{count}</span>
            </button>
          );
        })}
      </div>

      {/* Column 2: Real Drag-and-Drop Binary Upload + Auto-Sorted Table */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: 14, minWidth: 0 }}>
        <div
          className={`dropzone ${dragOver ? 'active' : ''}`}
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
          <input
            ref={fileRef}
            type="file"
            multiple
            accept=".pdf,.png,.jpg,.jpeg,.txt,.xml,.csv"
            style={{ display: 'none' }}
            onChange={(e) => void handleFiles(e.target.files)}
          />
          <UploadCloud size={26} style={{ color: 'var(--brand)', marginBottom: 6 }} />
          <div style={{ fontWeight: 700, fontSize: 14 }}>
            {uploading ? 'Extracting text, classifying & signing with ML-DSA-65...' : 'Drop PDF, Invoice, Scan, CAMT.053 or Contract here'}
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            Server auto-extracts content, renames to canonical GoBD format, files into folders 01–09, and seals with SHA3-256 + ML-DSA-65.
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <div style={{ position: 'relative', flex: 1, maxWidth: 340 }}>
              <Search size={14} style={{ position: 'absolute', left: 10, top: 11, color: 'var(--ink-muted)' }} />
              <input
                className="input"
                style={{ paddingLeft: 32 }}
                placeholder="Search FTS5 full text, supplier, venue, invoice #..."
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
                  <th>Auto-Renamed File</th>
                  <th>Counterparty &amp; Venue</th>
                  <th>Amount</th>
                  <th>Retention</th>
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
                      <td>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                          <FileText size={15} style={{ color: 'var(--brand)', flexShrink: 0 }} />
                          <div style={{ minWidth: 0 }}>
                            <div style={{ fontWeight: 600, fontSize: 13 }}>{doc.canonical_filename}</div>
                            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                              {doc.folder} · from <span className="mono">{doc.original_name}</span>
                            </div>
                          </div>
                        </div>
                      </td>
                      <td>
                        <div style={{ fontWeight: 600, fontSize: 12.5 }}>{doc.counterparty}</div>
                        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{doc.venue}</div>
                      </td>
                      <td className="num" style={{ fontWeight: 600 }}>
                        {doc.amount_minor > 0 ? fmtEur(doc.amount_minor) : '—'}
                      </td>
                      <td>
                        <span className="badge badge-neutral">{doc.retention_years}J</span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      {/* Column 3: Live Document Previewer & Inspector */}
      <div className="card" style={{ position: 'sticky', top: 72 }}>
        {activeDoc ? (
          <>
            <div className="card-head">
              <div style={{ minWidth: 0 }}>
                <div style={{ fontWeight: 700, fontSize: 13.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {activeDoc.canonical_filename}
                </div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{activeDoc.folder}</div>
              </div>
              <a
                className="btn btn-sm"
                href={`/api/v2/docs/${activeDoc.id}/file`}
                target="_blank"
                rel="noreferrer"
                title="Open raw file"
              >
                <ExternalLink size={13} />
              </a>
            </div>

            <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              {/* Real File Preview */}
              <div style={{ border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', overflow: 'hidden', background: 'var(--surface-2)' }}>
                {isPdf ? (
                  <iframe
                    src={`/api/v2/docs/${activeDoc.id}/file`}
                    title={activeDoc.canonical_filename}
                    style={{ width: '100%', height: 240, border: 0 }}
                  />
                ) : isImage ? (
                  <img
                    src={`/api/v2/docs/${activeDoc.id}/file`}
                    alt={activeDoc.canonical_filename}
                    style={{ width: '100%', maxHeight: 240, objectFit: 'contain', display: 'block' }}
                  />
                ) : (
                  <pre
                    className="mono"
                    style={{
                      margin: 0,
                      padding: 12,
                      maxHeight: 210,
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

              {/* Extracted Structured Metadata */}
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, fontSize: 12.5 }}>
                <div>
                  <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Counterparty</div>
                  <strong>{activeDoc.counterparty}</strong>
                </div>
                <div>
                  <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Venue</div>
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

              <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--ok-soft)', color: 'var(--ok)', fontSize: 11.5 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700 }}>
                  <ShieldCheck size={14} /> ML-DSA-65 Sealed · {activeDoc.retention_years}y GoBD Lock
                </div>
                <div className="mono" style={{ marginTop: 4, fontSize: 10.5, opacity: 0.9, wordBreak: 'break-all' }}>
                  SHA3: {activeDoc.sha3_256.slice(0, 32)}…
                </div>
              </div>

              <div style={{ display: 'flex', gap: 8 }}>
                <button className="btn btn-primary btn-sm" style={{ flex: 1 }} onClick={() => void createDraftOrder(activeDoc)}>
                  <Receipt size={13} /> Create Draft Bill / Order
                </button>
              </div>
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

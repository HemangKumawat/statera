import { useCallback, useEffect, useState } from 'react';
import { Building2, FileDown, FileText, Save, Upload } from 'lucide-react';
import type { Contact, DocVaultRow } from '../../types';
import { getJson, postJson, uploadBinaryWithGuard } from '../../api';

interface Props {
  contact: Contact;
  fallbackDocs: DocVaultRow[];
  onUpdatedContact: (next: Contact) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ContactDrawerExtras({
  contact,
  fallbackDocs,
  onUpdatedContact,
  onRefresh,
  onNotify,
}: Props) {
  const [leitwegId, setLeitwegId] = useState(contact.leitweg_id ?? '');
  const [savingLeitweg, setSavingLeitweg] = useState(false);
  const [docs, setDocs] = useState<DocVaultRow[]>([]);
  const [docsLoading, setDocsLoading] = useState(false);
  const [uploading, setUploading] = useState(false);

  useEffect(() => {
    setLeitwegId(contact.leitweg_id ?? '');
  }, [contact.id, contact.leitweg_id]);

  const loadDocs = useCallback(async () => {
    setDocsLoading(true);
    try {
      const res = await getJson<{ documents?: DocVaultRow[] }>(
        `/api/v3/crm/contacts/${contact.id}/documents`
      );
      setDocs(res.documents ?? []);
    } catch {
      setDocs(fallbackDocs.filter((d) => d.linked_contact_id === contact.id));
    } finally {
      setDocsLoading(false);
    }
  }, [contact.id, fallbackDocs]);

  useEffect(() => {
    void loadDocs();
  }, [loadDocs]);

  const handleSaveLeitweg = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingLeitweg(true);
    try {
      await postJson(`/api/v3/crm/contacts/${contact.id}/leitweg`, {
        leitweg_id: leitwegId.trim(),
      });
      onUpdatedContact({ ...contact, leitweg_id: leitwegId.trim() });
      onNotify(
        leitwegId.trim()
          ? `Leitweg-ID '${leitwegId.trim()}' für ${contact.name} gespeichert`
          : `Leitweg-ID für ${contact.name} entfernt`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSavingLeitweg(false);
    }
  };

  const handleUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setUploading(true);
    try {
      const url = `/api/v2/docs/upload?filename=${encodeURIComponent(file.name)}&linked_contact_id=${contact.id}`;
      await uploadBinaryWithGuard(url, file, file.type || 'application/octet-stream');
      e.target.value = '';
      onNotify(`Dokument '${file.name}' mit Kontakt verknüpft`);
      await loadDocs();
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setUploading(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
      <form
        onSubmit={(e) => void handleSaveLeitweg(e)}
        style={{
          padding: 10,
          borderRadius: 'var(--radius-sm)',
          background: 'var(--surface-2)',
          border: '1px solid var(--border)',
          display: 'flex',
          flexDirection: 'column',
          gap: 6,
        }}
      >
        <div style={{ fontSize: 12, fontWeight: 700, display: 'flex', alignItems: 'center', gap: 6 }}>
          <Building2 size={13} style={{ color: 'var(--brand)' }} />
          B2G Leitweg-ID (BT-10 · XRechnung)
        </div>
        <div style={{ display: 'flex', gap: 6 }}>
          <input
            className="input mono"
            style={{ flex: 1 }}
            aria-label="B2G Leitweg-ID BT-10"
            placeholder="z. B. 04011000-1234512345-06"
            value={leitwegId}
            onChange={(e) => setLeitwegId(e.target.value)}
          />
          <button type="submit" className="btn btn-sm btn-primary" disabled={savingLeitweg}>
            <Save size={12} /> {savingLeitweg ? '…' : 'Speichern'}
          </button>
        </div>
      </form>

      <div
        style={{
          padding: 10,
          borderRadius: 'var(--radius-sm)',
          background: 'var(--surface-2)',
          border: '1px solid var(--border)',
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
        }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <strong style={{ fontSize: 12, display: 'flex', alignItems: 'center', gap: 6 }}>
            <FileText size={13} style={{ color: 'var(--brand)' }} />
            Verknüpfte Dokumente ({docs.length})
          </strong>
          <label className="btn btn-sm" style={{ cursor: 'pointer' }}>
            <Upload size={12} /> {uploading ? 'Lädt hoch…' : 'Dokument hochladen'}
            <input
              type="file"
              aria-label="Upload document linked to contact"
              style={{ display: 'none' }}
              disabled={uploading}
              onChange={(e) => void handleUpload(e)}
            />
          </label>
        </div>
        {docsLoading ? (
          <div className="skeleton" style={{ height: 40 }} />
        ) : docs.length === 0 ? (
          <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
            Noch keine Dokumente direkt mit diesem Kontakt verknüpft.
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
            {docs.map((doc) => (
              <div
                key={doc.id}
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 8,
                  fontSize: 12,
                  padding: '5px 8px',
                  background: 'var(--surface)',
                  borderRadius: 6,
                  border: '1px solid var(--border)',
                }}
              >
                <div style={{ minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  <strong>{doc.canonical_filename || doc.original_name}</strong>
                  {doc.doc_date && (
                    <span style={{ color: 'var(--ink-muted)', marginInlineStart: 6 }}>{doc.doc_date}</span>
                  )}
                </div>
                <a className="btn btn-sm" href={`/api/v2/docs/${doc.id}/file`} target="_blank" rel="noreferrer">
                  <FileDown size={11} /> Öffnen
                </a>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

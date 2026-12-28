import { useCallback, useEffect, useState } from 'react';
import { FileDown, Upload } from 'lucide-react';
import type { DocVaultRow } from '../../types';
import { getJson, uploadBinaryWithGuard } from '../../api';

interface Props {
  bookingId: number;
  fallbackDocs: DocVaultRow[];
  canEdit: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function BanquetLinkedDocs({ bookingId, fallbackDocs, canEdit, onRefresh, onNotify }: Props) {
  const [docs, setDocs] = useState<DocVaultRow[]>([]);
  const [loading, setLoading] = useState(false);
  const [uploading, setUploading] = useState(false);

  const loadDocs = useCallback(async () => {
    setLoading(true);
    try {
      const res = await getJson<{ documents?: DocVaultRow[] }>(
        `/api/v3/banquet/bookings/${bookingId}/documents`
      );
      setDocs(res.documents ?? []);
    } catch {
      setDocs(fallbackDocs.filter((d) => d.linked_booking_id === bookingId));
    } finally {
      setLoading(false);
    }
  }, [bookingId, fallbackDocs]);

  useEffect(() => {
    void loadDocs();
  }, [loadDocs]);

  const handleUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setUploading(true);
    try {
      const url = `/api/v2/docs/upload?filename=${encodeURIComponent(file.name)}&linked_booking_id=${bookingId}`;
      await uploadBinaryWithGuard(url, file, file.type || 'application/octet-stream');
      e.target.value = '';
      onNotify(`Dokument '${file.name}' hochgeladen & verknüpft`);
      await loadDocs();
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setUploading(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        <strong style={{ fontSize: 12.5 }}>Verknüpfte Dokumente ({docs.length})</strong>
        {canEdit && (
          <label className="btn btn-sm" style={{ cursor: 'pointer' }}>
            <Upload size={12} /> {uploading ? 'Lädt hoch…' : 'Dokument hochladen'}
            <input
              type="file"
              aria-label="Upload document linked to booking"
              style={{ display: 'none' }}
              disabled={uploading}
              onChange={(e) => void handleUpload(e)}
            />
          </label>
        )}
      </div>
      {loading ? (
        <div className="skeleton" style={{ height: 48 }} />
      ) : docs.length === 0 ? (
        <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
          Noch keine Dokumente mit dieser Veranstaltung verknüpft.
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
  );
}

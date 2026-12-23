import { useEffect, useState } from 'react';
import { Download, FolderOpen, Plus, Trash2, X } from 'lucide-react';
import { deleteJson, getJson, postJson } from '../api';

interface WorkspaceState {
  slug: string;
  name: string;
  provides_model: string;
  fields: string[];
  records: Array<Record<string, unknown>>;
}

interface Props {
  slug: string | null;
  busyId: string | null;
  onBusyChange: (id: string | null) => void;
  onClose: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

function humanModelLabel(model: string): string {
  return model
    .replace(/^x_[a-z0-9_]+\./i, '')
    .replaceAll('_', ' ')
    .replaceAll('.', ' · ');
}

function humanFieldLabel(field: string): string {
  return field.replaceAll('_', ' ');
}

export function CartridgeRecordDrawer({ slug, busyId, onBusyChange, onClose, onNotify }: Props) {
  const [workspace, setWorkspace] = useState<WorkspaceState | null>(null);
  const [draftRow, setDraftRow] = useState<Record<string, string>>({});

  useEffect(() => {
    setWorkspace(null);
    if (!slug) return;
    let active = true;
    getJson<WorkspaceState>(`/api/v3/modules/cartridges/${encodeURIComponent(slug)}/records`)
      .then((res) => {
        if (!active) return;
        setWorkspace(res);
        setDraftRow(Object.fromEntries(res.fields.map((f) => [f, ''])));
      })
      .catch((err) => {
        if (active) {
          setWorkspace(null);
          onNotify(err instanceof Error ? err.message : `Failed to load plugin '${slug}'`, true);
        }
      });
    return () => { active = false; };
  }, [slug, onNotify]);

  if (!workspace) return null;

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    onBusyChange('rec-add');
    try {
      const res = await postJson<{ records?: Array<Record<string, unknown>> }>(
        `/api/v3/modules/cartridges/${encodeURIComponent(workspace.slug)}/records`,
        draftRow
      );
      setWorkspace((prev) => (prev ? { ...prev, records: res.records ?? prev.records } : prev));
      setDraftRow(Object.fromEntries(workspace.fields.map((f) => [f, ''])));
      onNotify(`Added record to ${workspace.name}`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  const handleDelete = async (id: unknown) => {
    if (typeof id !== 'number') return;
    onBusyChange(`rec-del:${id}`);
    try {
      const res = await deleteJson<{ records?: Array<Record<string, unknown>> }>(
        `/api/v3/modules/cartridges/${encodeURIComponent(workspace.slug)}/records/${id}`
      );
      setWorkspace((prev) => (prev ? { ...prev, records: res.records ?? [] } : prev));
      onNotify(`Removed record #${id}`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  return (
    <div className="card card-pad" style={{ border: '1px solid var(--brand)' }} data-testid="cartridge-record-drawer">
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <FolderOpen size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">{workspace.name}</h3>
            <span className="badge badge-ok">{workspace.records.length} records</span>
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
            {humanModelLabel(workspace.provides_model)} · {workspace.fields.map(humanFieldLabel).join(' · ')}
          </div>
        </div>
        <div style={{ display: 'flex', gap: 6 }}>
          <a className="btn btn-sm" href={`/api/v3/modules/cartridges/${encodeURIComponent(workspace.slug)}/manifest.toml`}>
            <Download size={12} /> Export .toml
          </a>
          <button type="button" className="btn btn-sm" onClick={onClose}>
            <X size={12} /> Close
          </button>
        </div>
      </div>

      <form onSubmit={(e) => void handleAdd(e)} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(150px, 1fr))', gap: 8, marginBottom: 12 }}>
        {workspace.fields.map((field) => (
          <input
            key={field}
            className="input"
            style={{ fontSize: 12, minHeight: 32 }}
            placeholder={humanFieldLabel(field)}
            aria-label={`Plugin field ${humanFieldLabel(field)}`}
            value={draftRow[field] ?? ''}
            onChange={(e) => setDraftRow((prev) => ({ ...prev, [field]: e.target.value }))}
          />
        ))}
        <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null}>
          <Plus size={12} /> Add Entry
        </button>
      </form>

      <div className="table-wrap">
        <table className="data-table">
          <thead>
            <tr>
              <th>#</th>
              {workspace.fields.map((f) => <th key={f}>{humanFieldLabel(f)}</th>)}
              <th style={{ textAlign: 'end' }}>Action</th>
            </tr>
          </thead>
          <tbody>
            {workspace.records.length === 0 ? (
              <tr>
                <td colSpan={workspace.fields.length + 2} style={{ color: 'var(--ink-muted)', fontSize: 12 }}>
                  No entries yet: add your first record above.
                </td>
              </tr>
            ) : (
              workspace.records.map((rec, idx) => (
                <tr key={String(rec.id ?? idx)}>
                  <td className="mono">{String(rec.id ?? idx + 1)}</td>
                  {workspace.fields.map((f) => <td key={f} style={{ fontSize: 12 }}>{String(rec[f] ?? '')}</td>)}
                  <td style={{ textAlign: 'end' }}>
                    <button
                      type="button"
                      className="btn btn-sm"
                      aria-label={`Delete record ${String(rec.id ?? idx + 1)}`}
                      disabled={busyId !== null}
                      onClick={() => void handleDelete(rec.id)}
                    >
                      <Trash2 size={11} />
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

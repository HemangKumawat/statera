import { useEffect, useRef, useState } from 'react';
import { Download, FolderOpen, Globe, Plus, Search, ShieldCheck, Trash2, Upload, X } from 'lucide-react';
import { deleteJson, postJson } from '../api';

export interface RegistryEntry {
  slug: string;
  name: string;
  source_suite: string;
  category: string;
  profile: string;
  provides_model: string;
  required_module: string;
  chart: string;
  verified_official: boolean;
  manifest_url: string;
  summary: string;
  fields: string[];
}

interface WorkspaceState {
  slug: string;
  name: string;
  provides_model: string;
  fields: string[];
  records: Array<Record<string, unknown>>;
}

interface Props {
  installedSlugs: Set<string>;
  openSlug: string | null;
  onSelectWorkspace: (slug: string | null) => void;
  busyId: string | null;
  onBusyChange: (id: string | null) => void;
  onInstallCartridge: (slug: string, name?: string, modelName?: string) => Promise<void>;
  onActivateProfile: (slug: string, name: string) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const SUITE_PILLS = [
  'All',
  'Odoo Enterprise',
  'StarLight',
  'GoHighLevel',
  'Zenchef & Delivery',
  'Statera Vertical',
  'SevaHub / Art of Living',
  'Krishi Deck / Agency Ops',
  'Statera Science OS',
  'Statera Edge Ops',
] as const;

export function CartridgeStudioDrawer({
  installedSlugs,
  openSlug,
  onSelectWorkspace,
  busyId,
  onBusyChange,
  onInstallCartridge,
  onActivateProfile,
  onRefresh,
  onNotify,
}: Props) {
  const [regQuery, setRegQuery] = useState('');
  const [suiteFilter, setSuiteFilter] = useState<string>('All');
  const [regEntries, setRegEntries] = useState<RegistryEntry[]>([]);
  const [remoteUrl, setRemoteUrl] = useState('');
  const [showPasteUpload, setShowPasteUpload] = useState(false);
  const [manifestToml, setManifestToml] = useState('');
  const [signatureHex, setSignatureHex] = useState('');
  const [workspace, setWorkspace] = useState<WorkspaceState | null>(null);
  const [draftRow, setDraftRow] = useState<Record<string, string>>({});
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    void fetch(`/api/v3/modules/registry?q=${encodeURIComponent(regQuery)}`)
      .then((r) => (r.ok ? r.json() : { entries: [] }))
      .then((res: { entries?: RegistryEntry[] }) => setRegEntries(res.entries ?? []))
      .catch(() => {});
  }, [regQuery]);

  useEffect(() => {
    if (!openSlug) {
      setWorkspace(null);
      return;
    }
    void fetch(`/api/v3/modules/cartridges/${encodeURIComponent(openSlug)}/records`)
      .then((r) => (r.ok ? r.json() : null))
      .then((res: WorkspaceState | null) => {
        if (!res) return;
        setWorkspace(res);
        setDraftRow(Object.fromEntries(res.fields.map((f) => [f, ''])));
      })
      .catch(() => {});
  }, [openSlug]);

  const handleInstallUrl = async (e: React.FormEvent) => {
    e.preventDefault();
    const url = remoteUrl.trim();
    if (!url) return;
    onBusyChange('url-install');
    try {
      const res = await postJson<{ cartridge?: { slug: string }; ml_dsa_65_verified?: boolean }>(
        '/api/v3/modules/cartridges/install-url',
        { url, apply_profile: false }
      );
      onNotify(`Installed "${res.cartridge?.slug ?? 'cartridge'}" over PQC TLS 1.3 (ML-DSA-65: ${res.ml_dsa_65_verified ? 'verified' : 'community'})`);
      setRemoteUrl('');
      await onRefresh();
      if (res.cartridge?.slug) onSelectWorkspace(res.cartridge.slug);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  const uploadManifestText = async (rawToml: string, sig?: string) => {
    if (!rawToml.trim()) return;
    onBusyChange('toml-upload');
    try {
      const res = await postJson<{ cartridge?: { slug: string; name: string }; ml_dsa_65_verified?: boolean }>(
        '/api/v3/modules/cartridges/upload',
        { manifest_toml: rawToml, signature_hex: sig?.trim() || undefined, apply_profile: false }
      );
      onNotify(`Uploaded Ring-2 module "${res.cartridge?.name ?? res.cartridge?.slug ?? 'pack'}" (${res.ml_dsa_65_verified ? 'ML-DSA-65 verified' : 'Ring-2 sandboxed'})`);
      setManifestToml('');
      setSignatureHex('');
      setShowPasteUpload(false);
      await onRefresh();
      if (res.cartridge?.slug) onSelectWorkspace(res.cartridge.slug);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  const handleFilePicked = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const text = await file.text();
    e.target.value = '';
    await uploadManifestText(text);
  };

  const handleAddRecord = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!workspace) return;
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
      onNotify(String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  const handleDeleteRecord = async (id: unknown) => {
    if (!workspace || typeof id !== 'number') return;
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

  const filteredEntries = suiteFilter === 'All'
    ? regEntries
    : regEntries.filter((e) => e.source_suite === suiteFilter);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Live Working Workspace for any installed or uploaded Ring-2 Feature Module */}
      {workspace && (
        <div className="card card-pad" style={{ border: '1px solid var(--brand)' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <FolderOpen size={16} style={{ color: 'var(--brand)' }} />
                <h3 className="card-title">{workspace.name} — Live Ring-2 Workspace</h3>
              </div>
              <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 2 }}>
                model: {workspace.provides_model}, {workspace.fields.length} typed fields, {workspace.records.length} records
              </div>
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <a className="btn btn-sm" href={`/api/v3/modules/cartridges/${encodeURIComponent(workspace.slug)}/manifest.toml`}>
                <Download size={12} /> Export .toml
              </a>
              <button type="button" className="btn btn-sm" onClick={() => onSelectWorkspace(null)}>
                <X size={12} /> Close
              </button>
            </div>
          </div>

          <form onSubmit={(e) => void handleAddRecord(e)} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(150px, 1fr))', gap: 8, marginBottom: 12 }}>
            {workspace.fields.map((field) => (
              <input
                key={field}
                className="input"
                style={{ fontSize: 12, minHeight: 30 }}
                placeholder={field.replaceAll('_', ' ')}
                aria-label={`Cartridge field ${field}`}
                value={draftRow[field] ?? ''}
                onChange={(e) => setDraftRow((prev) => ({ ...prev, [field]: e.target.value }))}
              />
            ))}
            <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null}>
              <Plus size={12} /> Add Record
            </button>
          </form>

          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>#</th>
                  {workspace.fields.map((f) => <th key={f}>{f.replaceAll('_', ' ')}</th>)}
                  <th style={{ textAlign: 'right' }}>Action</th>
                </tr>
              </thead>
              <tbody>
                {workspace.records.length === 0 ? (
                  <tr>
                    <td colSpan={workspace.fields.length + 2} style={{ color: 'var(--ink-muted)', fontSize: 12 }}>
                      No records yet: add the first {workspace.provides_model} entry above.
                    </td>
                  </tr>
                ) : (
                  workspace.records.map((rec, idx) => (
                    <tr key={String(rec.id ?? idx)}>
                      <td className="mono">{String(rec.id ?? idx + 1)}</td>
                      {workspace.fields.map((f) => <td key={f} style={{ fontSize: 12 }}>{String(rec[f] ?? '')}</td>)}
                      <td style={{ textAlign: 'right' }}>
                        <button type="button" className="btn btn-sm" disabled={busyId !== null} onClick={() => void handleDeleteRecord(rec.id)}>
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
      )}

      {/* Uploadable Extra Feature Packs (Odoo, StarLight, GoHighLevel, Zenchef) & Community Registry */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Globe size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Community Cartridge Registry &amp; Uploadable Extra Feature Packs (PQC TLS 1.3)</h3>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
            <input ref={fileInputRef} type="file" accept=".toml,.txt" style={{ display: 'none' }} onChange={(e) => void handleFilePicked(e)} />
            <button type="button" className="btn btn-sm btn-primary" disabled={busyId !== null} onClick={() => fileInputRef.current?.click()}>
              <Upload size={12} /> Upload .toml File
            </button>
            <button type="button" className="btn btn-sm" onClick={() => setShowPasteUpload((v) => !v)}>
              {showPasteUpload ? 'Hide Paste' : 'Paste .toml'}
            </button>
            <div style={{ position: 'relative', minWidth: 210 }}>
              <Search size={13} style={{ position: 'absolute', left: 9, top: 9, color: 'var(--ink-muted)' }} />
              <input
                className="input"
                style={{ paddingLeft: 28, minHeight: 30, fontSize: 12 }}
                aria-label="Search Odoo, StarLight, GHL, NGO" placeholder="Search Odoo, StarLight, GHL, NGO…"
                value={regQuery}
                onChange={(e) => setRegQuery(e.target.value)}
              />
            </div>
          </div>
        </div>

        <p style={{ margin: '0 0 10px', fontSize: 12, color: 'var(--ink-muted)' }}>
          Every specialty feature we kept out of Statera Core (Odoo PLM, Quality, Rental, ESG, Intrastat, StarLight Hotel PMS, Banquet AV, Spa, GoHighLevel Courses, Affiliates, Social, Zenchef Vouchers, Dark-Kitchen Brands) is a zero-bloat Ring-2 cartridge: 1-click install, export as <code>.toml</code>, or upload your own.
        </p>

        {showPasteUpload && (
          <form
            onSubmit={(e) => { e.preventDefault(); void uploadManifestText(manifestToml, signatureHex); }}
            style={{ display: 'flex', flexDirection: 'column', gap: 8, padding: 10, marginBottom: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}
          >
            <textarea
              className="input mono"
              rows={5}
              style={{ fontSize: 11.5 }}
              aria-label="id = 'my-extra-pack'\nname = 'My Optional Feature'\nring = 2\nprovides_model = 'x_custom.item'\nfields = ['title', 'owner', 'amount_eur', 'status']" placeholder={'id = "my-extra-pack"\nname = "My Optional Feature"\nring = 2\nprovides_model = "x_custom.item"\nfields = ["title", "owner", "amount_eur", "status"]'}
              value={manifestToml}
              onChange={(e) => setManifestToml(e.target.value)}
            />
            <div style={{ display: 'flex', gap: 8 }}>
              <input className="input mono" style={{ flex: 1, fontSize: 11.5 }} aria-label="Optional ML-DSA-65 signature.hex" placeholder="Optional ML-DSA-65 signature.hex" value={signatureHex} onChange={(e) => setSignatureHex(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null || !manifestToml.trim()}>
                <Upload size={12} /> Install Uploaded .toml
              </button>
            </div>
          </form>
        )}

        <form onSubmit={(e) => void handleInstallUrl(e)} style={{ display: 'flex', gap: 8, marginBottom: 10 }}>
          <input
            className="input mono"
            style={{ flex: 1, fontSize: 12 }}
            aria-label="https://github.com/<org>/<repo>/blob/main/cartridges/<slug>/manifest.toml" placeholder="https://github.com/<org>/<repo>/blob/main/cartridges/<slug>/manifest.toml"
            value={remoteUrl}
            onChange={(e) => setRemoteUrl(e.target.value)}
          />
          <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null || !remoteUrl.trim()}>
            <Globe size={13} /> Install from GitHub URL
          </button>
        </form>

        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginBottom: 10 }}>
          {SUITE_PILLS.map((pill) => {
            const count = pill === 'All' ? regEntries.length : regEntries.filter((e) => e.source_suite === pill).length;
            const active = suiteFilter === pill;
            return (
              <button
                key={pill}
                type="button"
                className={`btn btn-sm ${active ? 'btn-primary' : ''}`}
                onClick={() => setSuiteFilter(pill)}
              >
                {pill} ({count})
              </button>
            );
          })}
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 8 }}>
          {filteredEntries.map((r) => {
            const isInstalled = installedSlugs.has(r.slug);
            return (
              <div key={r.slug} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: `1px solid ${isInstalled ? 'var(--brand)' : 'var(--border)'}`, background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 6 }}>
                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                    <strong style={{ fontSize: 12.5 }}>{r.name}</strong>
                    {r.verified_official && <span className="badge badge-ok" style={{ fontSize: 10 }}><ShieldCheck size={10} /> Signed</span>}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 3 }}>{r.summary}</div>
                  <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', marginTop: 4 }}>
                    {r.source_suite}, {r.chart}, {r.provides_model}
                  </div>
                </div>
                <div style={{ display: 'flex', justifyContent: 'flex-end', flexWrap: 'wrap', gap: 6 }}>
                  <a className="btn btn-sm" href={`/api/v3/modules/cartridges/${encodeURIComponent(r.slug)}/manifest.toml`} title="Download portable .toml module">
                    <Download size={11} /> .toml
                  </a>
                  {r.profile && (
                    <button type="button" className="btn btn-sm" disabled={busyId !== null} onClick={() => void onActivateProfile(r.profile, r.name)}>
                      Activate
                    </button>
                  )}
                  {isInstalled ? (
                    <button type="button" className="btn btn-sm btn-primary" onClick={() => onSelectWorkspace(r.slug)}>
                      <FolderOpen size={11} /> Open
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn btn-sm btn-primary"
                      disabled={busyId !== null}
                      onClick={() => void onInstallCartridge(r.slug, r.name, r.provides_model).then(() => onSelectWorkspace(r.slug))}
                    >
                      <Plus size={11} /> Install
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

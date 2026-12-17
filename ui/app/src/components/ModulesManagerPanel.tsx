import { useState } from 'react';
import { Boxes, CheckCircle2, FolderOpen, Layers, Lock, Plus, Power, SlidersHorizontal, Trash2 } from 'lucide-react';
import type { BootstrapPayload, CompanyModuleState } from '../types';
import { postJson } from '../api';
import { CartridgeStudioDrawer } from './CartridgeStudioDrawer';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ModulesManagerPanel({ data, onRefresh, onNotify }: Props) {
  const overview = data.modules;
  const profiles = data.module_profiles ?? [];
  const [busyId, setBusyId] = useState<string | null>(null);
  const [customSlug, setCustomSlug] = useState('');
  const [customName, setCustomName] = useState('');
  const [customModel, setCustomModel] = useState('');
  const [openWorkspaceSlug, setOpenWorkspaceSlug] = useState<string | null>(null);

  const toggleModule = async (mod: CompanyModuleState) => {
    if (mod.locked) return;
    setBusyId(mod.id);
    try {
      await postJson(`/api/v3/modules/${mod.id}/toggle`, {
        enabled: !mod.enabled,
        cascade: !mod.enabled ? false : true,
      });
      onNotify(`${mod.name} ${mod.enabled ? 'disabled (sidebar updated)' : 'enabled'}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const applyProfile = async (slug: string, name: string) => {
    setBusyId(`profile:${slug}`);
    try {
      await postJson(`/api/v3/modules/profile/${slug}`);
      onNotify(`Switched workspace to "${name}" profile — sidebar & routes updated`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const installCartridge = async (slug: string, name?: string, modelName?: string) => {
    setBusyId(`cart:${slug}`);
    try {
      await postJson('/api/v3/modules/cartridges/install', {
        slug,
        name: name || undefined,
        model_name: modelName || undefined,
      });
      onNotify(`Installed Ring-2 cartridge "${slug}"`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const removeCartridge = async (slug: string) => {
    setBusyId(`cart:${slug}`);
    try {
      await postJson(`/api/v3/modules/cartridges/${slug}/remove`);
      onNotify(`Removed Ring-2 cartridge "${slug}" (GoBD records preserved)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const handleInstallCustom = async (e: React.FormEvent) => {
    e.preventDefault();
    const slug = customSlug.trim().toLowerCase().replace(/[^a-z0-9-]/g, '-');
    if (!slug) return;
    const displayName = customName.trim() || slug;
    const rawModel = customModel.trim() || `x_${slug.replace(/-/g, '_')}.record`;
    const model = rawModel.startsWith('x_') ? rawModel : `x_${rawModel}`;
    const toml = [
      `id = "${slug}"`,
      `name = "${displayName.replace(/"/g, '')}"`,
      'version = "1.0.0"',
      'ring = 2',
      `provides_model = "${model}"`,
      'required_module = "core-ledger"',
      'fields = ["title", "owner", "status", "notes"]',
    ].join('\n');
    setBusyId(`cart:${slug}`);
    try {
      await postJson('/api/v3/modules/cartridges/upload', { manifest_toml: toml, apply_profile: false });
      onNotify(`Uploaded custom Ring-2 pack "${slug}" (${model})`);
      setCustomSlug('');
      setCustomName('');
      setCustomModel('');
      await onRefresh();
      setOpenWorkspaceSlug(slug);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const enabledCount = overview?.enabled_ids.length ?? 0;
  const totalCount = overview?.modules.length ?? 0;
  const installedCarts = (overview?.cartridges ?? []).filter((c) => c.installed).length;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Section 1: 1-Click Omarchy / DHH Vertical Profiles */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <SlidersHorizontal size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">1-Click Organization Profiles (Restaurants, NGOs, Universities, Agencies &amp; More)</h3>
          </div>
          <span className="badge badge-info">
            {enabledCount}/{totalCount} modules active · {installedCarts} cartridges installed
          </span>
        </div>
        <p style={{ margin: '0 0 12px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Turn off everything your business does not use with zero database corruption. Switching profiles reshapes the live sidebar &amp; workspace immediately while preserving all GoBD ledger history.
        </p>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(240px, 1fr))', gap: 10 }}>
          {profiles.map((p) => {
            const isExactMatch =
              overview?.active_profile
                ? overview.active_profile === p.slug
                : overview !== undefined &&
                  overview !== null &&
                  p.enabled_modules.length === overview.enabled_ids.length &&
                  p.enabled_modules.every((m) => overview.enabled_ids.includes(m));
            return (
              <div
                key={p.slug}
                style={{
                  padding: 12,
                  borderRadius: 'var(--radius-sm)',
                  border: `1px solid ${isExactMatch ? 'var(--brand)' : 'var(--border)'}`,
                  background: isExactMatch ? 'var(--brand-soft)' : 'var(--surface-2)',
                  display: 'flex',
                  flexDirection: 'column',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                    <strong style={{ fontSize: 13 }}>{p.name}</strong>
                    {isExactMatch && <span className="badge badge-brand">Active</span>}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 4, lineHeight: 1.4 }}>
                    {p.summary}
                  </div>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                    {p.enabled_modules.length} modules{p.default_chart_preset ? ` · ${p.default_chart_preset.replace('de_', '').toUpperCase()}` : ''}
                  </span>
                  <button
                    type="button"
                    className={`btn btn-sm ${isExactMatch ? '' : 'btn-primary'}`}
                    disabled={busyId !== null}
                    onClick={() => void applyProfile(p.slug, p.name)}
                  >
                    {isExactMatch ? 'Applied' : 'Activate Profile'}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {/* Section 2: Ring-0 Core Spine & Ring-1 Toggleable Modules */}
      <div className="card">
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Layers size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Ring 0 Core Spine &amp; Ring 1 Toggleable Modules</h3>
          </div>
          <span className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
            CLI: statera module list | enable | disable | profile
          </span>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Module</th>
                <th>Ring</th>
                <th>Routes &amp; Dependencies</th>
                <th>Status</th>
                <th style={{ textAlign: 'right' }}>Action</th>
              </tr>
            </thead>
            <tbody>
              {(overview?.modules ?? []).map((m) => (
                <tr key={m.id} style={{ opacity: m.enabled ? 1 : 0.62 }}>
                  <td>
                    <div style={{ fontWeight: 700, fontSize: 13 }}>{m.name}</div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{m.summary}</div>
                  </td>
                  <td>
                    <span className={`badge ${m.locked ? 'badge-ok' : 'badge-info'}`}>
                      {m.locked ? 'Ring 0 Core' : 'Ring 1'}
                    </span>
                  </td>
                  <td style={{ fontSize: 11.5 }}>
                    <div className="mono">{m.routes.length > 0 ? m.routes.join(', ') : 'platform capability'}</div>
                    {m.depends_on.length > 0 && (
                      <div style={{ color: 'var(--ink-muted)' }}>needs: {m.depends_on.join(', ')}</div>
                    )}
                  </td>
                  <td>
                    <span className={`badge ${m.enabled ? 'badge-ok' : 'badge-neutral'}`}>
                      {m.enabled ? 'Enabled' : 'Disabled'}
                    </span>
                  </td>
                  <td style={{ textAlign: 'right' }}>
                    {m.locked ? (
                      <span className="badge badge-neutral" style={{ gap: 4 }}>
                        <Lock size={11} /> Always On
                      </span>
                    ) : (
                      <button
                        type="button"
                        className={`btn btn-sm ${m.enabled ? '' : 'btn-primary'}`}
                        disabled={busyId !== null}
                        onClick={() => void toggleModule(m)}
                      >
                        <Power size={12} /> {m.enabled ? 'Disable' : 'Enable'}
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {/* Section 3: Ring-2 Installable & Removable Signed Cartridges */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Boxes size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Ring 2 Installable / Removable Cartridges (Namespaced x_* Extensions)</h3>
          </div>
          <span className="badge badge-ok"><CheckCircle2 size={12} /> Zero Core Mutation</span>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 10, marginBottom: 14 }}>
          {(overview?.cartridges ?? []).map((c) => (
            <div key={c.slug} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 8 }}>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <strong style={{ fontSize: 13 }}>{c.name}</strong>
                  <span className={`badge ${c.installed ? 'badge-ok' : 'badge-neutral'} mono`}>
                    {c.installed ? 'Installed' : 'Available'}
                  </span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>{c.summary}</div>
                <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 6 }}>
                  model: {c.provides_model} · req: {c.required_module}
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
                {c.installed ? (
                  <>
                    <button
                      type="button"
                      className="btn btn-sm btn-primary"
                      onClick={() => setOpenWorkspaceSlug(c.slug)}
                    >
                      <FolderOpen size={12} /> Open
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busyId !== null}
                      onClick={() => {
                        if (openWorkspaceSlug === c.slug) setOpenWorkspaceSlug(null);
                        void removeCartridge(c.slug);
                      }}
                    >
                      <Trash2 size={12} /> Remove
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    disabled={busyId !== null}
                    onClick={() => void installCartridge(c.slug)}
                  >
                    <Plus size={12} /> Install Cartridge
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>

        <form
          onSubmit={(e) => void handleInstallCustom(e)}
          style={{ display: 'grid', gridTemplateColumns: '1fr 1.2fr 1fr auto', gap: 8, paddingTop: 12, borderTop: '1px solid var(--border)' }}
        >
          <input className="input mono" required aria-label="custom slug (e.g. bakery-oven)" placeholder="custom slug (e.g. bakery-oven)" value={customSlug} onChange={(e) => setCustomSlug(e.target.value)} />
          <input className="input" aria-label="Display Name (optional)" placeholder="Display Name (optional)" value={customName} onChange={(e) => setCustomName(e.target.value)} />
          <input className="input mono" aria-label="x_bakery.batch (optional)" placeholder="x_bakery.batch (optional)" value={customModel} onChange={(e) => setCustomModel(e.target.value)} />
          <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null}>
            <Plus size={13} /> Install Custom Pack
          </button>
        </form>
      </div>

      {/* Section 4: Uploadable Extra Feature Packs, Community Registry & Live Workspace */}
      <CartridgeStudioDrawer
        installedSlugs={new Set((overview?.cartridges ?? []).filter((c) => c.installed).map((c) => c.slug))}
        openSlug={openWorkspaceSlug}
        onSelectWorkspace={setOpenWorkspaceSlug}
        busyId={busyId}
        onBusyChange={setBusyId}
        onInstallCartridge={installCartridge}
        onActivateProfile={applyProfile}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
    </div>
  );
}

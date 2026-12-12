import { useEffect, useState } from 'react';
import { Boxes, CheckCircle2, Globe, Layers, Lock, Plus, Power, Search, ShieldCheck, Sparkles, Trash2 } from 'lucide-react';
import type { BootstrapPayload, CompanyModuleState } from '../types';
import { postJson } from '../api';

interface RegistryEntry {
  slug: string;
  name: string;
  category: string;
  profile: string;
  provides_model: string;
  required_module: string;
  chart: string;
  verified_official: boolean;
  manifest_url: string;
  summary: string;
}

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
  const [regQuery, setRegQuery] = useState('');
  const [regEntries, setRegEntries] = useState<RegistryEntry[]>([]);
  const [remoteUrl, setRemoteUrl] = useState('');

  useEffect(() => {
    void fetch(`/api/v3/modules/registry?q=${encodeURIComponent(regQuery)}`)
      .then((r) => (r.ok ? r.json() : { entries: [] }))
      .then((res: { entries?: RegistryEntry[] }) => setRegEntries(res.entries ?? []))
      .catch(() => {});
  }, [regQuery]);

  const handleInstallUrl = async (e: React.FormEvent) => {
    e.preventDefault();
    const url = remoteUrl.trim();
    if (!url) return;
    setBusyId('url-install');
    try {
      const res = await postJson<{ cartridge?: { slug: string }; ml_dsa_65_verified?: boolean }>(
        '/api/v3/modules/cartridges/install-url',
        { url, apply_profile: false }
      );
      onNotify(`Installed "${res.cartridge?.slug ?? 'cartridge'}" over PQC TLS 1.3 (ML-DSA-65: ${res.ml_dsa_65_verified ? 'verified' : 'community'})`);
      setRemoteUrl('');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusyId(null);
    }
  };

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
    const slug = customSlug.trim().toLowerCase();
    if (!slug) return;
    await installCartridge(slug, customName.trim(), customModel.trim());
    setCustomSlug('');
    setCustomName('');
    setCustomModel('');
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
            <Sparkles size={16} style={{ color: 'var(--brand)' }} />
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
              <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                {c.installed ? (
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyId !== null}
                    onClick={() => void removeCartridge(c.slug)}
                  >
                    <Trash2 size={12} /> Remove
                  </button>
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
          <input className="input mono" required placeholder="custom slug (e.g. bakery-oven)" value={customSlug} onChange={(e) => setCustomSlug(e.target.value)} />
          <input className="input" placeholder="Display Name (optional)" value={customName} onChange={(e) => setCustomName(e.target.value)} />
          <input className="input mono" placeholder="x_bakery.batch (optional)" value={customModel} onChange={(e) => setCustomModel(e.target.value)} />
          <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null}>
            <Plus size={13} /> Install Custom Pack
          </button>
        </form>
      </div>

      {/* Section 4: Community Cartridge Registry & GitHub URL Installer (PQC TLS 1.3) */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Globe size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Community Cartridge Registry &amp; GitHub URL Installer (PQC TLS 1.3)</h3>
          </div>
          <div style={{ position: 'relative', minWidth: 220 }}>
            <Search size={13} style={{ position: 'absolute', left: 9, top: 9, color: 'var(--ink-muted)' }} />
            <input
              className="input"
              style={{ paddingLeft: 28, minHeight: 30, fontSize: 12 }}
              placeholder="Search registry (ngo, uni, skr42…)"
              value={regQuery}
              onChange={(e) => setRegQuery(e.target.value)}
            />
          </div>
        </div>
        <form onSubmit={(e) => void handleInstallUrl(e)} style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
          <input
            className="input mono"
            style={{ flex: 1, fontSize: 12 }}
            placeholder="https://github.com/<org>/<repo>/blob/main/cartridges/<slug>/manifest.toml"
            value={remoteUrl}
            onChange={(e) => setRemoteUrl(e.target.value)}
          />
          <button type="submit" className="btn btn-primary btn-sm" disabled={busyId !== null || !remoteUrl.trim()}>
            <Globe size={13} /> Install from GitHub URL
          </button>
        </form>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(250px, 1fr))', gap: 8 }}>
          {regEntries.map((r) => (
            <div key={r.slug} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 6 }}>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <strong style={{ fontSize: 12.5 }}>{r.name}</strong>
                  {r.verified_official && <span className="badge badge-ok" style={{ fontSize: 10 }}><ShieldCheck size={10} /> Signed</span>}
                </div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 3 }}>{r.summary}</div>
                <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', marginTop: 4 }}>{r.category} · {r.chart} · {r.provides_model}</div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
                <button type="button" className="btn btn-sm" disabled={busyId !== null} onClick={() => void applyProfile(r.profile, r.name)}>
                  Activate
                </button>
                <button type="button" className="btn btn-sm btn-primary" disabled={busyId !== null} onClick={() => void installCartridge(r.slug, r.name, r.provides_model)}>
                  <Plus size={11} /> Install
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

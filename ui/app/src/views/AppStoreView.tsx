import { useEffect, useMemo, useState } from 'react';
import {
  Boxes, CheckCircle2, HeartHandshake, LayoutGrid, Megaphone, Microscope,
  Package, Radio, Search, SlidersHorizontal, Store, UtensilsCrossed,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload, CompanyModuleState, RoleKey } from '../types';
import { getJson, postJson } from '../api';
import { AppStoreRemoteBar } from '../components/AppStoreRemoteBar';
import { AgentPluginBuilderBanner } from '../components/AgentPluginBuilderBanner';
import {
  CATEGORY_PILLS,
  type CategoryId,
  type RegistryEntry,
  CatalogPluginGrid,
  InstalledPluginGrid,
  categoryForModule,
  categoryForPlugin,
  primaryRouteForModule,
} from '../components/AppStorePluginCards';
import { CartridgeRecordDrawer } from '../components/CartridgeRecordDrawer';

interface Props {
  data: BootstrapPayload;
  activeRole: RoleKey;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type StoreTab = 'browse' | 'installed' | 'templates';

function CategoryIcon({ cat }: { cat: CategoryId }) {
  switch (cat) {
    case 'hospitality': return <UtensilsCrossed size={16} />;
    case 'marketing': return <Megaphone size={16} />;
    case 'edge': return <Radio size={16} />;
    case 'science': return <Microscope size={16} />;
    case 'ngo': return <HeartHandshake size={16} />;
    case 'plugins': return <Package size={16} />;
    default: return <Boxes size={16} />;
  }
}

export function AppStoreView({ data, activeRole, onNavigate, onRefresh, onNotify }: Props) {
  const isOwner = activeRole === 'owner' && (data.session?.allowed_venues?.length ?? 0) === 0;
  const overview = data.modules;
  const profiles = data.module_profiles ?? [];

  const [tab, setTab] = useState<StoreTab>('browse');
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<CategoryId>('all');
  const [busyId, setBusyId] = useState<string | null>(null);
  const [openPackSlug, setOpenPackSlug] = useState<string | null>(null);

  const [activeSourceUrl, setActiveSourceUrl] = useState<string | null>(null);
  const [liveMode, setLiveMode] = useState(false);
  const [syncNonce, setSyncNonce] = useState(0);
  const [allowUnsigned, setAllowUnsigned] = useState(false);
  const [resolvedSourceUrl, setResolvedSourceUrl] = useState('');
  const [liveLoaded, setLiveLoaded] = useState(false);
  const [loadingRegistry, setLoadingRegistry] = useState(false);
  const [registryEntries, setRegistryEntries] = useState<RegistryEntry[]>([]);
  const [registryErr, setRegistryErr] = useState('');

  useEffect(() => {
    let active = true;
    const params = new URLSearchParams();
    if (activeSourceUrl) params.set('source', activeSourceUrl);
    if (liveMode) params.set('live', 'true');
    setRegistryErr('');
    setLoadingRegistry(true);
    const qs = params.toString();
    getJson<{ entries?: RegistryEntry[]; live?: boolean; source_url?: string }>(
      `/api/v3/modules/registry${qs ? `?${qs}` : ''}`
    )
      .then((body) => {
        if (!active) return;
        setRegistryEntries(body.entries ?? []);
        setLiveLoaded(Boolean(body.live));
        setResolvedSourceUrl(body.source_url ?? '');
      })
      .catch((err) => {
        if (!active) return;
        setRegistryErr(err instanceof Error ? err.message : String(err));
        setRegistryEntries([]);
        setLiveLoaded(false);
      })
      .finally(() => {
        if (active) setLoadingRegistry(false);
      });
    return () => { active = false; };
  }, [activeSourceUrl, liveMode, syncNonce]);

  const installedModuleIds = useMemo(() => new Set(overview?.enabled_ids ?? []), [overview?.enabled_ids]);
  const installedCartSlugs = useMemo(
    () => new Set((overview?.cartridges ?? []).filter((c) => c.installed).map((c) => c.slug)),
    [overview?.cartridges]
  );
  const moduleNameById = useMemo(
    () => new Map((overview?.modules ?? []).map((m) => [m.id, m.name])),
    [overview?.modules]
  );

  const toggleModule = async (mod: CompanyModuleState, enable: boolean) => {
    if (!isOwner || mod.locked) return;
    setBusyId(`mod:${mod.id}`);
    try {
      await postJson(`/api/v3/modules/${mod.id}/toggle`, { enabled: enable, cascade: !enable });
      onNotify(enable ? `Installed ${mod.name}` : `Uninstalled ${mod.name} (your data stays safe)`);
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const installPlugin = async (entry: RegistryEntry) => {
    if (!isOwner) return;
    setBusyId(`plug:${entry.slug}`);
    try {
      if ((activeSourceUrl !== null || liveLoaded) && entry.manifest_url.startsWith('https://')) {
        const allowCommunity = allowUnsigned && !entry.verified_official;
        await postJson('/api/v3/modules/cartridges/install-url', {
          url: entry.manifest_url,
          apply_profile: false,
          allow_community_unsigned: allowCommunity,
          enable_dependencies: !allowCommunity,
        });
      } else {
        await postJson('/api/v3/modules/cartridges/install', {
          slug: entry.slug,
          enable_dependencies: true,
        });
      }
      onNotify(`Installed "${entry.name}"`);
      await onRefresh();
      setOpenPackSlug(entry.slug);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const uninstallPlugin = async (slug: string, name: string) => {
    if (!isOwner) return;
    setBusyId(`plug:${slug}`);
    try {
      await postJson(`/api/v3/modules/cartridges/${encodeURIComponent(slug)}/remove`);
      if (openPackSlug === slug) setOpenPackSlug(null);
      onNotify(`Uninstalled "${name}" (records preserved)`);
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const applyTemplate = async (slug: string, name: string) => {
    if (!isOwner) return;
    setBusyId(`tpl:${slug}`);
    try {
      await postJson(`/api/v3/modules/profile/${encodeURIComponent(slug)}`);
      onNotify(`Applied "${name}": workspace updated`);
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const qTokens = useMemo(() => query.trim().toLowerCase().split(/\s+/).filter(Boolean), [query]);
  const matchesQuery = (hay: string) => qTokens.length === 0 || qTokens.every((tok) => hay.toLowerCase().includes(tok));
  const visibleModules = useMemo(() => {
    if (activeSourceUrl !== null) return [];
    return (overview?.modules ?? []).filter((m) => {
      if (tab === 'installed' && !m.enabled) return false;
      if (tab === 'browse' && category === 'plugins') return false;
      if (tab === 'browse' && category !== 'all' && categoryForModule(m) !== category) return false;
      return matchesQuery(`${m.name} ${m.summary} ${m.category} ${m.id}`);
    });
  }, [overview?.modules, tab, category, qTokens, activeSourceUrl]);

  const visiblePlugins = useMemo(() => {
    if (tab === 'installed') {
      return (overview?.cartridges ?? [])
        .filter((c) => c.installed)
        .filter((c) => matchesQuery(`${c.name} ${c.summary} ${c.slug}`));
    }
    const merged: RegistryEntry[] = [...registryEntries];
    if (activeSourceUrl === null) {
      const seen = new Set(merged.map((e) => e.slug));
      for (const c of overview?.cartridges ?? []) {
        if (seen.has(c.slug)) continue;
        if (!matchesQuery(`${c.name} ${c.summary} ${c.slug} ${c.provides_model}`)) continue;
        merged.push({
          slug: c.slug,
          name: c.name,
          source_suite: 'Statera Built-in Pack',
          category: c.required_module === 'hospitality-pos' ? 'Hospitality' : 'Operations',
          profile: '',
          provides_model: c.provides_model,
          required_module: c.required_module,
          chart: '',
          verified_official: true,
          manifest_url: `/api/v3/modules/cartridges/${encodeURIComponent(c.slug)}/manifest.toml`,
          summary: c.summary,
          fields: [],
        });
      }
    }
    return merged.filter((e) => {
      if (!matchesQuery(`${e.name} ${e.summary} ${e.slug} ${e.source_suite} ${e.category}`)) {
        return false;
      }
      if (category === 'all' || category === 'plugins') return true;
      return categoryForPlugin(e) === category;
    });
  }, [tab, overview?.cartridges, registryEntries, activeSourceUrl, category, qTokens]);

  const installedTotal = (overview?.enabled_ids.length ?? 0) + installedCartSlugs.size;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }} data-testid="app-store-view">
      {/* Header & Clean Tabs */}
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Store size={20} style={{ color: 'var(--brand)' }} />
            <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700, letterSpacing: '-0.02em' }}>App Store</h2>
            <span className="badge badge-brand">{installedTotal} installed</span>
          </div>
          <p style={{ margin: '4px 0 0', fontSize: 13, color: 'var(--ink-muted)' }}>
            Keep your workspace clean. Install only what you need, combine apps freely, or connect any GitHub repo or plugin server.
          </p>
        </div>

        <div className="tabs" role="tablist" aria-label="App Store sections" style={{ marginBottom: 0 }}>
          <button type="button" role="tab" aria-selected={tab === 'browse'} className={`tab-btn ${tab === 'browse' ? 'active' : ''}`} onClick={() => setTab('browse')} data-testid="store-tab-browse">
            <LayoutGrid size={14} /> Browse Store
          </button>
          <button type="button" role="tab" aria-selected={tab === 'installed'} className={`tab-btn ${tab === 'installed' ? 'active' : ''}`} onClick={() => setTab('installed')} data-testid="store-tab-installed">
            <CheckCircle2 size={14} /> Installed ({installedTotal})
          </button>
          <button type="button" role="tab" aria-selected={tab === 'templates'} className={`tab-btn ${tab === 'templates' ? 'active' : ''}`} onClick={() => setTab('templates')} data-testid="store-tab-templates">
            <SlidersHorizontal size={14} /> Starter Templates
          </button>
        </div>
      </div>

      {/* GitHub & Custom Plugin Hosting Server Bar (kept mounted across tab switches) */}
      <div data-statera-chrome="true"><AgentPluginBuilderBanner isOwner={isOwner} canUpgrades={!overview?.allowed_routes || overview.allowed_routes.includes('upgrades')} onNavigate={onNavigate} onNotify={onNotify} /></div>
      <div data-statera-chrome="true" style={{ display: tab === 'templates' ? 'none' : undefined }}>
        <AppStoreRemoteBar
          isOwner={isOwner}
          activeSourceUrl={activeSourceUrl}
          liveLoaded={liveLoaded}
          resolvedSourceUrl={resolvedSourceUrl}
          allowUnsigned={allowUnsigned}
          onAllowUnsignedChange={setAllowUnsigned}
          busyId={busyId}
          onBusyChange={setBusyId}
          onSelectSource={(url, live) => {
            setActiveSourceUrl(url);
            setLiveMode(Boolean(live));
            setSyncNonce((n) => n + 1);
            if (url !== null) setTab('browse');
          }}
          onInstalledSlug={(slug) => setOpenPackSlug(slug)}
          onRefresh={onRefresh}
          onNotify={onNotify}
        />
      </div>

      {/* Live Open Workspace Drawer for any installed Plugin */}
      <CartridgeRecordDrawer
        slug={openPackSlug}
        busyId={busyId}
        onBusyChange={setBusyId}
        onClose={() => setOpenPackSlug(null)}
        onNotify={onNotify}
      />

      {registryErr && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', fontSize: 13 }}>
          {registryErr}
        </div>
      )}

      {/* Search & Category Filter Row */}
      {tab !== 'templates' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            <div style={{ position: 'relative', flex: '1 1 260px', maxWidth: 420 }}>
              <Search size={14} style={{ position: 'absolute', insetInlineStart: 10, top: '50%', transform: 'translateY(-50%)', color: 'var(--ink-muted)' }} />
              <input
                className="input"
                style={{ paddingInlineStart: 32, width: '100%' }}
                placeholder="Search apps, CCTV, Science Lab, Delivery, GitHub plugins…"
                aria-label="Search App Store"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                data-testid="app-store-search"
              />
            </div>
            {tab === 'browse' && activeSourceUrl === null && (
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                {CATEGORY_PILLS.map((pill) => (
                  <button
                    key={pill.id}
                    type="button"
                    aria-pressed={category === pill.id}
                    className={`btn btn-sm ${category === pill.id ? 'btn-primary' : ''}`}
                    onClick={() => setCategory(pill.id)}
                    data-testid={`store-cat-${pill.id}`}
                  >
                    {pill.label}
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* Section A: Statera Native Apps */}
          {visibleModules.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ fontSize: 12, fontWeight: 700, textTransform: 'uppercase', letterSpacing: '0.04em', color: 'var(--ink-muted)' }}>
                {tab === 'installed' ? 'Installed Apps' : 'Statera Apps'} ({visibleModules.length})
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))', gap: 12 }}>
                {visibleModules.map((m) => {
                  const cat = categoryForModule(m);
                  const openRoute = primaryRouteForModule(m);
                  return (
                    <div
                      key={m.id}
                      className={`card card-pad ${m.enabled ? 'module-card-installed' : ''}`}
                      style={{
                        display: 'flex',
                        flexDirection: 'column',
                        justifyContent: 'space-between',
                        gap: 12,
                      }}
                      data-testid={`app-card-${m.id}`}
                    >
                      <div>
                        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                            <span style={{ color: 'var(--brand)', display: 'inline-flex' }}><CategoryIcon cat={cat} /></span>
                            <strong style={{ fontSize: 14, overflow: 'hidden', textOverflow: 'ellipsis' }}>{m.name}</strong>
                          </div>
                          {m.locked ? (
                            <span className="badge badge-ok">Core</span>
                          ) : m.enabled ? (
                            <span className="badge badge-brand">Installed</span>
                          ) : null}
                        </div>
                        <p style={{ margin: '8px 0 0', fontSize: 12.5, color: 'var(--ink-muted)', lineHeight: 1.45 }}>
                          {m.summary}
                        </p>
                      </div>
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                        <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{m.category}</span>
                        <div style={{ display: 'flex', gap: 6 }}>
                          {m.enabled && openRoute && (
                            <button type="button" className="btn btn-sm" onClick={() => onNavigate(openRoute)} data-testid={`app-open-${m.id}`}>
                              Open
                            </button>
                          )}
                          {!m.locked && isOwner && (
                            <button
                              type="button"
                              className={`btn btn-sm ${m.enabled ? '' : 'btn-primary'}`}
                              disabled={busyId !== null}
                              onClick={() => void toggleModule(m, !m.enabled)}
                              data-testid={`app-toggle-${m.id}`}
                            >
                              {busyId === `mod:${m.id}` ? '…' : m.enabled ? 'Uninstall' : 'Install'}
                            </button>
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* Section B: GitHub & Plugin Hosting Server Add-On Packs */}
          {visiblePlugins.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10, marginTop: visibleModules.length > 0 ? 8 : 0 }}>
              <div style={{ fontSize: 12, fontWeight: 700, textTransform: 'uppercase', letterSpacing: '0.04em', color: 'var(--ink-muted)' }}>
                {tab === 'installed'
                  ? `Installed GitHub & Extension Packs (${visiblePlugins.length})`
                  : activeSourceUrl
                    ? `Plugins from Connected Server (${visiblePlugins.length})`
                    : `GitHub Plugin Catalog (${visiblePlugins.length})`}
              </div>
              {tab === 'installed' ? (
                <InstalledPluginGrid
                  items={visiblePlugins as NonNullable<BootstrapPayload['modules']>['cartridges']}
                  isOwner={isOwner}
                  busyId={busyId}
                  onOpen={setOpenPackSlug}
                  onUninstall={(slug, name) => void uninstallPlugin(slug, name)}
                />
              ) : (
                <CatalogPluginGrid
                  entries={visiblePlugins as RegistryEntry[]}
                  installedCartSlugs={installedCartSlugs}
                  installedModuleIds={installedModuleIds}
                  moduleNameById={moduleNameById}
                  isOwner={isOwner}
                  busyId={busyId}
                  onOpen={setOpenPackSlug}
                  onInstall={(entry) => void installPlugin(entry)}
                  onUninstall={(slug, name) => void uninstallPlugin(slug, name)}
                  onCopyAgentPrompt={(entry) => {
                    const origin = window.location.origin;
                    const txt = `Customize or extend the Statera plugin "${entry.name}" for ${data.company.name}.\n1. Read the developer build guide first: ${origin}/agent-build-guide.md\n2. Inspect the plugin schema via Statera MCP: statera_modules(action: "registry", query: "${entry.name}")\n3. Connect Remote MCP: ${origin}/api/v3/mcp\n4. Keep changes in a private GitHub repo, grant read-only collaborator access, and submit for Admin review via \`statera upgrades propose --server ${origin} --visibility private_collaborator\`.`;
                    void navigator.clipboard.writeText(txt).then(() => onNotify(`Copied AI agent prompt for "${entry.name}".`));
                  }}
                />
              )}
            </div>
          )}

          {loadingRegistry && visiblePlugins.length === 0 && (
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))', gap: 12 }}>
              <div className="skeleton" style={{ height: 132 }} />
              <div className="skeleton" style={{ height: 132 }} />
              <div className="skeleton" style={{ height: 132 }} />
            </div>
          )}

          {!loadingRegistry && visibleModules.length === 0 && visiblePlugins.length === 0 && (
            <div className="card card-pad" style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 32 }}>
              No matching apps or plugins found. Try another search or connect a GitHub plugin repository above.
            </div>
          )}
        </div>
      )}

      {/* Starter Templates Tab (Tucked cleanly away from daily view!) */}
      {tab === 'templates' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }} data-testid="store-templates-panel">
          <div className="card card-pad" style={{ fontSize: 13, color: 'var(--ink-muted)' }}>
            Starter templates configure a clean set of apps for your type of organization in one click. Your ledger and saved records are never deleted, and you can add or remove individual apps anytime in <strong>Browse Store</strong>.
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(290px, 1fr))', gap: 12 }}>
            {profiles.map((p) => {
              const isActive = overview?.active_profile === p.slug;
              return (
                <div
                  key={p.slug}
                  className={`card card-pad ${isActive ? 'module-card-installed' : ''}`}
                  style={{
                    display: 'flex',
                    flexDirection: 'column',
                    justifyContent: 'space-between',
                    gap: 10,
                  }}
                >
                  <div>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                      <strong style={{ fontSize: 14 }}>{p.name}</strong>
                      {isActive && <span className="badge badge-brand">Active</span>}
                    </div>
                    <p style={{ margin: '6px 0 0', fontSize: 12.5, color: 'var(--ink-muted)', lineHeight: 1.45 }}>{p.summary}</p>
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                    <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{p.enabled_modules.length} apps</span>
                    {isOwner && (
                      <button
                        type="button"
                        className={`btn btn-sm ${isActive ? '' : 'btn-primary'}`}
                        disabled={busyId !== null}
                        onClick={() => void applyTemplate(p.slug, p.name)}
                        data-testid={`template-apply-${p.slug}`}
                      >
                        {isActive ? 'Applied' : 'Use Template'}
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

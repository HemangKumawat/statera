import { useEffect, useRef, useState } from 'react';
import { Download, Globe, Plus, RefreshCw, Server, ShieldCheck, Trash2, Upload, X } from 'lucide-react';
import { getJson, postJson, putJson } from '../api';

export interface SavedPluginSource {
  label: string;
  url: string;
}

interface Props {
  isOwner: boolean;
  activeSourceUrl: string | null;
  liveLoaded: boolean;
  resolvedSourceUrl: string;
  allowUnsigned: boolean;
  onAllowUnsignedChange: (v: boolean) => void;
  busyId: string | null;
  onBusyChange: (id: string | null) => void;
  onSelectSource: (url: string | null, live?: boolean) => void;
  onInstalledSlug: (slug: string) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const SURFACE_KEY = '__plugin_sources__';

function shortHostLabel(raw: string): string {
  const clean = raw.trim().replace(/^https?:\/\//i, '').replace(/\/+$/, '');
  const parts = clean.split('/');
  if ((parts[0] === 'github.com' || parts[0] === 'raw.githubusercontent.com') && parts.length >= 3) {
    return `${parts[1]}/${parts[2]}`;
  }
  return parts[0] || clean;
}

export function AppStoreRemoteBar({
  isOwner,
  activeSourceUrl,
  liveLoaded,
  resolvedSourceUrl,
  allowUnsigned,
  onAllowUnsignedChange,
  busyId,
  onBusyChange,
  onSelectSource,
  onInstalledSlug,
  onRefresh,
  onNotify,
}: Props) {
  const [sources, setSources] = useState<SavedPluginSource[]>([]);
  const [syncRev, setSyncRev] = useState(0);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [serverInput, setServerInput] = useState('');
  const [pluginUrlInput, setPluginUrlInput] = useState('');
  const [sourcesLoaded, setSourcesLoaded] = useState(false);
  const [sourcesLoadError, setSourcesLoadError] = useState('');
  const [pasteOpen, setPasteOpen] = useState(false);
  const [manifestToml, setManifestToml] = useState('');
  const fileRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onTopic = (ev: Event) => {
      const topic = (ev as CustomEvent<string>).detail;
      if (topic === 'ui_surface' || topic === 'reconnect') setSyncRev((n) => n + 1);
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, []);

  useEffect(() => {
    if (!isOwner) {
      setSources([]);
      setSourcesLoaded(true);
      setSourcesLoadError('');
      return;
    }
    let active = true;
    setSourcesLoaded(false);
    setSourcesLoadError('');
    getJson<{ surface?: { surface?: { sources?: SavedPluginSource[] } } }>(
      `/api/v3/ui/surfaces/${SURFACE_KEY}?scope=company`
    )
      .then((res) => {
        if (!active) return;
        const list = res.surface?.surface?.sources;
        setSources(
          Array.isArray(list)
            ? list.filter((s) => s && typeof s.url === 'string' && typeof s.label === 'string')
            : []
        );
        setSourcesLoaded(true);
      })
      .catch((err) => {
        if (!active) return;
        setSourcesLoadError(err instanceof Error ? err.message : 'Failed to load saved plugin sources');
        setSourcesLoaded(false);
      });
    return () => { active = false; };
  }, [isOwner, syncRev]);

  const persistSources = async (next: SavedPluginSource[]): Promise<boolean> => {
    if (!isOwner) return false;
    if (!sourcesLoaded || sourcesLoadError) {
      onNotify('Saved plugin sources have not loaded cleanly yet: retry loading before modifying.', true);
      return false;
    }
    try {
      await putJson(`/api/v3/ui/surfaces/${SURFACE_KEY}`, { scope: 'company', surface: { sources: next } });
      setSources(next);
      return true;
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Failed to save plugin source', true);
      return false;
    }
  };

  const handleBrowseServer = (e: React.FormEvent) => {
    e.preventDefault();
    const u = serverInput.trim();
    if (!u) return;
    onSelectSource(u, true);
  };

  const handleSaveServer = async () => {
    const u = serverInput.trim();
    if (!u) return;
    onBusyChange('save-source');
    try {
      const probe = await getJson<{ source_url?: string }>(
        `/api/v3/modules/registry?source=${encodeURIComponent(u)}&live=true`
      );
      const canonical = probe.source_url || u;
      const label = shortHostLabel(u);
      const next = [...sources.filter((s) => s.url !== canonical), { label, url: canonical }];
      if (await persistSources(next)) {
        onSelectSource(canonical, true);
        setServerInput('');
        onNotify(`Connected plugin source "${label}" (synced across computers)`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  const handleRemoveServer = async (url: string) => {
    const next = sources.filter((s) => s.url !== url);
    if (await persistSources(next)) {
      if (activeSourceUrl === url) onSelectSource(null, false);
      onNotify('Removed saved plugin source');
    }
  };

  const handleDownloadPlugin = async (e: React.FormEvent) => {
    e.preventDefault();
    const url = pluginUrlInput.trim();
    if (!url) return;
    onBusyChange('url-install');
    try {
      const res = await postJson<{ cartridge?: { slug: string; name: string }; ml_dsa_65_verified?: boolean }>(
        '/api/v3/modules/cartridges/install-url',
        { url, apply_profile: false, allow_community_unsigned: allowUnsigned, enable_dependencies: !allowUnsigned }
      );
      onNotify(
        `Installed "${res.cartridge?.name ?? res.cartridge?.slug ?? 'plugin'}" (${res.ml_dsa_65_verified ? 'signed' : 'community custom table'})`
      );
      setPluginUrlInput('');
      await onRefresh();
      if (res.cartridge?.slug) onInstalledSlug(res.cartridge.slug);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  const handleUploadToml = async (raw: string) => {
    if (!raw.trim()) return;
    onBusyChange('toml-upload');
    try {
      const res = await postJson<{ cartridge?: { slug: string; name: string } }>(
        '/api/v3/modules/cartridges/upload',
        { manifest_toml: raw, apply_profile: false, allow_community_unsigned: allowUnsigned }
      );
      onNotify(`Installed "${res.cartridge?.name ?? res.cartridge?.slug ?? 'plugin'}" from .toml`);
      setManifestToml('');
      setPasteOpen(false);
      await onRefresh();
      if (res.cartridge?.slug) onInstalledSlug(res.cartridge.slug);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      onBusyChange(null);
    }
  };

  return (
    <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }} data-testid="app-store-remote-bar">
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <button
            type="button"
            aria-pressed={activeSourceUrl === null}
            className={`btn btn-sm ${activeSourceUrl === null ? 'btn-primary' : ''}`}
            onClick={() => onSelectSource(null, false)}
            data-testid="source-official"
          >
            <ShieldCheck size={13} /> Official GitHub Store
          </button>
          <button
            type="button"
            className="btn btn-sm"
            disabled={busyId !== null}
            onClick={() => onSelectSource(activeSourceUrl, true)}
            title="Fetch live registry.toml from GitHub or plugin server over HTTPS"
            data-testid="sync-live-github"
          >
            <RefreshCw size={12} /> {liveLoaded ? 'Re-Sync Live' : 'Sync Live from GitHub'}
          </button>
          {sources.map((src) => (
            <div key={src.url} style={{ display: 'inline-flex', alignItems: 'center', gap: 2 }}>
              <button
                type="button"
                aria-pressed={activeSourceUrl === src.url}
                className={`btn btn-sm ${activeSourceUrl === src.url ? 'btn-primary' : ''}`}
                onClick={() => onSelectSource(src.url, true)}
                title={src.url}
              >
                <Server size={12} /> {src.label}
              </button>
              {isOwner && (
                <button
                  type="button"
                  className="btn btn-sm btn-icon"
                  disabled={!sourcesLoaded || Boolean(sourcesLoadError) || busyId !== null}
                  aria-label={`Remove source ${src.label}`}
                  onClick={() => void handleRemoveServer(src.url)}
                >
                  <Trash2 size={11} />
                </button>
              )}
            </div>
          ))}
        </div>

        <button
          type="button"
          aria-pressed={drawerOpen}
          className={`btn btn-sm ${drawerOpen ? 'btn-primary' : ''}`}
          onClick={() => setDrawerOpen((v) => !v)}
          data-testid="toggle-github-connect"
        >
          {drawerOpen ? <X size={13} /> : <Plus size={13} />}
          {drawerOpen ? 'Hide Connections' : 'Install from GitHub / Server'}
        </button>
      </div>

      {sourcesLoadError && (
        <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, padding: '6px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12 }}>
          <span>Could not load saved plugin sources: {sourcesLoadError}</span>
          <button type="button" className="btn btn-sm" onClick={() => setSyncRev((n) => n + 1)}>Retry</button>
        </div>
      )}

      {liveLoaded && (
        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <Globe size={12} style={{ color: 'var(--brand)' }} />
          <span>Live catalog loaded from <code className="mono">{resolvedSourceUrl}</code></span>
        </div>
      )}

      {drawerOpen && (
        <div
          style={{ display: 'flex', flexDirection: 'column', gap: 12, paddingTop: 12, borderTop: '1px solid var(--border)' }}
          data-testid="github-server-drawer"
        >
          <form onSubmit={handleBrowseServer} style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <input
              className="input"
              style={{ flex: '1 1 280px', fontSize: 12.5 }}
              placeholder="Browse GitHub repo or server: owner/repo or https://plugins.myserver.de/registry.toml"
              aria-label="GitHub repo or plugin hosting server URL"
              value={serverInput}
              onChange={(e) => setServerInput(e.target.value)}
              data-testid="plugin-server-url-input"
            />
            <button type="submit" className="btn btn-sm" disabled={busyId !== null || !serverInput.trim()}>
              <Server size={13} /> Browse Server
            </button>
            {isOwner && (
              <button type="button" className="btn btn-sm" disabled={busyId !== null || !serverInput.trim() || !sourcesLoaded || Boolean(sourcesLoadError)} onClick={() => void handleSaveServer()}>
                <Plus size={13} /> {busyId === 'save-source' ? 'Checking…' : 'Save Source'}
              </button>
            )}
          </form>

          {isOwner ? (
            <>
              <form onSubmit={(e) => void handleDownloadPlugin(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
                  <input
                    className="input"
                    style={{ flex: '1 1 280px', fontSize: 12.5 }}
                    placeholder="Auto-download plugin: owner/repo/cartridges/pack or https://plugins.myserver.de/pack/manifest.toml"
                    aria-label="Direct GitHub or plugin server manifest URL"
                    value={pluginUrlInput}
                    onChange={(e) => setPluginUrlInput(e.target.value)}
                    data-testid="direct-plugin-url-input"
                  />
                  <button
                    type="submit"
                    className="btn btn-primary btn-sm"
                    disabled={busyId !== null || !pluginUrlInput.trim()}
                    data-testid="direct-plugin-install-btn"
                  >
                    <Download size={13} /> {busyId === 'url-install' ? 'Downloading…' : 'Download & Install'}
                  </button>
                  <input
                    ref={fileRef}
                    type="file"
                    aria-label="Upload plugin TOML manifest"
                    accept=".toml,text/plain"
                    style={{ display: 'none' }}
                    onChange={(e) => {
                      const f = e.target.files?.[0];
                      e.target.value = '';
                      if (f) void f.text().then(handleUploadToml);
                    }}
                  />
                  <button type="button" className="btn btn-sm" disabled={busyId !== null} onClick={() => fileRef.current?.click()}>
                    <Upload size={13} /> Upload .toml
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setPasteOpen((v) => !v)}>
                    {pasteOpen ? 'Cancel Paste' : 'Paste .toml'}
                  </button>
                </div>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12, color: 'var(--ink-muted)', cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={allowUnsigned}
                    onChange={(e) => onAllowUnsignedChange(e.target.checked)}
                    data-testid="allow-community-unsigned-checkbox"
                  />
                  Allow unsigned community data-table packs (owner-explicit trust; official signed packs verify automatically)
                </label>
              </form>

              {pasteOpen && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <textarea
                    className="input mono"
                    rows={5}
                    style={{ fontSize: 12 }}
                    aria-label="Plugin manifest TOML" placeholder={'id = "my-custom-pack"\nname = "My Custom Pack"\nring = 2\nprovides_model = "x_custom.item"\nfields = ["title", "status", "notes"]'}
                    value={manifestToml}
                    onChange={(e) => setManifestToml(e.target.value)}
                  />
                  <div>
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={busyId !== null || !manifestToml.trim()}
                      onClick={() => void handleUploadToml(manifestToml)}
                    >
                      Install Pasted Pack
                    </button>
                  </div>
                </div>
              )}
            </>
          ) : (
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Signed in as Manager (browse-only). Ask an Owner to install plugins or save custom servers.
            </div>
          )}
        </div>
      )}
    </div>
  );
}

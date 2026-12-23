import { Download, ExternalLink, FolderOpen, Terminal, Trash2 } from 'lucide-react';
import type { AppRoute, CompanyModuleState, InstalledCartridgeRow } from '../types';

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

export const CATEGORY_PILLS = [
  { id: 'all', label: 'All Apps' },
  { id: 'hospitality', label: 'Hospitality' },
  { id: 'comms', label: 'Inbox & Support' },
  { id: 'marketing', label: 'Marketing & Social' },
  { id: 'ops', label: 'Operations & HR' },
  { id: 'edge', label: 'CCTV & Wi-Fi' },
  { id: 'science', label: 'Science & Labs' },
  { id: 'ngo', label: 'NGO & Community' },
  { id: 'plugins', label: 'GitHub Plugins' },
] as const;

export type CategoryId = (typeof CATEGORY_PILLS)[number]['id'];

export function categoryForModule(m: CompanyModuleState): CategoryId {
  if (m.id === 'science-lab-ops') return 'science';
  if (m.id === 'venue-edge-ops') return 'edge';
  if (m.id === 'prompt-commons' || m.id === 'upgrade-consolidation' || m.id === 'workspace-studio' || m.id.startsWith('ngo-')) return 'ngo';
  if (m.id === 'decision-inbox') return 'comms';
  if (['hospitality-pos', 'reservations-host', 'delivery-aggregators', 'banquet-events'].includes(m.id)) return 'hospitality';
  if (['inbox-crm', 'support-desk', 'meeting-crm'].includes(m.id)) return 'comms';
  if (['growth-automation', 'reputation-reach', 'social-autopilot', 'agency-multitenant'].includes(m.id)) return 'marketing';
  return 'ops';
}

export function categoryForPlugin(e: RegistryEntry): CategoryId {
  const hay = `${e.category} ${e.source_suite} ${e.slug} ${e.required_module}`.toLowerCase();
  if (hay.includes('sci') || hay.includes('uni')) return 'science';
  if (hay.includes('edge') || hay.includes('cctv') || hay.includes('wifi')) return 'edge';
  if (hay.includes('ngo') || hay.includes('nonprofit') || hay.includes('community')) return 'ngo';
  if (hay.includes('hospitality') || hay.includes('hotel') || hay.includes('haccp') || hay.includes('sommelier') || hay.includes('banquet') || hay.includes('reservation')) return 'hospitality';
  if (hay.includes('marketing') || hay.includes('growth') || hay.includes('seo') || hay.includes('whatsapp') || hay.includes('campaign') || hay.includes('media-dub') || hay.includes('pledge') || hay.includes('press')) return 'marketing';
  return 'ops';
}

export function primaryRouteForModule(m: CompanyModuleState): AppRoute | null {
  const first = m.routes[0];
  if (!first) return null;
  if (m.id === 'core-ledger') return 'accounting';
  return first as AppRoute;
}

interface InstalledProps {
  items: InstalledCartridgeRow[];
  isOwner: boolean;
  busyId: string | null;
  onOpen: (slug: string) => void;
  onUninstall: (slug: string, name: string) => void;
}

export function InstalledPluginGrid({ items, isOwner, busyId, onOpen, onUninstall }: InstalledProps) {
  return (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))', gap: 12 }}>
      {items.map((c) => (
        <div
          key={c.slug}
          className="card card-pad module-card-installed"
          style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 10 }}
          data-testid={`plugin-card-${c.slug}`}
        >
          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
              <strong style={{ fontSize: 13.5 }}>{c.name}</strong>
              <span className="badge badge-ok">Installed</span>
            </div>
            <p style={{ margin: '6px 0 0', fontSize: 12, color: 'var(--ink-muted)', lineHeight: 1.4 }}>{c.summary}</p>
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => onOpen(c.slug)} data-testid={`plugin-open-${c.slug}`}>
              <FolderOpen size={12} /> Open
            </button>
            {isOwner && (
              <button type="button" className="btn btn-sm" disabled={busyId !== null} onClick={() => onUninstall(c.slug, c.name)} data-testid={`plugin-remove-${c.slug}`}>
                <Trash2 size={12} /> Uninstall
              </button>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}

interface CatalogProps {
  entries: RegistryEntry[];
  installedCartSlugs: Set<string>;
  installedModuleIds: Set<string>;
  moduleNameById: Map<string, string>;
  isOwner: boolean;
  busyId: string | null;
  onOpen: (slug: string) => void;
  onInstall: (entry: RegistryEntry) => void;
  onUninstall: (slug: string, name: string) => void;
  onCopyAgentPrompt?: (entry: RegistryEntry) => void;
}

function safeManifestHref(url: string): string | null {
  const u = url.trim();
  if (u.startsWith('https://') || u.startsWith('/api/v3/modules/cartridges/')) return u;
  return null;
}

export function CatalogPluginGrid({
  entries,
  installedCartSlugs,
  installedModuleIds,
  moduleNameById,
  isOwner,
  busyId,
  onOpen,
  onInstall,
  onUninstall,
  onCopyAgentPrompt,
}: CatalogProps) {
  return (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))', gap: 12 }}>
      {entries.map((entry) => {
        const isInst = installedCartSlugs.has(entry.slug);
        const needsDep = entry.required_module && !installedModuleIds.has(entry.required_module);
        const depLabel = moduleNameById.get(entry.required_module)?.split(',')[0] ?? entry.required_module;
        return (
          <div
            key={entry.slug}
            className={`card card-pad ${isInst ? 'module-card-installed' : ''}`}
            style={{
              display: 'flex',
              flexDirection: 'column',
              justifyContent: 'space-between',
              gap: 10,
            }}
            data-testid={`plugin-card-${entry.slug}`}
          >
            <div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <strong style={{ fontSize: 13.5 }}>{entry.name}</strong>
                <span className={`badge ${isInst ? 'badge-brand' : entry.verified_official ? 'badge-ok' : 'badge-neutral'}`}>
                  {isInst ? 'Installed' : entry.verified_official ? 'GitHub · Signed' : 'Server Pack'}
                </span>
              </div>
              <p style={{ margin: '6px 0 0', fontSize: 12, color: 'var(--ink-muted)', lineHeight: 1.4 }}>{entry.summary}</p>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <span style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{entry.source_suite}</span>
              <div style={{ display: 'flex', gap: 6 }}>
                {isInst ? (
                  <>
                    <button type="button" className="btn btn-sm btn-primary" onClick={() => onOpen(entry.slug)} data-testid={`plugin-open-${entry.slug}`}>
                      <FolderOpen size={12} /> Open
                    </button>
                    {isOwner && (
                      <button type="button" className="btn btn-sm" disabled={busyId !== null} onClick={() => onUninstall(entry.slug, entry.name)}>
                        Uninstall
                      </button>
                    )}
                  </>
                ) : isOwner ? (
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    disabled={busyId !== null}
                    onClick={() => onInstall(entry)}
                    title={needsDep ? `Will also enable ${depLabel}` : `Download & install ${entry.name}`}
                    data-testid={`plugin-install-${entry.slug}`}
                  >
                    <Download size={12} /> {busyId === `plug:${entry.slug}` ? 'Installing…' : needsDep ? `Install (+ ${depLabel.slice(0, 14)})` : 'Install'}
                  </button>
                ) : (
                  <>
                    {onCopyAgentPrompt && (
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        onClick={() => onCopyAgentPrompt(entry)}
                        data-testid={`plugin-agent-${entry.slug}`}
                      >
                        <Terminal size={12} /> Customize with AI
                      </button>
                    )}
                    {safeManifestHref(entry.manifest_url) && (
                      <a className="btn btn-sm" href={safeManifestHref(entry.manifest_url) ?? undefined} target="_blank" rel="noreferrer">
                        <ExternalLink size={12} /> View
                      </a>
                    )}
                  </>
                )}
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}

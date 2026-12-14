import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, LayoutGrid, Pin, Sparkles, SlidersHorizontal } from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { getJson, putJson } from '../api';

export interface QuickActionItem {
  label: string;
  route: AppRoute;
  tab?: string;
  tileId?: string;
  requiredModule?: string;
  hint?: string;
}

interface DockCategory {
  route: AppRoute;
  label: string;
  requiredModule?: string;
  actions: QuickActionItem[];
}

interface Props {
  activeRoute: AppRoute;
  activeRole?: string;
  data: BootstrapPayload | null;
  allowedRoutes?: AppRoute[];
  reorganiseMode: boolean;
  onToggleReorganise: () => void;
  onJump: (route: AppRoute, tab?: string) => void;
}

const STORAGE_KEY_PREFIX = 'statera_quick_slice_usage_v2';
const REORGANISABLE_ROUTES: ReadonlySet<AppRoute> = new Set(['overview', 'marketing', 'edge', 'science', 'trust']);

const ALL_CATEGORIES: DockCategory[] = [
  {
    route: 'overview',
    label: 'Overview',
    actions: [
      { label: 'Workspace Overview', route: 'overview', hint: 'Active daily summary' },
      { label: 'Web Reach & Sentiment Tile', route: 'overview', tileId: 'reach', requiredModule: 'reputation-reach', hint: 'Consolidated 30d reach' },
      { label: 'CCTV & Wi-Fi Tile', route: 'overview', tileId: 'edge', requiredModule: 'venue-edge-ops', hint: 'Live venue sensors' },
    ],
  },
  {
    route: 'pos',
    label: 'POS & Floor',
    actions: [
      { label: 'Live Floor Plan & Tables', route: 'pos', tab: 'floor', requiredModule: 'hospitality-pos', hint: 'Headcount & auto-clear' },
      { label: 'Kitchen KDS (Hold / Fire)', route: 'pos', tab: 'kds', requiredModule: 'hospitality-pos', hint: 'Live kitchen tickets' },
      { label: 'Table Reservations & Waitlist', route: 'pos', tab: 'reservations', requiredModule: 'reservations-host', hint: '0% commission bookings' },
      { label: 'Delivery (Lieferando / Wolt)', route: 'pos', tab: 'delivery', requiredModule: 'delivery-aggregators', hint: 'Auto-86 & direct /order' },
    ],
  },
  {
    route: 'banquet',
    label: 'Banquet & Events',
    actions: [
      { label: 'Hall Gantt & BEO Quotes', route: 'banquet', requiredModule: 'banquet-events', hint: 'Overlap guard & DIN 5008' },
      { label: 'Deals & Enquiries Pipeline', route: 'pipeline', requiredModule: 'inbox-crm', hint: 'Kanban conversion flow' },
    ],
  },
  {
    route: 'inbox',
    label: 'Inbox & Guests',
    requiredModule: 'inbox-crm',
    actions: [
      { label: 'Omnichannel & Calm Mail', route: 'inbox', hint: 'Screener · Feed · Paper Trail' },
      { label: 'AI Support Desk', route: 'support', requiredModule: 'support-desk', hint: 'Widget & 6-digit OTP' },
      { label: 'Contacts & Guests', route: 'contacts', hint: 'Unified directory' },
    ],
  },
  {
    route: 'accounting',
    label: 'Accounting & Bank',
    actions: [
      { label: 'Ledger, Invoices & Bank', route: 'accounting', hint: 'SKR03/04/42 & CAMT.053' },
      { label: 'GoBD Document Vault', route: 'documents', hint: 'Auto-sort & OCR archive' },
    ],
  },
  {
    route: 'marketing',
    label: 'Marketing & Social',
    actions: [
      { label: 'Social Autopilot', route: 'marketing', tab: 'social', requiredModule: 'postiz-social-autopilot', hint: 'Schedule, approve & sync' },
      { label: 'Web Presence & Reach Hub', route: 'marketing', tab: 'presence', requiredModule: 'reputation-reach', hint: 'All scraped places' },
      { label: 'Sentiment Radar & Reviews', route: 'marketing', tab: 'reputation', requiredModule: 'reputation-reach', hint: 'DE/EN aspect heatmap' },
      { label: 'Automations & Workflows', route: 'marketing', tab: 'workflows', requiredModule: 'omarchy-workflows', hint: 'Declarative workflows' },
      { label: 'Cash ROAS & CAPI', route: 'marketing', tab: 'roas', requiredModule: 'growth-automation', hint: 'True posted cash ROAS' },
    ],
  },
  {
    route: 'team',
    label: 'Team & Operations',
    actions: [
      { label: 'Shift Roster & ArbZG', route: 'team', requiredModule: 'team-hr-de', hint: 'Timeclock & DATEV LODAS' },
      { label: 'Projects & Tasks', route: 'projects', requiredModule: 'projects-field', hint: 'Kanban & field ops' },
      { label: 'Inventory & Recipes', route: 'inventory', requiredModule: 'inventory-mrp', hint: 'FIFO/AVCO & HACCP' },
    ],
  },
  {
    route: 'edge',
    label: 'CCTV & Wi-Fi',
    requiredModule: 'venue-edge-ops',
    actions: [
      { label: 'Local CCTV & Alerts', route: 'edge', hint: 'DSGVO Frigate rules & legal holds' },
      { label: 'Multi-Venue Wi-Fi Tuning', route: 'edge', hint: 'RF, QoS & guest VLAN presets' },
    ],
  },
  {
    route: 'science',
    label: 'Science Lab',
    requiredModule: 'science-lab-ops',
    actions: [
      { label: 'ELN, Instruments & FAIR Sort', route: 'science', hint: 'SHA3-256 ELN, OpenIRIS & GefStoffV' },
    ],
  },
  {
    route: 'ngo',
    label: 'NGO Hub',
    actions: [
      { label: 'Funds, Grants, ZPP & Chapters', route: 'ngo', hint: 'SKR42 & outreach workspace' },
    ],
  },
  {
    route: 'apps',
    label: 'App Store',
    actions: [
      { label: 'Browse Apps & GitHub Plugins', route: 'apps', hint: 'Install, combine or connect plugin servers' },
    ],
  },
  {
    route: 'trust',
    label: 'Settings',
    actions: [
      { label: 'Setup & Backups', route: 'trust', tab: 'setup', hint: 'Company, fiscal & encrypted backups' },
      { label: 'AI & Connectors', route: 'trust', tab: 'services', hint: 'BYO CLI & agent notes' },
      { label: 'Updates & Rollouts', route: 'trust', tab: 'ota', hint: 'Signed updates & rollbacks' },
      { label: 'Temp Access & Diagnostics', route: 'trust', tab: 'diagnostics', hint: 'Leases & outage diagnostics' },
      { label: 'Custom Workflows', route: 'trust', tab: 'workflows', requiredModule: 'omarchy-workflows', hint: 'Declarative *.toml recipes' },
      { label: 'Security & Audit', route: 'trust', tab: 'security', hint: 'Passkeys, RBAC & ledger proofs' },
    ],
  },
];

interface UsageState {
  counts: Record<string, number>;
  pinned: AppRoute[];
}

function loadLocalUsage(storageKey: string): UsageState {
  try {
    const raw = localStorage.getItem(storageKey);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<UsageState>;
      return {
        counts: parsed.counts && typeof parsed.counts === 'object' ? parsed.counts : {},
        pinned: Array.isArray(parsed.pinned) ? parsed.pinned : [],
      };
    }
  } catch {
    // ignore storage errors
  }
  return { counts: { overview: 5, pos: 4, banquet: 3, inbox: 3, accounting: 2 }, pinned: [] };
}

export function QuickSliceDock({
  activeRoute,
  activeRole,
  data,
  allowedRoutes,
  reorganiseMode,
  onToggleReorganise,
  onJump,
}: Props) {
  const scopeKey = `${STORAGE_KEY_PREFIX}:${data?.company?.id ?? 0}:${data?.session?.user_email ?? 'anon'}`;
  const [usage, setUsage] = useState<UsageState>(() => loadLocalUsage(scopeKey));
  const [openMenu, setOpenMenu] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  const barRef = useRef<HTMLDivElement>(null);
  const saveTimerRef = useRef<number | null>(null);
  const hydratedRef = useRef(false);
  const lastTrackedRouteRef = useRef<AppRoute | null>(null);

  useEffect(() => {
    document.documentElement.style.setProperty('--quick-dock-h', collapsed ? '26px' : '34px');
  }, [collapsed]);

  useEffect(() => {
    return () => {
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
    };
  }, []);

  // Reload scoped local usage & pull cross-device synced most-used weights when company/user changes or ui_surface updates
  const [dockRev, setDockRev] = useState(0);
  useEffect(() => {
    const onTopic = (ev: Event) => {
      const topic = (ev as CustomEvent<string>).detail;
      if (topic === 'ui_surface' || topic === 'reconnect') setDockRev((n) => n + 1);
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, []);
  useEffect(() => {
    let active = true;
    hydratedRef.current = false;
    setUsage(loadLocalUsage(scopeKey));
    getJson<{ surface?: { surface?: Partial<UsageState> } }>('/api/v3/ui/surfaces/__quick_dock__')
      .then((res) => {
        const remote = res.surface?.surface;
        if (!active) return;
        if (remote && typeof remote.counts === 'object') {
          setUsage((prev) => ({
            counts: { ...prev.counts, ...remote.counts },
            pinned: Array.isArray(remote.pinned) ? remote.pinned : prev.pinned,
          }));
        }
      })
      .catch(() => {})
      .finally(() => {
        if (active) hydratedRef.current = true;
      });
    return () => { active = false; };
  }, [scopeKey, dockRev]);

  const persistUsage = useCallback((next: UsageState) => {
    try {
      localStorage.setItem(scopeKey, JSON.stringify(next));
    } catch {
      // ignore
    }
    if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
    saveTimerRef.current = window.setTimeout(() => {
      putJson('/api/v3/ui/surfaces/__quick_dock__', {
        scope: 'user',
        surface: next,
      }).catch(() => {});
    }, 600);
  }, [scopeKey]);

  // Increment usage weight naturally when user navigates to a different route after hydration
  useEffect(() => {
    if (lastTrackedRouteRef.current === activeRoute) return;
    lastTrackedRouteRef.current = activeRoute;
    if (!hydratedRef.current) return;
    setUsage((prev) => {
      const next: UsageState = {
        ...prev,
        counts: { ...prev.counts, [activeRoute]: (prev.counts[activeRoute] ?? 0) + 1 },
      };
      persistUsage(next);
      return next;
    });
  }, [activeRoute, persistUsage]);

  // Close dropdown on outside click or Escape
  useEffect(() => {
    if (!openMenu) return;
    const onDown = (e: MouseEvent) => {
      if (barRef.current && !barRef.current.contains(e.target as Node)) setOpenMenu(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpenMenu(null);
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [openMenu]);

  const enabled = data?.modules?.enabled_ids;
  const available = useMemo(() => {
    const role = activeRole ?? data?.session?.role;
    const isVenueScoped = (data?.session?.allowed_venues?.length ?? 0) > 0;
    const isAdmin = !role || role === 'owner' || role === 'manager';
    const isUnscopedAdmin = isAdmin && !isVenueScoped;
    const isAuditor = role === 'tax_advisor' || role === 'betriebspruefer';
    const trustTabOk = (tab?: string): boolean => {
      if (!tab) return true;
      if (tab === 'ota' || tab === 'services' || tab === 'setup' || tab === 'v4') return isUnscopedAdmin;
      if (tab === 'workflows') return isUnscopedAdmin && Boolean(enabled?.includes('omarchy-workflows'));
      if (tab === 'diagnostics') return isAdmin || role === 'cleaner' || role === 'technician' || role === 'lab_technician' || role === 'temp_worker';
      if (tab === 'security') return isAdmin || isAuditor || role === 'ai_agent';
      return isUnscopedAdmin;
    };
    return ALL_CATEGORIES.filter(
      (c) => !c.requiredModule || !enabled || enabled.includes(c.requiredModule)
    )
      .map((c) => ({
        ...c,
        actions: c.actions.filter(
          (a) =>
            (!a.requiredModule || !enabled || enabled.includes(a.requiredModule)) &&
            (!allowedRoutes || allowedRoutes.length === 0 || allowedRoutes.includes(a.route)) &&
            (a.route !== 'trust' || trustTabOk(a.tab))
        ),
      }))
      .filter((c) => c.actions.length > 0);
  }, [enabled, allowedRoutes, activeRole, data?.session?.role, data?.session?.allowed_venues]);

  const ranked = useMemo(() => {
    return [...available].sort((a, b) => {
      const pa = usage.pinned.includes(a.route) ? 1000 : 0;
      const pb = usage.pinned.includes(b.route) ? 1000 : 0;
      return pb + (usage.counts[b.route] ?? 0) - (pa + (usage.counts[a.route] ?? 0));
    });
  }, [available, usage]);

  const [barWidth, setBarWidth] = useState<number>(() => (typeof window === 'undefined' ? 1280 : window.innerWidth));
  useEffect(() => {
    const onResize = () => setBarWidth(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  const sliceCap = barWidth <= 560 ? 2 : barWidth <= 920 ? 3 : barWidth <= 1180 ? 4 : 5;
  const topSlice = ranked.slice(0, sliceCap);
  const overflow = ranked.slice(sliceCap);

  const togglePin = (r: AppRoute) => {
    setUsage((prev) => {
      const exists = prev.pinned.includes(r);
      const pinned = exists ? prev.pinned.filter((x) => x !== r) : [...prev.pinned, r];
      const next = { ...prev, pinned };
      persistUsage(next);
      return next;
    });
  };

  if (collapsed) {
    return (
      <div className="quick-slice-bar collapsed" ref={barRef} data-testid="quick-slice-dock">
        <button type="button" className="quick-slice-pill" onClick={() => setCollapsed(false)}>
          <Sparkles size={12} /> Most Used Bar
        </button>
      </div>
    );
  }

  return (
    <div className="quick-slice-bar" ref={barRef} data-testid="quick-slice-dock" role="navigation" aria-label="Most used quick slice">
      <div className="quick-slice-items">
        <span className="quick-slice-tag" title="Automatically adapts to your most-used workspaces & syncs across computers">
          <Sparkles size={11} /> Most Used
        </span>
        {topSlice.map((cat) => {
          const isOpen = openMenu === cat.route;
          const isPinned = usage.pinned.includes(cat.route);
          const count = usage.counts[cat.route] ?? 0;
          return (
            <div key={cat.route} className="quick-slice-menu-wrap">
              <button
                type="button"
                className={`quick-slice-pill ${activeRoute === cat.route ? 'active' : ''} ${isOpen ? 'open' : ''}`}
                data-testid={`quick-slice-${cat.route}`}
                onClick={() => setOpenMenu(isOpen ? null : cat.route)}
              >
                {isPinned && <Pin size={10} />}
                <span>{cat.label}</span>
                <ChevronDown size={11} />
              </button>
              {isOpen && (
                <div className="quick-slice-dropdown" role="menu">
                  <div className="quick-slice-dd-head">
                    <span>{cat.label}</span>
                    <button
                      type="button"
                      className="quick-slice-pin-btn"
                      onClick={() => togglePin(cat.route)}
                      title={isPinned ? 'Unpin from top slice' : 'Pin to top slice'}
                    >
                      <Pin size={11} /> {isPinned ? 'Pinned' : `Pin (${count})`}
                    </button>
                  </div>
                  {cat.actions.map((act) => (
                    <button
                      key={`${act.route}-${act.tab ?? act.label}`}
                      type="button"
                      role="menuitem"
                      className="quick-slice-dd-item"
                      onClick={() => {
                        setOpenMenu(null);
                        onJump(act.route, act.tab);
                        if (act.tileId) {
                          window.setTimeout(() => {
                            document.querySelector(`[data-bento-tile="${act.tileId}"]`)?.scrollIntoView({ behavior: 'smooth', block: 'center' });
                          }, 120);
                        }
                      }}
                    >
                      <strong>{act.label}</strong>
                      {act.hint && <span>{act.hint}</span>}
                    </button>
                  ))}
                </div>
              )}
            </div>
          );
        })}

        {overflow.length > 0 && (
          <div className="quick-slice-menu-wrap">
            <button
              type="button"
              className={`quick-slice-pill ${openMenu === '__more__' ? 'open' : ''}`}
              onClick={() => setOpenMenu(openMenu === '__more__' ? null : '__more__')}
            >
              <span>More</span>
              <ChevronDown size={11} />
            </button>
            {openMenu === '__more__' && (
              <div className="quick-slice-dropdown" role="menu">
                {overflow.map((cat) => (
                  <button
                    key={cat.route}
                    type="button"
                    role="menuitem"
                    className="quick-slice-dd-item"
                    onClick={() => {
                      setOpenMenu(null);
                      onJump(cat.route);
                    }}
                  >
                    <strong>{cat.label}</strong>
                    <span>{usage.counts[cat.route] ?? 0} visits</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="quick-slice-actions">
        {REORGANISABLE_ROUTES.has(activeRoute) && (
          <button
            type="button"
            className={`quick-slice-pill ${reorganiseMode ? 'active' : ''}`}
            data-testid="toggle-reorganise-cards"
            onClick={onToggleReorganise}
            title="Drag & reorder cards/boxes across your workspace (synced across devices)"
          >
            <LayoutGrid size={11} />
            <span>{reorganiseMode ? 'Done Reordering' : 'Rearrange Cards'}</span>
          </button>
        )}
        <button
          type="button"
          className="quick-slice-icon"
          onClick={() => setCollapsed(true)}
          title="Minimize thin slice"
          aria-label="Minimize top bar"
        >
          <SlidersHorizontal size={11} />
        </button>
      </div>
    </div>
  );
}

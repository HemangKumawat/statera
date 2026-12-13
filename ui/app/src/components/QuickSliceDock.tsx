import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, LayoutGrid, Pin, Sparkles, SlidersHorizontal } from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { getJson, putJson } from '../api';

export interface QuickActionItem {
  label: string;
  route: AppRoute;
  tab?: string;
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
  data: BootstrapPayload | null;
  reorganiseMode: boolean;
  onToggleReorganise: () => void;
  onJump: (route: AppRoute, tab?: string) => void;
}

const STORAGE_KEY = 'statera_quick_slice_usage_v1';

const ALL_CATEGORIES: DockCategory[] = [
  {
    route: 'overview',
    label: 'Overview',
    actions: [
      { label: 'Bento Command Deck', route: 'overview', hint: 'Auto-snapping draggable cards' },
      { label: 'Web Reach & Sentiment Tile', route: 'overview', hint: 'Consolidated 30d reach' },
      { label: 'Edge Ops CCTV & Wi-Fi Tile', route: 'overview', hint: 'Live venue sensors' },
    ],
  },
  {
    route: 'marketing',
    label: 'Marketing & Social',
    requiredModule: 'reputation-reach',
    actions: [
      { label: 'Social Autopilot (Postiz)', route: 'marketing', tab: 'social', hint: 'Schedule, approve & sync' },
      { label: 'Web Presence & Reach Hub', route: 'marketing', tab: 'presence', hint: 'All scraped places' },
      { label: 'Sentiment Radar & Reviews', route: 'marketing', tab: 'reputation', hint: 'DE/EN aspect heatmap' },
      { label: 'Automations & Omarchy TOML', route: 'marketing', tab: 'workflows', hint: 'Declarative workflows' },
      { label: 'Cash ROAS & CAPI', route: 'marketing', tab: 'roas', hint: 'True posted cash ROAS' },
    ],
  },
  {
    route: 'pos',
    label: 'POS & Floor',
    requiredModule: 'hospitality-pos',
    actions: [
      { label: 'Live Floor Plan & Tables', route: 'pos', tab: 'floor', hint: 'Headcount & auto-clear' },
      { label: 'Kitchen KDS (Hold / Fire)', route: 'pos', tab: 'kds', hint: 'Live kitchen tickets' },
      { label: 'Zenchef Host & Waitlist', route: 'pos', tab: 'host', hint: '0% commission bookings' },
      { label: 'Delivery (Lieferando/Wolt)', route: 'pos', tab: 'delivery', hint: 'Auto-86 & direct /order' },
    ],
  },
  {
    route: 'trust',
    label: 'Labs, Edge & Modules',
    actions: [
      { label: 'Science Lab OS (ELN · FAIR)', route: 'trust', tab: 'science', hint: 'Auto-sort .czi/.lif, LIMS & hooks' },
      { label: 'Temp Access & Outage Diagnostics', route: 'trust', tab: 'diagnostics', hint: 'Sweeper→Tech leases & break-glass' },
      { label: 'OTA & IWinter Patch Rollouts', route: 'trust', tab: 'ota', hint: 'ML-DSA-65 A/B updates & Canary rings' },
      { label: 'Local CCTV & Wi-Fi Tuning', route: 'trust', tab: 'edge', hint: 'Frigate alerts, RF/eduroam presets' },
      { label: 'Modules & 50 Signed Packs', route: 'trust', tab: 'modules', hint: 'Toggle Ring-1/Ring-2 packs' },
      { label: 'Omarchy Workflows (*.toml)', route: 'trust', tab: 'workflows', hint: 'Custom user recipes' },
      { label: 'AI, Services & Agent Notes', route: 'trust', tab: 'services', hint: 'BYO CLI & agent notes' },
      { label: 'Security & 357 Lean Proofs', route: 'trust', tab: 'security', hint: 'ML-DSA-65 & Cedar RBAC' },
    ],
  },
  {
    route: 'accounting',
    label: 'Accounting & Tax',
    actions: [
      { label: 'Ledger, Invoices & Bank', route: 'accounting', hint: 'SKR03/04/42 & CAMT.053' },
      { label: 'GoBD Document Vault', route: 'documents', hint: 'Auto-sort & OCR archive' },
    ],
  },
  {
    route: 'banquet',
    label: 'Banquet & Events',
    requiredModule: 'banquet-events',
    actions: [
      { label: 'Hall Gantt & BEO Quotes', route: 'banquet', hint: 'Overlap guard & DIN 5008' },
      { label: 'Deals & Enquiries Pipeline', route: 'pipeline', hint: 'Kanban conversion flow' },
    ],
  },
  {
    route: 'inbox',
    label: 'Calm Mail & Inbox',
    requiredModule: 'inbox-crm',
    actions: [
      { label: 'Omnichannel & Calm Mail', route: 'inbox', hint: 'Screener · Feed · Paper Trail' },
      { label: 'AI Support Desk', route: 'support', hint: 'Widget & 6-digit OTP' },
      { label: 'Contacts & Guests', route: 'contacts', hint: 'Unified CRM spine' },
    ],
  },
  {
    route: 'team',
    label: 'Team & Shifts',
    requiredModule: 'team-hr-de',
    actions: [
      { label: 'Shift Roster & ArbZG', route: 'team', hint: 'Timeclock & DATEV LODAS' },
      { label: 'Projects & Sankalpas', route: 'projects', hint: 'Kanban & field ops' },
      { label: 'Inventory & Recipes', route: 'inventory', hint: 'FIFO/AVCO & HACCP' },
    ],
  },
];

interface UsageState {
  counts: Record<string, number>;
  pinned: AppRoute[];
}

function loadLocalUsage(): UsageState {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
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
  return { counts: { overview: 5, marketing: 4, pos: 3, trust: 3, accounting: 2 }, pinned: [] };
}

export function QuickSliceDock({
  activeRoute,
  data,
  reorganiseMode,
  onToggleReorganise,
  onJump,
}: Props) {
  const [usage, setUsage] = useState<UsageState>(() => loadLocalUsage());
  const [openMenu, setOpenMenu] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  const barRef = useRef<HTMLDivElement>(null);
  const saveTimerRef = useRef<number | null>(null);

  // Pull cross-device synced most-used weights once on mount
  useEffect(() => {
    let active = true;
    getJson<{ surface?: { surface?: Partial<UsageState> } }>('/api/v3/ui/surfaces/__quick_dock__')
      .then((res) => {
        const remote = res.surface?.surface;
        if (!active || !remote || typeof remote.counts !== 'object') return;
        setUsage((prev) => ({
          counts: { ...prev.counts, ...remote.counts },
          pinned: Array.isArray(remote.pinned) ? remote.pinned : prev.pinned,
        }));
      })
      .catch(() => {});
    return () => { active = false; };
  }, []);

  const persistUsage = useCallback((next: UsageState) => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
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
  }, []);

  // Increment usage weight naturally when user visits a route
  useEffect(() => {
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
    return ALL_CATEGORIES.filter(
      (c) => !c.requiredModule || !enabled || enabled.includes(c.requiredModule)
    );
  }, [enabled]);

  const ranked = useMemo(() => {
    return [...available].sort((a, b) => {
      const pa = usage.pinned.includes(a.route) ? 1000 : 0;
      const pb = usage.pinned.includes(b.route) ? 1000 : 0;
      return pb + (usage.counts[b.route] ?? 0) - (pa + (usage.counts[a.route] ?? 0));
    });
  }, [available, usage]);

  const topSlice = ranked.slice(0, 5);
  const overflow = ranked.slice(5);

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

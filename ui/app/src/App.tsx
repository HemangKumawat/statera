import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Briefcase,
  CalendarDays,
  CheckSquare,
  Clock,
  CreditCard,
  FileSignature,
  FileText,
  Inbox,
  LayoutDashboard,
  Megaphone,
  Menu,
  Moon,
  Package,
  Search,
  ShieldCheck,
  Sun,
  Users,
  UtensilsCrossed,
  X,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload, RoleKey, ThemeMode, UxMode } from './types';
import { fetchBootstrap, fetchLiveEvents, getActiveRole, setActiveRole } from './api';
import { CommandPalette } from './components/CommandPalette';
import { OverviewView } from './views/OverviewView';
import { InboxView } from './views/InboxView';
import { PipelineView } from './views/PipelineView';
import { BanquetView } from './views/BanquetView';
import { DocumentsView } from './views/DocumentsView';
import { AccountingView } from './views/AccountingView';
import { PosView } from './views/PosView';
import { InventoryView } from './views/InventoryView';
import { ProjectsView } from './views/ProjectsView';
import { ContactsView } from './views/ContactsView';
import { SignView } from './views/SignView';
import { MarketingView } from './views/MarketingView';
import { TeamView } from './views/TeamView';
import { TrustView } from './views/TrustView';
import { PublicSignView } from './views/PublicSignView';
import { PublicEnquiryView } from './views/PublicEnquiryView';
import { PublicBookView } from './views/PublicBookView';

const ROUTE_TITLES: Record<AppRoute, { title: string; subtitle: string }> = {
  overview: { title: 'Overview', subtitle: 'Executive command center · Odoo 19 Enterprise + GoHighLevel unified' },
  inbox: { title: 'Inbox & Conversations', subtitle: '3-pane WhatsApp, Email, SMS, FB/IG & Google Reviews' },
  pipeline: { title: 'CRM Pipeline', subtitle: '6-stage drag-and-drop Kanban · inline deal edit · chatter' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Room Gantt · BEO PDF · .ics feed · half-open overlap guard' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting GoBD 9-folder archive · re-file · Steuerberater export' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Multi-line invoices · Vendor Bills · Credit Notes · Assets · Bank' },
  pos: { title: 'Restaurant POS & KDS', subtitle: 'Floor plan · Kitchen Display · split-bill · BSI TSE & Loyalty' },
  inventory: { title: 'Inventory & Purchases', subtitle: 'Warehouse SKUs · Lean-proved FIFO valuation · Supplier POs' },
  projects: { title: 'Projects & Checklists', subtitle: 'Event BEO checklists & staff requests Kanban' },
  contacts: { title: 'Contacts & Smart Lists', subtitle: '360° directory · edit · merge · GHL/CSV import & loyalty' },
  sign: { title: 'E-Sign Contracts', subtitle: 'Handwritten canvas pad · countersign · ML-DSA-65 PDF certificate' },
  marketing: { title: 'Marketing, Flows & Forms', subtitle: 'Multi-step workflows · DSGVO campaigns · hosted forms · ROAS' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly roster · open shift claims · clock · payroll CSV' },
  trust: { title: 'Trust, Proofs & API', subtitle: '150 Lean 4 proofs · live Cedar RBAC · Safe Outbox · GmbH entities' },
};

function initialParams(): { theme: ThemeMode; mode: UxMode; route: AppRoute } {
  const qs = new URLSearchParams(window.location.search);
  const t = qs.get('theme');
  const m = qs.get('mode');
  const r = qs.get('view') as AppRoute | null;
  const savedTheme = (localStorage.getItem('statera_theme') as ThemeMode | null) ?? 'chalk';
  const savedMode = (localStorage.getItem('statera_mode') as UxMode | null) ?? 'pro';
  return {
    theme: t === 'obsidian' || t === 'chalk' ? t : savedTheme,
    mode: m === 'simple' || m === 'pro' ? m : savedMode,
    route: r && r in ROUTE_TITLES ? r : 'overview',
  };
}

export function App() {
  const pathname = window.location.pathname;
  if (pathname.startsWith('/sign/')) {
    const token = pathname.slice('/sign/'.length).replace(/\/+$/, '');
    return <PublicSignView token={token} />;
  }
  if (pathname.startsWith('/forms/')) {
    const slug = pathname.slice('/forms/'.length).replace(/\/+$/, '') || 'banquet-enquiry';
    return <PublicEnquiryView slug={slug} />;
  }
  if (pathname === '/book' || pathname === '/book/') {
    return <PublicBookView />;
  }
  return <WorkspaceApp />;
}

function WorkspaceApp() {
  const init = useMemo(() => initialParams(), []);
  const [theme, setTheme] = useState<ThemeMode>(init.theme);
  const [uxMode, setUxMode] = useState<UxMode>(init.mode);
  const [route, setRoute] = useState<AppRoute>(init.route);
  const [selectedVenue, setSelectedVenue] = useState<string>('ALL');
  const [activeEntity, setActiveEntity] = useState<string>('');
  const [role, setRole] = useState<RoleKey>(() => getActiveRole());
  const [focusRecord, setFocusRecord] = useState<{ route: AppRoute; id: number } | null>(null);
  const [data, setData] = useState<BootstrapPayload | null>(null);
  const [error, setError] = useState<string>('');
  const [cmdOpen, setCmdOpen] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);
  const [toast, setToast] = useState<{ msg: string; isError: boolean } | null>(null);
  const seqRef = useRef<number>(0);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
    localStorage.setItem('statera_theme', theme);
  }, [theme]);

  useEffect(() => {
    localStorage.setItem('statera_mode', uxMode);
  }, [uxMode]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCmdOpen((o) => !o);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const notify = useCallback((msg: string, isError = false) => {
    setToast({ msg, isError });
    window.setTimeout(() => {
      setToast((cur) => (cur?.msg === msg ? null : cur));
    }, 4500);
  }, []);

  const refresh = useCallback(async () => {
    try {
      const payload = await fetchBootstrap();
      setData(payload);
      seqRef.current = payload.event_seq ?? 0;
      document.title = `${payload.company.name} — Statera`;
      setError('');
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Live Cross-Tab & Multi-Device Sync (BroadcastChannel + lightweight event cursor poll)
  useEffect(() => {
    let bc: BroadcastChannel | null = null;
    try {
      if (typeof BroadcastChannel !== 'undefined') {
        bc = new BroadcastChannel('statera-live');
        bc.onmessage = () => void refresh();
      }
    } catch {
      bc = null;
    }
    const timer = window.setInterval(() => {
      if (document.hidden) return;
      void fetchLiveEvents(seqRef.current).then((res) => {
        if (res.seq > seqRef.current) {
          seqRef.current = res.seq;
          void refresh();
        }
      });
    }, 6000);
    return () => {
      window.clearInterval(timer);
      bc?.close();
    };
  }, [refresh]);

  const navigate = useCallback((next: AppRoute) => {
    setRoute(next);
    setMobileOpen(false);
    window.scrollTo({ top: 0, behavior: 'instant' });
  }, []);

  const handleSelectRecord = useCallback((targetRoute: AppRoute, id: number) => {
    setFocusRecord({ route: targetRoute, id });
    setRoute(targetRoute);
    setMobileOpen(false);
  }, []);

  const clearFocus = useCallback(() => setFocusRecord(null), []);

  const handleRoleChange = (nextRole: RoleKey) => {
    setActiveRole(nextRole);
    setRole(nextRole);
    notify(
      nextRole === 'accountant_readonly'
        ? 'Switched to Steuerberater (Read-Only) — Cedar Lean 4 blocks all writes'
        : `Active Cedar RBAC role: ${nextRole}`
    );
  };

  const venueNames = useMemo(() => {
    if (!data) return [];
    return Array.from(new Set(data.venues.map((v) => v.venue_name)));
  }, [data]);

  const navGroups = useMemo(() => {
    const d = data;
    const simpleOnly = uxMode === 'simple';
    return [
      {
        label: 'Daily Operations',
        items: [
          { route: 'overview' as AppRoute, label: 'Overview', Icon: LayoutDashboard },
          { route: 'inbox' as AppRoute, label: 'Inbox', Icon: Inbox, badge: d?.kpis.inbox_count },
          { route: 'pipeline' as AppRoute, label: 'Pipeline Deals', Icon: Briefcase, badge: d?.opportunities.filter((o) => o.status === 'open').length },
          { route: 'banquet' as AppRoute, label: 'Banquet & Calendar', Icon: CalendarDays, badge: d?.kpis.active_bookings_count },
          ...(!simpleOnly
            ? [{ route: 'projects' as AppRoute, label: 'Projects & Tasks', Icon: CheckSquare, badge: d?.kpis.open_tasks_count }]
            : []),
        ],
      },
      {
        label: 'Money & Documents',
        items: [
          { route: 'accounting' as AppRoute, label: 'Accounting & Bank', Icon: CreditCard, badge: d?.kpis.unmatched_bank_count },
          { route: 'documents' as AppRoute, label: 'Documents Vault', Icon: FileText, badge: d?.documents.length },
          ...(!simpleOnly
            ? [
                { route: 'inventory' as AppRoute, label: 'Inventory & POs', Icon: Package, badge: d?.kpis.stock_skus_count },
                { route: 'sign' as AppRoute, label: 'E-Sign Contracts', Icon: FileSignature, badge: d?.kpis.pending_sign_count },
              ]
            : []),
        ],
      },
      ...(!simpleOnly
        ? [
            {
              label: 'Hospitality & Growth',
              items: [
                { route: 'pos' as AppRoute, label: 'POS & Kitchen KDS', Icon: UtensilsCrossed, badge: d?.kpis.open_kds_count || d?.pos_tables.filter((t) => t.items.length > 0).length },
                { route: 'contacts' as AppRoute, label: 'Contacts & Lists', Icon: Users, badge: d?.contacts.length },
                { route: 'marketing' as AppRoute, label: 'Marketing & Flows', Icon: Megaphone, badge: d?.workflow_rules.filter((w) => w.active).length },
                { route: 'team' as AppRoute, label: 'Team & Shifts', Icon: Clock, badge: d?.employees.length },
              ],
            },
            {
              label: 'Platform',
              items: [{ route: 'trust' as AppRoute, label: 'Trust, Proofs & API', Icon: ShieldCheck, badge: d?.lean_theorems }],
            },
          ]
        : [
            {
              label: 'Service',
              items: [{ route: 'pos' as AppRoute, label: 'Restaurant POS', Icon: UtensilsCrossed }],
            },
          ]),
    ];
  }, [data, uxMode]);

  const meta = ROUTE_TITLES[route];

  return (
    <div className="app-shell">
      <aside className={`sidebar ${mobileOpen ? 'open' : ''}`}>
        <div className="sidebar-brand">
          <div className="brand-mark">
            <div className="brand-cube">S</div>
            <div>
              <div>Statera</div>
              <div style={{ fontSize: 11, fontWeight: 500, color: 'var(--ink-muted)', lineHeight: 1.1 }}>
                {activeEntity || data?.company.name || 'Loading workspace…'}
              </div>
            </div>
          </div>
          <button className="btn btn-icon mobile-menu-btn" onClick={() => setMobileOpen(false)} aria-label="Close menu">
            <X size={16} />
          </button>
        </div>

        <div className="venue-box" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <select
            className="venue-select"
            value={selectedVenue}
            onChange={(e) => setSelectedVenue(e.target.value)}
            aria-label="Filter by venue"
          >
            <option value="ALL">All Venues ({venueNames.length || 3})</option>
            {venueNames.map((v) => (
              <option key={v} value={v}>{v}</option>
            ))}
          </select>

          {uxMode === 'pro' && (data?.company_entities?.length ?? 0) > 0 && (
            <select
              className="venue-select"
              value={activeEntity}
              onChange={(e) => setActiveEntity(e.target.value)}
              aria-label="Legal GmbH entity"
              style={{ fontSize: 11.5 }}
            >
              <option value="">Group Consolidated (4 GmbHs)</option>
              {(data?.company_entities ?? []).map((ent) => (
                <option key={ent.id} value={ent.name}>{ent.name}</option>
              ))}
            </select>
          )}
        </div>

        <nav className="nav-scroll">
          {navGroups.map((g) => (
            <div key={g.label} className="nav-group">
              <div className="nav-group-label">{g.label}</div>
              {g.items.map((item) => (
                <button
                  key={item.route}
                  type="button"
                  className={`nav-item ${route === item.route ? 'active' : ''}`}
                  onClick={() => navigate(item.route)}
                >
                  <item.Icon size={16} />
                  <span>{item.label}</span>
                  {item.badge !== undefined && item.badge > 0 && (
                    <span className="nav-badge">{item.badge}</span>
                  )}
                </button>
              ))}
            </div>
          ))}
        </nav>

        <div className="sidebar-footer" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <select
            className="venue-select"
            value={role}
            onChange={(e) => handleRoleChange(e.target.value as RoleKey)}
            aria-label="Active Cedar RBAC role"
            style={{ fontSize: 11.5 }}
          >
            <option value="owner">Role: Owner (Full)</option>
            <option value="manager">Role: Manager</option>
            <option value="waiter_pos">Role: Waiter / POS</option>
            <option value="accountant_readonly">Role: Steuerberater (RO)</option>
          </select>
          <button type="button" className="trust-pill" onClick={() => navigate('trust')}>
            <ShieldCheck size={15} />
            <span>{data?.lean_theorems ?? 150} Lean Proofs · ML-DSA-65</span>
          </button>
        </div>
      </aside>

      <div className="main-col">
        <header className="topbar">
          <div className="topbar-left">
            <button
              className="btn btn-icon mobile-menu-btn"
              onClick={() => setMobileOpen(true)}
              aria-label="Open navigation"
            >
              <Menu size={17} />
            </button>
            <div>
              <h1 className="topbar-title">{meta.title}</h1>
            </div>
            <span className="topbar-sub">{meta.subtitle}</span>
          </div>

          <div className="topbar-right">
            <button className="cmd-trigger" onClick={() => setCmdOpen(true)}>
              <Search size={14} />
              <span>Search</span>
              <kbd>⌘K</kbd>
            </button>

            <div className="seg-toggle" title="Switch Owner Simple vs Full Pro Mode">
              <button
                className={`seg-btn ${uxMode === 'simple' ? 'active' : ''}`}
                onClick={() => setUxMode('simple')}
              >
                Owner
              </button>
              <button
                className={`seg-btn ${uxMode === 'pro' ? 'active' : ''}`}
                onClick={() => setUxMode('pro')}
              >
                Full Pro
              </button>
            </div>

            <button
              className="btn btn-icon"
              onClick={() => setTheme((t) => (t === 'chalk' ? 'obsidian' : 'chalk'))}
              title={`Switch to Stark ${theme === 'chalk' ? 'Obsidian' : 'Chalk'}`}
              aria-label="Toggle theme"
            >
              {theme === 'chalk' ? <Moon size={16} /> : <Sun size={16} />}
            </button>
          </div>
        </header>

        <main className="workspace">
          {role !== 'owner' && (
            <div style={{ marginBottom: 14, padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--warn-soft)', border: '1px solid var(--warn)', color: 'var(--warn)', fontSize: 12.5, display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span>
                <strong>Cedar RBAC Active:</strong> Running as <span className="mono">{role}</span> — Lean-4 policy enforces allowed/forbidden API actions live.
              </span>
              <button className="btn btn-sm" onClick={() => handleRoleChange('owner')}>Switch to Owner</button>
            </div>
          )}

          {error && (
            <div className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', marginBottom: 16 }}>
              <strong>Connection error:</strong> {error}
            </div>
          )}

          {!data ? (
            <div className="kpi-grid">
              <div className="skeleton col-6" style={{ height: 180 }} />
              <div className="skeleton col-3" style={{ height: 180 }} />
              <div className="skeleton col-3" style={{ height: 180 }} />
              <div className="skeleton col-12" style={{ height: 340 }} />
            </div>
          ) : (
            <>
              {route === 'overview' && (
                <OverviewView data={data} uxMode={uxMode} selectedVenue={selectedVenue} onNavigate={navigate} />
              )}
              {route === 'inbox' && (
                <InboxView data={data} onRefresh={refresh} onNotify={notify} onNavigate={navigate} />
              )}
              {route === 'pipeline' && (
                <PipelineView
                  data={data}
                  focusId={focusRecord?.route === 'pipeline' ? focusRecord.id : null}
                  onClearFocus={clearFocus}
                  onRefresh={refresh}
                  onNotify={notify}
                  onNavigate={navigate}
                />
              )}
              {route === 'banquet' && (
                <BanquetView
                  data={data}
                  selectedVenue={selectedVenue}
                  focusId={focusRecord?.route === 'banquet' ? focusRecord.id : null}
                  onClearFocus={clearFocus}
                  onRefresh={refresh}
                  onNotify={notify}
                />
              )}
              {route === 'documents' && (
                <DocumentsView
                  data={data}
                  focusId={focusRecord?.route === 'documents' ? focusRecord.id : null}
                  onClearFocus={clearFocus}
                  onRefresh={refresh}
                  onNotify={notify}
                />
              )}
              {route === 'accounting' && (
                <AccountingView data={data} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'pos' && (
                <PosView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'inventory' && (
                <InventoryView data={data} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'projects' && (
                <ProjectsView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'contacts' && (
                <ContactsView
                  data={data}
                  focusId={focusRecord?.route === 'contacts' ? focusRecord.id : null}
                  onClearFocus={clearFocus}
                  onRefresh={refresh}
                  onNotify={notify}
                />
              )}
              {route === 'sign' && (
                <SignView data={data} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'marketing' && (
                <MarketingView data={data} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'team' && (
                <TeamView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'trust' && (
                <TrustView data={data} activeRole={role} onRefresh={refresh} onNotify={notify} />
              )}
            </>
          )}
        </main>
      </div>

      {data && (
        <CommandPalette
          open={cmdOpen}
          onClose={() => setCmdOpen(false)}
          data={data}
          onNavigate={navigate}
          onSelectRecord={handleSelectRecord}
        />
      )}

      {toast && (
        <div className={`toast ${toast.isError ? 'error' : ''}`} role="status">
          <span>{toast.msg}</span>
        </div>
      )}
    </div>
  );
}

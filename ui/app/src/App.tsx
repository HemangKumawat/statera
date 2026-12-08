import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Briefcase,
  CalendarDays,
  Clock,
  CreditCard,
  FileSignature,
  FileText,
  Inbox,
  LayoutDashboard,
  Megaphone,
  Menu,
  Moon,
  Search,
  ShieldCheck,
  Sun,
  Users,
  UtensilsCrossed,
  X,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from './types';
import { fetchBootstrap } from './api';
import { CommandPalette } from './components/CommandPalette';
import { OverviewView } from './views/OverviewView';
import { InboxView } from './views/InboxView';
import { PipelineView } from './views/PipelineView';
import { BanquetView } from './views/BanquetView';
import { DocumentsView } from './views/DocumentsView';
import { AccountingView } from './views/AccountingView';
import { PosView } from './views/PosView';
import { ContactsView } from './views/ContactsView';
import { SignView } from './views/SignView';
import { MarketingView } from './views/MarketingView';
import { TeamView } from './views/TeamView';
import { TrustView } from './views/TrustView';
import { PublicSignView } from './views/PublicSignView';
import { PublicEnquiryView } from './views/PublicEnquiryView';

const ROUTE_TITLES: Record<AppRoute, { title: string; subtitle: string }> = {
  overview: { title: 'Overview', subtitle: 'Executive command center · Odoo Enterprise + GoHighLevel unified' },
  inbox: { title: 'Inbox & Conversations', subtitle: '3-pane WhatsApp, Email, SMS, FB/IG & Google Reviews' },
  pipeline: { title: 'CRM Pipeline', subtitle: '6-stage drag-and-drop Kanban · Anfrage → Gewonnen' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Room occupancy Gantt · half-open overlap guard' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting & auto-renaming GoBD 9-folder archive' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Split-screen bank reconciliation · DIN 5008 · DATEV EXTF' },
  pos: { title: 'Restaurant POS', subtitle: 'Floor plan · 19%/7% German VAT · BSI TSE receipts & vouchers' },
  contacts: { title: 'Contacts & Smart Lists', subtitle: '360° guest directory · lead scoring · DSGVO & DND' },
  sign: { title: 'E-Sign Contracts', subtitle: 'German templates · live signing links · ML-DSA-65 seal' },
  marketing: { title: 'Marketing, Workflows & Reviews', subtitle: 'Visual automations · True Cash ROAS · GBP reputation' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly staff roster Gantt · live attendance clock' },
  trust: { title: 'Trust, Proofs & API', subtitle: '150 Lean 4 proofs · ML-DSA-65 · Cedar RBAC · Odoo /json/2/' },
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
  // Handle standalone public routes first (/sign/:token and /forms/:slug)
  const pathname = window.location.pathname;
  if (pathname.startsWith('/sign/')) {
    const token = pathname.slice('/sign/'.length).replace(/\/+$/, '');
    return <PublicSignView token={token} />;
  }
  if (pathname.startsWith('/forms/')) {
    return <PublicEnquiryView />;
  }

  return <WorkspaceApp />;
}

function WorkspaceApp() {
  const init = useMemo(() => initialParams(), []);
  const [theme, setTheme] = useState<ThemeMode>(init.theme);
  const [uxMode, setUxMode] = useState<UxMode>(init.mode);
  const [route, setRoute] = useState<AppRoute>(init.route);
  const [selectedVenue, setSelectedVenue] = useState<string>('ALL');
  const [data, setData] = useState<BootstrapPayload | null>(null);
  const [error, setError] = useState<string>('');
  const [cmdOpen, setCmdOpen] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);
  const [toast, setToast] = useState<{ msg: string; isError: boolean } | null>(null);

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
    }, 4200);
  }, []);

  const refresh = useCallback(async () => {
    try {
      const payload = await fetchBootstrap();
      setData(payload);
      document.title = `${payload.company.name} — Statera`;
      setError('');
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const navigate = useCallback((next: AppRoute) => {
    setRoute(next);
    setMobileOpen(false);
    window.scrollTo({ top: 0, behavior: 'instant' });
  }, []);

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
        ],
      },
      {
        label: 'Money & Documents',
        items: [
          { route: 'accounting' as AppRoute, label: 'Accounting & Bank', Icon: CreditCard, badge: d?.kpis.unmatched_bank_count },
          { route: 'documents' as AppRoute, label: 'Documents Vault', Icon: FileText, badge: d?.documents.length },
          ...(!simpleOnly
            ? [{ route: 'sign' as AppRoute, label: 'E-Sign Contracts', Icon: FileSignature, badge: d?.kpis.pending_sign_count }]
            : []),
        ],
      },
      ...(!simpleOnly
        ? [
            {
              label: 'Hospitality & Growth',
              items: [
                { route: 'pos' as AppRoute, label: 'Restaurant POS', Icon: UtensilsCrossed, badge: d?.pos_tables.filter((t) => t.items.length > 0).length },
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
      {/* Persistent Left Rail */}
      <aside className={`sidebar ${mobileOpen ? 'open' : ''}`}>
        <div className="sidebar-brand">
          <div className="brand-mark">
            <div className="brand-cube">S</div>
            <div>
              <div>Statera</div>
              <div style={{ fontSize: 11, fontWeight: 500, color: 'var(--ink-muted)', lineHeight: 1.1 }}>
                {data?.company.name ?? 'Loading workspace…'}
              </div>
            </div>
          </div>
          <button className="btn btn-icon mobile-menu-btn" onClick={() => setMobileOpen(false)} aria-label="Close menu">
            <X size={16} />
          </button>
        </div>

        <div className="venue-box">
          <select
            className="venue-select"
            value={selectedVenue}
            onChange={(e) => setSelectedVenue(e.target.value)}
            aria-label="Filter by venue"
          >
            <option value="ALL">All Venues ({venueNames.length || 4})</option>
            {venueNames.map((v) => (
              <option key={v} value={v}>{v}</option>
            ))}
          </select>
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

        <div className="sidebar-footer">
          <button type="button" className="trust-pill" onClick={() => navigate('trust')}>
            <ShieldCheck size={15} />
            <span>
              {data?.lean_theorems ?? 150} Lean Proofs · ML-DSA-65
            </span>
          </button>
        </div>
      </aside>

      {/* Main Content Area */}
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
                <PipelineView data={data} onRefresh={refresh} onNotify={notify} onNavigate={navigate} />
              )}
              {route === 'banquet' && (
                <BanquetView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'documents' && (
                <DocumentsView data={data} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'accounting' && (
                <AccountingView data={data} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'pos' && (
                <PosView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'contacts' && (
                <ContactsView data={data} onRefresh={refresh} onNotify={notify} />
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
                <TrustView data={data} onRefresh={refresh} onNotify={notify} />
              )}
            </>
          )}
        </main>
      </div>

      {data && (
        <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} data={data} onNavigate={navigate} />
      )}

      {toast && (
        <div className={`toast ${toast.isError ? 'error' : ''}`} role="status">
          <span>{toast.msg}</span>
        </div>
      )}
    </div>
  );
}

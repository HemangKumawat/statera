import { useCallback, useEffect, useMemo, useState } from 'react';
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
  LogOut,
  Megaphone,
  Menu,
  Package,
  ShieldCheck,
  Users,
  UtensilsCrossed,
  X,
} from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload, ThemeMode, UxMode } from './types';
import {
  UnauthorizedError,
  fetchBootstrap,
  fetchMe,
  logoutSession,
  subscribeLiveStream,
  switchActiveCompany,
} from './api';
import { type LocaleCode, isLocaleCode, localeDir, t } from './i18n';
import { CommandPalette } from './components/CommandPalette';
import { InkOverlay } from './components/InkOverlay';
import { LoginGate } from './components/LoginGate';
import { TopBarControls } from './components/TopBarControls';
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
  overview: { title: 'Overview', subtitle: 'Executive command center · ERP + Growth CRM unified' },
  inbox: { title: 'Inbox & Conversations', subtitle: '3-pane WhatsApp, Email, SMS, FB/IG & Reviews' },
  pipeline: { title: 'CRM Pipeline', subtitle: '6-stage drag-and-drop Kanban · inline deal edit · chatter' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Room Gantt · BEO PDF · Europe/Berlin .ics · cross-entity guard' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting GoBD 9-folder archive · Steuerberater export' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Multi-line invoices · Vendor Bills · Credit Notes · Assets · Bank' },
  pos: { title: 'Restaurant POS & KDS', subtitle: 'Floor plan · Kitchen Display · split-bill · BSI TSE & Loyalty' },
  inventory: { title: 'Inventory & Purchases', subtitle: 'Warehouse SKUs · Lean-proved FIFO valuation · Supplier POs' },
  projects: { title: 'Projects & Checklists', subtitle: 'Event BEO checklists & staff requests Kanban' },
  contacts: { title: 'Contacts & Smart Lists', subtitle: '360° directory · edit · merge · GHL/CSV import & loyalty' },
  sign: { title: 'E-Sign Contracts', subtitle: 'Handwritten canvas pad · countersign · ML-DSA-65 PDF certificate' },
  marketing: { title: 'Marketing, Flows & Forms', subtitle: 'Multi-step workflows · DSGVO campaigns · hosted forms · ROAS' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly roster · open shift claims · clock · attendance payroll CSV' },
  trust: { title: 'Trust, Proofs & API', subtitle: '210 Lean 4 theorems · 30 modules · Argon2id + WebAuthn · ML-DSA-65' },
};

function initialParams(): { theme: ThemeMode; mode: UxMode; route: AppRoute; locale: LocaleCode } {
  const qs = new URLSearchParams(window.location.search);
  const th = qs.get('theme');
  const m = qs.get('mode');
  const r = qs.get('view') as AppRoute | null;
  const l = qs.get('lang');
  const savedTheme = (localStorage.getItem('statera_theme') as ThemeMode | null) ?? 'chalk';
  const savedMode = (localStorage.getItem('statera_mode') as UxMode | null) ?? 'pro';
  const savedLocale = localStorage.getItem('statera_locale');
  return {
    theme: th === 'obsidian' || th === 'chalk' ? th : savedTheme,
    mode: m === 'simple' || m === 'pro' ? m : savedMode,
    route: r && r in ROUTE_TITLES ? r : 'overview',
    locale: isLocaleCode(l) ? l : isLocaleCode(savedLocale) ? savedLocale : 'en',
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
  const [locale, setLocale] = useState<LocaleCode>(init.locale);
  const [inkOpen, setInkOpen] = useState(false);
  const [selectedVenue, setSelectedVenue] = useState<string>('ALL');
  const [authChecked, setAuthChecked] = useState(false);
  const [session, setSession] = useState<AuthSession | null>(null);
  const [fiscalMode, setFiscalMode] = useState<string>('de_prod');
  const [focusRecord, setFocusRecord] = useState<{ route: AppRoute; id: number } | null>(null);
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
    document.documentElement.lang = locale;
    document.documentElement.dir = localeDir(locale);
    localStorage.setItem('statera_locale', locale);
  }, [locale]);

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
      if (payload.session) setSession(payload.session);
      if (payload.fiscal_mode) setFiscalMode(payload.fiscal_mode);
      document.title = `${payload.company.name} — Statera`;
      setError('');
    } catch (err) {
      if (err instanceof UnauthorizedError) {
        setSession(null);
        setData(null);
      } else {
        setError(String(err));
      }
    }
  }, []);

  useEffect(() => {
    let active = true;
    void fetchMe()
      .then((res) => {
        if (!active) return;
        if (res) {
          setSession(res.session);
          setFiscalMode(res.fiscal_mode);
        }
        setAuthChecked(true);
      })
      .catch(() => {
        if (active) setAuthChecked(true);
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (session) void refresh();
  }, [session?.active_company_id, session?.user_email, refresh]);

  // Live Cross-Tab & Multi-Device Sync via SSE (`/api/v3/stream`) + BroadcastChannel (`D16`)
  useEffect(() => {
    if (!session) return;
    let bc: BroadcastChannel | null = null;
    try {
      if (typeof BroadcastChannel !== 'undefined') {
        bc = new BroadcastChannel('statera-live');
        bc.onmessage = () => void refresh();
      }
    } catch {
      bc = null;
    }
    const unsubscribeSse = subscribeLiveStream(() => {
      if (!document.hidden) void refresh();
    });
    return () => {
      unsubscribeSse();
      bc?.close();
    };
  }, [session, refresh]);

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

  const handleCompanySwitch = async (companyId: number) => {
    try {
      const updated = await switchActiveCompany(companyId);
      setSession(updated);
      setSelectedVenue('ALL');
      await refresh();
      notify(`Switched legal entity to #${companyId}`);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleSignOut = async () => {
    await logoutSession();
    setSession(null);
    setData(null);
  };

  const venueNames = useMemo(() => {
    if (!data) return [];
    return Array.from(new Set(data.venues.map((v) => v.venue_name)));
  }, [data]);

  const navGroups = useMemo(() => {
    const d = data;
    const allowed = d?.modules?.allowed_routes;
    const keep = <T extends { route: AppRoute }>(arr: T[]) => (!allowed ? arr : arr.filter((i) => allowed.includes(i.route)));
    if (uxMode === 'simple') {
      return [
        {
          label: 'Owner Essentials',
          items: keep([
            { route: 'overview' as AppRoute, label: 'Overview', Icon: LayoutDashboard },
            { route: 'inbox' as AppRoute, label: 'Inbox', Icon: Inbox, badge: d?.kpis.inbox_count },
            { route: 'banquet' as AppRoute, label: 'Banquet & Calendar', Icon: CalendarDays, badge: d?.kpis.active_bookings_count },
            { route: 'accounting' as AppRoute, label: 'Accounting & Bank', Icon: CreditCard, badge: d?.kpis.unmatched_bank_count },
            { route: 'documents' as AppRoute, label: 'Documents Vault', Icon: FileText, badge: d?.documents.length },
            { route: 'pos' as AppRoute, label: 'Restaurant POS', Icon: UtensilsCrossed },
          ]),
        },
      ];
    }
    return [
      {
        label: 'Daily Operations',
        items: keep([
          { route: 'overview' as AppRoute, label: 'Overview', Icon: LayoutDashboard },
          { route: 'inbox' as AppRoute, label: 'Inbox', Icon: Inbox, badge: d?.kpis.inbox_count },
          { route: 'pipeline' as AppRoute, label: 'Pipeline Deals', Icon: Briefcase, badge: d?.opportunities.filter((o) => o.status === 'open').length },
          { route: 'banquet' as AppRoute, label: 'Banquet & Calendar', Icon: CalendarDays, badge: d?.kpis.active_bookings_count },
          { route: 'projects' as AppRoute, label: 'Projects & Tasks', Icon: CheckSquare, badge: d?.kpis.open_tasks_count },
        ]),
      },
      {
        label: 'Money & Documents',
        items: keep([
          { route: 'accounting' as AppRoute, label: 'Accounting & Bank', Icon: CreditCard, badge: d?.kpis.unmatched_bank_count },
          { route: 'documents' as AppRoute, label: 'Documents Vault', Icon: FileText, badge: d?.documents.length },
          { route: 'inventory' as AppRoute, label: 'Inventory & POs', Icon: Package, badge: d?.kpis.stock_skus_count },
          { route: 'sign' as AppRoute, label: 'E-Sign Contracts', Icon: FileSignature, badge: d?.kpis.pending_sign_count },
        ]),
      },
      {
        label: 'Hospitality & Growth',
        items: keep([
          { route: 'pos' as AppRoute, label: 'POS & Kitchen KDS', Icon: UtensilsCrossed, badge: d?.kpis.open_kds_count || d?.pos_tables.filter((t) => t.items.length > 0).length },
          { route: 'contacts' as AppRoute, label: 'Contacts & Lists', Icon: Users, badge: d?.contacts.length },
          { route: 'marketing' as AppRoute, label: 'Marketing & Flows', Icon: Megaphone, badge: d?.workflow_rules.filter((w) => w.active).length },
          { route: 'team' as AppRoute, label: 'Team & Shifts', Icon: Clock, badge: d?.employees.length },
        ]),
      },
      {
        label: 'Platform',
        items: [{ route: 'trust' as AppRoute, label: 'Modules, Proofs & API', Icon: ShieldCheck, badge: d?.modules?.enabled_ids.length ?? d?.lean_theorems }],
      },
    ].filter((g) => g.items.length > 0);
  }, [data, uxMode]);

  if (!authChecked) {
    return (
      <div className="auth-gate">
        <div className="skeleton" style={{ width: 420, height: 280 }} />
      </div>
    );
  }

  if (!session) {
    return (
      <LoginGate
        onSignedIn={(nextSession, nextFiscal) => {
          setSession(nextSession);
          setFiscalMode(nextFiscal);
        }}
      />
    );
  }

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
                {data?.company.name ?? 'Workspace'}
              </div>
            </div>
          </div>
          <button className="btn btn-icon mobile-menu-btn" onClick={() => setMobileOpen(false)} aria-label="Close menu">
            <X size={16} />
          </button>
        </div>

        <div className="venue-box" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {(data?.company_entities?.length ?? 0) > 1 && (
            <select
              className="venue-select"
              value={session.active_company_id}
              onChange={(e) => void handleCompanySwitch(Number(e.target.value))}
              aria-label="Active legal entity"
            >
              {(data?.company_entities ?? []).map((ent) => (
                <option key={ent.id} value={ent.id}>{ent.name}</option>
              ))}
            </select>
          )}
          <select
            className="venue-select"
            value={selectedVenue}
            onChange={(e) => setSelectedVenue(e.target.value)}
            aria-label="Filter by venue"
          >
            <option value="ALL">All Venues ({venueNames.length})</option>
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
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6, fontSize: 12 }}>
            <div style={{ minWidth: 0 }}>
              <div style={{ fontWeight: 600, overflow: 'hidden', textOverflow: 'ellipsis' }}>{session.user_email}</div>
              <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                {session.role} · {fiscalMode}
              </div>
            </div>
            <button className="btn btn-icon" onClick={() => void handleSignOut()} title="Sign out" aria-label="Sign out">
              <LogOut size={14} />
            </button>
          </div>
          <button type="button" className="trust-pill" onClick={() => navigate('trust')}>
            <ShieldCheck size={15} />
            <span>{t(locale, 'topbar.proofs', { count: data?.lean_theorems ?? 210 })}</span>
          </button>
        </div>
      </aside>

      <div className="main-col">
        <header className="topbar">
          <div className="topbar-left">
            <button className="btn btn-icon mobile-menu-btn" onClick={() => setMobileOpen(true)} aria-label="Open navigation">
              <Menu size={17} />
            </button>
            <h1 className="topbar-title">{t(locale, `nav.${route}`)}</h1>
            <span className="topbar-sub">{meta.subtitle}</span>
          </div>

          <TopBarControls
            locale={locale}
            onLocaleChange={setLocale}
            uxMode={uxMode}
            onUxModeChange={setUxMode}
            theme={theme}
            onToggleTheme={() => setTheme((prev) => (prev === 'chalk' ? 'obsidian' : 'chalk'))}
            inkOpen={inkOpen}
            onToggleInk={() => setInkOpen((prev) => !prev)}
            onOpenCommand={() => setCmdOpen(true)}
          />
        </header>

        <main className="workspace" data-ink-fold={`workspace:${route}:${selectedVenue}`}>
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
              {route === 'overview' && <OverviewView data={data} uxMode={uxMode} selectedVenue={selectedVenue} onNavigate={navigate} />}
              {route === 'inbox' && <InboxView data={data} onRefresh={refresh} onNotify={notify} onNavigate={navigate} />}
              {route === 'pipeline' && (
                <PipelineView data={data} focusId={focusRecord?.route === 'pipeline' ? focusRecord.id : null} onClearFocus={clearFocus} onRefresh={refresh} onNotify={notify} onNavigate={navigate} />
              )}
              {route === 'banquet' && (
                <BanquetView data={data} selectedVenue={selectedVenue} focusId={focusRecord?.route === 'banquet' ? focusRecord.id : null} onClearFocus={clearFocus} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'documents' && (
                <DocumentsView data={data} focusId={focusRecord?.route === 'documents' ? focusRecord.id : null} onClearFocus={clearFocus} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'accounting' && <AccountingView data={data} onRefresh={refresh} onNotify={notify} />}
              {route === 'pos' && <PosView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />}
              {route === 'inventory' && <InventoryView data={data} onRefresh={refresh} onNotify={notify} />}
              {route === 'projects' && <ProjectsView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />}
              {route === 'contacts' && (
                <ContactsView data={data} focusId={focusRecord?.route === 'contacts' ? focusRecord.id : null} onClearFocus={clearFocus} onRefresh={refresh} onNotify={notify} />
              )}
              {route === 'sign' && <SignView data={data} onRefresh={refresh} onNotify={notify} />}
              {route === 'marketing' && <MarketingView data={data} onRefresh={refresh} onNotify={notify} />}
              {route === 'team' && <TeamView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />}
              {route === 'trust' && <TrustView data={data} activeRole={session.role} onRefresh={refresh} onNotify={notify} />}
            </>
          )}
        </main>
      </div>

      {data && (
        <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} data={data} onNavigate={navigate} onSelectRecord={handleSelectRecord} />
      )}
      <InkOverlay
        scopeKey={`workspace:${route}:${selectedVenue}`}
        open={inkOpen}
        locale={locale}
        onClose={() => setInkOpen(false)}
        onSaved={(n) => notify(t(locale, 'ink.saved', { count: n }))}
      />
      {toast && (
        <div className={`toast ${toast.isError ? 'error' : ''}`} role="status">
          <span>{toast.msg}</span>
        </div>
      )}
    </div>
  );
}

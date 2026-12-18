import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { LogOut, Menu, ShieldCheck, X } from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload, ThemeMode, UxMode } from './types';
import {
  TAB_ID, UnauthorizedError, fetchBootstrap, fetchMe, logoutSession,
  setUnauthorizedHandler, subscribeLiveStream, switchActiveCompany,
} from './api';
import { type LocaleCode, localeDir, t } from './i18n';
import { CommandPalette } from './components/CommandPalette';
import { InkOverlay } from './components/InkOverlay';
import { LoginGate } from './components/LoginGate';
import { QuickSliceDock } from './components/QuickSliceDock';
import { SyncLockBanner } from './components/SyncLockBanner';
import { TopBarControls } from './components/TopBarControls';
import { ViewErrorBoundary } from './components/ViewErrorBoundary';
import { useViewportProfile } from './layout/useViewportProfile';
import { markSyncAlive, useSyncGuard, verifyConnectionOrLock } from './sync/syncGuard';

const FloatingMicBlackbox = lazy(() => import('./components/FloatingMicBlackbox').then((m) => ({ default: m.FloatingMicBlackbox })));
import {
  AccountingView, AppStoreView, BanquetView, ContactsView, DocumentsView, EdgeOpsView, ForgeView, InboxView,
  InventoryView, MarketingView, MeetingsView, NgoView, OverviewView, PipelineView, PosView, ProjectsView,
  PublicBookView, PublicBookingManageView, PublicEnquiryView, PublicEnrollView, PublicGutscheinView, PublicOrderView,
  PublicSignView, PublicWithdrawalView, ScienceLabView, SignView, SupportView, TeamView, TrustView, buildNavGroups,
  initialParams, resolveRouteMeta,
} from './routes';

const ViewSkeleton = () => (
  <div className="kpi-grid">
    <div className="skeleton col-6" style={{ height: 180 }} /><div className="skeleton col-6" style={{ height: 180 }} />
    <div className="skeleton col-12" style={{ height: 340 }} />
  </div>
);

export function App() {
  const p = window.location.pathname;
  const tail = (pre: string) => p.slice(pre.length).replace(/\/+$/, '');
  if (p.startsWith('/sign/')) return <Suspense fallback={<ViewSkeleton />}><PublicSignView token={tail('/sign/')} /></Suspense>;
  if (p.startsWith('/forms/')) return <Suspense fallback={<ViewSkeleton />}><PublicEnquiryView slug={tail('/forms/') || 'banquet-enquiry'} /></Suspense>;
  if (p === '/book' || p === '/book/') return <Suspense fallback={<ViewSkeleton />}><PublicBookView /></Suspense>;
  if (p === '/order' || p === '/order/') return <Suspense fallback={<ViewSkeleton />}><PublicOrderView /></Suspense>;
  if (p === '/gutschein' || p === '/gutschein/') return <Suspense fallback={<ViewSkeleton />}><PublicGutscheinView /></Suspense>;
  if (p === '/widerruf' || p === '/widerruf/') return <Suspense fallback={<ViewSkeleton />}><PublicWithdrawalView /></Suspense>;
  if (p.startsWith('/enroll/')) return <Suspense fallback={<ViewSkeleton />}><PublicEnrollView token={tail('/enroll/')} /></Suspense>;
  if (p.startsWith('/booking/')) return <Suspense fallback={<ViewSkeleton />}><PublicBookingManageView token={tail('/booking/')} /></Suspense>;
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
  const [banquetDraft, setBanquetDraft] = useState<{ title: string; contactName: string; contactId?: number; opportunityId?: number } | null>(null);
  const [data, setData] = useState<BootstrapPayload | null>(null);
  const [error, setError] = useState<string>('');
  const [cmdOpen, setCmdOpen] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);
  const [toast, setToast] = useState<{ msg: string; isError: boolean } | null>(null);
  const [sseConnected, setSseConnected] = useState(true);
  const [syncOpen, setSyncOpen] = useState(false);
  const [surfaceSyncTick, setSurfaceSyncTick] = useState(0);
  const [reorganiseMode, setReorganiseMode] = useState(false);
  const [tabHint, setTabHint] = useState<{ route: AppRoute; tab: string } | null>(null);
  const viewport = useViewportProfile();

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

  const inFlightRefresh = useRef<Promise<void> | null>(null);

  const refresh = useCallback(async () => {
    if (inFlightRefresh.current) {
      return inFlightRefresh.current;
    }
    const job = (async () => {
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
      } finally {
        inFlightRefresh.current = null;
      }
    })();
    inFlightRefresh.current = job;
    return job;
  }, []);

  useEffect(() => {
    setUnauthorizedHandler(() => {
      setSession(null);
      setData(null);
    });
    return () => setUnauthorizedHandler(null);
  }, []);

  useEffect(() => {
    let active = true;
    void fetchMe()
      .then((res) => { if (!active) return; if (res) { setSession(res.session); setFiscalMode(res.fiscal_mode); } setAuthChecked(true); })
      .catch(() => { if (active) setAuthChecked(true); });
    return () => { active = false; };
  }, []);

  const signedIn = session !== null;
  const activeCompanyId = session?.active_company_id ?? 0;
  const handleSyncRecovered = useCallback(() => {
    setSseConnected(true);
    setSurfaceSyncTick((n) => n + 1);
    void refresh();
    notify('Reconnected & synced with server');
  }, [notify, refresh]);
  const { snapshot: syncSnap, retryNow: retrySyncNow, setStrict: setStrictLock } = useSyncGuard(
    signedIn,
    handleSyncRecovered
  );
  const syncLocked = syncSnap.state === 'offline';
  const isFloorRole =
    session?.role === 'waiter_pos' ||
    session?.role === 'order_taker' ||
    session?.role === 'kitchen_kds' ||
    session?.role === 'host_desk';
  const floorCanBanquet = session?.role === 'host_desk' || session?.role === 'kitchen_kds';

  const allowedRoutes = data?.modules?.allowed_routes;
  const effectiveRoute: AppRoute = useMemo(() => {
    if (isFloorRole && route !== 'pos' && !(floorCanBanquet && route === 'banquet')) {
      return 'pos';
    }
    if (allowedRoutes && allowedRoutes.length > 0 && !allowedRoutes.includes(route)) {
      return allowedRoutes.includes('overview') ? 'overview' : (allowedRoutes[0] as AppRoute);
    }
    return route;
  }, [isFloorRole, floorCanBanquet, route, allowedRoutes]);

  useEffect(() => {
    if (effectiveRoute !== route) setRoute(effectiveRoute);
  }, [effectiveRoute, route]);

  useEffect(() => {
    if (signedIn) void refresh();
  }, [signedIn, activeCompanyId, session?.user_email, refresh]);

  // Live Cross-Tab & Multi-Device Sync via SSE (`/api/v3/stream`) + BroadcastChannel (`D16`)
  // Depends on `signedIn` + `activeCompanyId` (never the mutable `session` ref) so refreshes never tear down SSE.
  useEffect(() => {
    if (!signedIn) return;
    let bc: BroadcastChannel | null = null;
    try {
      if (typeof BroadcastChannel !== 'undefined') {
        bc = new BroadcastChannel('statera-live');
        bc.onmessage = (ev: MessageEvent<{ tabId?: string }>) => {
          if (ev.data?.tabId === TAB_ID) return;
          void refresh();
        };
      }
    } catch {
      bc = null;
    }
    const unsubscribeSse = subscribeLiveStream(
      (topic) => {
        if (topic === 'ui_surface' || topic === 'reconnect') setSurfaceSyncTick((n) => n + 1);
        window.dispatchEvent(new CustomEvent('statera:live-topic', { detail: topic }));
        if (!document.hidden || topic === 'reconnect') void refresh();
      },
      (connected) => {
        setSseConnected(connected);
        if (connected) markSyncAlive();
        else void verifyConnectionOrLock();
      }
    );
    const onVis = () => { if (!document.hidden) void refresh(); };
    document.addEventListener('visibilitychange', onVis);
    return () => { document.removeEventListener('visibilitychange', onVis); unsubscribeSse(); bc?.close(); };
  }, [signedIn, activeCompanyId, refresh]);

  const navigate = useCallback((next: AppRoute) => {
    setRoute(next); setMobileOpen(false); window.scrollTo({ top: 0, behavior: 'instant' });
  }, []);
  const jumpQuick = useCallback((next: AppRoute, tab?: string) => {
    setTabHint(tab ? { route: next, tab } : null); navigate(next);
  }, [navigate]);

  const handleSelectRecord = useCallback((targetRoute: AppRoute, id: number) => {
    setFocusRecord({ route: targetRoute, id });
    setRoute(targetRoute);
    setMobileOpen(false);
  }, []);

  const clearFocus = useCallback(() => setFocusRecord(null), []);

  const clearEntityState = () => { setData(null); setFocusRecord(null); setBanquetDraft(null); setTabHint(null); };

  const handleCompanySwitch = async (companyId: number) => {
    try {
      const updated = await switchActiveCompany(companyId);
      clearEntityState();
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
    clearEntityState();
  };

  const venueNames = useMemo(() => {
    if (!data) return [];
    return Array.from(new Set(data.venues.map((v) => v.venue_name)));
  }, [data]);

  const navGroups = useMemo(() => buildNavGroups(data, uxMode, locale), [data, uxMode, locale]);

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

  const meta = resolveRouteMeta(effectiveRoute, data);
  const canSci = Boolean(allowedRoutes?.includes('science'));
  const canEdge = Boolean(allowedRoutes?.includes('edge'));
  const footerTarget: AppRoute =
    session.role === 'lab_technician' && canSci
      ? 'science'
      : session.role === 'technician' && canEdge
        ? 'edge'
        : 'trust';
  const footerLabel =
    footerTarget === 'science'
      ? 'Science Lab'
      : footerTarget === 'edge'
        ? 'CCTV & Wi-Fi'
        : session.role === 'lab_technician' || session.role === 'technician'
          ? 'Diagnostics'
          : t(locale, 'topbar.proofs');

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

        {((data?.company_entities?.length ?? 0) > 1 || venueNames.length > 0) && (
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
            {venueNames.length > 0 && (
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
            )}
          </div>
        )}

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
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', textTransform: 'capitalize' }}>
                {session.role.replace(/_/g, ' ')}{fiscalMode === 'dev_sandbox' ? ' · Preview' : ''}
              </div>
            </div>
            <button className="btn btn-icon" onClick={() => void handleSignOut()} title={t(locale, 'topbar.signOut')} aria-label={t(locale, 'topbar.signOut')}>
              <LogOut size={14} />
            </button>
          </div>
          {(session.role === 'owner' || session.role === 'manager' || session.role === 'tax_advisor' || session.role === 'betriebspruefer' || session.role === 'ai_agent' || session.role === 'lab_technician' || session.role === 'technician') && (
            <button type="button" className="trust-pill" onClick={() => navigate(footerTarget)}>
              <ShieldCheck size={15} />
              <span>{footerLabel}</span>
            </button>
          )}
        </div>
      </aside>

      <div className="main-col">
        <QuickSliceDock
          activeRoute={effectiveRoute}
          activeRole={session.role}
          data={data}
          allowedRoutes={
            isFloorRole
              ? (floorCanBanquet ? ['pos', 'banquet'] : ['pos'])
              : (data?.modules?.allowed_routes as AppRoute[] | undefined)
          }
          reorganiseMode={reorganiseMode}
          onToggleReorganise={() => setReorganiseMode((v) => !v)}
          onJump={jumpQuick}
        />
        <header className="topbar">
          <div className="topbar-left">
            <button className="btn btn-icon mobile-menu-btn" onClick={() => setMobileOpen(true)} aria-label="Open navigation">
              <Menu size={17} />
            </button>
            <h1 className="topbar-title">{t(locale, `nav.${effectiveRoute}`)}</h1>
            <span className="topbar-sub">{meta.subtitle}</span>
          </div>

          <TopBarControls
            data={data} locale={locale} onLocaleChange={setLocale} uxMode={uxMode} onUxModeChange={setUxMode}
            theme={theme} onToggleTheme={() => setTheme((prev) => (prev === 'chalk' ? 'obsidian' : 'chalk'))}
            inkOpen={inkOpen} onToggleInk={() => setInkOpen((prev) => !prev)} onOpenCommand={() => setCmdOpen(true)}
            syncConnected={sseConnected && !syncLocked} syncOpen={syncOpen} onSyncOpen={() => setSyncOpen(true)}
            onSyncClose={() => setSyncOpen(false)} onNavigate={navigate} onRefresh={refresh} onNotify={notify}
          />
        </header>

        <SyncLockBanner snapshot={syncSnap} onRetryNow={retrySyncNow} onToggleStrict={setStrictLock} />

        <main key={session.active_company_id} className="workspace" data-sync-locked={syncLocked ? 'true' : undefined} data-ink-fold={`workspace:${route}:${selectedVenue}`}>
          {error && (
            <div className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', marginBottom: 16 }}>
              <strong>{t(locale, 'status.connectionError')}</strong> {error}
            </div>
          )}

          {!data ? (
            <ViewSkeleton />
          ) : (
            <ViewErrorBoundary resetKey={`${session.active_company_id}:${effectiveRoute}`}>
              <div key={effectiveRoute} className="organic-stage">
              <Suspense fallback={<ViewSkeleton />}>
                {effectiveRoute === 'overview' && <OverviewView data={data} session={session} viewport={viewport} surfaceSyncTick={surfaceSyncTick} syncLocked={syncLocked} reorganiseMode={reorganiseMode} uxMode={uxMode} selectedVenue={selectedVenue} onNavigate={navigate} onJump={jumpQuick} onNotify={notify} />}
                {effectiveRoute === 'inbox' && <InboxView data={data} onRefresh={refresh} onNotify={notify} onNavigate={navigate} />}
                {effectiveRoute === 'meetings' && <MeetingsView onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'support' && <SupportView onNotify={notify} />}
                {effectiveRoute === 'pipeline' && <PipelineView data={data} focusId={focusRecord?.route === 'pipeline' ? focusRecord.id : null} onClearFocus={clearFocus} onScheduleHall={(draft) => { setBanquetDraft(draft); navigate('banquet'); }} onRefresh={refresh} onNotify={notify} onNavigate={navigate} />}
                {effectiveRoute === 'banquet' && <BanquetView data={data} selectedVenue={selectedVenue} focusId={focusRecord?.route === 'banquet' ? focusRecord.id : null} onClearFocus={clearFocus} prefillDraft={banquetDraft} onClearPrefill={() => setBanquetDraft(null)} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'documents' && <DocumentsView data={data} focusId={focusRecord?.route === 'documents' ? focusRecord.id : null} onClearFocus={clearFocus} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'accounting' && <AccountingView data={data} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'pos' && <PosView data={data} selectedVenue={selectedVenue} initialTab={tabHint?.route === 'pos' ? tabHint.tab : undefined} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'inventory' && <InventoryView data={data} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'projects' && <ProjectsView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'contacts' && (
                  <ContactsView data={data} focusId={focusRecord?.route === 'contacts' ? focusRecord.id : null} onClearFocus={clearFocus} onRefresh={refresh} onNotify={notify} />
                )}
                {effectiveRoute === 'sign' && <SignView data={data} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'marketing' && <MarketingView data={data} initialTab={tabHint?.route === 'marketing' ? tabHint.tab : undefined} reorganiseMode={reorganiseMode} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'ngo' && <NgoView enabledModules={data.modules?.enabled_ids} fiscalMode={fiscalMode} onNotify={notify} />}
                {effectiveRoute === 'edge' && <EdgeOpsView data={data} activeRole={session.role} reorganiseMode={reorganiseMode} onNotify={notify} />}
                {effectiveRoute === 'science' && <ScienceLabView reorganiseMode={reorganiseMode} onNotify={notify} />}
                {effectiveRoute === 'forge' && <ForgeView onNotify={notify} />}
                {effectiveRoute === 'team' && <TeamView data={data} selectedVenue={selectedVenue} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'apps' && <AppStoreView data={data} activeRole={session.role} onNavigate={navigate} onRefresh={refresh} onNotify={notify} />}
                {effectiveRoute === 'trust' && <TrustView data={data} activeRole={session.role} uxMode={uxMode} initialTab={tabHint?.route === 'trust' ? tabHint.tab : undefined} reorganiseMode={reorganiseMode} onNavigate={navigate} onRefresh={refresh} onNotify={notify} />}
              </Suspense>
              </div>
            </ViewErrorBoundary>
          )}
        </main>
      </div>

      {data && (
        <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} data={data} onNavigate={navigate} onSelectRecord={handleSelectRecord} />
      )}
      <InkOverlay
        scopeKey={`workspace:c${session.active_company_id}:${route}:${selectedVenue}`}
        open={inkOpen}
        locale={locale}
        onClose={() => setInkOpen(false)}
        onSaved={(n) => notify(t(locale, 'ink.saved', { count: n }))}
      />
      {session.role !== 'betriebspruefer' &&
        session.role !== 'tax_advisor' &&
        Boolean(data && data.company.id === session.active_company_id && data.modules?.enabled_ids?.includes('voice-blackbox')) && (
          <Suspense fallback={null}>
            <FloatingMicBlackbox key={session.active_company_id} enabled canTriage={(session.role === 'owner' || session.role === 'manager') && (session.allowed_venues?.length ?? 0) === 0} route={route} viewport={viewport} onNotify={notify} />
          </Suspense>
        )}
      {toast && (
        <div className={`toast ${toast.isError ? 'error' : ''}`} role="status">
          <span>{toast.msg}</span>
        </div>
      )}
    </div>
  );
}

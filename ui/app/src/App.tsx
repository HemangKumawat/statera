import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Menu } from 'lucide-react';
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
import { useViewportProfile } from './layout/useViewportProfile';
import { markSyncAlive, useSyncGuard, verifyConnectionOrLock } from './sync/syncGuard';

const FloatingMicBlackbox = lazy(() => import('./components/FloatingMicBlackbox').then((m) => ({ default: m.FloatingMicBlackbox })));
import {
  PublicBookView, PublicBookingManageView, PublicEnquiryView, PublicEnrollView, PublicGutscheinView, PublicOrderView,
  PublicSignView, PublicWithdrawalView, SEVA_VOLUNTEER_ROUTES, buildNavGroups, initialParams, isSevaNgoProfile, resolveRouteMeta,
} from './routes';
import { AppSidebar } from './components/AppSidebar';
import { RouteStage, ViewSkeleton } from './views/RouteStage';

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
  const [volunteerPreview, setVolunteerPreview] = useState(false);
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

  const isSevaProfile = isSevaNgoProfile(data?.modules?.active_profile);
  const simplifiedVolunteer = isSevaProfile && (session?.role !== 'owner' || volunteerPreview);
  const rawAllowedRoutes = data?.modules?.allowed_routes;
  const allowedRoutes = useMemo(() => {
    if (!simplifiedVolunteer) return rawAllowedRoutes;
    return SEVA_VOLUNTEER_ROUTES.filter((r) => !rawAllowedRoutes || rawAllowedRoutes.includes(r));
  }, [simplifiedVolunteer, rawAllowedRoutes]);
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

  const navGroups = useMemo(
    () => buildNavGroups(data, uxMode, locale, simplifiedVolunteer),
    [data, uxMode, locale, simplifiedVolunteer]
  );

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

  return (
    <div className="app-shell">
      <AppSidebar
        mobileOpen={mobileOpen}
        onCloseMobile={() => setMobileOpen(false)}
        data={data}
        session={session}
        fiscalMode={fiscalMode}
        locale={locale}
        selectedVenue={selectedVenue}
        onVenue={setSelectedVenue}
        navGroups={navGroups}
        route={route}
        onNavigate={navigate}
        onCompany={(id) => void handleCompanySwitch(id)}
        onSignOut={() => void handleSignOut()}
        allowedRoutes={allowedRoutes}
        simplifiedVolunteer={simplifiedVolunteer}
      />

      <div className="main-col">
        {!simplifiedVolunteer && (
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
        )}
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
            simplifiedVolunteer={simplifiedVolunteer}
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
            <RouteStage
              data={data}
              session={session}
              viewport={viewport}
              surfaceSyncTick={surfaceSyncTick}
              syncLocked={syncLocked}
              reorganiseMode={reorganiseMode}
              uxMode={uxMode}
              selectedVenue={selectedVenue}
              fiscalMode={fiscalMode}
              effectiveRoute={effectiveRoute}
              focusRecord={focusRecord}
              onClearFocus={clearFocus}
              banquetDraft={banquetDraft}
              onScheduleHall={(draft) => { setBanquetDraft(draft); navigate('banquet'); }}
              onClearPrefill={() => setBanquetDraft(null)}
              tabHint={tabHint}
              simplifiedVolunteer={simplifiedVolunteer}
              volunteerPreview={volunteerPreview}
              onToggleVolunteerPreview={() => setVolunteerPreview((v) => !v)}
              onRefresh={refresh}
              onNotify={notify}
              onNavigate={navigate}
              onJump={jumpQuick}
            />
          )}
        </main>
      </div>

      {data && (
        <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} data={data} allowedRoutes={allowedRoutes} onNavigate={navigate} onSelectRecord={handleSelectRecord} />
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

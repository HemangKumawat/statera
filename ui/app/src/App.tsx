import { Suspense, lazy, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Menu } from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload, ThemeMode, UxMode } from './types';
import {
  TAB_ID, UnauthorizedError, fetchBootstrap, fetchMe, logoutSession,
  setUnauthorizedHandler, subscribeLiveStream, switchActiveCompany,
} from './api';
import { type LocaleCode, localeDir, t } from './i18n';
import { CommandPalette } from './components/CommandPalette';
import { InkOverlay } from './components/InkOverlay';
import { KeyboardShortcutsModal, useWorkspaceShortcuts } from './components/KeyboardShortcutsModal';
import { LoginGate } from './components/LoginGate';
import { SetupWizardModal } from './components/SetupWizardModal';
import { SyncLockBanner } from './components/SyncLockBanner';
import { QuickToolsBar } from './components/QuickToolsBar';
import { TopBarControls } from './components/TopBarControls';
import { applyBrandTheme, usePublicBranding } from './utils/brandTheme';
import { requestOpenStudioSurface } from './openui/useOpenUiStudio';
import { useViewportProfile } from './layout/useViewportProfile';
import { markSyncAlive, useSyncGuard, verifyConnectionOrLock } from './sync/syncGuard';

const FloatingMicBlackbox = lazy(() => import('./components/FloatingMicBlackbox').then((m) => ({ default: m.FloatingMicBlackbox })));
import {
  PublicBookView, PublicBookingManageView, PublicEnquiryView, PublicEnrollView, PublicGutscheinView, PublicOrderView,
  COMMUNITY_VOLUNTEER_ROUTES, PublicSignView, PublicWithdrawalView, buildNavGroups, initialParams, isCommunityChapterProfile, resolveRouteMeta,
} from './routes';
import { AppSidebar } from './components/AppSidebar';
import { RouteStage, ViewSkeleton } from './views/RouteStage';
import { clearAllStoredInboxDrafts, clearHydratedEmailCache, setUiStorageScope } from './views/inbox/inboxDrafts';
import { useAccessibleTablists } from './hooks/useAccessibleTablists';

function PublicShell({ children }: { children: React.ReactNode }) {
  usePublicBranding();
  return <Suspense fallback={<ViewSkeleton />}>{children}</Suspense>;
}

export function App() {
  const p = window.location.pathname;
  const isGermanLegalOnly = p === '/widerruf' || p === '/widerruf/';
  const initLoc = useMemo(() => (isGermanLegalOnly ? 'de' : initialParams().locale), [isGermanLegalOnly]);
  useLayoutEffect(() => {
    document.documentElement.lang = initLoc;
    document.documentElement.dir = localeDir(initLoc);
  }, [initLoc]);
  useAccessibleTablists();
  const tail = (pre: string) => p.slice(pre.length).replace(/\/+$/, '');
  if (p.startsWith('/sign/')) return <PublicShell><PublicSignView token={tail('/sign/')} /></PublicShell>;
  if (p === '/forms' || p.startsWith('/forms/')) return <PublicShell><PublicEnquiryView slug={p === '/forms' ? '' : tail('/forms/')} /></PublicShell>;
  if (p === '/book' || p === '/book/') return <PublicShell><PublicBookView /></PublicShell>;
  if (p === '/order' || p === '/order/') return <PublicShell><PublicOrderView /></PublicShell>;
  if (p === '/gutschein' || p === '/gutschein/') return <PublicShell><PublicGutscheinView /></PublicShell>;
  if (p === '/widerruf' || p === '/widerruf/') return <PublicShell><PublicWithdrawalView /></PublicShell>;
  if (p.startsWith('/enroll/')) return <PublicShell><PublicEnrollView token={tail('/enroll/')} /></PublicShell>;
  if (p.startsWith('/booking/')) return <PublicShell><PublicBookingManageView token={tail('/booking/')} /></PublicShell>;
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
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [setupOpen, setSetupOpen] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);
  const [toast, setToast] = useState<{ msg: string; isError: boolean } | null>(null);
  const [sseConnected, setSseConnected] = useState(true);
  const [syncOpen, setSyncOpen] = useState(false);
  const [volunteerPreview, setVolunteerPreview] = useState(false);
  const [surfaceSyncTick, setSurfaceSyncTick] = useState(0);
  const [reorganiseMode, setReorganiseMode] = useState(false);
  const [issueRecorderOpen, setIssueRecorderOpen] = useState(false);
  const [tabHint, setTabHint] = useState<{ route: AppRoute; tab: string } | null>(null);
  const viewport = useViewportProfile();

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
    try { localStorage.setItem('statera_theme', theme); } catch { /* restricted storage */ }
  }, [theme]);

  useLayoutEffect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = localeDir(locale);
    try { localStorage.setItem('statera_locale', locale); } catch { /* restricted storage */ }
  }, [locale]);

  useEffect(() => {
    applyBrandTheme(data?.company.brand_color);
  }, [data?.company.brand_color]);

  useEffect(() => {
    if (!session || !data) return;
    const qs = new URLSearchParams(window.location.search);
    if (qs.get('studio') === '1') {
      qs.delete('studio');
      window.history.replaceState({}, '', `${window.location.pathname}${qs.toString() ? `?${qs.toString()}` : ''}`);
      requestOpenStudioSurface(null, 'How is business today?');
    }
  }, [session, data]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCmdOpen((o) => { if (!o) window.dispatchEvent(new CustomEvent('statera:close-studio')); return !o; });
      }
    };
    const onCloseCmd = () => setCmdOpen(false);
    window.addEventListener('keydown', onKey);
    window.addEventListener('statera:close-cmd', onCloseCmd);
    return () => { window.removeEventListener('keydown', onKey); window.removeEventListener('statera:close-cmd', onCloseCmd); };
  }, []);

  const notify = useCallback((msg: string, isError = false) => {
    setToast({ msg, isError });
    window.setTimeout(() => {
      setToast((cur) => (cur?.msg === msg ? null : cur));
    }, 4500);
  }, []);

  useEffect(() => {
    const qs = new URLSearchParams(window.location.search);
    const conn = qs.get('mail_connected');
    const oauthErr = qs.get('mail_oauth_error');
    if (!conn && !oauthErr) return;
    qs.delete('mail_connected'); qs.delete('mail_oauth_error');
    const clean = `${window.location.pathname}${qs.toString() ? `?${qs.toString()}` : ''}${window.location.hash}`;
    window.history.replaceState({}, '', clean);
    if (conn) { notify(`Connected ${conn === 'm365' ? 'Microsoft 365' : 'Gmail'} mailbox via OAuth2`); setRoute('inbox'); }
    else if (oauthErr) { notify(`Mailbox OAuth sign-in did not complete (${oauthErr})`, true); }
  }, [notify]);

  const resetEntityWorkspaceState = useCallback(() => {
    setFocusRecord(null); setBanquetDraft(null); setTabHint(null); setSelectedVenue('ALL');
    setVolunteerPreview(false); setInkOpen(false); setIssueRecorderOpen(false);
    setCmdOpen(false); setSyncOpen(false); setSetupOpen(false); setShortcutsOpen(false); setReorganiseMode(false); setMobileOpen(false);
    clearHydratedEmailCache();
  }, []);

  const inFlightRefresh = useRef<Promise<void> | null>(null);
  const refreshCtrlRef = useRef<AbortController | null>(null);
  const refreshGenRef = useRef(0);
  const refreshQueuedRef = useRef(false);
  const lastRefreshOkRef = useRef(false);
  const cancelInFlightRefresh = useCallback(() => {
    refreshGenRef.current += 1; refreshQueuedRef.current = false;
    refreshCtrlRef.current?.abort(); refreshCtrlRef.current = null; inFlightRefresh.current = null;
  }, []);

  const resetSessionWorkspaceState = useCallback(() => {
    cancelInFlightRefresh(); setUiStorageScope(null, null); applyBrandTheme('');
    setSession(null); setData(null); setError(''); setToast(null); setSetupOpen(false); setShortcutsOpen(false);
    document.title = 'Statera — Business OS';
    resetEntityWorkspaceState(); clearAllStoredInboxDrafts();
  }, [cancelInFlightRefresh, resetEntityWorkspaceState]);

  const sessionKeyRef = useRef<string>('');
  useLayoutEffect(() => {
    sessionKeyRef.current = session ? `${session.active_company_id}:${session.user_email.toLowerCase()}` : '';
    setUiStorageScope(session?.user_email, session?.active_company_id);
  }, [session?.active_company_id, session?.user_email]);

  const refresh = useCallback(async (force = false) => {
    if (force) cancelInFlightRefresh();
    else if (inFlightRefresh.current) { refreshQueuedRef.current = true; return inFlightRefresh.current; }
    const gen = refreshGenRef.current;
    const ac = new AbortController();
    refreshCtrlRef.current = ac;
    lastRefreshOkRef.current = false;
    const job = (async () => {
      try {
        const payload = await fetchBootstrap({ signal: ac.signal });
        if (ac.signal.aborted || gen !== refreshGenRef.current) return;
        if (payload.session) {
          const nextKey = `${payload.session.active_company_id}:${payload.session.user_email.toLowerCase()}`;
          if (sessionKeyRef.current && sessionKeyRef.current !== nextKey) resetEntityWorkspaceState();
          sessionKeyRef.current = nextKey;
          setUiStorageScope(payload.session.user_email, payload.session.active_company_id);
          setSession(payload.session);
        }
        setData(payload);
        if (payload.fiscal_mode) setFiscalMode(payload.fiscal_mode);
        document.title = `${payload.company.name} — Statera`;
        setError('');
        lastRefreshOkRef.current = true;
      } catch (err) {
        if (ac.signal.aborted || gen !== refreshGenRef.current || (err instanceof DOMException && err.name === 'AbortError')) return;
        if (err instanceof UnauthorizedError) resetSessionWorkspaceState();
        else setError(String(err));
      } finally {
        if (gen === refreshGenRef.current) {
          inFlightRefresh.current = null;
          refreshCtrlRef.current = null;
          if (refreshQueuedRef.current) {
            refreshQueuedRef.current = false;
            if (lastRefreshOkRef.current) void refresh(false);
          }
        }
      }
    })();
    inFlightRefresh.current = job;
    return job;
  }, [cancelInFlightRefresh, resetEntityWorkspaceState, resetSessionWorkspaceState]);

  useEffect(() => {
    setUnauthorizedHandler(resetSessionWorkspaceState);
    return () => setUnauthorizedHandler(null);
  }, [resetSessionWorkspaceState]);

  useEffect(() => {
    let active = true;
    void fetchMe()
      .then((res) => {
        if (!active) return;
        if (res) {
          setSession(res.session);
          setFiscalMode(res.fiscal_mode);
        } else {
          setUiStorageScope(null, null);
          clearAllStoredInboxDrafts();
          clearHydratedEmailCache();
        }
        setAuthChecked(true);
      })
      .catch(() => { if (active) setAuthChecked(true); });
    return () => { active = false; };
  }, []);

  const signedIn = session !== null;
  const activeCompanyId = session?.active_company_id ?? 0;
  const handleSyncRecovered = useCallback(() => {
    setSseConnected(true);
    setSurfaceSyncTick((n) => n + 1);
    void refresh();
    notify(t(locale, 'status.reconnected'));
  }, [locale, notify, refresh]);
  const { snapshot: syncSnap, retryNow: retrySyncNow, setStrict: setStrictLock } = useSyncGuard(
    signedIn,
    handleSyncRecovered
  );
  const syncLocked = syncSnap.state !== 'online';
  useEffect(() => { if (syncLocked && syncSnap.strictLock) setInkOpen(false); }, [syncLocked, syncSnap.strictLock]);
  const isFloorRole =
    session?.role === 'waiter_pos' ||
    session?.role === 'order_taker' ||
    session?.role === 'kitchen_kds' ||
    session?.role === 'host_desk';
  const floorCanBanquet = session?.role === 'host_desk' || session?.role === 'kitchen_kds';

  const isChapterProfile = isCommunityChapterProfile(data?.modules?.active_profile);
  const simplifiedVolunteer = isChapterProfile && (session?.role !== 'owner' || volunteerPreview);
  const rawAllowedRoutes = data?.modules?.allowed_routes;
  const enabledIds = data?.modules?.enabled_ids ?? [];
  const isVenueScoped = (session?.allowed_venues?.length ?? 0) > 0;
  const activeInkVenue = selectedVenue !== 'ALL' ? selectedVenue : (session?.allowed_venues?.[0] || '');
  const canUseInkRole = session?.role === 'owner' || session?.role === 'manager';
  const hasInkModule = canUseInkRole && ['projects-field', 'banquet-events', 'ngo-social-syndicator', 'growth-automation'].some((m) =>
    enabledIds.includes(m)
  );
  const hasVoiceBlackbox = enabledIds.includes('voice-blackbox');
  const allowedRoutes = useMemo(() => {
    if (!simplifiedVolunteer) return rawAllowedRoutes;
    return COMMUNITY_VOLUNTEER_ROUTES.filter((r) => !rawAllowedRoutes || rawAllowedRoutes.includes(r));
  }, [simplifiedVolunteer, rawAllowedRoutes]);
  const effectiveRoute: AppRoute = useMemo(() => {
    if (allowedRoutes && allowedRoutes.length > 0 && !allowedRoutes.includes(route)) {
      if (isFloorRole && allowedRoutes.includes('pos')) return 'pos';
      if (isFloorRole && floorCanBanquet && allowedRoutes.includes('banquet')) return 'banquet';
      return allowedRoutes.includes('overview') ? 'overview' : (allowedRoutes[0] as AppRoute);
    }
    if (!allowedRoutes && isFloorRole && route !== 'pos' && !(floorCanBanquet && route === 'banquet')) {
      return 'pos';
    }
    return route;
  }, [isFloorRole, floorCanBanquet, route, allowedRoutes]);

  useEffect(() => {
    if (effectiveRoute !== route) setRoute(effectiveRoute);
  }, [effectiveRoute, route]);

  useEffect(() => {
    clearHydratedEmailCache();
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
          void refresh(true);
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

  useEffect(() => {
    try { localStorage.setItem('statera_mode', uxMode); } catch { /* restricted storage */ }
  }, [uxMode]);

  const navigate = useCallback((next: AppRoute) => {
    setRoute(next); setMobileOpen(false); window.scrollTo({ top: 0, behavior: 'instant' });
  }, []);
  const toggleShortcuts = useCallback(() => setShortcutsOpen((v) => !v), []);
  useWorkspaceShortcuts({ enabled: signedIn, helpOpen: shortcutsOpen, allowedRoutes, onNavigate: navigate, onToggleHelp: toggleShortcuts });
  const jumpQuick = useCallback((next: AppRoute, tab?: string) => {
    setTabHint(tab ? { route: next, tab } : null); navigate(next);
  }, [navigate]);

  const handleSelectRecord = useCallback((targetRoute: AppRoute, id: number) => {
    setFocusRecord({ route: targetRoute, id });
    setRoute(targetRoute);
    setMobileOpen(false);
  }, []);

  const clearFocus = useCallback(() => setFocusRecord(null), []);

  const handleCompanySwitch = async (companyId: number) => {
    try {
      const updated = await switchActiveCompany(companyId);
      cancelInFlightRefresh();
      sessionKeyRef.current = `${updated.active_company_id}:${updated.user_email.toLowerCase()}`;
      setUiStorageScope(updated.user_email, updated.active_company_id);
      setError(''); setData(null);
      resetEntityWorkspaceState();
      setSession(updated);
      await refresh(true);
      if (lastRefreshOkRef.current) notify(t(locale, 'status.switchedEntity', { id: companyId }));
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleSignOut = async () => {
    // Unmount authenticated views first so no in-flight effect or keystroke can re-save drafts.
    resetSessionWorkspaceState();
    try {
      await logoutSession();
    } catch {
      // Session is already cleared locally; server cookie expires or clears on next auth probe.
    } finally {
      clearAllStoredInboxDrafts();
      clearHydratedEmailCache();
    }
  };

  const navGroups = useMemo(
    () => buildNavGroups(data, uxMode, locale, simplifiedVolunteer),
    [data, uxMode, locale, simplifiedVolunteer]
  );

  if (!authChecked) {
    return <div className="auth-gate"><div className="skeleton" style={{ width: 'min(420px, 100%)', height: 280 }} /></div>;
  }

  if (!session) {
    return (
      <LoginGate
        locale={locale}
        onLocaleChange={setLocale}
        onSignedIn={(nextSession, nextFiscal) => {
          setSession(nextSession);
          setFiscalMode(nextFiscal);
        }}
      />
    );
  }

  const meta = resolveRouteMeta(effectiveRoute, data, locale);

  return (
    <div className="app-shell">
      <AppSidebar
        mobileOpen={mobileOpen} onCloseMobile={() => setMobileOpen(false)} data={data} session={session}
        fiscalMode={fiscalMode} locale={locale} onLocaleChange={setLocale} selectedVenue={selectedVenue} onVenue={setSelectedVenue}
        navGroups={navGroups} route={route} onNavigate={navigate} onCompany={(id) => void handleCompanySwitch(id)}
        onSignOut={() => void handleSignOut()} allowedRoutes={allowedRoutes} simplifiedVolunteer={simplifiedVolunteer}
        uxMode={uxMode} onUxModeChange={setUxMode} surfaceSyncTick={surfaceSyncTick} error={error} onRetry={() => void refresh()}
        onOpenSetup={() => setSetupOpen(true)} onOpenShortcuts={() => setShortcutsOpen(true)}
      />

      <div className="main-col">
        <header className="topbar">
          <div className="topbar-left">
            <button type="button" className="btn btn-icon mobile-menu-btn" onClick={() => setMobileOpen(true)} aria-label={t(locale, 'topbar.openNav')}>
              <Menu size={17} />
            </button>
            <h1 className="topbar-title">{meta.title}</h1>
            <span className="topbar-sub">{meta.subtitle}</span>
          </div>

          <TopBarControls
            key={`${session.user_email}:${session.active_company_id}`}
            data={data} locale={locale} onLocaleChange={setLocale} uxMode={uxMode} onUxModeChange={setUxMode}
            selectedVenue={selectedVenue} simplifiedVolunteer={simplifiedVolunteer}
            theme={theme} onToggleTheme={() => setTheme((prev) => (prev === 'chalk' ? 'obsidian' : 'chalk'))}
            inkOpen={hasInkModule && inkOpen} showInk={hasInkModule} onToggleInk={() => setInkOpen((prev) => !prev)} onOpenCommand={() => setCmdOpen(true)}
            syncConnected={sseConnected && !syncLocked} syncOpen={syncOpen} onSyncOpen={() => setSyncOpen(true)}
            onSyncClose={() => setSyncOpen(false)} onNavigate={navigate} onRefresh={refresh} onNotify={notify}
          />
        </header>

        <QuickToolsBar companyId={session.active_company_id} userEmail={session.user_email} data={data} route={effectiveRoute} locale={locale} allowedRoutes={allowedRoutes} navGroups={navGroups} onNavigate={navigate} />

        <SyncLockBanner snapshot={syncSnap} onRetryNow={retrySyncNow} onToggleStrict={setStrictLock} />

        <main key={`${session.user_email}:${session.active_company_id}`} className="workspace" data-sync-locked={syncLocked ? 'true' : undefined} data-ink-fold={`workspace:${route}:${selectedVenue}`}>
          {error && (
            <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', marginBottom: 16, display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
              <div><strong>{t(locale, 'status.connectionError')}</strong> {error}</div>
              <button type="button" className="btn btn-sm" onClick={() => void refresh()}>{t(locale, 'status.retry')}</button>
            </div>
          )}

          {!data ? (
            error ? null : <ViewSkeleton />
          ) : (
            <RouteStage
              data={data} session={session} viewport={viewport} surfaceSyncTick={surfaceSyncTick}
              syncLocked={syncLocked} reorganiseMode={reorganiseMode} onToggleReorganise={() => setReorganiseMode((v) => !v)} uxMode={uxMode}
              selectedVenue={selectedVenue} fiscalMode={fiscalMode} effectiveRoute={effectiveRoute}
              focusRecord={focusRecord} onClearFocus={clearFocus} banquetDraft={banquetDraft}
              onScheduleHall={(draft) => { setBanquetDraft(draft); navigate('banquet'); }}
              onClearPrefill={() => setBanquetDraft(null)} tabHint={tabHint}
              simplifiedVolunteer={simplifiedVolunteer} volunteerPreview={volunteerPreview}
              onToggleVolunteerPreview={() => setVolunteerPreview((v) => !v)}
              onRefresh={refresh} onNotify={notify} onNavigate={navigate} onJump={jumpQuick}
            />
          )}
        </main>
      </div>

      {data && (
        <>
          <CommandPalette
            open={cmdOpen} onClose={() => setCmdOpen(false)} data={data} locale={locale}
            allowedRoutes={allowedRoutes} onNavigate={navigate} onSelectRecord={handleSelectRecord}
            reorganiseMode={reorganiseMode} onToggleReorganise={() => setReorganiseMode((v) => !v)}
            onOpenIssueRecorder={hasVoiceBlackbox ? () => setIssueRecorderOpen((v) => !v) : undefined}
          />
          <SetupWizardModal open={setupOpen} data={data} onClose={() => setSetupOpen(false)} onNavigate={navigate} onRefresh={refresh} onNotify={notify} />
        </>
      )}
      <KeyboardShortcutsModal open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
      {hasInkModule && (
        <InkOverlay
          scopeKey={isVenueScoped ? `venue:${activeInkVenue}:${route}` : `route:${route}`}
          open={inkOpen} locale={locale} onClose={() => setInkOpen(false)}
          onSaved={(n) => notify(t(locale, 'ink.saved', { count: n }))}
        />
      )}
      {hasVoiceBlackbox && session.role !== 'betriebspruefer' && session.role !== 'tax_advisor'
        && Boolean(data && data.company.id === session.active_company_id) && (
          <Suspense fallback={null}>
            <FloatingMicBlackbox key={session.active_company_id} enabled canTriage={(session.role === 'owner' || session.role === 'manager') && (session.allowed_venues?.length ?? 0) === 0} hudOpen={issueRecorderOpen} onHudOpenChange={setIssueRecorderOpen} route={route} locale={locale} viewport={viewport} onNotify={notify} />
          </Suspense>
        )}
      {toast && (
        <div className={`toast ${toast.isError ? 'error' : ''}`} role={toast.isError ? 'alert' : 'status'}>
          <span>{toast.msg}</span>
        </div>
      )}
    </div>
  );
}

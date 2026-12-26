import { useEffect, useMemo, useState } from 'react';
import { ChevronDown, ChevronRight, Download, Keyboard, LogOut, ShieldCheck, SlidersHorizontal, Sparkles, X } from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload, UxMode } from '../types';
import type { LocaleCode, MessageKey } from '../i18n';
import { SUPPORTED_LOCALES, t } from '../i18n';
import type { NavItemSpec } from '../routes';
import { requestOpenStudioSurface, useSavedOpenUiSurfaces } from '../openui/useOpenUiStudio';

interface Props {
  mobileOpen: boolean;
  onCloseMobile: () => void;
  data: BootstrapPayload | null;
  session: AuthSession;
  fiscalMode: string;
  locale: LocaleCode;
  onLocaleChange?: (loc: LocaleCode) => void;
  selectedVenue: string;
  onVenue: (venue: string) => void;
  navGroups: Array<{ label: string; items: NavItemSpec[] }>;
  route: AppRoute;
  onNavigate: (route: AppRoute) => void;
  onCompany: (companyId: number) => void;
  onSignOut: () => void;
  allowedRoutes?: string[];
  simplifiedVolunteer?: boolean;
  uxMode?: UxMode;
  onUxModeChange?: (mode: UxMode) => void;
  surfaceSyncTick?: number;
  error?: string;
  onRetry?: () => void;
  onOpenSetup?: () => void;
  onOpenShortcuts?: () => void;
}

const ALWAYS_PRIMARY_ROUTES = new Set<AppRoute>([
  'overview',
  'inbox',
  'documents',
  'contacts',
  'banquet',
  'accounting',
  'apps',
  'trust',
]);

function isRouteEmptyOptional(item: NavItemSpec, data: BootstrapPayload | null, activeRoute: AppRoute): boolean {
  if (!data || item.route === activeRoute || ALWAYS_PRIMARY_ROUTES.has(item.route)) return false;
  if (item.badge !== undefined && item.badge > 0) return false;
  switch (item.route) {
    case 'pos':
      return (
        data.pos_tables.length === 0 &&
        data.kitchen_tickets.length === 0 &&
        data.pos_sessions.length === 0 &&
        data.menu_items.length === 0 &&
        data.gift_vouchers.length === 0
      );
    case 'team':
      return data.shifts.length === 0 && data.employees.length === 0;
    case 'projects':
      return data.project_tasks.length === 0;
    case 'marketing':
      return (
        data.campaigns.length === 0 &&
        data.custom_forms.length === 0 &&
        data.workflow_rules.length === 0 &&
        data.trigger_links.length === 0 &&
        data.capi_outbox.length === 0 &&
        !data.inbox_messages.some((m) => m.channel.toLowerCase() === 'gmb')
      );
    case 'inventory':
      return data.stock_levels.length === 0 && data.purchase_orders.length === 0;
    case 'pipeline':
      return data.opportunities.length === 0;
    case 'sign':
      return data.sign_requests.length === 0 && data.sign_templates.length === 0;
    default:
      return false;
  }
}

export function AppSidebar({
  mobileOpen, onCloseMobile, data, session, fiscalMode, locale, onLocaleChange, selectedVenue, onVenue,
  navGroups, route, onNavigate, onCompany, onSignOut, allowedRoutes, simplifiedVolunteer = false, uxMode, onUxModeChange, surfaceSyncTick = 0, error, onRetry, onOpenSetup, onOpenShortcuts,
}: Props) {
  const [readyWireOpen, setReadyWireOpen] = useState(false);
  const [installPrompt, setInstallPrompt] = useState<(Event & { prompt: () => Promise<void>; userChoice: Promise<{ outcome: string }> }) | null>(null);
  useEffect(() => {
    const onPrompt = (e: Event) => { e.preventDefault(); setInstallPrompt(e as Event & { prompt: () => Promise<void>; userChoice: Promise<{ outcome: string }> }); };
    window.addEventListener('beforeinstallprompt', onPrompt);
    return () => window.removeEventListener('beforeinstallprompt', onPrompt);
  }, []);
  const isUnscopedOwner = session.role === 'owner' && (session.allowed_venues?.length ?? 0) === 0;
  const canSavedOpenUi = (session.role === 'owner' || session.role === 'manager') && (session.allowed_venues?.length ?? 0) === 0;
  const { surfaces: savedSurfaces } = useSavedOpenUiSurfaces(canSavedOpenUi, session.active_company_id, surfaceSyncTick);
  const pinnedSidebarApps = useMemo(() => savedSurfaces.filter((s) => s.pin_sidebar), [savedSurfaces]);
  const venueNames = useMemo(() => {
    if (!data) return [];
    return Array.from(new Set(data.venues.map((v) => v.venue_name)));
  }, [data]);
  const { visibleGroups, emptyItems } = useMemo(() => {
    const empty: NavItemSpec[] = [];
    const groups = navGroups
      .map((g) => {
        const kept: NavItemSpec[] = [];
        for (const item of g.items) {
          if (isRouteEmptyOptional(item, data, route)) {
            empty.push(item);
          } else {
            kept.push(item);
          }
        }
        return { label: g.label, items: kept };
      })
      .filter((g) => g.items.length > 0);
    return { visibleGroups: groups, emptyItems: empty };
  }, [navGroups, data, route]);
  const canSci = Boolean(allowedRoutes?.includes('science'));
  const canEdge = Boolean(allowedRoutes?.includes('edge'));
  const footerTarget: AppRoute = session.role === 'lab_technician' && canSci
    ? 'science'
    : session.role === 'technician' && canEdge
      ? 'edge'
      : 'trust';
  const footerLabel = footerTarget === 'science'
    ? t(locale, 'nav.science')
    : footerTarget === 'edge'
      ? t(locale, 'nav.edge')
      : session.role === 'lab_technician' || session.role === 'technician'
        ? t(locale, 'sidebar.diagnostics')
        : t(locale, 'topbar.proofs');
  const showFooter = !simplifiedVolunteer && (session.role === 'owner' || session.role === 'manager' || session.role === 'tax_advisor'
    || session.role === 'betriebspruefer' || session.role === 'ai_agent' || session.role === 'lab_technician'
    || session.role === 'technician');

  return (
    <>
    {mobileOpen && (
      <button type="button" className="sidebar-scrim" aria-label={t(locale, 'sidebar.closeMenu')} onClick={onCloseMobile} tabIndex={-1} />
    )}
    <aside className={`sidebar ${mobileOpen ? 'open' : ''}`}>
      <div className="sidebar-brand">
        <div className="brand-mark">
          {data?.company.brand_logo_url ? (
            <img
              src={data.company.brand_logo_url}
              alt={data.company.name}
              style={{ width: 32, height: 32, borderRadius: 9, objectFit: 'contain', background: 'var(--surface-2)', border: '1px solid var(--border)', padding: 2 }}
            />
          ) : (
            <div className="brand-cube">S</div>
          )}
          <div>
            <div>Statera</div>
            <div style={{ fontSize: 11, fontWeight: 500, color: 'var(--ink-muted)', lineHeight: 1.1 }}>
              {data?.company.name ?? t(locale, 'sidebar.workspace')}
            </div>
          </div>
        </div>
        <button type="button" className="btn btn-icon mobile-menu-btn" onClick={onCloseMobile} aria-label={t(locale, 'sidebar.closeMenu')}>
          <X size={16} />
        </button>
      </div>
      {((data?.company_entities?.length ?? 0) > 1 || venueNames.length > 0) && (
        <div className="venue-box" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {(data?.company_entities?.length ?? 0) > 1 && (
            <select className="venue-select" value={session.active_company_id} onChange={(e) => onCompany(Number(e.target.value))} aria-label={t(locale, 'sidebar.activeEntity')}>
              {(data?.company_entities ?? []).map((ent) => (
                <option key={ent.id} value={ent.id}>{ent.name}</option>
              ))}
            </select>
          )}
          {venueNames.length > 0 && (
            <select className="venue-select" value={selectedVenue} onChange={(e) => onVenue(e.target.value)} aria-label={t(locale, 'sidebar.filterLocation')}>
              <option value="ALL">
                {Boolean(data?.modules?.allowed_routes?.includes('pos') || data?.modules?.allowed_routes?.includes('banquet'))
                  ? t(locale, 'sidebar.allVenues', { count: venueNames.length })
                  : t(locale, 'sidebar.allLocations', { count: venueNames.length })}
              </option>
              {venueNames.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
          )}
        </div>
      )}
      <nav className="nav-scroll">
        {!data ? (
          error ? (
            <div role="alert" style={{ padding: '12px 10px', fontSize: 12.5, color: 'var(--ink-muted)', display: 'flex', flexDirection: 'column', gap: 8 }}>
              <span>{t(locale, 'status.connectionError')}</span>
              {onRetry && <button type="button" className="btn btn-sm" onClick={onRetry}>{t(locale, 'status.retry')}</button>}
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, padding: '8px 6px' }} aria-busy="true">
              <div className="skeleton" style={{ height: 28, borderRadius: 'var(--radius-sm)' }} />
              <div className="skeleton" style={{ height: 28, borderRadius: 'var(--radius-sm)' }} />
              <div className="skeleton" style={{ height: 28, borderRadius: 'var(--radius-sm)' }} />
              <div className="skeleton" style={{ height: 28, borderRadius: 'var(--radius-sm)' }} />
            </div>
          )
        ) : (
          <>
            {visibleGroups.map((g) => (
              <div key={g.label} className="nav-group">
                <div className="nav-group-label">{g.label}</div>
                {g.items.map((item) => (
                  <button key={item.route} type="button" aria-current={route === item.route ? 'page' : undefined} className={`nav-item ${route === item.route ? 'active' : ''}`} onClick={() => onNavigate(item.route)}>
                    <item.Icon size={16} />
                    <span>{item.label}</span>
                    {item.badge !== undefined && item.badge > 0 && <span className="nav-badge">{item.badge}</span>}
                  </button>
                ))}
              </div>
            ))}
            {emptyItems.length > 0 && (
              <div className="nav-group" data-testid="sidebar-ready-to-wire">
                <button
                  type="button"
                  className="nav-item"
                  aria-expanded={readyWireOpen}
                  style={{ color: 'var(--ink-muted)', fontSize: 12 }}
                  onClick={() => setReadyWireOpen((v) => !v)}
                >
                  {readyWireOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} className="rtl-flip" />}
                  <span>{t(locale, 'sidebar.readyToWire')}</span>
                  <span className="nav-badge">{emptyItems.length}</span>
                </button>
                {readyWireOpen && emptyItems.map((item) => (
                  <button key={item.route} type="button" aria-current={route === item.route ? 'page' : undefined} className={`nav-item ${route === item.route ? 'active' : ''}`} style={{ paddingInlineStart: 22, opacity: 0.88 }} onClick={() => onNavigate(item.route)}>
                    <item.Icon size={15} />
                    <span>{item.label}</span>
                  </button>
                ))}
              </div>
            )}
            {pinnedSidebarApps.length > 0 && (
              <div className="nav-group" data-testid="sidebar-pinned-openui">
                <div className="nav-group-label">Pinned Mini-Apps</div>
                {pinnedSidebarApps.map((app) => (
                  <button
                    key={app.id}
                    type="button"
                    className="nav-item"
                    onClick={() => {
                      onCloseMobile();
                      requestOpenStudioSurface(app);
                    }}
                  >
                    <Sparkles size={15} style={{ color: 'var(--brand)' }} />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{app.title}</span>
                  </button>
                ))}
              </div>
            )}
          </>
        )}
      </nav>
      <div className="sidebar-footer">
        {!simplifiedVolunteer && uxMode && onUxModeChange && (
          <div className="seg-toggle sidebar-lang-toggle" role="group" aria-label={t(locale, 'topbar.modeToggleTitle')} style={{ width: '100%', justifyContent: 'space-between', marginBottom: 6 }}>
            <button type="button" aria-pressed={uxMode === 'simple'} className={`seg-btn ${uxMode === 'simple' ? 'active' : ''}`} style={{ flex: 1 }} onClick={() => onUxModeChange('simple')}>
              {t(locale, 'topbar.owner')}
            </button>
            <button type="button" aria-pressed={uxMode === 'pro'} className={`seg-btn ${uxMode === 'pro' ? 'active' : ''}`} style={{ flex: 1 }} onClick={() => onUxModeChange('pro')}>
              {t(locale, 'topbar.pro')}
            </button>
          </div>
        )}
        {onLocaleChange && (
          <div className="seg-toggle sidebar-lang-toggle" role="group" aria-label={t(locale, 'auth.languageLabel')} style={{ width: '100%', justifyContent: 'space-between', marginBottom: 6 }}>
            {SUPPORTED_LOCALES.map((loc) => (
              <button
                key={loc.code}
                type="button"
                aria-pressed={locale === loc.code}
                className={`seg-btn ${locale === loc.code ? 'active' : ''}`}
                style={{ flex: 1 }}
                onClick={() => onLocaleChange(loc.code)}
              >
                {loc.label}
              </button>
            ))}
          </div>
        )}
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6, fontSize: 12 }}>
          <div style={{ minWidth: 0 }}>
            <div style={{ fontWeight: 600, overflow: 'hidden', textOverflow: 'ellipsis' }}>{session.user_email}</div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              {simplifiedVolunteer
                ? t(locale, 'sidebar.volunteer')
                : t(locale, `role.${session.role}.badge` as MessageKey)}
              {fiscalMode === 'dev_sandbox' ? ` · ${t(locale, 'sidebar.preview')}` : ''}
            </div>
          </div>
          <div style={{ display: 'flex', gap: 4 }}>
            {onOpenShortcuts && (
              <button type="button" className="btn btn-icon" onClick={onOpenShortcuts} title="Keyboard shortcuts (?)" aria-label="Keyboard shortcuts" data-testid="sidebar-shortcuts-btn">
                <Keyboard size={14} />
              </button>
            )}
            <button type="button" className="btn btn-icon" onClick={onSignOut} title={t(locale, 'topbar.signOut')} aria-label={t(locale, 'topbar.signOut')}>
              <LogOut size={14} />
            </button>
          </div>
        </div>
        {isUnscopedOwner && onOpenSetup && !simplifiedVolunteer && (
          <button
            type="button"
            className="btn btn-sm"
            style={{ width: '100%', justifyContent: 'space-between' }}
            onClick={() => { onCloseMobile(); onOpenSetup(); }}
            data-testid="sidebar-setup-wizard-btn"
          >
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
              <SlidersHorizontal size={13} /> Setup &amp; Brand
            </span>
            {!data?.company.setup_completed_at && <span className="pill ok" style={{ fontSize: 10 }}>4 steps</span>}
          </button>
        )}
        {installPrompt && (
          <button
            type="button"
            className="btn btn-sm btn-primary"
            style={{ width: '100%' }}
            onClick={async () => {
              await installPrompt.prompt();
              await installPrompt.userChoice;
              setInstallPrompt(null);
            }}
            data-testid="sidebar-pwa-install-btn"
          >
            <Download size={13} /> Install Desktop App
          </button>
        )}
        {showFooter && (
          <button type="button" className="trust-pill" aria-current={route === footerTarget ? 'page' : undefined} onClick={() => onNavigate(footerTarget)}>
            <ShieldCheck size={15} />
            <span>{footerLabel}</span>
          </button>
        )}
      </div>
    </aside>
    </>
  );
}

import { useMemo } from 'react';
import { LogOut, ShieldCheck, X } from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload } from '../types';
import type { LocaleCode } from '../i18n';
import { t } from '../i18n';
import type { NavItemSpec } from '../routes';

interface Props {
  mobileOpen: boolean;
  onCloseMobile: () => void;
  data: BootstrapPayload | null;
  session: AuthSession;
  fiscalMode: string;
  locale: LocaleCode;
  selectedVenue: string;
  onVenue: (venue: string) => void;
  navGroups: Array<{ label: string; items: NavItemSpec[] }>;
  route: AppRoute;
  onNavigate: (route: AppRoute) => void;
  onCompany: (companyId: number) => void;
  onSignOut: () => void;
  allowedRoutes?: string[];
  simplifiedVolunteer?: boolean;
}

export function AppSidebar({
  mobileOpen, onCloseMobile, data, session, fiscalMode, locale, selectedVenue, onVenue,
  navGroups, route, onNavigate, onCompany, onSignOut, allowedRoutes, simplifiedVolunteer = false,
}: Props) {
  const venueNames = useMemo(() => {
    if (!data) return [];
    return Array.from(new Set(data.venues.map((v) => v.venue_name)));
  }, [data]);
  const canSci = Boolean(allowedRoutes?.includes('science'));
  const canEdge = Boolean(allowedRoutes?.includes('edge'));
  const footerTarget: AppRoute = session.role === 'lab_technician' && canSci
    ? 'science'
    : session.role === 'technician' && canEdge
      ? 'edge'
      : 'trust';
  const footerLabel = footerTarget === 'science'
    ? 'Science Lab'
    : footerTarget === 'edge'
      ? 'CCTV & Wi-Fi'
      : session.role === 'lab_technician' || session.role === 'technician'
        ? 'Diagnostics'
        : t(locale, 'topbar.proofs');
  const showFooter = !simplifiedVolunteer && (session.role === 'owner' || session.role === 'manager' || session.role === 'tax_advisor'
    || session.role === 'betriebspruefer' || session.role === 'ai_agent' || session.role === 'lab_technician'
    || session.role === 'technician');

  return (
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
        <button className="btn btn-icon mobile-menu-btn" onClick={onCloseMobile} aria-label="Close menu">
          <X size={16} />
        </button>
      </div>
      {((data?.company_entities?.length ?? 0) > 1 || venueNames.length > 0) && (
        <div className="venue-box" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {(data?.company_entities?.length ?? 0) > 1 && (
            <select className="venue-select" value={session.active_company_id} onChange={(e) => onCompany(Number(e.target.value))} aria-label="Active legal entity">
              {(data?.company_entities ?? []).map((ent) => (
                <option key={ent.id} value={ent.id}>{ent.name}</option>
              ))}
            </select>
          )}
          {venueNames.length > 0 && (
            <select className="venue-select" value={selectedVenue} onChange={(e) => onVenue(e.target.value)} aria-label="Filter by venue">
              <option value="ALL">All Venues ({venueNames.length})</option>
              {venueNames.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
          )}
        </div>
      )}
      <nav className="nav-scroll">
        {navGroups.map((g) => (
          <div key={g.label} className="nav-group">
            <div className="nav-group-label">{g.label}</div>
            {g.items.map((item) => (
              <button key={item.route} type="button" className={`nav-item ${route === item.route ? 'active' : ''}`} onClick={() => onNavigate(item.route)}>
                <item.Icon size={16} />
                <span>{item.label}</span>
                {item.badge !== undefined && item.badge > 0 && <span className="nav-badge">{item.badge}</span>}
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
              {simplifiedVolunteer ? 'Volunteer' : session.role.replace(/_/g, ' ')}{fiscalMode === 'dev_sandbox' ? ' · Preview' : ''}
            </div>
          </div>
          <button className="btn btn-icon" onClick={onSignOut} title={t(locale, 'topbar.signOut')} aria-label={t(locale, 'topbar.signOut')}>
            <LogOut size={14} />
          </button>
        </div>
        {showFooter && (
          <button type="button" className="trust-pill" onClick={() => onNavigate(footerTarget)}>
            <ShieldCheck size={15} />
            <span>{footerLabel}</span>
          </button>
        )}
      </div>
    </aside>
  );
}

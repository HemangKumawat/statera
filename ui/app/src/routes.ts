import { lazy } from 'react';
import {
  Briefcase,
  CalendarDays,
  CheckSquare,
  Clock,
  CreditCard,
  FileSignature,
  FileText,
  Headphones,
  HeartHandshake,
  Inbox,
  LayoutDashboard,
  Megaphone,
  Package,
  ShieldCheck,
  Users,
  UtensilsCrossed,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from './types';
import { type LocaleCode, isLocaleCode, t } from './i18n';

export const ROUTE_TITLES: Record<AppRoute, { title: string; subtitle: string }> = {
  overview: { title: 'Overview', subtitle: 'Executive command center · ERP + Growth CRM unified' },
  inbox: { title: 'Inbox & Conversations', subtitle: '3-pane WhatsApp, Email, SMS, FB/IG, Web Widget & Agent Assist' },
  support: { title: 'AI Support Desk & Portal', subtitle: '1-line /w.js iframe widget · SQLite FTS5 + Live Sync KB · 6-digit OTP · Host-locked portal' },
  pipeline: { title: 'CRM Pipeline', subtitle: '6-stage drag-and-drop Kanban · inline deal edit · chatter' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Room Gantt · BEO PDF · Europe/Berlin .ics · cross-entity guard' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting GoBD 9-folder archive · Steuerberater export' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Multi-line invoices · Vendor Bills · Credit Notes · Tax Audit · Bank' },
  pos: { title: 'Restaurant POS, KDS, Delivery & Host Desk', subtitle: 'Floor plan · Lieferando / Wolt / Uber Eats · Zenchef reservations · KDS · BSI TSE' },
  inventory: { title: 'Inventory & Purchases', subtitle: 'Warehouse SKUs · Lean-proved FIFO valuation · Supplier POs' },
  projects: { title: 'Projects & Checklists', subtitle: 'Event BEO checklists & staff requests Kanban' },
  contacts: { title: 'Contacts & Smart Lists', subtitle: '360° directory · edit · merge · GHL/CSV import & loyalty' },
  sign: { title: 'E-Sign Contracts', subtitle: 'Handwritten canvas pad · countersign · ML-DSA-65 PDF certificate' },
  marketing: { title: 'Marketing, Flows & Forms', subtitle: 'Multi-step workflows · DSGVO campaigns · hosted forms · ROAS' },
  ngo: { title: 'NGO & Cross-Industry Moats Hub', subtitle: 'SKR42 funds & § 10b · ZPP § 20 SGB V · Event Broadcast & Group Relay · Ads Pacing & Hash Gate · FTS5 Quotes · Watchdog' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly roster · open shift claims · clock · attendance payroll CSV' },
  trust: { title: 'Trust, Proofs & API', subtitle: 'Kernel-checked Lean 4 proofs · Passkey-Only WebAuthn · ML-DSA-65 + ML-KEM-1024' },
};

export interface NavItemSpec {
  route: AppRoute;
  label: string;
  Icon: LucideIcon;
  badge?: number;
}

export function resolveRouteMeta(
  route: AppRoute,
  data: BootstrapPayload | null
): { title: string; subtitle: string } {
  const base = ROUTE_TITLES[route];
  const custom = data?.modules?.route_labels?.[route];
  return custom ? { title: custom, subtitle: base.subtitle } : base;
}

export function buildNavGroups(
  data: BootstrapPayload | null,
  uxMode: UxMode,
  locale: LocaleCode = 'en'
): Array<{ label: string; items: NavItemSpec[] }> {
  const allowed = data?.modules?.allowed_routes;
  const labels = data?.modules?.route_labels ?? {};
  const lbl = (route: AppRoute, fallback: string) =>
    labels[route] ?? (locale !== 'en' ? t(locale, `nav.${route}`) : fallback);
  const keep = (arr: NavItemSpec[]) => (!allowed ? arr : arr.filter((i) => allowed.includes(i.route)));
  const hasPos = !allowed || allowed.includes('pos');
  if (uxMode === 'simple') {
    const simpleItems = keep([
      { route: 'overview', label: lbl('overview', 'Overview'), Icon: LayoutDashboard },
      { route: 'ngo', label: lbl('ngo', 'NGO & Moats Hub'), Icon: HeartHandshake },
      { route: 'inbox', label: lbl('inbox', 'Inbox'), Icon: Inbox, badge: data?.kpis.inbox_count },
      { route: 'support', label: lbl('support', 'AI Support Desk'), Icon: Headphones },
      { route: 'banquet', label: lbl('banquet', 'Banquet & Calendar'), Icon: CalendarDays, badge: data?.kpis.active_bookings_count },
      { route: 'projects', label: lbl('projects', 'Projects & Tasks'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      { route: 'accounting', label: lbl('accounting', 'Accounting & Bank'), Icon: CreditCard, badge: data?.kpis.unmatched_bank_count },
      { route: 'documents', label: lbl('documents', 'Documents Vault'), Icon: FileText, badge: data?.documents.length },
      { route: 'pos', label: lbl('pos', 'Restaurant POS'), Icon: UtensilsCrossed },
    ]);
    if (simpleItems.length > 0) {
      return [{ label: 'Owner Essentials', items: simpleItems }];
    }
    const trustFallback = keep([{ route: 'trust', label: lbl('trust', 'Workspace & Ops'), Icon: ShieldCheck }]);
    return trustFallback.length > 0 ? [{ label: 'Workspace', items: trustFallback }] : [];
  }
  return [
    {
      label: 'Daily Operations',
      items: keep([
        { route: 'overview', label: lbl('overview', 'Overview'), Icon: LayoutDashboard },
        { route: 'ngo', label: lbl('ngo', 'NGO & Moats Hub'), Icon: HeartHandshake },
        { route: 'inbox', label: lbl('inbox', 'Inbox'), Icon: Inbox, badge: data?.kpis.inbox_count },
        { route: 'support', label: lbl('support', 'AI Support Desk'), Icon: Headphones },
        { route: 'pipeline', label: lbl('pipeline', 'Pipeline Deals'), Icon: Briefcase, badge: data?.opportunities.filter((o) => o.status === 'open').length },
        { route: 'banquet', label: lbl('banquet', 'Banquet & Calendar'), Icon: CalendarDays, badge: data?.kpis.active_bookings_count },
        { route: 'projects', label: lbl('projects', 'Projects & Tasks'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      ]),
    },
    {
      label: 'Money & Documents',
      items: keep([
        { route: 'accounting', label: lbl('accounting', 'Accounting & Bank'), Icon: CreditCard, badge: data?.kpis.unmatched_bank_count },
        { route: 'documents', label: lbl('documents', 'Documents Vault'), Icon: FileText, badge: data?.documents.length },
        { route: 'inventory', label: lbl('inventory', 'Inventory & POs'), Icon: Package, badge: data?.kpis.stock_skus_count },
        { route: 'sign', label: lbl('sign', 'E-Sign Contracts'), Icon: FileSignature, badge: data?.kpis.pending_sign_count },
      ]),
    },
    {
      label: hasPos ? 'Hospitality & Growth' : 'People & Growth',
      items: keep([
        { route: 'pos', label: lbl('pos', 'POS & Kitchen KDS'), Icon: UtensilsCrossed, badge: data?.kpis.open_kds_count || data?.pos_tables.filter((t) => t.items.length > 0).length },
        { route: 'contacts', label: lbl('contacts', 'Contacts & Lists'), Icon: Users, badge: data?.contacts.length },
        { route: 'marketing', label: lbl('marketing', 'Marketing & Flows'), Icon: Megaphone, badge: data?.workflow_rules.filter((w) => w.active).length },
        { route: 'team', label: lbl('team', 'Team & Shifts'), Icon: Clock, badge: data?.employees.length },
      ]),
    },
    {
      label: 'Platform',
      items: keep([{ route: 'trust' as AppRoute, label: lbl('trust', 'Modules, Proofs & API'), Icon: ShieldCheck, badge: data?.modules?.enabled_ids.length ?? data?.lean_theorems }]),
    },
  ].filter((g) => g.items.length > 0);
}

export const OverviewView = lazy(() => import('./views/OverviewView').then((m) => ({ default: m.OverviewView })));
export const InboxView = lazy(() => import('./views/InboxView').then((m) => ({ default: m.InboxView })));
export const SupportView = lazy(() => import('./views/SupportView').then((m) => ({ default: m.SupportView })));
export const PipelineView = lazy(() => import('./views/PipelineView').then((m) => ({ default: m.PipelineView })));
export const BanquetView = lazy(() => import('./views/BanquetView').then((m) => ({ default: m.BanquetView })));
export const DocumentsView = lazy(() => import('./views/DocumentsView').then((m) => ({ default: m.DocumentsView })));
export const AccountingView = lazy(() => import('./views/AccountingView').then((m) => ({ default: m.AccountingView })));
export const PosView = lazy(() => import('./views/PosView').then((m) => ({ default: m.PosView })));
export const InventoryView = lazy(() => import('./views/InventoryView').then((m) => ({ default: m.InventoryView })));
export const ProjectsView = lazy(() => import('./views/ProjectsView').then((m) => ({ default: m.ProjectsView })));
export const ContactsView = lazy(() => import('./views/ContactsView').then((m) => ({ default: m.ContactsView })));
export const SignView = lazy(() => import('./views/SignView').then((m) => ({ default: m.SignView })));
export const MarketingView = lazy(() => import('./views/MarketingView').then((m) => ({ default: m.MarketingView })));
export const NgoView = lazy(() => import('./views/NgoView').then((m) => ({ default: m.NgoView })));
export const TeamView = lazy(() => import('./views/TeamView').then((m) => ({ default: m.TeamView })));
export const TrustView = lazy(() => import('./views/TrustView').then((m) => ({ default: m.TrustView })));
export const PublicSignView = lazy(() => import('./views/PublicSignView').then((m) => ({ default: m.PublicSignView })));
export const PublicEnquiryView = lazy(() => import('./views/PublicEnquiryView').then((m) => ({ default: m.PublicEnquiryView })));
export const PublicBookView = lazy(() => import('./views/PublicBookView').then((m) => ({ default: m.PublicBookView })));
export const PublicEnrollView = lazy(() => import('./views/PublicEnrollView').then((m) => ({ default: m.PublicEnrollView })));
export const PublicBookingManageView = lazy(() => import('./views/PublicBookingManageView').then((m) => ({ default: m.PublicBookingManageView })));
export const PublicOrderView = lazy(() => import('./views/PublicOrderView').then((m) => ({ default: m.PublicOrderView })));

export function initialParams(): { theme: ThemeMode; mode: UxMode; route: AppRoute; locale: LocaleCode } {
  const qs = new URLSearchParams(window.location.search);
  const th = qs.get('theme');
  const m = qs.get('mode');
  const r = (qs.get('view') ?? qs.get('route')) as AppRoute | null;
  const l = qs.get('lang');
  const savedTheme = (localStorage.getItem('statera_theme') as ThemeMode | null) ?? 'chalk';
  // ponytail: calm Owner Essentials on first boot (DHH ONCE style); Pro stays 1 click away in TopBar
  const savedMode = (localStorage.getItem('statera_mode') as UxMode | null) ?? 'simple';
  const savedLocale = localStorage.getItem('statera_locale');
  return {
    theme: th === 'obsidian' || th === 'chalk' ? th : savedTheme,
    mode: m === 'simple' || m === 'pro' ? m : savedMode,
    route: r && Object.prototype.hasOwnProperty.call(ROUTE_TITLES, r) ? r : 'overview',
    locale: isLocaleCode(l) ? l : isLocaleCode(savedLocale) ? savedLocale : 'en',
  };
}

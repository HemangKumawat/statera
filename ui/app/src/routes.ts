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
  Mic,
  ShieldCheck,
  Compass,
  Cpu,
  GitPullRequest,
  Microscope,
  Package,
  Radio,
  Settings,
  Store,
  Users,
  UtensilsCrossed,
  Wrench,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from './types';
import { type LocaleCode, isLocaleCode, t } from './i18n';

export const ROUTE_TITLES: Record<AppRoute, { title: string; subtitle: string }> = {
  overview: { title: 'Overview', subtitle: 'Your active workspace at a glance' },
  inbox: { title: 'Inbox & Conversations', subtitle: 'Email, messaging & correspondence' },
  decisions: { title: 'Decision Inbox', subtitle: 'Pending approvals & review rules' },
  meetings: { title: 'Meetings & Promises', subtitle: 'Call transcripts, follow-ups & introductions' },
  support: { title: 'Support Desk', subtitle: 'Website chat widget, knowledge base & help portal' },
  pipeline: { title: 'CRM Pipeline', subtitle: 'Enquiries, proposals & deal stages' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Room schedule, quotes, overlap guard & calendar sync' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting archive & tax advisor export' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Invoices, vendor bills, bank reconciliation & tax' },
  pos: { title: 'POS & Floor', subtitle: 'Tables, kitchen display, reservations & orders' },
  inventory: { title: 'Inventory & Purchases', subtitle: 'Stock levels, bills of materials & supplier orders' },
  projects: { title: 'Projects & Tasks', subtitle: 'Checklists, milestones & team boards' },
  contacts: { title: 'Contacts', subtitle: 'Directory, smart segments & history' },
  sign: { title: 'E-Sign Contracts', subtitle: 'Digital agreements & signed PDF certificates' },
  marketing: { title: 'Marketing & Social', subtitle: 'Campaigns, social scheduler, reviews & web reach' },
  ngo: { title: 'NGO Hub', subtitle: 'SKR42 funds, grants, courses, chapters & outreach' },
  workspace: { title: 'Workspace & Tools', subtitle: 'Organization tools, teams & shared resources' },
  prompts: { title: 'AI Commons', subtitle: 'Shared tasks & community prompts' },
  upgrades: { title: 'Upgrades', subtitle: 'Community proposals, polls & version releases' },
  edge: { title: 'Edge Ops & Remote Desk', subtitle: 'Local cameras, Wi-Fi config & remote host access' },
  science: { title: 'Science Lab', subtitle: 'Lab notebooks, instrument booking, chemicals & data archive' },
  forge: { title: 'Maintainer Control Plane', subtitle: 'Roadmap, releases, modules & statutory updates' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly roster, timeclock & payroll export' },
  apps: { title: 'App Store', subtitle: 'Install modules & extensions for your workspace' },
  trust: { title: 'Settings', subtitle: 'Company setup, backups, passkeys, updates & verification' },
};

export interface NavItemSpec {
  route: AppRoute;
  label: string;
  Icon: LucideIcon;
  badge?: number;
}

export function resolveRouteMeta(
  route: AppRoute,
  data: BootstrapPayload | null,
  locale: LocaleCode = 'en'
): { title: string; subtitle: string } {
  const custom = data?.modules?.route_labels?.[route];
  if (locale !== 'en') {
    return { title: custom || t(locale, `nav.${route}`), subtitle: t(locale, `sub.${route}`) };
  }
  const base = ROUTE_TITLES[route];
  return custom ? { title: custom, subtitle: base.subtitle } : base;
}

export const COMMUNITY_VOLUNTEER_ROUTES: readonly AppRoute[] = [
  'overview',
  'prompts',
  'upgrades',
  'apps',
  'workspace',
  'projects',
  'decisions',
  'meetings',
];

export function isCommunityChapterProfile(profileSlug?: string | null): boolean {
  return profileSlug === 'community-chapter-de';
}

export function isGenericNgoProfile(profileSlug?: string | null): boolean {
  return Boolean(profileSlug && profileSlug.startsWith('ngo-'));
}

export function buildNavGroups(
  data: BootstrapPayload | null,
  uxMode: UxMode,
  locale: LocaleCode = 'en',
  simplifiedVolunteer = false
): Array<{ label: string; items: NavItemSpec[] }> {
  const allowed = data?.modules?.allowed_routes;
  const labels = data?.modules?.route_labels ?? {};
  const lbl = (route: AppRoute, fallback: string) =>
    labels[route] ?? (locale !== 'en' ? t(locale, `nav.${route}`) : fallback);
  const keep = (arr: NavItemSpec[]) => (!allowed ? arr : arr.filter((i) => allowed.includes(i.route)));

  if (simplifiedVolunteer) {
    const volunteerItems = keep([
      { route: 'overview', label: t(locale, 'nav.volunteerHome'), Icon: LayoutDashboard },
      { route: 'prompts', label: lbl('prompts', 'AI Commons'), Icon: Cpu },
      { route: 'upgrades', label: lbl('upgrades', 'Upgrades'), Icon: GitPullRequest },
      { route: 'apps', label: t(locale, 'nav.pluginStore'), Icon: Store },
      { route: 'workspace', label: lbl('workspace', 'Workspace & Tools'), Icon: Compass },
      { route: 'projects', label: lbl('projects', 'Commitments & Ideas'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      { route: 'decisions', label: lbl('decisions', 'Decision Inbox'), Icon: ShieldCheck },
      { route: 'meetings', label: lbl('meetings', 'Meetings & Promises'), Icon: Mic },
    ]);
    return [{ label: t(locale, 'nav.communityHub'), items: volunteerItems }].filter((g) => g.items.length > 0);
  }
  const hasPos = !allowed || allowed.includes('pos');
  const platformItems = keep([
    { route: 'apps', label: lbl('apps', 'App Store'), Icon: Store },
    { route: 'trust', label: lbl('trust', 'Settings'), Icon: Settings },
  ]);
  const addonItems = keep([
    { route: 'prompts', label: lbl('prompts', 'AI Commons'), Icon: Cpu },
    { route: 'upgrades', label: lbl('upgrades', 'Upgrades'), Icon: GitPullRequest },
    { route: 'workspace', label: lbl('workspace', 'Workspace & Tools'), Icon: Compass },
    { route: 'ngo', label: lbl('ngo', 'NGO Hub'), Icon: HeartHandshake },
    { route: 'edge', label: lbl('edge', 'CCTV & Wi-Fi'), Icon: Radio },
    { route: 'science', label: lbl('science', 'Science Lab'), Icon: Microscope },
    { route: 'forge', label: lbl('forge', 'Statera Forge'), Icon: Wrench },
  ]);

  if (uxMode === 'simple') {
    const simpleItems = keep([
      { route: 'overview', label: lbl('overview', 'Overview'), Icon: LayoutDashboard },
      { route: 'inbox', label: lbl('inbox', 'Inbox'), Icon: Inbox, badge: data?.kpis.inbox_count },
      { route: 'decisions', label: lbl('decisions', 'Decision Inbox'), Icon: ShieldCheck },
      { route: 'meetings', label: lbl('meetings', 'Meetings'), Icon: Mic },
      { route: 'pipeline', label: lbl('pipeline', 'Pipeline Deals'), Icon: Briefcase, badge: data?.opportunities.filter((o) => o.status === 'open').length },
      { route: 'banquet', label: lbl('banquet', 'Banquet & Calendar'), Icon: CalendarDays, badge: data?.kpis.active_bookings_count },
      { route: 'pos', label: lbl('pos', 'POS & Floor'), Icon: UtensilsCrossed },
      { route: 'accounting', label: lbl('accounting', 'Accounting & Bank'), Icon: CreditCard, badge: data?.kpis.unmatched_bank_count },
      { route: 'documents', label: lbl('documents', 'Documents'), Icon: FileText, badge: data?.documents.length },
      { route: 'contacts', label: lbl('contacts', 'Contacts'), Icon: Users, badge: data?.contacts.length },
      { route: 'sign', label: lbl('sign', 'E-Sign Contracts'), Icon: FileSignature, badge: data?.kpis.pending_sign_count },
      { route: 'support', label: lbl('support', 'AI Support'), Icon: Headphones },
      { route: 'projects', label: lbl('projects', 'Projects'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      { route: 'marketing', label: lbl('marketing', 'Marketing & Social'), Icon: Megaphone },
      { route: 'team', label: lbl('team', 'Team & Shifts'), Icon: Clock },
      { route: 'inventory', label: lbl('inventory', 'Inventory'), Icon: Package },
    ]);
    return [
      { label: t(locale, 'navGroup.workspace'), items: simpleItems },
      { label: t(locale, 'navGroup.addons'), items: addonItems },
      { label: t(locale, 'navGroup.system'), items: platformItems },
    ].filter((g) => g.items.length > 0);
  }
  return [
    {
      label: t(locale, 'navGroup.dailyOps'),
      items: keep([
        { route: 'overview', label: lbl('overview', 'Overview'), Icon: LayoutDashboard },
        { route: 'inbox', label: lbl('inbox', 'Inbox'), Icon: Inbox, badge: data?.kpis.inbox_count },
        { route: 'decisions', label: lbl('decisions', 'Decision Inbox'), Icon: ShieldCheck },
        { route: 'meetings', label: lbl('meetings', 'Meetings & Promises'), Icon: Mic },
        { route: 'support', label: lbl('support', 'AI Support'), Icon: Headphones },
        { route: 'pipeline', label: lbl('pipeline', 'Pipeline Deals'), Icon: Briefcase, badge: data?.opportunities.filter((o) => o.status === 'open').length },
        { route: 'banquet', label: lbl('banquet', 'Banquet & Calendar'), Icon: CalendarDays, badge: data?.kpis.active_bookings_count },
        { route: 'projects', label: lbl('projects', 'Projects & Tasks'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      ]),
    },
    {
      label: t(locale, 'navGroup.moneyDocs'),
      items: keep([
        { route: 'accounting', label: lbl('accounting', 'Accounting & Bank'), Icon: CreditCard, badge: data?.kpis.unmatched_bank_count },
        { route: 'documents', label: lbl('documents', 'Documents Vault'), Icon: FileText, badge: data?.documents.length },
        { route: 'inventory', label: lbl('inventory', 'Inventory & POs'), Icon: Package, badge: data?.kpis.stock_skus_count },
        { route: 'sign', label: lbl('sign', 'E-Sign Contracts'), Icon: FileSignature, badge: data?.kpis.pending_sign_count },
      ]),
    },
    {
      label: hasPos ? t(locale, 'navGroup.hospitalityGrowth') : t(locale, 'navGroup.peopleGrowth'),
      items: keep([
        { route: 'pos', label: lbl('pos', 'POS & Kitchen KDS'), Icon: UtensilsCrossed, badge: data?.kpis.open_kds_count || data?.pos_tables.filter((t) => t.items.length > 0).length },
        { route: 'contacts', label: lbl('contacts', 'Contacts & Lists'), Icon: Users, badge: data?.contacts.length },
        { route: 'marketing', label: lbl('marketing', 'Marketing & Social'), Icon: Megaphone, badge: data?.workflow_rules.filter((w) => w.active).length },
        { route: 'team', label: lbl('team', 'Team & Shifts'), Icon: Clock, badge: data?.employees.length },
      ]),
    },
    { label: t(locale, 'navGroup.addons'), items: addonItems },
    { label: t(locale, 'navGroup.system'), items: platformItems },
  ].filter((g) => g.items.length > 0);
}

export const OverviewView = lazy(() => import('./views/OverviewView').then((m) => ({ default: m.OverviewView })));
export const NgoHomeView = lazy(() => import('./views/NgoHomeView').then((m) => ({ default: m.NgoHomeView })));
export const CommunityHomeView = lazy(() => import('./views/CommunityHomeView').then((m) => ({ default: m.CommunityHomeView })));
export const InboxView = lazy(() => import('./views/InboxView').then((m) => ({ default: m.InboxView })));
export const MeetingsView = lazy(() => import('./views/MeetingsView').then((m) => ({ default: m.MeetingsView })));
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
export const EdgeOpsView = lazy(() => import('./views/EdgeOpsView').then((m) => ({ default: m.EdgeOpsView })));
export const ScienceLabView = lazy(() => import('./views/ScienceLabView').then((m) => ({ default: m.ScienceLabView })));
export const ForgeView = lazy(() => import('./views/ForgeView').then((m) => ({ default: m.ForgeView })));
export const TeamView = lazy(() => import('./views/TeamView').then((m) => ({ default: m.TeamView })));
export const AppStoreView = lazy(() => import('./views/AppStoreView').then((m) => ({ default: m.AppStoreView })));
export const TrustView = lazy(() => import('./views/TrustView').then((m) => ({ default: m.TrustView })));
export const WorkspaceStudioView = lazy(() => import('./views/WorkspaceStudioView').then((m) => ({ default: m.WorkspaceStudioView })));
export const DecisionInboxView = lazy(() => import('./views/DecisionInboxView').then((m) => ({ default: m.DecisionInboxView })));
export const PromptCommonsView = lazy(() => import('./views/PromptCommonsView').then((m) => ({ default: m.PromptCommonsView })));
export const UpgradesView = lazy(() => import('./views/UpgradesView').then((m) => ({ default: m.UpgradesView })));
export const PublicSignView = lazy(() => import('./views/PublicSignView').then((m) => ({ default: m.PublicSignView })));
export const PublicEnquiryView = lazy(() => import('./views/PublicEnquiryView').then((m) => ({ default: m.PublicEnquiryView })));
export const PublicBookView = lazy(() => import('./views/PublicBookView').then((m) => ({ default: m.PublicBookView })));
export const PublicEnrollView = lazy(() => import('./views/PublicEnrollView').then((m) => ({ default: m.PublicEnrollView })));
export const PublicBookingManageView = lazy(() => import('./views/PublicBookingManageView').then((m) => ({ default: m.PublicBookingManageView })));
export const PublicOrderView = lazy(() => import('./views/PublicOrderView').then((m) => ({ default: m.PublicOrderView })));
export const PublicGutscheinView = lazy(() => import('./views/PublicGutscheinView').then((m) => ({ default: m.PublicGutscheinView })));
export const PublicWithdrawalView = lazy(() => import('./views/PublicWithdrawalView').then((m) => ({ default: m.PublicWithdrawalView })));

export function initialParams(): { theme: ThemeMode; mode: UxMode; route: AppRoute; locale: LocaleCode } {
  const qs = new URLSearchParams(window.location.search);
  const th = qs.get('theme');
  const m = qs.get('mode');
  const r = (qs.get('view') ?? qs.get('route')) as AppRoute | null;
  const l = qs.get('lang');
  let savedTheme: ThemeMode = 'chalk';
  let savedMode: UxMode = 'simple';
  let savedLocale: string | null = null;
  try {
    savedTheme = (localStorage.getItem('statera_theme') as ThemeMode | null) ?? 'chalk';
    savedMode = (localStorage.getItem('statera_mode') as UxMode | null) ?? 'simple';
    savedLocale = localStorage.getItem('statera_locale');
  } catch { /* Third-party iframe storage blocked (Safari ITP / sandbox) */ }
  return {
    theme: th === 'obsidian' || th === 'chalk' ? th : savedTheme,
    mode: m === 'simple' || m === 'pro' ? m : savedMode,
    route: r && Object.prototype.hasOwnProperty.call(ROUTE_TITLES, r) ? r : 'overview',
    locale: isLocaleCode(l) ? l : isLocaleCode(savedLocale) ? savedLocale : 'en',
  };
}

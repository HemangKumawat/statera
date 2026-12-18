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
  inbox: { title: 'Inbox & Conversations', subtitle: 'WhatsApp, Email, SMS, GBP & guest messaging' },
  decisions: { title: 'Decision Inbox', subtitle: 'Calm human decisions, safety floors & inspectable taste rules' },
  meetings: { title: 'Meetings & Promises', subtitle: 'Call transcripts, two-way promises, scorecards & warm intros' },
  support: { title: 'AI Support Desk', subtitle: 'Website widget, knowledge base & guest self-service portal' },
  pipeline: { title: 'CRM Pipeline', subtitle: 'Enquiries, proposals & event deal stages' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Hall schedule, BEO quotes, overlap guard & calendar sync' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting GoBD archive & tax advisor export' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Invoices, vendor bills, bank reconciliation & tax' },
  pos: { title: 'POS & Floor', subtitle: 'Tables, Kitchen KDS, reservations & order management' },
  inventory: { title: 'Inventory & Purchases', subtitle: 'Stock levels, recipes & supplier purchase orders' },
  projects: { title: 'Projects & Tasks', subtitle: 'Checklists, event prep & team boards' },
  contacts: { title: 'Contacts & Guests', subtitle: 'Directory, smart segments & communication history' },
  sign: { title: 'E-Sign Contracts', subtitle: 'Digital contracts & cryptographic PDF certificates' },
  marketing: { title: 'Marketing & Social', subtitle: 'Campaigns, social scheduler, reviews & web reach' },
  ngo: { title: 'NGO Hub', subtitle: 'SKR42 funds, grants, courses, chapters & outreach' },
  workspace: { title: 'Workspace & Tools', subtitle: 'Best-practice baseline, 28 org & nonprofit tools, teams & drive guide' },
  prompts: { title: 'AI Commons', subtitle: 'Share mega-prompt tasks with members who have spare AI credits' },
  upgrades: { title: 'Upgrades & Consolidation', subtitle: 'GitHub-linked community proposals, feature polls & Omarchy release train' },
  edge: { title: 'Edge Ops & Remote Desk', subtitle: 'Local DSGVO cameras, Wi-Fi tuning, 4K 240Hz HDR10 Remote Desk & hardware IP-KVM' },
  science: { title: 'Science Lab', subtitle: 'ELN notebooks, instrument booking, LIMS & FAIR data sorting' },
  forge: { title: 'Statera Forge', subtitle: 'Maintainer control plane: roadmap, releases, module matrix & regulatory radar' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly roster, timeclock & payroll export' },
  apps: { title: 'App Store', subtitle: 'Install apps & plugins from GitHub or custom servers' },
  trust: { title: 'Settings', subtitle: 'Workspace setup, backups, staff passkeys, updates & security' },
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

export const SEVA_VOLUNTEER_ROUTES: readonly AppRoute[] = [
  'overview',
  'prompts',
  'upgrades',
  'apps',
  'workspace',
  'projects',
  'decisions',
  'meetings',
];

export function isSevaNgoProfile(profileSlug?: string | null): boolean {
  if (!profileSlug) return false;
  return profileSlug === 'seva-hub-aol-de' || profileSlug.startsWith('ngo-');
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
      { route: 'overview', label: 'Home & My Perks', Icon: LayoutDashboard },
      { route: 'prompts', label: lbl('prompts', 'AI Commons'), Icon: Cpu },
      { route: 'upgrades', label: lbl('upgrades', 'Upgrades'), Icon: GitPullRequest },
      { route: 'apps', label: 'Plugin Store', Icon: Store },
      { route: 'workspace', label: lbl('workspace', 'Workspace & Tools'), Icon: Compass },
      { route: 'projects', label: lbl('projects', 'Sankalpas & Live Ideas'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      { route: 'decisions', label: lbl('decisions', 'Decision Inbox'), Icon: ShieldCheck },
      { route: 'meetings', label: lbl('meetings', 'Meetings & Promises'), Icon: Mic },
    ]);
    return [{ label: 'Seva Hub', items: volunteerItems }].filter((g) => g.items.length > 0);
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
      { route: 'banquet', label: lbl('banquet', 'Banquet & Calendar'), Icon: CalendarDays, badge: data?.kpis.active_bookings_count },
      { route: 'pos', label: lbl('pos', 'POS & Floor'), Icon: UtensilsCrossed },
      { route: 'accounting', label: lbl('accounting', 'Accounting & Bank'), Icon: CreditCard, badge: data?.kpis.unmatched_bank_count },
      { route: 'documents', label: lbl('documents', 'Documents'), Icon: FileText, badge: data?.documents.length },
      { route: 'support', label: lbl('support', 'AI Support'), Icon: Headphones },
      { route: 'projects', label: lbl('projects', 'Projects'), Icon: CheckSquare, badge: data?.kpis.open_tasks_count },
      { route: 'marketing', label: lbl('marketing', 'Marketing & Social'), Icon: Megaphone },
      { route: 'team', label: lbl('team', 'Team & Shifts'), Icon: Clock },
      { route: 'inventory', label: lbl('inventory', 'Inventory'), Icon: Package },
    ]);
    return [
      { label: 'Workspace', items: simpleItems },
      { label: 'Installed Add-Ons', items: addonItems },
      { label: 'System', items: platformItems },
    ].filter((g) => g.items.length > 0);
  }
  return [
    {
      label: 'Daily Operations',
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
        { route: 'marketing', label: lbl('marketing', 'Marketing & Social'), Icon: Megaphone, badge: data?.workflow_rules.filter((w) => w.active).length },
        { route: 'team', label: lbl('team', 'Team & Shifts'), Icon: Clock, badge: data?.employees.length },
      ]),
    },
    { label: 'Installed Add-Ons', items: addonItems },
    { label: 'System', items: platformItems },
  ].filter((g) => g.items.length > 0);
}

export const OverviewView = lazy(() => import('./views/OverviewView').then((m) => ({ default: m.OverviewView })));
export const SevaHomeView = lazy(() => import('./views/SevaHomeView').then((m) => ({ default: m.SevaHomeView })));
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
  const savedTheme = (localStorage.getItem('statera_theme') as ThemeMode | null) ?? 'chalk';
  const savedMode = (localStorage.getItem('statera_mode') as UxMode | null) ?? 'simple';
  const savedLocale = localStorage.getItem('statera_locale');
  return {
    theme: th === 'obsidian' || th === 'chalk' ? th : savedTheme,
    mode: m === 'simple' || m === 'pro' ? m : savedMode,
    route: r && Object.prototype.hasOwnProperty.call(ROUTE_TITLES, r) ? r : 'overview',
    locale: isLocaleCode(l) ? l : isLocaleCode(savedLocale) ? savedLocale : 'en',
  };
}

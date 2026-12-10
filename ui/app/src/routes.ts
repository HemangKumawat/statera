import { lazy } from 'react';
import type { AppRoute, ThemeMode, UxMode } from './types';
import { type LocaleCode, isLocaleCode } from './i18n';

export const ROUTE_TITLES: Record<AppRoute, { title: string; subtitle: string }> = {
  overview: { title: 'Overview', subtitle: 'Executive command center · ERP + Growth CRM unified' },
  inbox: { title: 'Inbox & Conversations', subtitle: '3-pane WhatsApp, Email, SMS, FB/IG & Reviews' },
  pipeline: { title: 'CRM Pipeline', subtitle: '6-stage drag-and-drop Kanban · inline deal edit · chatter' },
  banquet: { title: 'Banquet & Calendar', subtitle: 'Room Gantt · BEO PDF · Europe/Berlin .ics · cross-entity guard' },
  documents: { title: 'Documents Vault', subtitle: 'Auto-sorting GoBD 9-folder archive · Steuerberater export' },
  accounting: { title: 'Accounting & Banking', subtitle: 'Multi-line invoices · Vendor Bills · Credit Notes · Tax Audit · Bank' },
  pos: { title: 'Restaurant POS & KDS', subtitle: 'Floor plan · Kitchen Display · split-bill · BSI TSE & Loyalty' },
  inventory: { title: 'Inventory & Purchases', subtitle: 'Warehouse SKUs · Lean-proved FIFO valuation · Supplier POs' },
  projects: { title: 'Projects & Checklists', subtitle: 'Event BEO checklists & staff requests Kanban' },
  contacts: { title: 'Contacts & Smart Lists', subtitle: '360° directory · edit · merge · GHL/CSV import & loyalty' },
  sign: { title: 'E-Sign Contracts', subtitle: 'Handwritten canvas pad · countersign · ML-DSA-65 PDF certificate' },
  marketing: { title: 'Marketing, Flows & Forms', subtitle: 'Multi-step workflows · DSGVO campaigns · hosted forms · ROAS' },
  team: { title: 'Team & Shifts', subtitle: 'Weekly roster · open shift claims · clock · attendance payroll CSV' },
  trust: { title: 'Trust, Proofs & API', subtitle: '233 Lean 4 theorems · 32 modules · Argon2id + WebAuthn · ML-DSA-65 + ML-KEM-1024' },
};

export const OverviewView = lazy(() => import('./views/OverviewView').then((m) => ({ default: m.OverviewView })));
export const InboxView = lazy(() => import('./views/InboxView').then((m) => ({ default: m.InboxView })));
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
export const TeamView = lazy(() => import('./views/TeamView').then((m) => ({ default: m.TeamView })));
export const TrustView = lazy(() => import('./views/TrustView').then((m) => ({ default: m.TrustView })));
export const PublicSignView = lazy(() => import('./views/PublicSignView').then((m) => ({ default: m.PublicSignView })));
export const PublicEnquiryView = lazy(() => import('./views/PublicEnquiryView').then((m) => ({ default: m.PublicEnquiryView })));
export const PublicBookView = lazy(() => import('./views/PublicBookView').then((m) => ({ default: m.PublicBookView })));

export function initialParams(): { theme: ThemeMode; mode: UxMode; route: AppRoute; locale: LocaleCode } {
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

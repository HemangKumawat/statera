import { useEffect, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  Briefcase, CalendarDays, CheckSquare, Clock, CreditCard, FileSignature, FileText,
  Headphones, HeartHandshake, Inbox, LayoutDashboard, Megaphone, Mic, Microscope, Package,
  ShieldCheck, Compass, Cpu, GitPullRequest,
  Radio, Search, Settings, Store, Users, UtensilsCrossed, Wrench,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { type LocaleCode, t } from '../i18n';
import { fmtEur, getJson } from '../api';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface TantivyHit {
  kind: string;
  id: string;
  title: string;
  subtitle: string;
  snippet: string;
  tab: string;
  score: number;
}

function mapSearchTab(tab: string): AppRoute {
  if (tab === 'docs' || tab === 'documents') return 'documents';
  if (tab === 'contacts') return 'contacts';
  if (tab === 'inbox') return 'inbox';
  if (tab === 'banquet') return 'banquet';
  if (tab === 'support') return 'support';
  return 'overview';
}

interface Props {
  open: boolean;
  onClose: () => void;
  data: BootstrapPayload;
  locale?: LocaleCode;
  allowedRoutes?: string[];
  onNavigate: (route: AppRoute) => void;
  onSelectRecord: (route: AppRoute, id: number) => void;
  reorganiseMode?: boolean;
  onToggleReorganise?: () => void;
  onOpenIssueRecorder?: () => void;
}

const APP_ITEMS: { route: AppRoute; label: string; hint: string; Icon: typeof Inbox }[] = [
  { route: 'overview', label: 'Overview', hint: 'Workspace summary & daily metrics', Icon: LayoutDashboard },
  { route: 'inbox', label: 'Inbox & Conversations', hint: 'Email screener, messaging & replies', Icon: Inbox },
  { route: 'decisions', label: 'Decision Inbox', hint: 'Pending approvals & review rules', Icon: ShieldCheck },
  { route: 'meetings', label: 'Meetings & Promises', hint: 'Call transcripts, follow-ups & introductions', Icon: Mic },
  { route: 'support', label: 'Support Desk', hint: 'Website chat widget, knowledge base & help portal', Icon: Headphones },
  { route: 'pipeline', label: 'CRM Pipeline', hint: 'Kanban stages & inline deal editor', Icon: Briefcase },
  { route: 'banquet', label: 'Banquet & Calendar', hint: 'Room schedule, quotes, calendar feed & overlap guard', Icon: CalendarDays },
  { route: 'documents', label: 'Documents Vault', hint: 'Auto-sorting archive, re-file & tax advisor export', Icon: FileText },
  { route: 'accounting', label: 'Accounting & Banking', hint: 'Invoices, vendor bills, bank reconciliation & tax', Icon: CreditCard },
  { route: 'pos', label: 'POS & Floor', hint: 'Tables, kitchen display, split bill & fiscal receipts', Icon: UtensilsCrossed },
  { route: 'inventory', label: 'Inventory & Purchases', hint: 'Stock items, valuation & supplier orders', Icon: Package },
  { route: 'projects', label: 'Projects & Tasks', hint: 'Checklists, milestones & team boards', Icon: CheckSquare },
  { route: 'contacts', label: 'Contacts & Lists', hint: 'Directory, edit, merge & CSV/JSON import', Icon: Users },
  { route: 'sign', label: 'E-Sign Contracts', hint: 'Signature canvas, countersign, templates & signed PDF', Icon: FileSignature },
  { route: 'marketing', label: 'Marketing & Social', hint: 'Workflows, social scheduler, reviews & web reach', Icon: Megaphone },
  { route: 'workspace', label: 'Workspace & Tools', hint: 'Organization tools, teams & shared resources', Icon: Compass },
  { route: 'prompts', label: 'AI Commons', hint: 'Shared tasks & community prompts', Icon: Cpu },
  { route: 'upgrades', label: 'Upgrades', hint: 'Community proposals, polls & version releases', Icon: GitPullRequest },
  { route: 'ngo', label: 'NGO Hub', hint: 'SKR42 funds, grants, courses, chapters & outreach', Icon: HeartHandshake },
  { route: 'edge', label: 'CCTV & Wi-Fi', hint: 'Local cameras, alerts & Wi-Fi configuration', Icon: Radio },
  { route: 'science', label: 'Science Lab', hint: 'Lab notebooks, instrument booking, chemicals & archive', Icon: Microscope },
  { route: 'forge', label: 'Statera Forge', hint: 'Roadmap, releases, modules & statutory updates', Icon: Wrench },
  { route: 'team', label: 'Team & Shifts', hint: 'Weekly shift roster, attendance & payroll export', Icon: Clock },
  { route: 'apps', label: 'App Store', hint: 'Install modules & extensions for your workspace', Icon: Store },
  { route: 'trust', label: 'Settings', hint: 'Setup, backups, staff passkeys, updates & verification', Icon: Settings },
];

export function CommandPalette({ open, onClose, data, locale = 'en', allowedRoutes, onNavigate, onSelectRecord, reorganiseMode, onToggleReorganise, onOpenIssueRecorder }: Props) {
  const [q, setQ] = useState('');
  const [ftHits, setFtHits] = useState<TantivyHit[]>([]);

  useEffect(() => {
    if (!open) { setQ(''); setFtHits([]); }
  }, [open]);
  useEscapeKey(open, onClose);

  useEffect(() => {
    const trimmed = q.trim();
    if (!open || trimmed.length < 2) { setFtHits([]); return; }
    const ac = new AbortController();
    const timer = window.setTimeout(() => {
      void getJson<{ ok: boolean; hits?: TantivyHit[] }>(`/api/v3/search?q=${encodeURIComponent(trimmed)}&limit=8`, { signal: ac.signal })
        .then((res) => { if (!ac.signal.aborted && res?.hits) setFtHits(res.hits); })
        .catch(() => { if (!ac.signal.aborted) setFtHits([]); });
    }, 150);
    return () => { window.clearTimeout(timer); ac.abort(); };
  }, [open, q]);

  const effectiveAllowed = allowedRoutes ?? data.modules?.allowed_routes;
  const canRoute = (r: AppRoute) => !effectiveAllowed || effectiveAllowed.includes(r);
  const banquetAllowed = canRoute('banquet');

  const visibleFtHits = useMemo(
    () => ftHits.filter((h) => !effectiveAllowed || effectiveAllowed.includes(mapSearchTab(h.tab))),
    [ftHits, effectiveAllowed]
  );

  const matches = useMemo(() => {
    const s = q.trim().toLowerCase();
    const allowed = effectiveAllowed;
    const allow = (r: AppRoute) => !allowed || allowed.includes(r);
    const labels = data.modules?.route_labels ?? {};
    const apps = APP_ITEMS
      .filter((a) => allow(a.route))
      .map((a) => ({
        ...a,
        label: labels[a.route] ?? (locale !== 'en' ? t(locale, `nav.${a.route}`) : a.label),
        hint: locale !== 'en' ? t(locale, `sub.${a.route}`) : a.hint,
      }))
      .filter((a) => !s || a.label.toLowerCase().includes(s) || a.hint.toLowerCase().includes(s));
    const deals = s && allow('pipeline')
      ? data.opportunities
          .filter((o) => o.title.toLowerCase().includes(s) || o.stage_name.toLowerCase().includes(s))
          .slice(0, 5)
      : [];
    const contacts = s && allow('contacts')
      ? data.contacts
          .filter(
            (c) =>
              c.name.toLowerCase().includes(s) ||
              c.email_lower.toLowerCase().includes(s) ||
              c.preferred_venue.toLowerCase().includes(s)
          )
          .slice(0, 5)
      : [];
    const docs = s && allow('documents')
      ? data.documents
          .filter(
            (d) =>
              d.canonical_rel_path.toLowerCase().includes(s) ||
              d.counterparty.toLowerCase().includes(s) ||
              d.summary.toLowerCase().includes(s)
          )
          .slice(0, 5)
      : [];
    const bookings = s && allow('banquet')
      ? data.banquet_bookings
          .filter((b) => b.title.toLowerCase().includes(s) || b.room_name.toLowerCase().includes(s))
          .slice(0, 4)
      : [];
    return { apps, deals, contacts, docs, bookings };
  }, [q, data, locale, effectiveAllowed]);

  if (!open) return null;

  return createPortal(
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={t(locale, 'cmd.dialogLabel')}>
      <button type="button" className="modal-scrim" aria-label={t(locale, 'cmd.closeBackdrop')} onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 600 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, padding: '12px 16px', borderBottom: '1px solid var(--border)' }}>
          <Search size={18} style={{ color: 'var(--ink-muted)' }} />
          <input
            autoFocus
            className="input cmd-search-input"
            aria-label={t(locale, banquetAllowed ? 'cmd.placeholderBanquet' : 'cmd.placeholder')}
            placeholder={t(locale, banquetAllowed ? 'cmd.placeholderBanquet' : 'cmd.placeholder')}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') onClose();
              if (e.key === 'Enter') {
                if (matches.deals[0]) {
                  onSelectRecord('pipeline', matches.deals[0].id);
                  onClose();
                } else if (matches.contacts[0]) {
                  onSelectRecord('contacts', matches.contacts[0].id);
                  onClose();
                } else if (matches.bookings[0]) {
                  onSelectRecord('banquet', matches.bookings[0].id);
                  onClose();
                } else if (matches.docs[0]) {
                  onSelectRecord('documents', matches.docs[0].id);
                  onClose();
                } else if (matches.apps[0]) {
                  onNavigate(matches.apps[0].route);
                  onClose();
                }
              }
            }}
          />
          <button type="button" className="btn btn-sm" onClick={onClose}>
            {t(locale, 'cmd.close')}
          </button>
        </div>

        <div style={{ padding: 10, maxHeight: 460, overflowY: 'auto' }}>
          {visibleFtHits.length > 0 && (
            <div style={{ marginBottom: 10 }} data-testid="tantivy-search-hits">
              <div className="nav-group-label">Workspace Search</div>
              {visibleFtHits.map((h) => (
                <button
                  key={`${h.kind}-${h.id}`}
                  type="button"
                  className="nav-item"
                  style={{ width: '100%', textAlign: 'start' }}
                  onClick={() => {
                    const r = mapSearchTab(h.tab);
                    const num = Number(h.id);
                    if (Number.isFinite(num) && num > 0 && (r === 'documents' || r === 'banquet')) {
                      onSelectRecord(r, num);
                    } else {
                      onNavigate(r);
                    }
                    onClose();
                  }}
                >
                  <Search size={14} style={{ flexShrink: 0 }} />
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ fontWeight: 600, fontSize: 13 }}>{h.title}</div>
                    <div style={{ fontSize: 11, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {h.kind.toUpperCase()} · {h.subtitle}{h.snippet ? ` · ${h.snippet}` : ''}
                    </div>
                  </div>
                </button>
              ))}
            </div>
          )}
          {matches.deals.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">{t(locale, 'cmd.deals')}</div>
              {matches.deals.map((d) => (
                <button type="button"
                  key={d.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('pipeline', d.id);
                    onClose();
                  }}
                >
                  <Briefcase size={15} />
                  <span>{d.title}</span>
                  <span className="badge badge-neutral" style={{ marginInlineStart: 'auto' }}>
                    {d.stage_name} · {fmtEur(d.monetary_value_minor)}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.contacts.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">{t(locale, 'cmd.contacts')}</div>
              {matches.contacts.map((c) => (
                <button type="button"
                  key={c.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('contacts', c.id);
                    onClose();
                  }}
                >
                  <Users size={15} />
                  <span>{c.name}</span>
                  <span style={{ marginInlineStart: 'auto', fontSize: 12, color: 'var(--ink-muted)' }}>
                    {c.email_lower || c.phone_e164}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.bookings.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">{t(locale, 'cmd.bookings')}</div>
              {matches.bookings.map((b) => (
                <button type="button"
                  key={b.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('banquet', b.id);
                    onClose();
                  }}
                >
                  <CalendarDays size={15} />
                  <span>{b.title}</span>
                  <span className="badge badge-info" style={{ marginInlineStart: 'auto' }}>
                    {b.room_name} · {t(locale, 'cmd.guestsShort', { count: b.guests })}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.docs.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">{t(locale, 'cmd.docs')}</div>
              {matches.docs.map((d) => (
                <button type="button"
                  key={d.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('documents', d.id);
                    onClose();
                  }}
                >
                  <FileText size={15} />
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {d.canonical_filename}
                  </span>
                  <span className="badge badge-neutral" style={{ marginInlineStart: 'auto' }}>
                    {d.folder}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.apps.length > 0 && (
            <div>
              <div className="nav-group-label">{t(locale, 'cmd.workspaces')}</div>
              {matches.apps.map((item) => (
                <button type="button"
                  key={item.route}
                  className="nav-item"
                  onClick={() => {
                    onNavigate(item.route);
                    onClose();
                  }}
                >
                  <item.Icon size={16} />
                  <span>{item.label}</span>
                  <span style={{ marginInlineStart: 'auto', fontSize: 12, color: 'var(--ink-muted)' }}>{item.hint}</span>
                </button>
              ))}
            </div>
          )}
          <div style={{ marginTop: 8, paddingTop: 8, borderTop: '1px solid var(--border)', display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {onToggleReorganise && (
              <button type="button" className="btn btn-sm" onClick={() => { onToggleReorganise(); onClose(); }}>
                {reorganiseMode ? t(locale, 'cmd.finishRearrange') : t(locale, 'cmd.rearrange')}
              </button>
            )}
            {onOpenIssueRecorder && (
              <button type="button" className="btn btn-sm" onClick={() => { onOpenIssueRecorder(); onClose(); }}>
                <Mic size={13} /> {t(locale, 'cmd.reportIssue')}
              </button>
            )}
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
}

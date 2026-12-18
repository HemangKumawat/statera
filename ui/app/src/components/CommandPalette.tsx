import { useEffect, useMemo, useState } from 'react';
import {
  Briefcase, CalendarDays, CheckSquare, Clock, CreditCard, FileSignature, FileText,
  Headphones, HeartHandshake, Inbox, LayoutDashboard, Megaphone, Mic, Microscope, Package,
  ShieldCheck, Compass, Cpu, GitPullRequest,
  Radio, Search, Settings, Store, Users, UtensilsCrossed,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { fmtEur } from '../api';

interface Props {
  open: boolean;
  onClose: () => void;
  data: BootstrapPayload;
  allowedRoutes?: string[];
  onNavigate: (route: AppRoute) => void;
  onSelectRecord: (route: AppRoute, id: number) => void;
}

const APP_ITEMS: { route: AppRoute; label: string; hint: string; Icon: typeof Inbox }[] = [
  { route: 'overview', label: 'Overview', hint: 'Executive command center & daily KPIs', Icon: LayoutDashboard },
  { route: 'inbox', label: 'Inbox & Conversations', hint: 'Calm Mail Screener, WhatsApp, Email, SMS, FB, Google Reviews', Icon: Inbox },
  { route: 'decisions', label: 'Decision Inbox', hint: 'Calm human decisions, safety floors and inspectable taste rules', Icon: ShieldCheck },
  { route: 'meetings', label: 'Meetings & Promises', hint: 'Local-first call transcripts, two-way I-Owe/They-Owe ledger, scorecards & warm intros', Icon: Mic },
  { route: 'support', label: 'AI Support Desk', hint: '1-line /w.js widget, SQLite FTS5 KB, 6-digit OTP & Host-locked portal', Icon: Headphones },
  { route: 'pipeline', label: 'CRM Pipeline', hint: '6-stage drag-and-drop Kanban & inline deal editor', Icon: Briefcase },
  { route: 'banquet', label: 'Banquet & Calendar', hint: 'Room Gantt, BEO PDF, .ics calendar feed & overlap guard', Icon: CalendarDays },
  { route: 'documents', label: 'Documents Vault', hint: 'GoBD 9-folder auto-sort, re-file & Steuerberater bundle', Icon: FileText },
  { route: 'accounting', label: 'Accounting & Banking', hint: 'Multi-line invoices, Vendor Bills, Credit Notes, Bank, Assets & Subs', Icon: CreditCard },
  { route: 'pos', label: 'Restaurant POS & KDS', hint: 'Floor plan, Kitchen Display, split-bill, TSE & Loyalty', Icon: UtensilsCrossed },
  { route: 'inventory', label: 'Inventory & Purchases', hint: 'Warehouse SKUs, FIFO valuation & supplier POs', Icon: Package },
  { route: 'projects', label: 'Projects & Checklists', hint: 'Event BEO checklists & staff requests Kanban', Icon: CheckSquare },
  { route: 'contacts', label: 'Contacts & Smart Lists', hint: '360° guest directory, edit, merge, GHL/CSV import', Icon: Users },
  { route: 'sign', label: 'E-Sign Contracts', hint: 'Signature canvas, countersign, templates & sealed PDF', Icon: FileSignature },
  { route: 'marketing', label: 'Marketing & Social', hint: 'Workflows, social autopilot, sentiment radar & web reach', Icon: Megaphone },
  { route: 'workspace', label: 'Workspace & Tools', hint: 'Best-practice baseline, 28 nonprofit tools, teams and the volunteer drive guide', Icon: Compass },
  { route: 'prompts', label: 'AI Commons', hint: 'Share mega-prompt tasks with volunteers who have spare AI credits', Icon: Cpu },
  { route: 'upgrades', label: 'Upgrades', hint: 'Push GitHub-linked volunteer upgrades for Omarchy-style Admin consolidation', Icon: GitPullRequest },
  { route: 'ngo', label: 'NGO Hub', hint: 'SKR42 funds, grants, ZPP courses, chapters & outreach', Icon: HeartHandshake },
  { route: 'edge', label: 'CCTV & Wi-Fi', hint: 'Local DSGVO cameras, alerts & multi-venue Wi-Fi tuning', Icon: Radio },
  { route: 'science', label: 'Science Lab', hint: 'ELN notebooks, instrument booking, LIMS & FAIR data sorting', Icon: Microscope },
  { route: 'team', label: 'Team & Shifts', hint: 'Weekly shift roster, open shift claims, attendance & payroll CSV', Icon: Clock },
  { route: 'apps', label: 'App Store', hint: 'Install apps, combine modules, or download GitHub & server plugins', Icon: Store },
  { route: 'trust', label: 'Settings', hint: 'Setup, backups, staff passkeys, updates & security audit', Icon: Settings },
];

export function CommandPalette({ open, onClose, data, allowedRoutes, onNavigate, onSelectRecord }: Props) {
  const [q, setQ] = useState('');

  useEffect(() => {
    if (!open) setQ('');
  }, [open]);

  const matches = useMemo(() => {
    const s = q.trim().toLowerCase();
    const allowed = allowedRoutes ?? data.modules?.allowed_routes;
    const apps = APP_ITEMS
      .filter((a) => !allowed || allowed.includes(a.route))
      .map((a) =>
        a.route === 'trust'
          ? { ...a, hint: `${data.lean_theorems} Lean 4 proofs, live Cedar RBAC, Safe Outbox & GmbH entities` }
          : a
      )
      .filter((a) => !s || a.label.toLowerCase().includes(s) || a.hint.toLowerCase().includes(s));
    const deals = s
      ? data.opportunities
          .filter((o) => o.title.toLowerCase().includes(s) || o.stage_name.toLowerCase().includes(s))
          .slice(0, 5)
      : [];
    const contacts = s
      ? data.contacts
          .filter(
            (c) =>
              c.name.toLowerCase().includes(s) ||
              c.email_lower.toLowerCase().includes(s) ||
              c.preferred_venue.toLowerCase().includes(s)
          )
          .slice(0, 5)
      : [];
    const docs = s
      ? data.documents
          .filter(
            (d) =>
              d.canonical_rel_path.toLowerCase().includes(s) ||
              d.counterparty.toLowerCase().includes(s) ||
              d.summary.toLowerCase().includes(s)
          )
          .slice(0, 5)
      : [];
    const bookings = s
      ? data.banquet_bookings
          .filter((b) => b.title.toLowerCase().includes(s) || b.room_name.toLowerCase().includes(s))
          .slice(0, 4)
      : [];
    return { apps, deals, contacts, docs, bookings };
  }, [q, data, allowedRoutes]);

  if (!open) return null;

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Quick command search">
      <button type="button" className="modal-scrim" aria-label="Close command palette" onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 600 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, padding: '12px 16px', borderBottom: '1px solid var(--border)' }}>
          <Search size={18} style={{ color: 'var(--ink-muted)' }} />
          <input
            autoFocus
            className="input cmd-search-input"
            aria-label="Search apps, deals, contacts, bookings, and documents"
            placeholder="Jump straight to any app, deal, guest, booking, or GoBD doc..."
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
          <button className="btn btn-sm" onClick={onClose}>
            Esc
          </button>
        </div>

        <div style={{ padding: 10, maxHeight: 460, overflowY: 'auto' }}>
          {matches.deals.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">Pipeline Deals (opens record)</div>
              {matches.deals.map((d) => (
                <button
                  key={d.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('pipeline', d.id);
                    onClose();
                  }}
                >
                  <Briefcase size={15} />
                  <span>{d.title}</span>
                  <span className="badge badge-neutral" style={{ marginLeft: 'auto' }}>
                    {d.stage_name} · {fmtEur(d.monetary_value_minor)}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.contacts.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">Contacts (opens profile)</div>
              {matches.contacts.map((c) => (
                <button
                  key={c.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('contacts', c.id);
                    onClose();
                  }}
                >
                  <Users size={15} />
                  <span>{c.name}</span>
                  <span style={{ marginLeft: 'auto', fontSize: 12, color: 'var(--ink-muted)' }}>
                    {c.email_lower || c.phone_e164}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.bookings.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">Banquet Bookings (opens BEO)</div>
              {matches.bookings.map((b) => (
                <button
                  key={b.id}
                  className="nav-item"
                  onClick={() => {
                    onSelectRecord('banquet', b.id);
                    onClose();
                  }}
                >
                  <CalendarDays size={15} />
                  <span>{b.title}</span>
                  <span className="badge badge-info" style={{ marginLeft: 'auto' }}>
                    {b.room_name} · {b.guests}p
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.docs.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">GoBD Documents (opens preview)</div>
              {matches.docs.map((d) => (
                <button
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
                  <span className="badge badge-neutral" style={{ marginLeft: 'auto' }}>
                    {d.folder}
                  </span>
                </button>
              ))}
            </div>
          )}

          {matches.apps.length > 0 && (
            <div>
              <div className="nav-group-label">Workspaces</div>
              {matches.apps.map((item) => (
                <button
                  key={item.route}
                  className="nav-item"
                  onClick={() => {
                    onNavigate(item.route);
                    onClose();
                  }}
                >
                  <item.Icon size={16} />
                  <span>{item.label}</span>
                  <span style={{ marginLeft: 'auto', fontSize: 12, color: 'var(--ink-muted)' }}>{item.hint}</span>
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

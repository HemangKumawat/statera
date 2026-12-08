import { useEffect, useMemo, useState } from 'react';
import {
  Briefcase,
  CalendarDays,
  CreditCard,
  FileSignature,
  FileText,
  Inbox,
  LayoutDashboard,
  Megaphone,
  Search,
  ShieldCheck,
  Users,
  UtensilsCrossed,
  Clock,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { fmtEur } from '../api';

interface Props {
  open: boolean;
  onClose: () => void;
  data: BootstrapPayload;
  onNavigate: (route: AppRoute) => void;
  onSelectRecord?: (route: AppRoute, id: number) => void;
}

const APP_ITEMS: { route: AppRoute; label: string; hint: string; Icon: typeof Inbox }[] = [
  { route: 'overview', label: 'Overview', hint: 'Executive command center & daily KPIs', Icon: LayoutDashboard },
  { route: 'inbox', label: 'Inbox & Conversations', hint: '3-pane WhatsApp, Email, SMS, FB, Google Reviews', Icon: Inbox },
  { route: 'pipeline', label: 'CRM Pipeline', hint: '6-stage drag-and-drop Kanban & deals', Icon: Briefcase },
  { route: 'banquet', label: 'Banquet & Calendar', hint: '9 Tegeler rooms + Neumanns + Neffes occupancy Gantt', Icon: CalendarDays },
  { route: 'documents', label: 'Documents Vault', hint: 'GoBD 9-folder auto-sort, upload & preview', Icon: FileText },
  { route: 'accounting', label: 'Accounting & Banking', hint: 'Bank reconciliation, DIN 5008 invoices, DATEV, SEPA', Icon: CreditCard },
  { route: 'pos', label: 'Restaurant POS', hint: 'Floor plan, table checks, BSI TSE receipts & vouchers', Icon: UtensilsCrossed },
  { route: 'contacts', label: 'Contacts & Smart Lists', hint: '360° guest directory, lead scores & DSGVO', Icon: Users },
  { route: 'sign', label: 'E-Sign Contracts', hint: 'German banquet agreements & live signing links', Icon: FileSignature },
  { route: 'marketing', label: 'Marketing, Workflows & Reviews', hint: 'Visual automations, ROAS, Google Reviews, forms', Icon: Megaphone },
  { route: 'team', label: 'Team & Shifts', hint: 'Weekly shift Gantt & attendance clock', Icon: Clock },
  { route: 'trust', label: 'Trust, Proofs & API', hint: '150 Lean 4 proofs, ML-DSA-65, Cedar RBAC, MCP', Icon: ShieldCheck },
];

export function CommandPalette({ open, onClose, data, onNavigate }: Props) {
  const [q, setQ] = useState('');

  useEffect(() => {
    if (!open) setQ('');
  }, [open]);

  const matches = useMemo(() => {
    const s = q.trim().toLowerCase();
    const apps = APP_ITEMS.filter(
      (a) => !s || a.label.toLowerCase().includes(s) || a.hint.toLowerCase().includes(s)
    );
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
    return { apps, deals, contacts, docs };
  }, [q, data]);

  if (!open) return null;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" style={{ maxWidth: 580 }} onClick={(e) => e.stopPropagation()}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, padding: '12px 16px', borderBottom: '1px solid var(--border)' }}>
          <Search size={18} style={{ color: 'var(--ink-muted)' }} />
          <input
            autoFocus
            className="input"
            style={{ border: 0, padding: 0, outline: 'none', boxShadow: 'none' }}
            placeholder="Jump to any app, deal, guest, or GoBD document..."
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') onClose();
              if (e.key === 'Enter' && matches.apps[0]) {
                onNavigate(matches.apps[0].route);
                onClose();
              }
            }}
          />
          <button className="btn btn-sm" onClick={onClose}>
            Esc
          </button>
        </div>

        <div style={{ padding: 10, maxHeight: 440, overflowY: 'auto' }}>
          {matches.apps.length > 0 && (
            <div style={{ marginBottom: 10 }}>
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

          {matches.deals.length > 0 && (
            <div style={{ marginBottom: 10 }}>
              <div className="nav-group-label">Pipeline Deals</div>
              {matches.deals.map((d) => (
                <button
                  key={d.id}
                  className="nav-item"
                  onClick={() => {
                    onNavigate('pipeline');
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
              <div className="nav-group-label">Contacts</div>
              {matches.contacts.map((c) => (
                <button
                  key={c.id}
                  className="nav-item"
                  onClick={() => {
                    onNavigate('contacts');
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

          {matches.docs.length > 0 && (
            <div>
              <div className="nav-group-label">GoBD Documents</div>
              {matches.docs.map((d) => (
                <button
                  key={d.id}
                  className="nav-item"
                  onClick={() => {
                    onNavigate('documents');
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
        </div>
      </div>
    </div>
  );
}

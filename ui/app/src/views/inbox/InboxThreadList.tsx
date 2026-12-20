import { Ban, Search } from 'lucide-react';
import type {
  CalmFilter, CalmMailStateRow, CalmWorkflowFlag, Contact, InboxMessage, MailBucket,
} from '../../types';

export interface InboxThreadItem {
  key: string;
  contact: Contact;
  subject: string;
  msgs: InboxMessage[];
  last: InboxMessage | undefined;
  senderKey: string;
  bucket: MailBucket;
  flag: CalmWorkflowFlag;
}

export function messageSubject(m: InboxMessage): string {
  if (m.subject && m.subject.trim()) return m.subject.trim();
  const hit = m.body.match(/^\[([^\]]{1,200})\]\s*/);
  return hit ? hit[1].trim() : '';
}

function normalizeSubjectKey(raw: string): string {
  return raw
    .replace(/^(re|aw|antwort|fwd|fw|wg|sv):\s*/gi, '')
    .replace(/^(re|aw|antwort|fwd|fw|wg|sv):\s*/gi, '')
    .trim()
    .toLowerCase();
}

export function buildInboxThreads(
  contacts: Contact[],
  messages: InboxMessage[],
  stateByMsgId: Map<number, CalmMailStateRow>,
  effectiveFilter: CalmFilter,
  channelFilter: string,
  search: string,
): InboxThreadItem[] {
  const contactById = new Map<number, Contact>();
  for (const c of contacts) contactById.set(c.id, c);

  const groups = new Map<string, { contact: Contact; subject: string; msgs: InboxMessage[] }>();
  for (const m of messages) {
    const contact = contactById.get(m.contact_id);
    if (!contact) continue;
    const subj = messageSubject(m);
    let gKey: string;
    if (m.channel.toLowerCase() === 'email') {
      const tk = m.thread_key?.trim() || (subj ? `subj:${normalizeSubjectKey(subj)}` : '');
      gKey = tk ? `email:${contact.id}:${tk}` : `email:${contact.id}:msg:${m.id}`;
    } else {
      gKey = `contact:${contact.id}`;
    }
    const existing = groups.get(gKey);
    if (existing) {
      existing.msgs.push(m);
      if (!existing.subject && subj) existing.subject = subj;
    } else {
      groups.set(gKey, { contact, subject: subj, msgs: [m] });
    }
  }

  if (effectiveFilter === 'all' && channelFilter === 'all') {
    const seen = new Set(Array.from(groups.values()).map((g) => g.contact.id));
    for (const c of contacts) {
      if (!seen.has(c.id)) groups.set(`contact:${c.id}`, { contact: c, subject: '', msgs: [] });
    }
  }

  return Array.from(groups.entries())
    .map(([key, g]): InboxThreadItem => {
      const msgs = g.msgs.slice().sort((a, b) => a.id - b.id);
      const last = msgs[msgs.length - 1];
      const senderKey = (g.contact.email_lower || `contact#${g.contact.id}`).toLowerCase();
      const latestState = last ? stateByMsgId.get(last.id) : undefined;
      return {
        key,
        contact: g.contact,
        subject: g.subject,
        msgs,
        last,
        senderKey,
        bucket: latestState?.bucket ?? 'screener',
        flag: latestState?.workflow_flag ?? 'none',
      };
    })
    .filter((t) => {
      if (effectiveFilter === 'all') {
        if (t.msgs.length > 0 && (t.bucket === 'probable_spam' || t.bucket === 'spam')) return false;
      } else if (effectiveFilter === 'reply_later' || effectiveFilter === 'set_aside' || effectiveFilter === 'bubble_up') {
        if (!t.msgs.some((m) => stateByMsgId.get(m.id)?.workflow_flag === effectiveFilter)) return false;
      } else if (effectiveFilter === 'probable_spam') {
        if (!t.msgs.some((m) => {
          const b = stateByMsgId.get(m.id)?.bucket ?? 'screener';
          return b === 'probable_spam' || b === 'spam';
        })) return false;
      } else if (t.msgs.length === 0 || !t.msgs.some((m) => (stateByMsgId.get(m.id)?.bucket ?? 'screener') === effectiveFilter)) {
        return false;
      }
      if (channelFilter !== 'all' && !t.msgs.some((m) => m.channel.toLowerCase() === channelFilter)) return false;
      if (search.trim()) {
        const s = search.trim().toLowerCase();
        return (
          t.contact.name.toLowerCase().includes(s) ||
          t.contact.email_lower.toLowerCase().includes(s) ||
          t.subject.toLowerCase().includes(s) ||
          t.msgs.some((m) => m.body.toLowerCase().includes(s))
        );
      }
      return true;
    })
    .sort((a, b) => (b.last?.id ?? 0) - (a.last?.id ?? 0));
}

const CHANNELS = ['all', 'whatsapp', 'email', 'sms', 'fb', 'gmb'] as const;

interface Props {
  threads: InboxThreadItem[];
  activeKey: string;
  channelFilter: string;
  search: string;
  onChannelChange: (ch: string) => void;
  onSearchChange: (q: string) => void;
  onSelectThread: (key: string) => void;
}

export function InboxThreadList({
  threads,
  activeKey,
  channelFilter,
  search,
  onChannelChange,
  onSearchChange,
  onSelectThread,
}: Props) {
  return (
    <div className="inbox-pane">
      <div style={{ padding: 12, borderBottom: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10, flexShrink: 0 }}>
        <div style={{ position: 'relative' }}>
          <Search size={14} style={{ position: 'absolute', left: 10, top: 11, color: 'var(--ink-muted)' }} />
          <input
            className="input"
            aria-label="Search messages, guests, or spam"
            style={{ paddingLeft: 32 }}
            placeholder="Search messages, guests, spam…"
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
          />
        </div>
        <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
          {CHANNELS.map((ch) => (
            <button
              key={ch}
              type="button"
              className={`btn btn-sm ${channelFilter === ch ? 'btn-primary' : ''}`}
              style={{ minHeight: 26, padding: '2px 7px', fontSize: 11 }}
              onClick={() => onChannelChange(ch)}
            >
              {ch === 'all' ? 'All' : ch === 'whatsapp' ? 'WA' : ch === 'gmb' ? 'GBP' : ch.toUpperCase()}
            </button>
          ))}
        </div>
      </div>

      <div style={{ flex: 1, overflowY: 'auto' }}>
        {threads.map((t) => {
          const active = activeKey === t.key;
          return (
            <button
              key={t.key}
              type="button"
              onClick={() => onSelectThread(t.key)}
              style={{
                width: '100%',
                textAlign: 'left',
                padding: '11px 14px',
                border: 0,
                borderBottom: '1px solid var(--border)',
                background: active ? 'var(--brand-soft)' : 'transparent',
                cursor: 'pointer',
                display: 'flex',
                flexDirection: 'column',
                gap: 3,
                color: 'var(--ink)',
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                <strong style={{ fontSize: 13.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {t.contact.name}
                </strong>
                {t.contact.global_dnd && <Ban size={13} style={{ color: 'var(--danger)', flexShrink: 0 }} />}
                <span style={{ marginLeft: 'auto', fontSize: 11, color: 'var(--ink-muted)' }}>
                  {t.msgs.length}
                </span>
              </div>
              {t.subject && (
                <div style={{ fontSize: 12.5, fontWeight: 600, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {t.subject}
                </div>
              )}
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {t.last ? t.last.body : `${t.contact.preferred_venue} · ${t.contact.segment}`}
              </div>
              <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap', marginTop: 2 }}>
                {t.last && <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{t.last.channel.toUpperCase()}</span>}
                <span className="badge badge-info" style={{ fontSize: 10 }}>{t.bucket.replace('_', ' ')}</span>
              </div>
            </button>
          );
        })}
        {threads.length === 0 && (
          <div style={{ padding: 28, textAlign: 'center', fontSize: 12.5, color: 'var(--ink-muted)' }}>
            No threads in this calm bucket yet.
          </div>
        )}
      </div>
    </div>
  );
}

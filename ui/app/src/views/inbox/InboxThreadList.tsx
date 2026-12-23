import type { RefObject } from 'react';
import { Ban, PenLine, Search, X } from 'lucide-react';
import type {
  CalmFilter, CalmMailStateRow, CalmSenderRuleRow, CalmWorkflowFlag, Contact, InboxMessage, MailBucket,
} from '../../types';
import { stripSubjectPrefixText } from './inboxDrafts';

export interface InboxThreadItem {
  key: string;
  threadKey: string;
  contact: Contact;
  subject: string;
  msgs: InboxMessage[];
  last: InboxMessage | undefined;
  workflowMsgId: number | null;
  flaggedMsgIds: number[];
  senderKey: string;
  bucket: MailBucket;
  flag: CalmWorkflowFlag;
}

export function messageSubject(m: InboxMessage): string {
  if (m.subject && m.subject.trim()) return m.subject.trim();
  const hit = m.body.match(/^\[([^\]]{1,200})\]\s*/);
  return hit ? hit[1].trim() : '';
}

// Mirrors backend `compute_email_thread_key` Unicode alphanumeric slug in `mail_sanitize.rs`.
function normalizeSubjectSlug(raw: string): string {
  let s = raw.trim();
  for (let i = 0; i < 6; i += 1) {
    const next = s.replace(/^(re|aw|antwort|fwd|fw|wg|sv|ref|weiterleitung):\s*/i, '').trim();
    if (next === s) break;
    s = next;
  }
  let out = '';
  for (const ch of s.toLowerCase()) {
    if (/[\p{L}\p{N}]/u.test(ch)) {
      out += ch;
      if (out.length >= 64) break;
    }
  }
  return out;
}

function ruleToBucket(rule: string | undefined): MailBucket | null {
  switch (rule) {
    case 'allow_imbox':
      return 'imbox';
    case 'allow_feed':
      return 'the_feed';
    case 'allow_paper_trail':
      return 'paper_trail';
    case 'human_blocked_spam':
      return 'spam';
    default:
      return null;
  }
}

function cleanPreviewText(m: InboxMessage): string {
  return stripSubjectPrefixText(m.body, messageSubject(m)).replace(/\s+/g, ' ').trim();
}

function formatCompactTime(raw: string | undefined): string {
  if (!raw) return '';
  const dt = new Date(raw);
  if (Number.isNaN(dt.getTime())) return '';
  const now = new Date();
  const sameDay =
    dt.getFullYear() === now.getFullYear() &&
    dt.getMonth() === now.getMonth() &&
    dt.getDate() === now.getDate();
  if (sameDay) return dt.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const diffDays = Math.floor((now.getTime() - dt.getTime()) / 86_400_000);
  if (diffDays === 1) return 'Yesterday';
  return dt.toLocaleDateString([], { month: 'short', day: 'numeric' });
}

const BUCKET_CHIP: Record<MailBucket, string> = {
  imbox: 'Inbox',
  screener: 'Screener',
  the_feed: 'Feed',
  paper_trail: 'Paper Trail',
  probable_spam: 'Probable Spam',
  spam: 'Blocked',
};

export function buildInboxThreads(
  contacts: Contact[],
  messages: InboxMessage[],
  stateByMsgId: Map<number, CalmMailStateRow>,
  ruleBySender: Map<string, CalmSenderRuleRow>,
  effectiveFilter: CalmFilter,
  channelFilter: string,
  search: string,
): InboxThreadItem[] {
  const contactById = new Map<number, Contact>();
  for (const c of contacts) contactById.set(c.id, c);

  const groups = new Map<string, { contact: Contact; subject: string; threadKey: string; msgs: InboxMessage[] }>();
  for (const m of messages) {
    const contact = contactById.get(m.contact_id);
    if (!contact) continue;
    const subj = messageSubject(m);
    let gKey: string;
    let threadKey = m.thread_key?.trim() || '';
    if (m.channel.toLowerCase() === 'email') {
      if (!threadKey && subj) {
        const slug = normalizeSubjectSlug(subj);
        if (slug) threadKey = `subj:${slug}`;
      }
      gKey = threadKey ? `email:${contact.id}:${threadKey}` : `email:${contact.id}:msg:${m.id}`;
    } else {
      gKey = `contact:${contact.id}`;
    }
    const existing = groups.get(gKey);
    if (existing) {
      existing.msgs.push(m);
      if (!existing.subject && subj) existing.subject = subj;
      if (!existing.threadKey && threadKey) existing.threadKey = threadKey;
    } else {
      groups.set(gKey, { contact, subject: subj, threadKey, msgs: [m] });
    }
  }

  if (effectiveFilter === 'all' && channelFilter === 'all') {
    const seen = new Set(Array.from(groups.values()).map((g) => g.contact.id));
    for (const c of contacts) {
      if (!seen.has(c.id)) groups.set(`contact:${c.id}`, { contact: c, subject: '', threadKey: '', msgs: [] });
    }
  }

  return Array.from(groups.entries())
    .map(([key, g]): InboxThreadItem => {
      const msgs = g.msgs.slice().sort((a, b) => a.id - b.id);
      const last = msgs[msgs.length - 1];
      const senderKey = (g.contact.email_lower || `contact#${g.contact.id}`).toLowerCase();

      // Prefer latest INBOUND message for bucket & workflow target so outbound replies
      // never overwrite Paper Trail/The Feed buckets or trap Reply Later flags.
      let latestInboundState: CalmMailStateRow | undefined;
      let latestInboundId: number | null = null;
      let latestAnyState: CalmMailStateRow | undefined;
      let activeFlag: CalmWorkflowFlag = 'none';
      const flaggedMsgIds: number[] = [];

      for (let i = msgs.length - 1; i >= 0; i -= 1) {
        const m = msgs[i];
        const st = stateByMsgId.get(m.id);
        if (st && !latestAnyState) latestAnyState = st;
        if (m.direction !== 'outbound') {
          if (latestInboundId === null) latestInboundId = m.id;
          if (st && !latestInboundState) latestInboundState = st;
        }
        if (st && st.workflow_flag !== 'none') {
          flaggedMsgIds.push(m.id);
          if (activeFlag === 'none') activeFlag = st.workflow_flag;
        }
      }

      const fallbackBucket = ruleToBucket(ruleBySender.get(senderKey)?.rule) ?? latestAnyState?.bucket ?? 'screener';
      return {
        key,
        threadKey: g.threadKey,
        contact: g.contact,
        subject: g.subject,
        msgs,
        last,
        workflowMsgId: latestInboundId ?? last?.id ?? null,
        flaggedMsgIds,
        senderKey,
        bucket: latestInboundState?.bucket ?? fallbackBucket,
        flag: activeFlag,
      };
    })
    .filter((t) => {
      const hasSearch = search.trim().length > 0;
      if (effectiveFilter === 'all') {
        if (!hasSearch && t.msgs.length > 0 && (t.bucket === 'probable_spam' || t.bucket === 'spam')) return false;
      } else if (effectiveFilter === 'reply_later' || effectiveFilter === 'set_aside' || effectiveFilter === 'bubble_up') {
        if (t.flag !== effectiveFilter && !t.msgs.some((m) => stateByMsgId.get(m.id)?.workflow_flag === effectiveFilter)) return false;
      } else if (effectiveFilter === 'probable_spam') {
        const isSpamBucket = t.bucket === 'probable_spam' || t.bucket === 'spam';
        if (!isSpamBucket && !t.msgs.some((m) => {
          if (m.direction === 'outbound') return false;
          const b = stateByMsgId.get(m.id)?.bucket;
          return b === 'probable_spam' || b === 'spam';
        })) return false;
      } else if (
        t.msgs.length === 0 ||
        (t.bucket !== effectiveFilter &&
          !t.msgs.some((m) => m.direction !== 'outbound' && stateByMsgId.get(m.id)?.bucket === effectiveFilter))
      ) {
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
  draftKeys: Set<string>;
  channelFilter: string;
  search: string;
  searchInputRef?: RefObject<HTMLInputElement | null>;
  onChannelChange: (ch: string) => void;
  onSearchChange: (q: string) => void;
  onSelectThread: (key: string) => void;
}

export function InboxThreadList({
  threads,
  activeKey,
  draftKeys,
  channelFilter,
  search,
  searchInputRef,
  onChannelChange,
  onSearchChange,
  onSelectThread,
}: Props) {
  return (
    <div className="inbox-pane">
      <div style={{ padding: 12, borderBottom: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10, flexShrink: 0 }}>
        <div style={{ position: 'relative' }}>
          <Search size={14} style={{ position: 'absolute', insetInlineStart: 10, top: 11, color: 'var(--ink-muted)' }} />
          <input
            ref={searchInputRef}
            className="input"
            aria-label="Search messages, guests, or spam"
            style={{ paddingInlineStart: 32, paddingInlineEnd: search ? 34 : 10 }}
            placeholder="Search messages, guests, spam… (/)"
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && search) {
                e.preventDefault();
                onSearchChange('');
              }
            }}
          />
          {search && (
            <button
              type="button"
              aria-label="Clear search"
              onClick={() => onSearchChange('')}
              style={{
                position: 'absolute',
                insetInlineEnd: 4,
                top: 4,
                width: 28,
                height: 28,
                border: 0,
                background: 'transparent',
                color: 'var(--ink-muted)',
                cursor: 'pointer',
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                borderRadius: 'var(--radius-sm)',
              }}
            >
              <X size={14} />
            </button>
          )}
        </div>
        <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
          {CHANNELS.map((ch) => (
            <button
              key={ch}
              type="button"
              aria-pressed={channelFilter === ch}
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
          const hasDraft = draftKeys.has(t.key);
          const preview = t.last ? cleanPreviewText(t.last) : `${t.contact.preferred_venue} · ${t.contact.segment}`;
          const timeLabel = formatCompactTime(t.last?.created_at);
          return (
            <button
              key={t.key}
              type="button"
              aria-current={active ? 'true' : undefined}
              data-testid={`inbox-thread-${t.key}`}
              onClick={() => onSelectThread(t.key)}
              style={{
                width: '100%',
                textAlign: 'start',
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
                <span style={{ marginInlineStart: 'auto', fontSize: 11, color: 'var(--ink-muted)', flexShrink: 0 }}>
                  {timeLabel ? `${timeLabel} · ${t.msgs.length}` : t.msgs.length}
                </span>
              </div>
              {t.subject && (
                <div style={{ fontSize: 12.5, fontWeight: 600, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {t.subject}
                </div>
              )}
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {preview || t.subject}
              </div>
              <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap', marginTop: 2 }}>
                {t.last && <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{t.last.channel.toUpperCase()}</span>}
                <span className="badge badge-info" style={{ fontSize: 10 }}>{BUCKET_CHIP[t.bucket]}</span>
                {hasDraft && (
                  <span
                    className="badge"
                    data-testid="thread-draft-badge"
                    style={{
                      fontSize: 10,
                      background: 'var(--draft-fill)',
                      color: '#fdfcfa',
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: 3,
                    }}
                  >
                    <PenLine size={10} /> Draft
                  </span>
                )}
              </div>
            </button>
          );
        })}
        {threads.length === 0 && (
          <div style={{ padding: 28, textAlign: 'center', fontSize: 12.5, color: 'var(--ink-muted)' }}>
            {search.trim() ? 'No matching threads found.' : 'No threads in this calm bucket yet.'}
          </div>
        )}
      </div>
    </div>
  );
}

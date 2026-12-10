import { useMemo, useState } from 'react';
import {
  Ban,
  BookMarked,
  CalendarDays,
  CheckCircle2,
  Mail,
  MessageCircle,
  Phone,
  Search,
  Send,
  Sparkles,
  Star,
  StickyNote,
  Tag,
} from 'lucide-react';
import type { AgentAssistResponse, AppRoute, BootstrapPayload } from '../types';
import { fmtDateTime, fmtEur, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onNavigate: (route: AppRoute) => void;
}

const CHANNELS = ['all', 'whatsapp', 'email', 'sms', 'fb', 'gmb'] as const;

export function InboxView({ data, onRefresh, onNotify, onNavigate }: Props) {
  const [channelFilter, setChannelFilter] = useState<string>('all');
  const [search, setSearch] = useState('');
  const [selectedContactId, setSelectedContactId] = useState<number>(() => {
    return data.inbox_messages[0]?.contact_id ?? data.contacts[0]?.id ?? 0;
  });
  const [replyChannel, setReplyChannel] = useState('whatsapp');
  const [isInternalNote, setIsInternalNote] = useState(false);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [aiDrafting, setAiDrafting] = useState(false);
  const [aiSuggestions, setAiSuggestions] = useState<string[]>([]);
  const [showSnippets, setShowSnippets] = useState(false);

  // Build threads grouped by contact
  const threads = useMemo(() => {
    const map = new Map<number, typeof data.inbox_messages>();
    for (const c of data.contacts) {
      map.set(c.id, []);
    }
    for (const m of data.inbox_messages) {
      const list = map.get(m.contact_id) ?? [];
      list.push(m);
      map.set(m.contact_id, list);
    }
    return data.contacts
      .map((contact) => {
        const msgs = (map.get(contact.id) ?? []).slice().sort((a, b) => a.id - b.id);
        const last = msgs[msgs.length - 1];
        return { contact, msgs, last };
      })
      .filter((t) => {
        if (channelFilter !== 'all') {
          if (!t.msgs.some((m) => m.channel.toLowerCase() === channelFilter)) return false;
        }
        if (search.trim()) {
          const s = search.trim().toLowerCase();
          return (
            t.contact.name.toLowerCase().includes(s) ||
            t.contact.email_lower.toLowerCase().includes(s) ||
            t.msgs.some((m) => m.body.toLowerCase().includes(s))
          );
        }
        return true;
      })
      .sort((a, b) => (b.last?.id ?? 0) - (a.last?.id ?? 0));
  }, [data.contacts, data.inbox_messages, channelFilter, search]);

  const activeThread = threads.find((t) => t.contact.id === selectedContactId) ?? threads[0];
  const activeContact = activeThread?.contact;
  const contactDeals = data.opportunities.filter((o) => o.contact_id === activeContact?.id);
  const contactBookings = data.banquet_bookings.filter((b) => b.contact_id === activeContact?.id);

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeContact || !draft.trim()) return;
    setSending(true);
    try {
      const res = await postJson<{ ok: boolean; result?: { sent: boolean; reason: string } }>(
        '/api/v2/inbox/reply',
        {
          contact_id: activeContact.id,
          channel: replyChannel,
          body: draft.trim(),
          internal_note: isInternalNote,
        }
      );
      if (!isInternalNote && res.result && !res.result.sent) {
        onNotify(`Blocked by Lean 4 DND/DSGVO guard: ${res.result.reason}`, true);
      } else {
        setDraft('');
        onNotify(isInternalNote ? 'Internal note logged to Chatter' : `Sent via ${replyChannel.toUpperCase()}`);
        await onRefresh();
      }
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSending(false);
    }
  };

  const handleAiAssist = async (mode: 'draft_reply' | 'suggest_replies' | 'internal_note') => {
    if (!activeContact) return;
    setAiDrafting(true);
    try {
      const lastMsg = activeThread?.msgs[activeThread.msgs.length - 1]?.body ?? '';
      const res = await postJson<AgentAssistResponse>('/api/v3/support/assist', {
        mode,
        contact_name: activeContact.name,
        latest_message: lastMsg,
        channel: replyChannel,
      });
      if (mode === 'internal_note') {
        setIsInternalNote(true);
        setDraft(res.assist.draft);
      } else if (mode === 'suggest_replies') {
        setAiSuggestions(res.assist.suggestions ?? []);
      } else {
        setDraft(res.assist.draft);
        setAiSuggestions(res.assist.suggestions ?? []);
      }
      onNotify(`Agent Assist ready via ${res.assist.provider}`);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setAiDrafting(false);
    }
  };

  const toggleDnd = async () => {
    if (!activeContact) return;
    try {
      await postJson(`/api/v2/contacts/${activeContact.id}/meta`, {
        global_dnd: !activeContact.global_dnd,
      });
      onNotify(activeContact.global_dnd ? 'DND removed for contact' : 'Global DND lock enabled');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="inbox-grid">
      {/* Pane 1: Thread List & Channel Filters */}
      <div className="inbox-pane">
        <div style={{ padding: 12, borderBottom: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ position: 'relative' }}>
            <Search size={14} style={{ position: 'absolute', left: 10, top: 11, color: 'var(--ink-muted)' }} />
            <input
              className="input"
              style={{ paddingLeft: 32 }}
              placeholder="Search conversations..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
          <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
            {CHANNELS.map((ch) => (
              <button
                key={ch}
                type="button"
                className={`btn btn-sm ${channelFilter === ch ? 'btn-primary' : ''}`}
                style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
                onClick={() => setChannelFilter(ch)}
              >
                {ch === 'all' ? 'All' : ch.toUpperCase()}
              </button>
            ))}
          </div>
        </div>

        <div style={{ flex: 1, overflowY: 'auto' }}>
          {threads.map(({ contact, msgs, last }) => {
            const active = activeContact?.id === contact.id;
            return (
              <button
                key={contact.id}
                type="button"
                onClick={() => {
                  setSelectedContactId(contact.id);
                  if (last?.channel) setReplyChannel(last.channel);
                }}
                style={{
                  width: '100%',
                  textAlign: 'left',
                  padding: '12px 14px',
                  border: 0,
                  borderBottom: '1px solid var(--border)',
                  background: active ? 'var(--brand-soft)' : 'transparent',
                  cursor: 'pointer',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 4,
                  color: 'var(--ink)',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <strong style={{ fontSize: 13.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {contact.name}
                  </strong>
                  {contact.global_dnd && <Ban size={13} style={{ color: 'var(--danger)', flexShrink: 0 }} />}
                  <span style={{ marginLeft: 'auto', fontSize: 11, color: 'var(--ink-muted)' }}>
                    {msgs.length}
                  </span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {last ? last.body : `${contact.preferred_venue} · ${contact.segment}`}
                </div>
                <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                  {last && <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{last.channel.toUpperCase()}</span>}
                  <span style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Score {contact.lead_score}</span>
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {/* Pane 2: Active Threaded Conversation & Composer */}
      <div className="inbox-pane">
        {activeContact ? (
          <>
            <div className="card-head" style={{ padding: '12px 18px' }}>
              <div>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <strong style={{ fontSize: 15 }}>{activeContact.name}</strong>
                  <span className="badge badge-info">{activeContact.preferred_venue}</span>
                  {activeContact.global_dnd && <span className="badge badge-danger">DND Locked</span>}
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                  {activeContact.email_lower || 'No email'} · {activeContact.phone_e164 || 'No phone'}
                </div>
              </div>
              <button className="btn btn-sm" onClick={() => void toggleDnd()}>
                {activeContact.global_dnd ? 'Unlock DND' : 'Lock DND'}
              </button>
            </div>

            <div style={{ flex: 1, overflowY: 'auto', padding: 18, display: 'flex', flexDirection: 'column', gap: 12, background: 'var(--bg)' }}>
              {(activeThread?.msgs ?? []).length === 0 && (
                <div style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 40 }}>
                  No messages with {activeContact.name} yet. Start a WhatsApp, Email, or SMS conversation below.
                </div>
              )}
              {(activeThread?.msgs ?? []).map((m) => {
                const outbound = m.direction === 'outbound';
                return (
                  <div
                    key={m.id}
                    style={{
                      alignSelf: outbound ? 'flex-end' : 'flex-start',
                      maxWidth: '78%',
                      padding: '10px 14px',
                      borderRadius: 'var(--radius-md)',
                      background: outbound ? 'var(--brand)' : 'var(--surface)',
                      color: outbound ? '#ffffff' : 'var(--ink)',
                      border: outbound ? 'none' : '1px solid var(--border)',
                      boxShadow: 'var(--shadow-sm)',
                    }}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 11, opacity: 0.82, marginBottom: 4 }}>
                      <span>{m.channel.toUpperCase()}</span>
                      <span>·</span>
                      <span>{m.message_type}</span>
                      <span style={{ marginLeft: 'auto' }}>{fmtDateTime(m.created_at)}</span>
                    </div>
                    <div style={{ fontSize: 13.5, whiteSpace: 'pre-wrap' }}>{m.body}</div>
                  </div>
                );
              })}
            </div>

            <form onSubmit={handleSend} style={{ padding: 14, borderTop: '1px solid var(--border)', background: 'var(--surface)', display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
                <div className="seg-toggle">
                  <button
                    type="button"
                    className={`seg-btn ${!isInternalNote ? 'active' : ''}`}
                    onClick={() => setIsInternalNote(false)}
                  >
                    <MessageCircle size={12} style={{ marginRight: 4 }} />
                    Guest reply
                  </button>
                  <button
                    type="button"
                    className={`seg-btn ${isInternalNote ? 'active' : ''}`}
                    onClick={() => setIsInternalNote(true)}
                  >
                    <StickyNote size={12} style={{ marginRight: 4 }} />
                    Internal note
                  </button>
                </div>

                <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  {!isInternalNote && (
                    <select
                      className="select"
                      style={{ width: 150, minHeight: 30, padding: '4px 8px', fontSize: 12 }}
                      value={replyChannel}
                      onChange={(e) => setReplyChannel(e.target.value)}
                    >
                      <option value="whatsapp">WhatsApp</option>
                      <option value="email">Email</option>
                      <option value="sms">SMS</option>
                      <option value="fb">Facebook / IG</option>
                      <option value="gmb">Google Review Reply</option>
                    </select>
                  )}
                  <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => void handleAiAssist('draft_reply')}>
                    <Sparkles size={13} /> {aiDrafting ? 'Working…' : 'AI Draft'}
                  </button>
                  <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => void handleAiAssist('suggest_replies')}>
                    3 Replies
                  </button>
                  <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => void handleAiAssist('internal_note')}>
                    Handoff Note
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setShowSnippets((s) => !s)}>
                    <BookMarked size={13} /> Snippets ({data.inbox_snippets.length})
                  </button>
                </div>
              </div>

              {aiSuggestions.length > 0 && (
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: 8, background: 'var(--brand-soft)', borderRadius: 'var(--radius-sm)' }}>
                  {aiSuggestions.map((sg, idx) => (
                    <button key={idx} type="button" className="btn btn-sm" onClick={() => { setIsInternalNote(false); setDraft(sg); setAiSuggestions([]); }}>
                      {sg.slice(0, 72)}…
                    </button>
                  ))}
                </div>
              )}

              {showSnippets && (
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: 8, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                  {data.inbox_snippets.map((sn) => (
                    <button
                      key={sn.id}
                      type="button"
                      className="btn btn-sm"
                      onClick={() => {
                        setDraft(sn.body);
                        setShowSnippets(false);
                      }}
                    >
                      {sn.title}
                    </button>
                  ))}
                </div>
              )}

              <div style={{ display: 'flex', gap: 8 }}>
                <input
                  className="input"
                  placeholder={
                    isInternalNote
                      ? 'Internal note for your team (never sent to guest)...'
                      : activeContact.global_dnd
                        ? 'DND locked — outbound promotional sends will be blocked by Lean 4 guard...'
                        : `Reply via ${replyChannel.toUpperCase()}...`
                  }
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                />
                <button type="submit" className="btn btn-primary" disabled={sending || !draft.trim()}>
                  <Send size={14} />
                  {isInternalNote ? 'Log note' : 'Send'}
                </button>
              </div>
            </form>
          </>
        ) : (
          <div style={{ padding: 40, textAlign: 'center', color: 'var(--ink-muted)' }}>
            Select a conversation to view messages.
          </div>
        )}
      </div>

      {/* Pane 3: GHL Contact 360° Inspector */}
      <div className="inbox-pane" style={{ padding: 16, gap: 16, overflowY: 'auto' }}>
        {activeContact && (
          <>
            <div>
              <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)', marginBottom: 4 }}>
                Contact 360°
              </div>
              <div style={{ fontSize: 16, fontWeight: 700 }}>{activeContact.name}</div>
              <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
                <span className="badge badge-brand">Score {activeContact.lead_score}/100</span>
                <span className="badge badge-neutral">{activeContact.segment}</span>
                {activeContact.global_dnd ? (
                  <span className="badge badge-danger">DND Locked</span>
                ) : (
                  <span className="badge badge-ok">
                    <CheckCircle2 size={11} /> DSGVO OK
                  </span>
                )}
              </div>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12.5, borderTop: '1px solid var(--border)', paddingTop: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <Mail size={14} style={{ color: 'var(--ink-muted)' }} />
                <span>{activeContact.email_lower || '—'}</span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <Phone size={14} style={{ color: 'var(--ink-muted)' }} />
                <span className="num">{activeContact.phone_e164 || '—'}</span>
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <Tag size={14} style={{ color: 'var(--ink-muted)' }} />
                <span>Source: {activeContact.source_utm || 'Direct'}</span>
              </div>
            </div>

            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
              <div style={{ fontWeight: 700, fontSize: 12.5, marginBottom: 8 }}>
                Active Deals ({contactDeals.length})
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {contactDeals.map((d) => (
                  <div
                    key={d.id}
                    style={{ padding: 8, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', cursor: 'pointer' }}
                    onClick={() => onNavigate('pipeline')}
                  >
                    <div style={{ fontWeight: 600, fontSize: 12.5 }}>{d.title}</div>
                    <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                      <span>{d.stage_name}</span>
                      <strong className="num">{fmtEur(d.monetary_value_minor)}</strong>
                    </div>
                  </div>
                ))}
                {contactDeals.length === 0 && (
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>No deals linked.</div>
                )}
              </div>
            </div>

            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
              <div style={{ fontWeight: 700, fontSize: 12.5, marginBottom: 8 }}>
                Banquet Bookings ({contactBookings.length})
              </div>
              {contactBookings.map((b) => (
                <div
                  key={b.id}
                  style={{ padding: 8, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', marginBottom: 6, cursor: 'pointer' }}
                  onClick={() => onNavigate('banquet')}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600, fontSize: 12.5 }}>
                    <CalendarDays size={13} />
                    {b.room_name}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                    {fmtDateTime(b.occ_from)} · {b.guests}p ({b.state})
                  </div>
                </div>
              ))}
            </div>

            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12, display: 'flex', flexDirection: 'column', gap: 6 }}>
              <button
                className="btn btn-sm"
                onClick={async () => {
                  try {
                    const res = await postJson<{ ok: boolean; result?: { created: boolean; reason: string } }>(
                      '/api/v2/reviews/request',
                      { contact_id: activeContact.id, channel: 'whatsapp', source_doc: `inbox-${activeContact.id}-${Date.now()}` }
                    );
                    onNotify(res.ok ? 'Google Review invite queued!' : `Review blocked: ${res.result?.reason ?? 'denied'}`, !res.ok);
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                <Star size={13} /> Send Google Review Invite
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

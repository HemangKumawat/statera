import { useCallback, useEffect, useMemo, useState } from 'react';
import { Ban, Search } from 'lucide-react';
import type {
  AgentAssistResponse, AppRoute, BootstrapPayload, CalmFilter, CalmMailCounts,
  CalmMailStateRow, CalmMailSummaryResponse, CalmSenderRuleRow, CalmWorkflowFlag, MailBucket,
} from '../types';
import { fmtDateTime, postJson } from '../api';
import { WorkspaceGateStrip } from '../components/WorkspaceGateStrip';
import { CalmMailActions } from './inbox/CalmMailActions';
import { CalmMailBar } from './inbox/CalmMailBar';
import { ContactInspectorPane } from './inbox/ContactInspectorPane';
import { InboxComposerForm } from './inbox/InboxComposerForm';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onNavigate: (route: AppRoute) => void;
}

const CHANNELS = ['all', 'whatsapp', 'email', 'sms', 'fb', 'gmb'] as const;

const EMPTY_COUNTS: CalmMailCounts = {
  screener: 0, imbox: 0, the_feed: 0, paper_trail: 0,
  probable_spam: 0, spam: 0, reply_later: 0, set_aside: 0, bubble_up: 0,
};

export function InboxView({ data, onRefresh, onNotify, onNavigate }: Props) {
  const [calmFilter, setCalmFilter] = useState<CalmFilter>('all');
  const [focusMode, setFocusMode] = useState(false);
  const [channelFilter, setChannelFilter] = useState<string>('all');
  const [search, setSearch] = useState('');
  const [selectedContactId, setSelectedContactId] = useState<number>(
    () => data.inbox_messages[0]?.contact_id ?? data.contacts[0]?.id ?? 0
  );
  const [replyChannel, setReplyChannel] = useState('email');
  const [isInternalNote, setIsInternalNote] = useState(false);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [calmBusy, setCalmBusy] = useState(false);
  const [aiDrafting, setAiDrafting] = useState(false);
  const [aiSuggestions, setAiSuggestions] = useState<string[]>([]);
  const [showSnippets, setShowSnippets] = useState(false);
  const [syncingMail, setSyncingMail] = useState(false);
  const [counts, setCounts] = useState<CalmMailCounts>(EMPTY_COUNTS);
  const [calmStates, setCalmStates] = useState<CalmMailStateRow[]>([]);
  const [senderRules, setSenderRules] = useState<CalmSenderRuleRow[]>([]);

  const loadCalmSummary = useCallback(async () => {
    try {
      const res = await fetch('/api/v3/calm-mail/summary', { credentials: 'same-origin' });
      if (!res.ok) return;
      const body = (await res.json()) as CalmMailSummaryResponse;
      if (body.ok) {
        setCounts(body.counts);
        setCalmStates(body.states);
        setSenderRules(body.sender_rules);
      }
    } catch {
      // Surface next poll/SSE tick without breaking thread view
    }
  }, []);

  // Re-fetch Calm Mail state whenever bootstrap refreshes (including live SSE from other machines).
  useEffect(() => {
    void loadCalmSummary();
  }, [data.inbox_messages, loadCalmSummary]);

  const stateByMsgId = useMemo(() => {
    const map = new Map<number, CalmMailStateRow>();
    for (const s of calmStates) map.set(s.message_id, s);
    return map;
  }, [calmStates]);

  const ruleBySender = useMemo(() => {
    const map = new Map<string, CalmSenderRuleRow>();
    for (const r of senderRules) map.set(r.sender_key, r);
    return map;
  }, [senderRules]);

  const effectiveFilter: CalmFilter = focusMode ? 'reply_later' : calmFilter;

  const threads = useMemo(() => {
    const map = new Map<number, typeof data.inbox_messages>();
    for (const c of data.contacts) map.set(c.id, []);
    for (const m of data.inbox_messages) {
      const list = map.get(m.contact_id) ?? [];
      list.push(m);
      map.set(m.contact_id, list);
    }
    return data.contacts
      .map((contact) => {
        const msgs = (map.get(contact.id) ?? []).slice().sort((a, b) => a.id - b.id);
        const last = msgs[msgs.length - 1];
        const senderKey = (contact.email_lower || `contact#${contact.id}`).toLowerCase();
        const latestState = last ? stateByMsgId.get(last.id) : undefined;
        const bucket: MailBucket = latestState?.bucket ?? 'screener';
        const flag: CalmWorkflowFlag = latestState?.workflow_flag ?? 'none';
        return { contact, msgs, last, senderKey, bucket, flag };
      })
      .filter((t) => {
        if (effectiveFilter !== 'all') {
          if (effectiveFilter === 'reply_later') {
            if (!t.msgs.some((m) => stateByMsgId.get(m.id)?.workflow_flag === 'reply_later')) return false;
          } else if (effectiveFilter === 'set_aside') {
            if (!t.msgs.some((m) => stateByMsgId.get(m.id)?.workflow_flag === 'set_aside')) return false;
          } else if (effectiveFilter === 'bubble_up') {
            if (!t.msgs.some((m) => stateByMsgId.get(m.id)?.workflow_flag === 'bubble_up')) return false;
          } else if (t.msgs.length === 0 || !t.msgs.some((m) => (stateByMsgId.get(m.id)?.bucket ?? 'screener') === effectiveFilter)) {
            return false;
          }
        }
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
  }, [data.contacts, data.inbox_messages, stateByMsgId, effectiveFilter, channelFilter, search]);

  const activeThread = threads.find((t) => t.contact.id === selectedContactId) ?? threads[0];
  const activeContact = activeThread?.contact;
  const activeSenderKey = activeThread?.senderKey ?? '';
  const activeBucket: MailBucket = activeThread?.bucket ?? 'screener';
  const activeFlag: CalmWorkflowFlag = activeThread?.flag ?? 'none';
  const activeRule = ruleBySender.get(activeSenderKey);
  const isHumanBlocked = activeRule?.rule === 'human_blocked_spam' || activeBucket === 'spam';
  const contactDeals = data.opportunities.filter((o) => o.contact_id === activeContact?.id);
  const contactBookings = data.banquet_bookings.filter((b) => b.contact_id === activeContact?.id);

  const handleScreen = async (bucket: 'imbox' | 'the_feed' | 'paper_trail') => {
    if (!activeSenderKey) return;
    setCalmBusy(true);
    try {
      await postJson('/api/v3/calm-mail/screen', { sender_key: activeSenderKey, bucket });
      onNotify(`Screened ${activeSenderKey} -> ${bucket.replace('_', ' ')}`);
      await Promise.all([loadCalmSummary(), onRefresh()]);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCalmBusy(false);
    }
  };

  const handleToggleBlock = async (block: boolean) => {
    if (!activeSenderKey) return;
    setCalmBusy(true);
    try {
      await postJson('/api/v3/calm-mail/block', {
        sender_key: activeSenderKey,
        blocked: block,
        unblock_bucket: 'imbox',
      });
      onNotify(
        block
          ? `Blocked ${activeSenderKey}: existing & future incoming moved to searchable Spam`
          : `Unblocked ${activeSenderKey} back to Imbox`
      );
      await Promise.all([loadCalmSummary(), onRefresh()]);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCalmBusy(false);
    }
  };

  const handleWorkflow = async (flag: CalmWorkflowFlag) => {
    const mid = activeThread?.last?.id;
    if (!mid) return;
    setCalmBusy(true);
    try {
      await postJson('/api/v3/calm-mail/workflow', { message_id: mid, flag });
      onNotify(flag === 'none' ? 'Cleared calm stack flag' : `Marked ${flag.replace('_', ' ')}`);
      await loadCalmSummary();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCalmBusy(false);
    }
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeContact || !draft.trim()) return;
    setSending(true);
    try {
      const res = await postJson<{ ok: boolean; safe_draft?: boolean; result?: { sent: boolean; reason: string } }>(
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
        const isSafeDraft = !isInternalNote && (res.safe_draft || (replyChannel === 'email' && data.transports?.send_mode !== 'live_send'));
        setDraft('');
        onNotify(isInternalNote ? 'Internal note logged to Chatter' : isSafeDraft ? 'Saved email draft locally (Safe Draft mode)' : `Sent via ${replyChannel.toUpperCase()}`);
        await Promise.all([onRefresh(), loadCalmSummary()]);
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

  const canManageMail = data.session?.role === 'owner' && (data.session?.allowed_venues?.length ?? 0) === 0;
  const openMailSetup = () => window.dispatchEvent(new Event('statera:open-mail-setup'));

  const handleSyncMail = async () => {
    setSyncingMail(true);
    try {
      const res = await postJson<{ imported?: number; attachments_archived?: number }>(
        '/api/v3/transports/imap/sync',
        {}
      );
      onNotify(`Synced ${res.imported ?? 0} emails & ${res.attachments_archived ?? 0} attachments`);
      await Promise.all([onRefresh(), loadCalmSummary()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSyncingMail(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
      <CalmMailBar
        activeFilter={effectiveFilter}
        counts={counts}
        focusMode={focusMode}
        transports={data.transports}
        canManageMail={canManageMail}
        syncingMail={syncingMail}
        onSelectFilter={(f) => {
          setFocusMode(false);
          setCalmFilter(f);
        }}
        onToggleFocusMode={() => setFocusMode((v) => !v)}
        onSyncMail={() => void handleSyncMail()}
        onOpenMailSetup={openMailSetup}
      />

      <WorkspaceGateStrip data={data} mode="inbox" />

      <div className="inbox-grid" style={{ flex: 1, minHeight: 0 }}>
        {/* Pane 1: Thread List & Channel Filters */}
        <div className="inbox-pane">
          <div style={{ padding: 12, borderBottom: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ position: 'relative' }}>
              <Search size={14} style={{ position: 'absolute', left: 10, top: 11, color: 'var(--ink-muted)' }} />
              <input
                className="input"
                aria-label="Search messages, guests, or spam"
                style={{ paddingLeft: 32 }}
                placeholder="Search messages, guests, spam…"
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
                  style={{ minHeight: 26, padding: '2px 7px', fontSize: 11 }}
                  onClick={() => setChannelFilter(ch)}
                >
                  {ch === 'all' ? 'All' : ch === 'whatsapp' ? 'WA' : ch === 'gmb' ? 'GBP' : ch.toUpperCase()}
                </button>
              ))}
            </div>
          </div>

          <div style={{ flex: 1, overflowY: 'auto' }}>
            {threads.map(({ contact, msgs, last, bucket }) => {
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
                  <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                    {last && <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{last.channel.toUpperCase()}</span>}
                    <span className="badge badge-info" style={{ fontSize: 10 }}>{bucket.replace('_', ' ')}</span>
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

        {/* Pane 2: Active Threaded Conversation, Calm Triage & Composer */}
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
                <button
                  className="btn btn-sm"
                  onClick={() => void toggleDnd()}
                  title="Do-Not-Disturb prevents accidental outbound emails, SMS, or WhatsApp messages to this contact"
                >
                  {activeContact.global_dnd ? 'Unlock DND' : 'Pause Outreach (DND)'}
                </button>
              </div>

              <CalmMailActions
                senderKey={activeSenderKey}
                currentBucket={activeBucket}
                currentFlag={activeFlag}
                isHumanBlocked={isHumanBlocked}
                latestMessageId={activeThread?.last?.id ?? null}
                busy={calmBusy}
                onScreen={(b) => void handleScreen(b)}
                onToggleBlock={(blk) => void handleToggleBlock(blk)}
                onWorkflow={(wf) => void handleWorkflow(wf)}
              />

              <div style={{ flex: 1, overflowY: 'auto', padding: 18, display: 'flex', flexDirection: 'column', gap: 12, background: 'var(--bg)' }}>
                {(activeThread?.msgs ?? []).length === 0 && (
                  <div style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 40 }}>
                    No messages with {activeContact.name} yet.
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
                        background: outbound ? 'var(--brand-fill)' : 'var(--surface)',
                        color: outbound ? '#fdfcfa' : 'var(--ink)',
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

              <InboxComposerForm
                replyChannel={replyChannel}
                isInternalNote={isInternalNote}
                draft={draft}
                sending={sending}
                aiDrafting={aiDrafting}
                aiSuggestions={aiSuggestions}
                showSnippets={showSnippets}
                snippets={data.inbox_snippets}
                transports={data.transports}
                contactName={activeContact.name}
                contactEmail={activeContact.email_lower}
                contactDnd={activeContact.global_dnd}
                onChannelChange={setReplyChannel}
                onInternalNoteChange={setIsInternalNote}
                onDraftChange={setDraft}
                onSubmit={handleSend}
                onAiAssist={(m) => void handleAiAssist(m)}
                onPickSuggestion={(sg) => {
                  setIsInternalNote(false);
                  setDraft(sg);
                  setAiSuggestions([]);
                }}
                onToggleSnippets={() => setShowSnippets((s) => !s)}
                onPickSnippet={(body) => {
                  setDraft(body);
                  setShowSnippets(false);
                }}
              />
            </>
          ) : (
            <div style={{ padding: 40, textAlign: 'center', color: 'var(--ink-muted)' }}>
              Select a conversation to view messages.
            </div>
          )}
        </div>

        <ContactInspectorPane
          contact={activeContact}
          deals={contactDeals}
          bookings={contactBookings}
          onNavigate={onNavigate}
          onNotify={onNotify}
        />
      </div>
    </div>
  );
}

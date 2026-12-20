import { useCallback, useEffect, useMemo, useState } from 'react';
import type {
  AgentAssistResponse, AppRoute, BootstrapPayload, CalmFilter, CalmMailCounts,
  CalmMailStateRow, CalmMailSummaryResponse, CalmSenderRuleRow, CalmWorkflowFlag,
  InboxMessage, MailBucket,
} from '../types';
import { postJson } from '../api';
import { WorkspaceGateStrip } from '../components/WorkspaceGateStrip';
import { CalmMailActions } from './inbox/CalmMailActions';
import { CalmMailBar } from './inbox/CalmMailBar';
import { ContactInspectorPane } from './inbox/ContactInspectorPane';
import { EmailMessageCard } from './inbox/EmailMessageCard';
import { InboxComposerForm } from './inbox/InboxComposerForm';
import { InboxThreadList, buildInboxThreads, messageSubject } from './inbox/InboxThreadList';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onNavigate: (route: AppRoute) => void;
}

const EMPTY_COUNTS: CalmMailCounts = {
  screener: 0, imbox: 0, the_feed: 0, paper_trail: 0,
  probable_spam: 0, spam: 0, reply_later: 0, set_aside: 0, bubble_up: 0,
};

export function InboxView({ data, onRefresh, onNotify, onNavigate }: Props) {
  const [calmFilter, setCalmFilter] = useState<CalmFilter>('all');
  const [focusMode, setFocusMode] = useState(false);
  const [channelFilter, setChannelFilter] = useState<string>('all');
  const [search, setSearch] = useState('');
  const [selectedThreadKey, setSelectedThreadKey] = useState<string>('');
  const [replyChannel, setReplyChannel] = useState('email');
  const [isInternalNote, setIsInternalNote] = useState(false);
  const [draft, setDraft] = useState('');
  const [composeSubject, setComposeSubject] = useState('');
  const [composeCc, setComposeCc] = useState('');
  const [composeToOverride, setComposeToOverride] = useState('');
  const [composeInReplyTo, setComposeInReplyTo] = useState('');
  const [composeMode, setComposeMode] = useState<'reply' | 'reply_all' | 'forward'>('reply');
  const [focusSignal, setFocusSignal] = useState(0);
  const [sending, setSending] = useState(false);
  const [calmBusy, setCalmBusy] = useState(false);
  const [aiDrafting, setAiDrafting] = useState(false);
  const [aiSuggestions, setAiSuggestions] = useState<string[]>([]);
  const [showSnippets, setShowSnippets] = useState(false);
  const [syncingMail, setSyncingMail] = useState(false);
  const [counts, setCounts] = useState<CalmMailCounts>(EMPTY_COUNTS);
  const [calmStates, setCalmStates] = useState<CalmMailStateRow[]>([]);
  const [senderRules, setSenderRules] = useState<CalmSenderRuleRow[]>([]);
  const [imageAllowedSenders, setImageAllowedSenders] = useState<string[]>([]);

  const loadCalmSummary = useCallback(async () => {
    try {
      const res = await fetch('/api/v3/calm-mail/summary', { credentials: 'same-origin' });
      if (!res.ok) return;
      const body = (await res.json()) as CalmMailSummaryResponse;
      if (body.ok) {
        setCounts(body.counts);
        setCalmStates(body.states);
        setSenderRules(body.sender_rules);
        setImageAllowedSenders(body.image_allowed_senders ?? []);
      }
    } catch {
      // Surface next poll/SSE tick without breaking thread view
    }
  }, []);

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

  const imageAllowedSet = useMemo(
    () => new Set(imageAllowedSenders.map((s) => s.toLowerCase())),
    [imageAllowedSenders]
  );

  const effectiveFilter: CalmFilter = focusMode ? 'reply_later' : calmFilter;

  const threads = useMemo(
    () => buildInboxThreads(data.contacts, data.inbox_messages, stateByMsgId, effectiveFilter, channelFilter, search),
    [data.contacts, data.inbox_messages, stateByMsgId, effectiveFilter, channelFilter, search],
  );

  const activeThread = threads.find((t) => t.key === selectedThreadKey) ?? threads[0];
  const activeContact = activeThread?.contact;
  const activeSenderKey = activeThread?.senderKey ?? '';
  const activeBucket: MailBucket = activeThread?.bucket ?? 'screener';
  const activeFlag: CalmWorkflowFlag = activeThread?.flag ?? 'none';
  const activeRule = ruleBySender.get(activeSenderKey);
  const isHumanBlocked = activeRule?.rule === 'human_blocked_spam' || activeBucket === 'spam';
  const contactDeals = data.opportunities.filter((o) => o.contact_id === activeContact?.id);
  const contactBookings = data.banquet_bookings.filter((b) => b.contact_id === activeContact?.id);

  // Keep composer subject synchronized with active email thread when switching threads.
  useEffect(() => {
    if (!activeThread) return;
    setComposeMode('reply');
    setComposeToOverride('');
    setComposeCc('');
    setComposeInReplyTo(activeThread.last?.external_ref?.replace(/^msg:/, '') ?? '');
    if (activeThread.subject) {
      const clean = activeThread.subject.trim();
      setComposeSubject(/^re:/i.test(clean) ? clean : `Re: ${clean}`);
    } else {
      setComposeSubject('');
    }
    if (activeThread.last?.channel) {
      setReplyChannel(activeThread.last.channel);
    }
  }, [activeThread?.key]);

  const handleCardReply = (m: InboxMessage, mode: 'reply' | 'reply_all' | 'forward') => {
    const subj = messageSubject(m);
    setIsInternalNote(false);
    setReplyChannel('email');
    setComposeMode(mode);
    setComposeInReplyTo(m.external_ref?.replace(/^msg:/, '') ?? '');
    if (mode === 'forward') {
      setComposeSubject(subj ? (/^fwd:/i.test(subj) ? subj : `Fwd: ${subj}`) : 'Fwd: Email');
      setComposeCc('');
      setDraft(`\n\n---------- Forwarded message ----------\nFrom: ${activeContact?.name ?? ''} <${activeContact?.email_lower ?? ''}>\nSubject: ${subj}\n\n${m.body}`);
    } else {
      setComposeSubject(subj ? (/^re:/i.test(subj) ? subj : `Re: ${subj}`) : '');
      setComposeToOverride('');
      setComposeCc(mode === 'reply_all' ? (m.cc_addresses ?? '') : '');
    }
    setFocusSignal((n) => n + 1);
  };

  const handleAllowSenderImages = async (senderKey: string) => {
    try {
      await postJson('/api/v3/calm-mail/image-pref', { sender_key: senderKey, allow_remote_images: true });
      setImageAllowedSenders((prev) => Array.from(new Set([...prev, senderKey.toLowerCase()])));
      onNotify(`Always loading privacy-proxied images from ${senderKey}`);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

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
          subject: composeSubject.trim(),
          cc: composeCc.trim(),
          to_override: composeMode === 'forward' ? composeToOverride.trim() : '',
          in_reply_to: composeInReplyTo.trim(),
          thread_key: activeThread?.last?.thread_key ?? '',
        }
      );
      if (!isInternalNote && res.result && !res.result.sent) {
        onNotify(`Blocked by Lean 4 DND/DSGVO guard: ${res.result.reason}`, true);
      } else {
        const isSafeDraft = !isInternalNote && (res.safe_draft || (replyChannel === 'email' && data.transports?.send_mode !== 'live_send'));
        setDraft('');
        setComposeMode('reply');
        setComposeToOverride('');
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

      <div className="inbox-grid">
        <InboxThreadList
          threads={threads}
          activeKey={activeThread?.key ?? ''}
          channelFilter={channelFilter}
          search={search}
          onChannelChange={setChannelFilter}
          onSearchChange={setSearch}
          onSelectThread={setSelectedThreadKey}
        />

        {/* Pane 2: Active Threaded Conversation, Calm Triage & Sticky Composer */}
        <div className="inbox-pane">
          {activeContact ? (
            <>
              <div className="card-head" style={{ padding: '10px 16px', flexShrink: 0 }}>
                <div style={{ minWidth: 0 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <strong style={{ fontSize: 15 }}>{activeContact.name}</strong>
                    {activeThread?.subject && (
                      <span style={{ fontSize: 13, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {activeThread.subject}
                      </span>
                    )}
                    <span className="badge badge-info">{activeContact.preferred_venue}</span>
                    {activeContact.global_dnd && <span className="badge badge-danger">DND Locked</span>}
                  </div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                    {activeContact.email_lower || 'No email'} · {activeContact.phone_e164 || 'No phone'}
                  </div>
                </div>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => void toggleDnd()}
                  title="Do-Not-Disturb prevents accidental outbound emails, SMS, or WhatsApp messages to this contact"
                >
                  {activeContact.global_dnd ? 'Unlock DND' : 'Pause Outreach (DND)'}
                </button>
              </div>

              <div style={{ flexShrink: 0 }}>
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
              </div>

              <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: 16, display: 'flex', flexDirection: 'column', gap: 12, background: 'var(--bg)' }}>
                {(activeThread?.msgs ?? []).length === 0 && (
                  <div style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 40 }}>
                    No messages with {activeContact.name} yet.
                  </div>
                )}
                {(activeThread?.msgs ?? []).map((m) => (
                  <EmailMessageCard
                    key={m.id}
                    message={m}
                    senderName={activeContact.name}
                    senderEmail={activeContact.email_lower}
                    senderKey={activeSenderKey}
                    bucket={activeBucket}
                    senderImagesAllowed={imageAllowedSet.has(activeSenderKey)}
                    onReply={handleCardReply}
                    onAllowSenderImages={(sk) => void handleAllowSenderImages(sk)}
                  />
                ))}
              </div>

              <InboxComposerForm
                replyChannel={replyChannel}
                isInternalNote={isInternalNote}
                draft={draft}
                subject={composeSubject}
                cc={composeCc}
                toOverride={composeToOverride}
                composeMode={composeMode}
                focusSignal={focusSignal}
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
                onSubjectChange={setComposeSubject}
                onCcChange={setComposeCc}
                onToOverrideChange={setComposeToOverride}
                onResetComposeMode={() => {
                  setComposeMode('reply');
                  setComposeToOverride('');
                }}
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

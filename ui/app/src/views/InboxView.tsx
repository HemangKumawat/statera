import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { PanelRight } from 'lucide-react';
import type {
  AgentAssistResponse, AppRoute, BootstrapPayload, CalmFilter, CalmMailCounts,
  CalmMailStateRow, CalmMailSummaryResponse, CalmSenderRuleRow, CalmWorkflowFlag,
  InboxMessage, MailBucket,
} from '../types';
import { getJson, postJson } from '../api';
import { WorkspaceGateStrip } from '../components/WorkspaceGateStrip';
import { CalmMailActions } from './inbox/CalmMailActions';
import { CalmMailBar } from './inbox/CalmMailBar';
import { ContactInspectorPane } from './inbox/ContactInspectorPane';
import { EmailMessageCard } from './inbox/EmailMessageCard';
import { InboxComposerForm } from './inbox/InboxComposerForm';
import { InboxThreadList, buildInboxThreads, messageSubject } from './inbox/InboxThreadList';
import {
  applyCardReplyDraft, applyChannelChangeDraft, defaultThreadDraft, extractRfcMessageId,
  mergeSnippetIntoDraft, resetComposeModeDraft, useInboxDrafts, useInboxShortcuts,
  type ComposeMode, type FocusRequest,
} from './inbox/inboxDrafts';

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
  const companyId = data.company.id;
  const userScope = data.session?.user_email || '';
  const [calmFilter, setCalmFilter] = useState<CalmFilter>('all');
  const [focusMode, setFocusMode] = useState(false);
  const [channelFilter, setChannelFilter] = useState<string>('all');
  const [search, setSearch] = useState('');
  const [selectedThreadKey, setSelectedThreadKey] = useState<string>('');
  const [focusRequest, setFocusRequest] = useState<FocusRequest>({ seq: 0, target: 'body' });
  const [sending, setSending] = useState(false);
  const [calmBusy, setCalmBusy] = useState(false);
  const [aiDrafting, setAiDrafting] = useState(false);
  const [aiSuggestions, setAiSuggestions] = useState<string[]>([]);
  const [showSnippets, setShowSnippets] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [syncingMail, setSyncingMail] = useState(false);
  const [counts, setCounts] = useState<CalmMailCounts>(EMPTY_COUNTS);
  const [calmStates, setCalmStates] = useState<CalmMailStateRow[]>([]);
  const [senderRules, setSenderRules] = useState<CalmSenderRuleRow[]>([]);
  const [imageAllowedSenders, setImageAllowedSenders] = useState<string[]>([]);

  const messagesPaneRef = useRef<HTMLDivElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const activeKeyRef = useRef<string>('');
  const calmReqIdRef = useRef(0);

  useEffect(() => {
    setSelectedThreadKey('');
    setSearch('');
    setAiSuggestions([]);
    setShowSnippets(false);
    setCounts(EMPTY_COUNTS);
    setCalmStates([]);
    setSenderRules([]);
    setImageAllowedSenders([]);
  }, [companyId]);

  const loadCalmSummary = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++calmReqIdRef.current;
    try {
      const body = await getJson<CalmMailSummaryResponse>('/api/v3/calm-mail/summary', { signal });
      if (signal?.aborted || reqId !== calmReqIdRef.current) return;
      if (body.ok) {
        setCounts(body.counts);
        setCalmStates(body.states);
        setSenderRules(body.sender_rules);
        setImageAllowedSenders(body.image_allowed_senders ?? []);
      }
    } catch {
      // Aborted or transient error; refreshed on next SSE tick without breaking thread view
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    void loadCalmSummary(ac.signal);
    return () => ac.abort();
  }, [data.inbox_messages, companyId, loadCalmSummary]);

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
    () => buildInboxThreads(data.contacts, data.inbox_messages, stateByMsgId, ruleBySender, effectiveFilter, channelFilter, search),
    [data.contacts, data.inbox_messages, stateByMsgId, ruleBySender, effectiveFilter, channelFilter, search],
  );

  useEffect(() => {
    if (threads.length === 0) return;
    if (!selectedThreadKey || !threads.some((t) => t.key === selectedThreadKey)) {
      setSelectedThreadKey(threads[0].key);
    }
  }, [threads, selectedThreadKey]);

  const activeThread = threads.find((t) => t.key === selectedThreadKey) ?? threads[0];
  const activeKey = activeThread?.key ?? '';
  activeKeyRef.current = activeKey;

  const { currentDraft, draftKeys, dirtyKeys, updateDraftFor, clearDraftFor } = useInboxDrafts(userScope, companyId, activeThread);
  const focusBody = useCallback(() => setFocusRequest((r) => ({ seq: r.seq + 1, target: 'body' })), []);
  const focusTo = useCallback(() => setFocusRequest((r) => ({ seq: r.seq + 1, target: 'to' })), []);
  useInboxShortcuts(threads, activeKey, searchInputRef, setSelectedThreadKey, focusBody);

  const activeContact = activeThread?.contact;
  const activeSenderKey = activeThread?.senderKey ?? '';
  const activeBucket: MailBucket = activeThread?.bucket ?? 'screener';
  const activeFlag: CalmWorkflowFlag = activeThread?.flag ?? 'none';
  const activeRule = ruleBySender.get(activeSenderKey);
  const isHumanBlocked = activeRule?.rule === 'human_blocked_spam' || activeBucket === 'spam';
  const contactDeals = data.opportunities.filter((o) => o.contact_id === activeContact?.id);
  const contactBookings = data.banquet_bookings.filter((b) => b.contact_id === activeContact?.id);

  useEffect(() => {
    setAiSuggestions([]);
    setShowSnippets(false);
  }, [activeKey]);

  const activeMsgCount = activeThread?.msgs.length ?? 0;
  useEffect(() => {
    const pane = messagesPaneRef.current;
    if (pane) pane.scrollTop = pane.scrollHeight;
  }, [activeKey, activeMsgCount]);

  const handleCardReply = (m: InboxMessage, mode: ComposeMode) => {
    if (!activeKey) return;
    const subj = messageSubject(m);
    const cardInReplyTo = mode === 'forward' ? '' : extractRfcMessageId(m.external_ref);
    const fromLine = m.direction === 'outbound'
      ? (data.transports?.email_address || 'You')
      : `${activeContact?.name ?? ''} <${activeContact?.email_lower ?? ''}>`;
    const defaults = defaultThreadDraft(activeThread);
    updateDraftFor(activeKey, (prev) =>
      applyCardReplyDraft(prev, defaults, mode, subj, cardInReplyTo, m.cc_addresses ?? '', fromLine, m.body)
    );
    if (mode === 'forward') focusTo();
    else focusBody();
  };

  const handleResetComposeMode = () => {
    if (!activeKey) return;
    const defaults = defaultThreadDraft(activeThread);
    updateDraftFor(activeKey, (prev) => resetComposeModeDraft(prev, defaults));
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
      onNotify(`Screened ${activeSenderKey} -> ${bucket === 'imbox' ? 'Inbox' : bucket.replace('_', ' ')}`);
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
          : `Unblocked ${activeSenderKey} back to Inbox`
      );
      await Promise.all([loadCalmSummary(), onRefresh()]);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCalmBusy(false);
    }
  };

  const handleWorkflow = async (flag: CalmWorkflowFlag) => {
    if (!activeThread) return;
    const clearIds = flag === 'none'
      ? (activeThread.flaggedMsgIds.length > 0 ? activeThread.flaggedMsgIds : (activeThread.workflowMsgId ? [activeThread.workflowMsgId] : []))
      : activeThread.flaggedMsgIds.filter((id) => id !== activeThread.workflowMsgId);
    const setId = flag !== 'none' ? activeThread.workflowMsgId : null;
    if (clearIds.length === 0 && !setId) return;
    setCalmBusy(true);
    try {
      const ops: Promise<unknown>[] = clearIds.map((mid) => postJson('/api/v3/calm-mail/workflow', { message_id: mid, flag: 'none' }));
      if (setId) ops.push(postJson('/api/v3/calm-mail/workflow', { message_id: setId, flag }));
      await Promise.all(ops);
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
    if (!activeContact || !activeKey || !currentDraft.body.trim()) return;
    const sentThreadKey = activeKey;
    const snap = currentDraft;
    setSending(true);
    try {
      const res = await postJson<{ ok: boolean; safe_draft?: boolean }>('/api/v2/inbox/reply', {
        contact_id: activeContact.id,
        channel: snap.channel,
        body: snap.body.trim(),
        internal_note: snap.isInternalNote,
        subject: snap.subject.trim(),
        cc: snap.cc.trim(),
        to_override: snap.mode === 'forward' && snap.channel === 'email' ? snap.toOverride.trim() : '',
        in_reply_to: snap.mode === 'forward' ? '' : snap.inReplyTo.trim(),
        thread_key: activeThread?.threadKey || activeThread?.last?.thread_key || '',
      });
      const isSafeDraft = !snap.isInternalNote && Boolean(res.safe_draft);
      clearDraftFor(sentThreadKey);
      onNotify(snap.isInternalNote ? 'Internal note logged to Chatter' : isSafeDraft ? 'Saved email draft locally (Safe Draft mode)' : `Sent via ${snap.channel.toUpperCase()}`);
      await Promise.all([onRefresh(), loadCalmSummary()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSending(false);
    }
  };

  const handleAiAssist = async (mode: 'draft_reply' | 'suggest_replies' | 'internal_note') => {
    if (!activeContact || !activeKey) return;
    const startedKey = activeKey;
    const startedThread = activeThread;
    setAiDrafting(true);
    try {
      const lastMsg = startedThread?.msgs[startedThread.msgs.length - 1]?.body ?? '';
      const res = await postJson<AgentAssistResponse>('/api/v3/support/assist', {
        mode,
        contact_name: activeContact.name,
        latest_message: lastMsg,
        channel: currentDraft.channel,
      });
      if (mode === 'internal_note') {
        updateDraftFor(startedKey, (prev) => ({ ...prev, isInternalNote: true, body: res.assist.draft }), startedThread);
      } else if (mode === 'suggest_replies') {
        if (activeKeyRef.current === startedKey) setAiSuggestions(res.assist.suggestions ?? []);
      } else {
        updateDraftFor(startedKey, (prev) => ({ ...prev, body: res.assist.draft }), startedThread);
        if (activeKeyRef.current === startedKey) setAiSuggestions(res.assist.suggestions ?? []);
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
      await postJson(`/api/v2/contacts/${activeContact.id}/meta`, { global_dnd: !activeContact.global_dnd });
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
      const res = await postJson<{ imported?: number; attachments_archived?: number }>('/api/v3/transports/imap/sync', {});
      onNotify(`Synced ${res.imported ?? 0} emails & ${res.attachments_archived ?? 0} attachments`);
      await Promise.all([onRefresh(), loadCalmSummary()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSyncingMail(false);
    }
  };

  return (
    <div className="inbox-shell">
      <CalmMailBar
        activeFilter={effectiveFilter}
        counts={counts}
        focusMode={focusMode}
        transports={data.transports}
        canManageMail={canManageMail}
        syncingMail={syncingMail}
        onSelectFilter={(f) => { setFocusMode(false); setCalmFilter(f); }}
        onToggleFocusMode={() => setFocusMode((v) => !v)}
        onSyncMail={() => void handleSyncMail()}
        onOpenMailSetup={openMailSetup}
      />

      <WorkspaceGateStrip data={data} mode="inbox" />

      <div className={`inbox-grid ${inspectorOpen ? 'inspector-open' : ''}`}>
        <InboxThreadList
          threads={threads}
          activeKey={activeKey}
          draftKeys={draftKeys}
          channelFilter={channelFilter}
          search={search}
          searchInputRef={searchInputRef}
          onChannelChange={setChannelFilter}
          onSearchChange={setSearch}
          onSelectThread={setSelectedThreadKey}
        />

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
                    {activeContact.preferred_venue && (
                      <span className="badge badge-info">{activeContact.preferred_venue}</span>
                    )}
                    {activeContact.global_dnd && <span className="badge badge-danger">DND Locked</span>}
                  </div>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                    {activeContact.email_lower || 'No email'} · {activeContact.phone_e164 || 'No phone'}
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 6, flexShrink: 0, alignItems: 'center' }}>
                  <button
                    type="button"
                    className={`btn btn-sm inbox-inspector-toggle ${inspectorOpen ? 'btn-primary' : ''}`}
                    aria-expanded={inspectorOpen}
                    onClick={() => setInspectorOpen((v) => !v)}
                    data-testid="inbox-inspector-toggle"
                  >
                    <PanelRight size={13} /> {inspectorOpen ? 'Hide Contact' : 'Contact 360°'}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => void toggleDnd()}
                    title="Do-Not-Disturb prevents accidental outbound emails, SMS, or WhatsApp messages to this contact"
                  >
                    {activeContact.global_dnd ? 'Unlock DND' : 'Pause Outreach (DND)'}
                  </button>
                </div>
              </div>

              <div style={{ flexShrink: 0 }}>
                <CalmMailActions
                  senderKey={activeSenderKey}
                  currentBucket={activeBucket}
                  currentFlag={activeFlag}
                  isHumanBlocked={isHumanBlocked}
                  latestMessageId={activeThread?.workflowMsgId ?? null}
                  busy={calmBusy}
                  onScreen={(b) => void handleScreen(b)}
                  onToggleBlock={(blk) => void handleToggleBlock(blk)}
                  onWorkflow={(wf) => void handleWorkflow(wf)}
                />
              </div>

              <div
                ref={messagesPaneRef}
                style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: 16, display: 'flex', flexDirection: 'column', gap: 12, background: 'var(--bg)' }}
              >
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
                replyChannel={currentDraft.channel}
                isInternalNote={currentDraft.isInternalNote}
                draft={currentDraft.body}
                subject={currentDraft.subject}
                cc={currentDraft.cc}
                toOverride={currentDraft.toOverride}
                composeMode={currentDraft.mode}
                focusRequest={focusRequest}
                hasSavedDraft={dirtyKeys.has(activeKey)}
                sending={sending}
                aiDrafting={aiDrafting}
                aiSuggestions={aiSuggestions}
                showSnippets={showSnippets}
                snippets={data.inbox_snippets}
                transports={data.transports}
                contactName={activeContact.name}
                contactEmail={activeContact.email_lower}
                contactDnd={activeContact.global_dnd}
                onChannelChange={(ch) => {
                  const defaults = defaultThreadDraft(activeThread);
                  updateDraftFor(activeKey, (p) => applyChannelChangeDraft(p, defaults, ch));
                }}
                onInternalNoteChange={(internal) => updateDraftFor(activeKey, (p) => ({ ...p, isInternalNote: internal }))}
                onDraftChange={(text) => updateDraftFor(activeKey, (p) => ({ ...p, body: text }))}
                onSubjectChange={(s) => updateDraftFor(activeKey, (p) => ({ ...p, subject: s }))}
                onCcChange={(c) => updateDraftFor(activeKey, (p) => ({ ...p, cc: c }))}
                onToOverrideChange={(to) => updateDraftFor(activeKey, (p) => ({ ...p, toOverride: to }))}
                onResetComposeMode={handleResetComposeMode}
                onDiscardDraft={() => { clearDraftFor(activeKey); onNotify('Draft discarded for this thread'); }}
                onSubmit={handleSend}
                onAiAssist={(m) => void handleAiAssist(m)}
                onPickSuggestion={(sg) => { updateDraftFor(activeKey, (p) => ({ ...p, isInternalNote: false, body: sg })); setAiSuggestions([]); }}
                onToggleSnippets={() => setShowSnippets((s) => !s)}
                onPickSnippet={(body) => { updateDraftFor(activeKey, (p) => ({ ...p, body: mergeSnippetIntoDraft(p.body, body) })); setShowSnippets(false); }}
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
          banquetEnabled={Boolean(data.modules?.allowed_routes?.includes('banquet'))}
          marketingEnabled={Boolean(data.modules?.allowed_routes?.includes('marketing'))}
          onNavigate={onNavigate}
          onNotify={onNotify}
        />
      </div>
    </div>
  );
}

import { useEffect, useRef } from 'react';
import { BookMarked, Lock, MessageCircle, PenLine, Send, ShieldCheck, StickyNote, Trash2, X } from 'lucide-react';
import type { InboxSnippet, TransportsStatus } from '../../types';
import type { ComposeMode, FocusRequest } from './inboxDrafts';

interface Props {
  replyChannel: string;
  isInternalNote: boolean;
  draft: string;
  subject: string;
  cc: string;
  toOverride: string;
  composeMode: ComposeMode;
  focusRequest: FocusRequest;
  hasSavedDraft: boolean;
  sending: boolean;
  aiDrafting: boolean;
  aiSuggestions: string[];
  showSnippets: boolean;
  snippets: InboxSnippet[];
  transports?: TransportsStatus | null;
  contactName?: string;
  contactEmail?: string;
  contactDnd?: boolean;
  onChannelChange: (ch: string) => void;
  onInternalNoteChange: (internal: boolean) => void;
  onDraftChange: (text: string) => void;
  onSubjectChange: (s: string) => void;
  onCcChange: (c: string) => void;
  onToOverrideChange: (to: string) => void;
  onResetComposeMode: () => void;
  onDiscardDraft: () => void;
  onSubmit: (e: React.FormEvent) => void;
  onAiAssist: (mode: 'draft_reply' | 'suggest_replies' | 'internal_note') => void;
  onPickSuggestion: (text: string) => void;
  onToggleSnippets: () => void;
  onPickSnippet: (body: string) => void;
}

export function InboxComposerForm({
  replyChannel,
  isInternalNote,
  draft,
  subject,
  cc,
  toOverride,
  composeMode,
  focusRequest,
  hasSavedDraft,
  sending,
  aiDrafting,
  aiSuggestions,
  showSnippets,
  snippets,
  transports,
  contactName,
  contactEmail,
  contactDnd = false,
  onChannelChange,
  onInternalNoteChange,
  onDraftChange,
  onSubjectChange,
  onCcChange,
  onToOverrideChange,
  onResetComposeMode,
  onDiscardDraft,
  onSubmit,
  onAiAssist,
  onPickSuggestion,
  onToggleSnippets,
  onPickSnippet,
}: Props) {
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const toRef = useRef<HTMLInputElement>(null);
  const targetRef = useRef(focusRequest.target);
  const lastHandledSeqRef = useRef(focusRequest.seq);
  targetRef.current = focusRequest.target;

  // Trigger focus ONLY when focusRequest.seq advances while mounted — never steal Search focus on remount.
  useEffect(() => {
    if (focusRequest.seq <= 0 || focusRequest.seq === lastHandledSeqRef.current) return;
    lastHandledSeqRef.current = focusRequest.seq;
    if (targetRef.current === 'to' && toRef.current) {
      toRef.current.focus();
    } else {
      inputRef.current?.focus();
    }
  }, [focusRequest.seq]);

  useEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    el.style.height = 'auto';
    const next = Math.min(116, Math.max(48, el.scrollHeight));
    el.style.height = `${next}px`;
  }, [draft]);

  const isEmail = !isInternalNote && replyChannel === 'email';
  const effectiveForward = isEmail && composeMode === 'forward';
  const emailLiveSend = transports?.send_mode === 'live_send' && Boolean(transports?.smtp_configured);
  const isDraftEmail = isEmail && !emailLiveSend;
  const missingForwardRecipient = effectiveForward && !toOverride.trim();
  const blockedByDnd = contactDnd && !isInternalNote && !effectiveForward;
  const submitDisabled = sending || !draft.trim() || missingForwardRecipient || blockedByDnd;

  let stripTone: 'draft' | 'live' | 'blocked' | '' = '';
  let stripText = '';
  let submitLabel = 'Send';
  let submitClass = 'btn btn-primary';

  if (isInternalNote) {
    stripTone = 'draft';
    stripText = 'Private team note: saved inside Statera only, never sent externally.';
    submitLabel = 'Save Note';
    submitClass = 'btn btn-draft';
  } else if (blockedByDnd) {
    stripTone = 'blocked';
    stripText = `Do-Not-Disturb is active for ${contactName || 'this contact'}: outbound delivery is paused until unlocked.`;
    submitLabel = 'Paused (DND)';
    submitClass = 'btn';
  } else if (missingForwardRecipient) {
    stripTone = 'draft';
    stripText = 'Enter a recipient email in the To field before forwarding this message.';
    submitLabel = isDraftEmail ? 'Save Forward Draft' : 'Forward Email';
    submitClass = isDraftEmail ? 'btn btn-draft' : 'btn btn-primary';
  } else if (isDraftEmail) {
    stripTone = 'draft';
    stripText = 'Safe Draft Mode: saves your reply locally without sending externally. Enable Live Send in Mailbox Settings whenever ready.';
    submitLabel = effectiveForward ? 'Save Forward Draft' : 'Save Draft';
    submitClass = 'btn btn-draft';
  } else if (isEmail) {
    const dest = effectiveForward && toOverride.trim() ? toOverride.trim() : (contactEmail || contactName || 'recipient');
    stripTone = 'live';
    stripText = `Sends live email to ${dest} via ${transports?.email_address || 'your connected mailbox'}.`;
    submitLabel = effectiveForward ? 'Forward Email' : 'Send Email';
    submitClass = 'btn btn-primary';
  } else {
    stripTone = '';
    stripText = `Queues ${replyChannel.toUpperCase()} reply for ${contactName || 'contact'} through your configured channel.`;
    submitLabel = 'Send Reply';
    submitClass = 'btn btn-primary';
  }

  const preventHeaderSubmit = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      inputRef.current?.focus();
    } else if (e.key === 'Escape' && composeMode !== 'reply') {
      e.preventDefault();
      onResetComposeMode();
    }
  };

  return (
    <form
      onSubmit={onSubmit}
      data-testid="inbox-composer-form"
      style={{
        flexShrink: 0,
        maxHeight: 'min(330px, 56%)',
        overflowY: 'auto',
        padding: '10px 14px',
        borderTop: '1px solid var(--border-strong)',
        background: 'var(--surface)',
        display: 'flex',
        flexDirection: 'column',
        gap: 8,
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <div className="seg-toggle" role="group" aria-label="Reply visibility">
            <button
              type="button"
              aria-pressed={!isInternalNote}
              className={`seg-btn ${!isInternalNote ? 'active' : ''}`}
              onClick={() => onInternalNoteChange(false)}
            >
              <MessageCircle size={12} style={{ marginInlineEnd: 4 }} />
              {effectiveForward ? 'Forward' : composeMode === 'reply_all' && isEmail ? 'Reply All' : 'Direct reply'}
            </button>
            <button
              type="button"
              aria-pressed={isInternalNote}
              className={`seg-btn ${isInternalNote ? 'active' : ''}`}
              onClick={() => onInternalNoteChange(true)}
            >
              <StickyNote size={12} style={{ marginInlineEnd: 4 }} />
              Team note
            </button>
          </div>
          {composeMode !== 'reply' && isEmail && (
            <button type="button" className="btn btn-sm" data-testid="inbox-reset-mode-btn" onClick={onResetComposeMode} title="Reset to standard Reply">
              <X size={12} /> {composeMode === 'forward' ? 'Cancel forward' : 'Single reply'}
            </button>
          )}
          {hasSavedDraft && (
            <button
              type="button"
              className="btn btn-sm"
              data-testid="inbox-discard-draft-btn"
              onClick={onDiscardDraft}
              title="Discard unsent draft for this thread"
              style={{ color: 'var(--danger)' }}
            >
              <Trash2 size={12} /> Discard draft
            </button>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          {!isInternalNote && (
            <select
              className="select"
              aria-label="Reply channel"
              style={{ width: 140, minHeight: 28, padding: '3px 8px', fontSize: 12 }}
              value={replyChannel}
              onChange={(e) => onChannelChange(e.target.value)}
            >
              <option value="email">Email</option>
              <option value="whatsapp">WhatsApp</option>
              <option value="sms">SMS</option>
              <option value="fb">Facebook / IG</option>
              <option value="gmb">Google Review Reply</option>
            </select>
          )}
          <button
            type="button"
            className="btn btn-sm"
            disabled={aiDrafting}
            onClick={() => onAiAssist('draft_reply')}
            title="Drafts text into the box below, sends nothing automatically"
          >
            <PenLine size={13} /> {aiDrafting ? 'Drafting…' : 'AI Draft'}
          </button>
          <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => onAiAssist('suggest_replies')}>
            3 Ideas
          </button>
          <button type="button" className="btn btn-sm" onClick={onToggleSnippets}>
            <BookMarked size={13} /> Snippets ({snippets.length})
          </button>
        </div>
      </div>

      {isEmail && (
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 6 }}>
          {effectiveForward && (
            <input
              ref={toRef}
              className="input"
              aria-label="Forward To email address"
              style={{ minHeight: 30, padding: '4px 8px', fontSize: 12 }}
              placeholder="To: recipient@example.de"
              value={toOverride}
              onChange={(e) => onToOverrideChange(e.target.value)}
              onKeyDown={preventHeaderSubmit}
            />
          )}
          <input
            className="input"
            aria-label="Email subject"
            style={{ minHeight: 30, padding: '4px 8px', fontSize: 12 }}
            placeholder="Subject (e.g. Re: Proposal)"
            value={subject}
            onChange={(e) => onSubjectChange(e.target.value)}
            onKeyDown={preventHeaderSubmit}
          />
          <input
            className="input"
            aria-label="Email Cc recipients"
            style={{ minHeight: 30, padding: '4px 8px', fontSize: 12 }}
            placeholder="Cc (optional, comma separated)"
            value={cc}
            onChange={(e) => onCcChange(e.target.value)}
            onKeyDown={preventHeaderSubmit}
          />
        </div>
      )}

      {aiSuggestions.length > 0 && (
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: 6, background: 'var(--brand-soft)', borderRadius: 'var(--radius-sm)' }}>
          {aiSuggestions.map((sg, idx) => (
            <button key={idx} type="button" className="btn btn-sm" onClick={() => onPickSuggestion(sg)}>
              {sg.slice(0, 72)}…
            </button>
          ))}
        </div>
      )}

      {showSnippets && (
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: 6, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
          {snippets.map((sn) => (
            <button key={sn.id} type="button" className="btn btn-sm" onClick={() => onPickSnippet(sn.body)}>
              {sn.title}
            </button>
          ))}
        </div>
      )}

      <div className={`consequence-strip ${stripTone}`} data-testid="inbox-consequence-strip">
        {blockedByDnd ? (
          <Lock size={14} style={{ color: 'var(--danger)', flexShrink: 0 }} />
        ) : (
          <ShieldCheck size={14} style={{ color: stripTone === 'live' ? 'var(--brand)' : 'var(--draft)', flexShrink: 0 }} />
        )}
        <span>{stripText}</span>
      </div>

      <div style={{ display: 'flex', gap: 8, alignItems: 'flex-end' }}>
        <textarea
          ref={inputRef}
          rows={2}
          className="input"
          aria-label={isInternalNote ? 'Internal team note' : 'Reply message'}
          style={{ resize: 'vertical', minHeight: 54, maxHeight: 160, lineHeight: 1.45 }}
          placeholder={
            isInternalNote
              ? 'Write a private note for your team…'
              : `Write a ${replyChannel.toUpperCase()} reply for ${contactName || 'this contact'} (Ctrl+Enter to send)…`
          }
          value={draft}
          onChange={(e) => onDraftChange(e.target.value)}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && !submitDisabled) {
              e.preventDefault();
              e.currentTarget.form?.requestSubmit();
            } else if (e.key === 'Escape') {
              if (showSnippets) onToggleSnippets();
              else if (composeMode !== 'reply') onResetComposeMode();
              else e.currentTarget.blur();
            }
          }}
        />
        <button
          type="submit"
          className={submitClass}
          disabled={submitDisabled}
          data-testid="inbox-submit-btn"
          style={{ minHeight: 40, flexShrink: 0 }}
        >
          <Send size={14} />
          {submitLabel}
        </button>
      </div>
    </form>
  );
}
